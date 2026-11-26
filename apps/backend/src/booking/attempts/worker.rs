//! Reconcile only signed hashes. Read the original payload even for a reject:
//! a failed transaction's summary does not identify all reviewed parameters.
use super::*;
use anyhow::{ensure, Context};
use concordium_rust_sdk::{
    base::{
        hashes::TransactionHash,
        transactions::{BlockItem, EncodedPayload, Payload, UpdateContractPayload},
    },
    endpoints::QueryError,
    types::{AccountTransactionEffects, RejectReason},
    v2::upward::Upward,
};
use concordium_std::{AccountAddress, ContractAddress};
use futures_util::TryStreamExt;
use std::time::Duration;

#[derive(sqlx::FromRow)]
struct Pending {
    id: String,
    actor: String,
    method: String,
    target_index: String,
    target_subindex: String,
    target_module: String,
    amount: String,
    parameter_digest: Vec<u8>,
    after_height: i64,
    tx_hash: String,
}
impl Pending {
    fn matches(&self, sender: AccountAddress, call: &UpdateContractPayload) -> bool {
        let Ok(owner) = terms::account(&self.actor) else {
            return false;
        };
        sender.is_alias(&owner)
            && call.address.index.to_string() == self.target_index
            && call.address.subindex.to_string() == self.target_subindex
            && call.receive_name.as_receive_name().get_chain_name() == self.method
            && call.amount.micro_ccd().to_string() == self.amount
            && Sha256::digest(call.message.as_ref())[..] == self.parameter_digest
    }
}

enum Observation {
    Pending,
    Different,
    Final {
        block: String,
        index: i64,
        reason: Option<String>,
    },
}

fn signed_call(
    item: BlockItem<EncodedPayload>,
) -> anyhow::Result<Option<(AccountAddress, UpdateContractPayload)>> {
    let (sender, bytes) = match item {
        BlockItem::AccountTransaction(t) => (t.header.sender, t.payload),
        BlockItem::AccountTransactionV1(t) => (t.header.sender, t.payload),
        _ => return Ok(None),
    };
    Ok(match bytes.decode()? {
        Payload::Update { payload } => Some((sender, payload)),
        _ => None,
    })
}

fn rejection(reason: &RejectReason) -> String {
    match reason {
        RejectReason::RejectedReceive { reject_reason, .. } => {
            format!("Contract rejection {reject_reason}")
        }
        // Other protocol reasons have a stable variant name. Do not copy
        // arguments, credential identifiers or arbitrary chain bytes to storage.
        other => format!("{other:?}")
            .split([' ', '{', '('])
            .next()
            .unwrap_or("Transaction rejected")
            .to_owned(),
    }
}

async fn observe(a: &Pending, deployment: &str) -> anyhow::Result<Observation> {
    let mut s = Snapshot::finalized().await?;
    ensure!(s.key == deployment, "unexpected booking deployment");
    let client = &mut s.head.market.client;
    let hash: TransactionHash = a.tx_hash.parse()?;
    let status = match client.get_block_item_status(&hash).await {
        Err(QueryError::NotFound) => return Ok(Observation::Pending),
        result => result?,
    };
    let Some((block, summary)) = status.is_finalized() else {
        return Ok(Observation::Pending);
    };
    ensure!(summary.hash == hash, "transaction summary hash mismatch");
    let info = client.get_block_info(*block).await?.response;
    ensure!(
        info.finalized && info.block_hash == *block,
        "unfinalized transaction block"
    );
    if i64::try_from(info.block_height.height)? <= a.after_height {
        return Ok(Observation::Different);
    }
    let mut items = client.get_block_items(*block).await?;
    ensure!(items.block_hash == *block, "transaction block mismatch");
    // The summary supplies the exact transaction position. Drop the stream as
    // soon as that signed item arrives and verify its locally computed hash.
    let mut index = 0;
    let item = loop {
        let t = items
            .response
            .try_next()
            .await?
            .context("transaction missing in finalized block")?;
        if index == summary.index.index {
            break t.known().context("unknown transaction encoding")?;
        }
        index += 1;
    };
    ensure!(item.hash() == hash, "signed transaction hash mismatch");
    let Some((sender, call)) = signed_call(item)? else {
        return Ok(Observation::Different);
    };
    if !a.matches(sender, &call) {
        return Ok(Observation::Different);
    }
    let address = ContractAddress::new(a.target_index.parse()?, a.target_subindex.parse()?);
    let instance = client.get_instance_info(address, *block).await?.response;
    ensure!(
        instance.source_module().to_string() == a.target_module,
        "unexpected module at transaction block"
    );
    let details = summary
        .details
        .as_known()
        .and_then(|d| d.as_account_transaction())
        .context("unknown account transaction summary")?;
    ensure!(details.sender.is_alias(&sender), "summary sender mismatch");
    let reason = match &details.effects {
        Upward::Known(AccountTransactionEffects::None { reject_reason, .. }) => Some(
            reject_reason
                .as_known()
                .map_or_else(|| "Unrecognized protocol rejection".to_owned(), rejection),
        ),
        Upward::Known(AccountTransactionEffects::ContractUpdateIssued { .. }) => None,
        _ => anyhow::bail!("unexpected contract update outcome"),
    };
    Ok(Observation::Final {
        block: block.to_string(),
        index: i64::try_from(index)?,
        reason,
    })
}

