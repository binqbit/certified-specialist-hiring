use super::*;
use anyhow::Context;
use std::time::Duration;

/// Read known wallet requests directly at a pinned finalized block. Claiming
/// only schedules the next attempt; the cursor advances with a successful read.
async fn poll(pool: &PgPool, deployment: &str) -> anyhow::Result<bool> {
    let key:Option<(String,String,String,Vec<u8>)> = sqlx::query_as("WITH due AS (
        SELECT proposal_id,deployment FROM public.booking_sync WHERE deployment=$1 AND next_read<=clock_timestamp()
        ORDER BY next_read,proposal_id FOR UPDATE SKIP LOCKED LIMIT 1)
        UPDATE public.booking_sync s SET next_read=clock_timestamp()+interval '30 seconds'
        FROM due d,public.booking_keys k,public.market_proposals p
        WHERE s.proposal_id=d.proposal_id AND s.deployment=d.deployment AND
          (k.proposal_id,k.deployment)=(s.proposal_id,s.deployment) AND p.id=k.proposal_id
        RETURNING p.id,p.client_id,p.specialist_id,k.salt")
        .bind(deployment).fetch_optional(pool).await?;
    let Some((proposal, client_id, specialist_id, salt)) = key else {
        return Ok(false);
    };
    let (pins, chain) = chain::configured().await?;
    let (mut market, block, now, config) = chain.finalized_market().await?;
    let info = market.client.get_block_info(block).await?.response;
    anyhow::ensure!(
        info.finalized && info.block_hash == block,
        "booking cursor block is not finalized"
    );
    let height = i64::try_from(info.block_height.height)?;
    let buyer = terms::account(&client_id).map_err(|_| anyhow::anyhow!("invalid booking buyer"))?;
    let specialist = terms::account(&specialist_id)
        .map_err(|_| anyhow::anyhow!("invalid booking specialist"))?;
    let request_id = terms::request_id(
        buyer,
        salt.try_into()
            .map_err(|_| anyhow::anyhow!("invalid stored salt"))?,
    );
    let current = Chain::request_at(&mut market, block, request_id).await?;
    let request = match current {
        Some(request) => {
            anyhow::ensure!(
                request.buyer == buyer && request.terms.specialist == specialist,
                "booking participants mismatch"
            );
            let owner = identity::stored_actor(Mode::Wallet, &client_id)
                .context("invalid booking actor")?;
            let agreed = market::agreed(pool, &proposal, &owner)
                .await
                .map_err(|_| anyhow::anyhow!("booking agreement unavailable"))?;
            anyhow::ensure!(
                request.terms.agreement_hash
                    == terms::agreement_digest(&agreed)
                        .map_err(|_| anyhow::anyhow!("invalid agreement"))?,
                "booking agreement mismatch"
            );
            let mut snapshot = Snapshot {
                market,
                block,
                now,
                config,
                key: deployment.to_owned(),
                module: pins.module,
            };
            let (execution, reviewers) =
                work_projection(&mut snapshot, request_id, &request).await?;
            json!({"requestId":hex::encode(request_id),"request":request_summary(&request),"work":execution,"reviewers":reviewers})
        }
        None => {
            json!({"requestId":hex::encode(request_id),"request":null,"work":null,"reviewers":[]})
        }
    };
    save_snapshot(
        &mut *pool.acquire().await?,
        &proposal,
        deployment,
        height,
        &block.to_string(),
        &request,
    )
    .await?;
    Ok(true)
}

