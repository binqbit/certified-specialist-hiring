//! Privileged delivery worker. Only the delivery process loads the receipt signing key.
use super::*;
use anyhow::{ensure, Context};
use concordium_std::{SignatureEd25519, Timestamp};
use ed25519_dalek::{Signer, SigningKey};
use marketplace::{AccessReceipt, DeliveryRef, WorkPhase};
use std::time::Duration;

#[derive(sqlx::FromRow)]
struct Check {
    proposal_id: String,
    agreement: String,
    digest: String,
    booking_terms: Vec<u8>,
    salt: Vec<u8>,
    client_id: String,
    specialist_id: String,
}

struct ReceiptTarget {
    network: Digest,
    market: concordium_std::ContractAddress,
    id: Digest,
    buyer: AccountAddress,
    specialist: AccountAddress,
    verifier: concordium_std::PublicKeyEd25519,
}

impl ReceiptTarget {
    async fn attest(
        &self,
        item: &Check,
        deployment: &str,
        key: &SigningKey,
        request: &Request,
        work: &WorkRecord,
        now: Timestamp,
    ) -> anyhow::Result<Option<AccessReceipt>> {
        ensure!(
            request.status == marketplace::RequestStatus::Confirmed
                && request.buyer == self.buyer
                && request.terms.specialist == self.specialist
                && request.terms_digest.as_slice() == item.booking_terms,
            "delivery does not belong to the confirmed booking"
        );
        if work.phase != WorkPhase::AwaitingAccess || hex::encode(work.agreement) != item.agreement
        {
            return Ok(None);
        }
        let delivery = work.latest_delivery.context("missing submitted work")?;
        if hex::encode(delivery.content) != item.digest {
            return Ok(None);
        }
        ensure!(
            work.policy.delivery_key.0 == key.verifying_key().to_bytes()
                && work.policy.delivery_key != self.verifier,
            "wrong delivery signer"
        );
        ensure!(
            now >= delivery.submitted_at,
            "unfinalized delivery timestamp"
        );
        let object =
            storage::object_key(deployment, &item.proposal_id, &item.agreement, &item.digest);
        // Verify the same immutable bytes served by the buyer's authorized download.
        storage::configured()
            .await?
            .get(&object, &item.digest)
            .await?;
        let reference = DeliveryRef {
            id: self.id,
            agreement: work.agreement,
            content: delivery.content,
        };
        let message = marketplace::access_receipt_message(
            &self.network,
            self.market,
            &reference,
            self.buyer,
            self.specialist,
            now,
        );
        Ok(Some(AccessReceipt {
            id: self.id,
            agreement: work.agreement,
            content: delivery.content,
            granted_at: now,
            signature: SignatureEd25519(key.sign(&message).to_bytes()),
        }))
    }
}

