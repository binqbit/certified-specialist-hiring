use super::{projection::work_projection, save_snapshot};
use crate::{
    booking::{terms, view::request_summary, Snapshot},
    chain,
    identity::{self, Mode},
    market,
};
use anyhow::Context;
use marketplace_chain::chain::Chain;
use serde_json::json;
use sqlx::PgPool;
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
    let mut snapshot = Snapshot::finalized().await?;
    anyhow::ensure!(snapshot.key == deployment, "booking deployment mismatch");
    let block = snapshot.block;
    let info = snapshot.market.client.get_block_info(block).await?.response;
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
    let current = Chain::request_at(&mut snapshot.market, block, request_id).await?;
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