async fn save_snapshot(
    db: &mut sqlx::PgConnection,
    proposal: &str,
    deployment: &str,
    height: i64,
    block: &str,
    state: &Value,
) -> Result<(), sqlx::Error> {
    // A response from a slower poll can arrive after a newer finalized snapshot.
    let terminal = matches!(
        state["request"]["status"].as_str(),
        Some("Withdrawn" | "Expired")
    ) || state["work"]["phase"] == "Closed";
    sqlx::query("UPDATE public.booking_sync SET block_height=$3,block_hash=$4,checked_at=clock_timestamp(),snapshot=$5,
           next_read=CASE WHEN $6 THEN 'infinity'::timestamptz ELSE next_read END
           WHERE proposal_id=$1 AND deployment=$2 AND (block_height IS NULL OR block_height<$3 OR (block_height=$3 AND block_hash=$4))")
        .bind(proposal).bind(deployment).bind(height).bind(block).bind(state).bind(terminal).execute(db).await?;
    Ok(())
}

async fn work_projection(
    snapshot: &mut Snapshot,
    id: marketplace::Digest,
    request: &Request,
) -> anyhow::Result<(Value, Vec<String>)> {
    if request.status != marketplace::RequestStatus::Confirmed
        || !snapshot
            .supports_work()
            .await
            .map_err(|error| anyhow::anyhow!(error.1))?
    {
        return Ok((Value::Null, Vec::new()));
    }
    let Some(work) = snapshot
        .market
        .view::<_, Option<marketplace::WorkRecord>, ViewError>("viewWork", &id, snapshot.block)
        .await?
    else {
        return Ok((Value::Null, Vec::new()));
    };
    let mut state = json!({"price":amount(work.price),"minutes":work.minutes,"deadline":terms::timestamp(work.deadline),
        "corrections":work.corrections,"pendingInvoice":work.pending_invoice.map(hex::encode),"reviewEnds":work.latest_delivery.and_then(|d|d.review_ends.map(terms::timestamp)),
        "agreement":hex::encode(work.agreement),"phase":format!("{:?}",work.phase),"outcome":work.outcome.map(work::outcome_name),"version":work.version,
        "delivery":work.latest_delivery.map(|d|hex::encode(d.content)),"case":work.dispute.map(|d|hex::encode(d.key.id))});
    let Some(dispute) = work.dispute else {
        return Ok((state, Vec::new()));
    };
    anyhow::ensure!(
        dispute.key.consumer == snapshot.market.address,
        "case consumer mismatch"
    );
    let mut audit = snapshot
        .audit()
        .await
        .map_err(|error| anyhow::anyhow!(error.1))?;
    let case = audit
        .view::<_, Option<auditor_interface::AuditCase>, ViewError>(
            "viewCase",
            &dispute.key,
            snapshot.block,
        )
        .await?
        .context("missing governed case")?;
    let replacement = audit
        .view::<_, auditor_interface::ReplacementState, ViewError>(
            "viewReplacement",
            &dispute.key,
            snapshot.block,
        )
        .await?;
    state["casePhase"] = json!(work::phase_label(case.phase));
    state["caseDeadline"] = json!(terms::timestamp(case.deadline));
    let reviewers = work::reviewers(&case, &replacement)
        .map(|(member, _)| member.to_string())
        .collect();
    Ok((state, reviewers))
}

pub(crate) async fn for_proposal(
    db: &mut sqlx::PgConnection,
    proposal: &str,
) -> Result<Option<Value>, sqlx::Error> {
    let Some(d) = chain::deployment().map_err(|e| sqlx::Error::Configuration(e.into()))? else {
        return Ok(None);
    };
    let key = d.key();
    sqlx::query_scalar("SELECT jsonb_build_object('deployment',deployment,'height',block_height::text,'blockHash',block_hash,'checkedAt',checked_at,'state',snapshot)
            FROM public.booking_sync WHERE proposal_id=$1 AND deployment=$2 AND checked_at IS NOT NULL")
        .bind(proposal).bind(key).fetch_optional(db).await
}

pub(crate) async fn run(pool: &PgPool, mode: Mode) {
    if mode != Mode::Wallet {
        std::future::pending::<()>().await;
    }
    let deployment = match chain::deployment() {
        Ok(Some(d)) => d.key(),
        Ok(None) => {
            std::future::pending::<()>().await;
            return;
        }
        Err(error) => {
            tracing::error!(%error,"invalid booking deployment");
            return;
        }
    };
    loop {
        match tokio::time::timeout(Duration::from_secs(25), poll(pool, &deployment)).await {
            Ok(Ok(true)) => continue,
            Ok(Ok(false)) => (),
            Ok(Err(e)) => tracing::warn!(error=%e,"could not reconcile finalized booking"),
            Err(_) => tracing::warn!("finalized booking reconciliation timed out"),
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

pub(super) async fn projection(
    State(w): State<Workspace>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Reply {
    w.agreed(&headers, &id).await?;
    let mut db = w.pool.acquire().await.map_err(unavailable)?;
    let value = for_proposal(&mut db, &id).await.map_err(unavailable)?;
    Ok(Json(json!({"finalized":value})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires migrated disposable PostgreSQL in CSH_TEST_DATABASE_URL"]
    async fn cursor_preserves_latest_finalized_state_after_delayed_reads() {
        let pool = PgPool::connect(&std::env::var("CSH_TEST_DATABASE_URL").unwrap())
            .await
            .unwrap();
        let mut tx = pool.begin().await.unwrap();
        let proposal:String=sqlx::query_scalar("WITH offer AS (
                INSERT INTO public.market_offers(owner_id,owner_name,title,specialty,description,hourly_rate_micro_ccd,qualifications,published)
                VALUES('seller','Seller','Review','Data','Review',1,'[]',true) RETURNING id
            ), brief AS (
                INSERT INTO public.market_briefs(owner_id,title,description,criteria,budget_micro_ccd,deadline)
                VALUES('buyer','Data','Validate','Complete',10,current_date) RETURNING id
            ) INSERT INTO public.market_proposals(client_id,specialist_id,offer_id,offer_revision,offer_title,specialist_name,
                qualifications,brief_id,brief_revision,title,description,criteria,deadline)
                SELECT 'buyer','seller',offer.id,1,'Review','Seller','[]',brief.id,1,'Data','Validate','Complete',current_date
                FROM offer,brief RETURNING id").fetch_one(&mut *tx).await.unwrap();
        let deployment = "disposable-test";
        sqlx::query(
            "INSERT INTO public.booking_keys(proposal_id,deployment,salt) VALUES($1,$2,$3)",
        )
        .bind(&proposal)
        .bind(deployment)
        .bind([3_u8; 32].as_slice())
        .execute(&mut *tx)
        .await
        .unwrap();
        let read: Option<i64> =
            sqlx::query_scalar("SELECT block_height FROM public.booking_sync WHERE proposal_id=$1")
                .bind(&proposal)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(read, None);
        let pending = json!({"request":{"status":"Pending"},"work":null});
        let closed = json!({"request":{"status":"Confirmed"},"work":{"phase":"Closed"}});
        save_snapshot(&mut tx, &proposal, deployment, 51, "pending", &pending)
            .await
            .unwrap();
        save_snapshot(&mut tx, &proposal, deployment, 52, "accepted", &closed)
            .await
            .unwrap();
        save_snapshot(&mut tx, &proposal, deployment, 51, "pending", &pending)
            .await
            .unwrap();
        save_snapshot(
            &mut tx,
            &proposal,
            deployment,
            52,
            "conflicting-hash",
            &pending,
        )
        .await
        .unwrap();
        let (height,hash,snapshot,finished):(i64,String,Value,bool)=sqlx::query_as("SELECT block_height,block_hash,snapshot,next_read='infinity' FROM public.booking_sync WHERE proposal_id=$1")
            .bind(&proposal).fetch_one(&mut *tx).await.unwrap();
        assert_eq!(
            (height, hash, snapshot, finished),
            (52, "accepted".into(), closed, true)
        );
        tx.rollback().await.unwrap();
    }
}