async fn check(pool: &PgPool, deployment: &str, key: &SigningKey) -> anyhow::Result<bool> {
    let item:Option<Check>=sqlx::query_as("WITH due AS (
        SELECT j.proposal_id,j.deployment,j.agreement,j.digest FROM public.delivery_checks j
        JOIN public.delivery_recipients eligible USING (proposal_id,deployment,agreement,digest)
        WHERE j.deployment=$1 AND j.next_read<=clock_timestamp()
        AND NOT EXISTS(SELECT FROM public.delivery_receipts r WHERE (r.proposal_id,r.deployment,r.agreement,r.digest)=(j.proposal_id,j.deployment,j.agreement,j.digest))
        ORDER BY j.next_read,j.proposal_id FOR UPDATE OF j SKIP LOCKED LIMIT 1)
        UPDATE public.delivery_checks j SET next_read=clock_timestamp()+interval '30 seconds' FROM due d,public.delivery_recipients m
        WHERE (j.proposal_id,j.deployment,j.agreement,j.digest)=(d.proposal_id,d.deployment,d.agreement,d.digest)
          AND (m.proposal_id,m.deployment,m.agreement,m.digest)=(d.proposal_id,d.deployment,d.agreement,d.digest)
        RETURNING m.proposal_id,m.agreement,m.digest,m.booking_terms,m.salt,m.client_id,m.specialist_id")
        .bind(deployment).fetch_optional(pool).await?;
    let Some(item) = item else { return Ok(false) };
    let (_, chain) = chain::configured().await?;
    let marketplace_chain::chain::FinalizedMarket {
        mut market,
        block,
        time_ms: now,
        config,
        ..
    } = chain.finalized_market().await?;
    let buyer =
        terms::account(&item.client_id).map_err(|_| anyhow::anyhow!("invalid recipient"))?;
    let specialist =
        terms::account(&item.specialist_id).map_err(|_| anyhow::anyhow!("invalid sender"))?;
    let id = terms::request_id(
        buyer,
        item.salt
            .as_slice()
            .try_into()
            .map_err(|_| anyhow::anyhow!("invalid request salt"))?,
    );
    let req = Chain::request_at(&mut market, block, id)
        .await?
        .context("missing booking")?;
    let w = market
        .view::<_, Option<WorkRecord>, ViewError>("viewWork", &id, block)
        .await?
        .context("missing work")?;
    if w.phase == WorkPhase::Closed {
        // Only closure rules out a future match. A lagging finalized node may
        // still be reporting the agreement version before this upload.
        sqlx::query(
            "UPDATE public.delivery_checks SET next_read='infinity'
            WHERE proposal_id=$1 AND deployment=$2 AND agreement=$3",
        )
        .bind(&item.proposal_id)
        .bind(deployment)
        .bind(&item.agreement)
        .execute(pool)
        .await?;
        return Ok(true);
    }
    let target = ReceiptTarget {
        network: config.network,
        market: market.address,
        id,
        buyer,
        specialist,
        verifier: config.verifier,
    };
    let Some(receipt) = target
        .attest(
            &item,
            deployment,
            key,
            &req,
            &w,
            Timestamp::from_timestamp_millis(now),
        )
        .await?
    else {
        return Ok(true);
    };
    sqlx::query("INSERT INTO public.delivery_receipts(proposal_id,deployment,agreement,digest,granted_at,signature,uploader)
        VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT DO NOTHING")
        .bind(item.proposal_id).bind(deployment).bind(item.agreement).bind(item.digest)
        .bind(i64::try_from(now)?).bind(receipt.signature.0.as_slice()).bind(item.specialist_id).execute(pool).await?;
    Ok(true)
}

pub(crate) async fn run(pool: &PgPool) -> anyhow::Result<()> {
    let key = SigningKey::from_bytes(
        &hex::decode(storage::secret("CSH_DELIVERY_SEED_FILE")?)?
            .try_into()
            .map_err(|_| anyhow::anyhow!("expected 32-byte delivery seed"))?,
    );
    ensure!(
        hex::encode(key.verifying_key().to_bytes()) == std::env::var("CSH_DELIVERY_PUBLIC_KEY")?,
        "delivery public key mismatch"
    );
    storage::configured().await?;
    let d = chain::deployment()?.context("delivery signer requires pinned marketplace")?;
    let deployment = d.key();
    let mut next_heartbeat = tokio::time::Instant::now();
    loop {
        let worked =
            match tokio::time::timeout(Duration::from_secs(45), check(pool, &deployment, &key))
                .await
            {
                Ok(Ok(worked)) => worked,
                Ok(Err(e)) => {
                    tracing::warn!(error=%e,"delivery access check unavailable");
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    continue;
                }
                Err(_) => {
                    tracing::warn!("delivery access check timed out");
                    continue;
                }
            };
        // Report only after the queue was readable and our own S3 credential worked.
        if next_heartbeat <= tokio::time::Instant::now() {
            next_heartbeat = tokio::time::Instant::now() + Duration::from_secs(15);
            let report = async {
                let snapshot = Snapshot::finalized().await?;
                ensure!(
                    snapshot.key == deployment
                        && snapshot.head.config.verifier.0 != key.verifying_key().to_bytes(),
                    "delivery signer deployment or key mismatch"
                );
                storage::configured().await?.check_access(false).await?;
                let heartbeat = sqlx::query(
                    "INSERT INTO public.delivery_signer_health(deployment, public_key)
                     SELECT $1, $2 WHERE has_table_privilege(current_user,'public.delivery_receipts','INSERT')
                     ON CONFLICT(deployment,public_key) DO UPDATE SET last_seen_at=clock_timestamp()"
                )
                .bind(&deployment)
                .bind(key.verifying_key().as_bytes().as_slice())
                .execute(pool)
                .await?;
                ensure!(
                    heartbeat.rows_affected() == 1,
                    "signer cannot insert delivery receipts"
                );
                anyhow::Ok(())
            };
            match tokio::time::timeout(Duration::from_secs(6), report).await {
                Ok(Ok(())) => (),
                Ok(Err(error)) => tracing::warn!(%error, "delivery signer unavailable"),
                Err(_) => tracing::warn!("delivery signer readiness check timed out"),
            }
        }
        if !worked {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "../rehearsal.rs"]
mod rehearsal;