/// A manually recovered hash must match a finalized signed transaction. The
/// writer also preserves any other hash while its outcome is still unknown.
pub(super) async fn verify_recovery(
    pool: &PgPool,
    proposal: &str,
    deployment: &str,
    actor: &str,
    id: &str,
    hash: &str,
) -> ApiResult<()> {
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad("Enter the 64-character transaction hash from Wallet."));
    }
    let attempt:Pending=sqlx::query_as("SELECT id::text,actor,method,target_index,target_subindex,target_module,amount,parameter_digest,after_height,$5::text AS tx_hash
        FROM public.wallet_attempts WHERE id=$1::text::uuid AND proposal_id=$2 AND deployment=$3 AND actor=$4")
        .bind(id).bind(proposal).bind(deployment).bind(actor).bind(hash).fetch_optional(pool).await.map_err(unavailable)?.ok_or_else(missing)?;
    match tokio::time::timeout(Duration::from_secs(18), observe(&attempt, deployment))
        .await
        .map_err(unavailable)?
        .map_err(unavailable)?
    {
        Observation::Final { .. } => Ok(()),
        Observation::Pending => Err(conflict(
            "This hash has not finalized yet. Check it in Wallet and try again.",
        )),
        Observation::Different => Err(bad("This hash does not match the reviewed wallet action.")),
    }
}

async fn poll(pool: &PgPool, deployment: &str) -> anyhow::Result<bool> {
    let row:Option<Pending>=sqlx::query_as("WITH due AS (SELECT id FROM public.wallet_attempts WHERE deployment=$1 AND state IN ('submitted','late')
        AND next_check<=clock_timestamp() ORDER BY next_check LIMIT 1 FOR UPDATE SKIP LOCKED)
        UPDATE public.wallet_attempts a SET next_check=clock_timestamp()+interval '20 seconds' FROM due WHERE a.id=due.id
        RETURNING a.id::text,a.actor,a.method,a.target_index,a.target_subindex,a.target_module,a.amount,a.parameter_digest,a.after_height,a.tx_hash")
        .bind(deployment).fetch_optional(pool).await?;
    let Some(a) = row else { return Ok(false) };
    let outcome = observe(&a, deployment).await?;
    save(pool, &a.id, &a.tx_hash, outcome).await?;
    Ok(true)
}
async fn save(pool: &PgPool, id: &str, hash: &str, outcome: Observation) -> anyhow::Result<()> {
    match outcome {
        Observation::Pending => (),
        Observation::Different => {
            sqlx::query("UPDATE public.wallet_attempts SET state=CASE WHEN state='late' THEN 'cancelled' ELSE 'awaiting' END,tx_hash=NULL,reason='This hash does not match the reviewed wallet action.'
                WHERE id=$1::text::uuid AND state IN ('submitted','late') AND tx_hash=$2").bind(id).bind(hash).execute(pool).await?;
        }
        Observation::Final {
            block,
            index,
            reason,
        } => {
            let mut tx = pool.begin().await?;
            let status = if reason.is_some() {
                "rejected"
            } else {
                "succeeded"
            };
            let result=sqlx::query_as::<_,(String,String)>("UPDATE public.wallet_attempts SET state=$3,block_hash=$4,tx_index=$5,reason=$6
                WHERE id=$1::text::uuid AND state IN ('submitted','late') AND tx_hash=$2 RETURNING proposal_id,deployment")
                .bind(id).bind(hash).bind(status).bind(block).bind(index).bind(reason).fetch_optional(&mut *tx).await;
            let row = match result {
                Err(ref e)
                    if e.as_database_error().and_then(|e| e.constraint())
                        == Some("wallet_finalized_transaction") =>
                {
                    tx.rollback().await?;
                    sqlx::query("UPDATE public.wallet_attempts SET state=CASE WHEN state='late' THEN 'cancelled' ELSE 'awaiting' END,tx_hash=NULL,reason='This transaction was recorded for another attempt.' WHERE id=$1::text::uuid AND state IN ('submitted','late') AND tx_hash=$2")
                        .bind(id).bind(hash).execute(pool).await?;
                    return Ok(());
                }
                result => result?,
            };
            if let Some((proposal, deployment)) = row {
                sqlx::query("UPDATE public.booking_sync SET next_read=clock_timestamp() WHERE proposal_id=$1 AND deployment=$2")
                    .bind(proposal).bind(deployment).execute(&mut *tx).await?;
            }
            tx.commit().await?;
        }
    }
    Ok(())
}
pub(crate) async fn run(pool: &PgPool, mode: Mode) {
    let deployment = if mode == Mode::Wallet {
        chain::deployment().ok().flatten()
    } else {
        None
    };
    let Some(deployment) = deployment else {
        std::future::pending::<()>().await;
        return;
    };
    let key = deployment.key();
    loop {
        match tokio::time::timeout(Duration::from_secs(18), poll(pool, &key)).await {
            Ok(Ok(true)) => continue,
            Ok(Ok(false)) => (),
            Ok(Err(e)) => tracing::warn!(error=%e,"wallet transaction reconciliation failed"),
            Err(_) => tracing::warn!("wallet transaction reconciliation timed out"),
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

#[cfg(test)]
mod tests;
