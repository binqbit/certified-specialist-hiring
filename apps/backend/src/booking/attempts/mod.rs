//! Owner-scoped records of the exact wallet update prepared for one booking.
//! These records never authorize a contract call or hold a spending key.
mod worker;
use super::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};
pub(crate) use worker::run;

pub(super) fn routes() -> Router<Workspace> {
    Router::new()
        .route("/api/proposals/:id/wallet-attempts", get(list).post(create))
        .route("/api/proposals/:id/wallet-attempts/:attempt", post(update))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Prepare {
    id: String,
    receive_name: String,
    #[serde(deserialize_with = "parameter_bytes")]
    parameter: Vec<u8>,
    amount: String,
    target_index: String,
    target_subindex: String,
    target_module: String,
}
fn parameter_bytes<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
    use serde::de::Error;
    let hex = String::deserialize(d)?;
    if hex.len() > 2 * concordium_rust_sdk::smart_contracts::common::constants::MAX_PARAMETER_LEN {
        return Err(D::Error::custom("Parameter exceeds the contract limit."));
    }
    hex::decode(hex).map_err(D::Error::custom)
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
enum Change {
    Attach { hash: String },
    Recover { hash: String },
    Cancel,
}
fn conflict(msg: &str) -> Error {
    Error(StatusCode::CONFLICT, msg.into())
}
fn missing() -> Error {
    Error(StatusCode::NOT_FOUND, "Wallet attempt not found.".into())
}
fn uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
async fn owner(w: &Workspace, h: &HeaderMap) -> Result<Actor, AccessError> {
    let actor = identity::require_actor(&w.pool, h, w.mode)
        .await
        .map_err(AccessError::Session)?;
    if w.mode != Mode::Wallet {
        return Err(bad("A wallet session is required.").into());
    }
    Ok(actor)
}
pub(super) fn deployment_key() -> ApiResult<String> {
    chain::deployment()
        .map_err(unavailable)?
        .map(|d| d.key())
        .ok_or_else(|| unavailable("deployment not configured"))
}

pub(super) async fn history(
    pool: &PgPool,
    proposal: &str,
    deployment: &str,
    actor: &str,
) -> ApiResult<Value> {
    let records:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',id,'receiveName',method,'amount',amount,'overtime',overtime,
        'status',state,'hash',tx_hash,'block',block_hash,'transactionIndex',tx_index,'reason',reason,'createdAt',created_at)
        FROM public.wallet_attempts WHERE proposal_id=$1 AND deployment=$2 AND actor=$3
        ORDER BY (state IN ('awaiting','submitted','late')) DESC,created_at DESC LIMIT 20")
        .bind(proposal).bind(deployment).bind(actor).fetch_all(pool).await.map_err(unavailable)?;
    Ok(json!(records))
}
async fn list(
    State(w): State<Workspace>,
    Path(proposal): Path<String>,
    headers: HeaderMap,
) -> Reply {
    let actor = owner(&w, &headers).await?;
    Ok(Json(
        history(&w.pool, &proposal, &deployment_key()?, &actor.id).await?,
    ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Booking,
    Work,
    Audit,
}
fn target(method: &str) -> ApiResult<Target> {
    let (contract, entry) = method
        .split_once('.')
        .ok_or_else(|| bad("Invalid wallet entry point."))?;
    match (contract, entry) {
        (
            "marketplace",
            "submitWorkRequest" | "confirmRequest" | "withdrawRequest" | "expireRequest",
        ) => Ok(Target::Booking),
        (
            "marketplace",
            "submitDelivery"
            | "attestAccess"
            | "acceptDelivery"
            | "requestCorrection"
            | "proposeChange"
            | "approveChange"
            | "withdrawChange"
            | "openWorkDispute"
            | "applyVerdict"
            | "agreeWorkSettlement"
            | "applySettlement"
            | "withdraw"
            | "proposeDirectSettlement"
            | "withdrawDirectSettlement"
            | "acceptDirectSettlement",
        ) => Ok(Target::Work),
        (
            "auditor_registry",
            "respondCase"
            | "submitReview"
            | "submitFallback"
            | "withdrawSettlement"
            | "agreeReplacement"
            | "withdrawReplacement",
        ) => Ok(Target::Audit),
        _ => Err(bad("Unsupported wallet entry point.")),
    }
}

async fn create(
    State(w): State<Workspace>,
    Path(proposal): Path<String>,
    headers: HeaderMap,
    Json(input): Json<Prepare>,
) -> Reply {
    let actor = owner(&w, &headers).await?;
    if !uuid(&input.id)
        || input
            .amount
            .parse::<u64>()
            .ok()
            .map(|n| n.to_string())
            .as_ref()
            != Some(&input.amount)
    {
        return Err(bad("Invalid wallet attempt parameters.").into());
    }
    let parameter = &input.parameter;
    let target = target(&input.receive_name)?;
    let (snapshot, prefix) = if target == Target::Booking {
        let agreed = market::agreed(&w.pool, &proposal, &actor)
            .await
            .map_err(AccessError::Market)?;
        let mut snapshot = Snapshot::finalized().await.map_err(unavailable)?;
        if input.receive_name == "marketplace.submitWorkRequest"
            && (!snapshot.head.supports_work
                || agreed["clientId"] != actor.id
                || agreed["status"] != "agreed")
        {
            return Err(bad(
                "Only the client may fund an agreed booking with delivery and payouts.",
            )
            .into());
        }
        let salt: Vec<u8> = sqlx::query_scalar(
            "SELECT salt FROM public.booking_keys WHERE proposal_id=$1 AND deployment=$2",
        )
        .bind(&proposal)
        .bind(&snapshot.key)
        .fetch_optional(&w.pool)
        .await
        .map_err(unavailable)?
        .ok_or_else(missing)?;
        let buyer = terms::account(agreed["clientId"].as_str().ok_or_else(missing)?)?;
        let id = terms::request_id(
            buyer,
            salt.try_into()
                .map_err(|_| unavailable("invalid booking salt"))?,
        );
        if input.receive_name == "marketplace.confirmRequest"
            && (agreed["specialistId"] != actor.id
                || !snapshot.has_work_record(id).await.map_err(unavailable)?)
        {
            return Err(bad(
                "Only the specialist may confirm a booking with delivery and payouts.",
            )
            .into());
        }
        (snapshot, id.to_vec())
    } else {
        work::wallet_resource(&w, &actor, &proposal, target == Target::Audit).await?
    };
    let (address, module) = if target == Target::Audit {
        (
            snapshot.head.config.auditor_registry,
            snapshot.head.config.auditor_registry_module,
        )
    } else {
        (snapshot.head.market.address, snapshot.module)
    };
    if !parameter.starts_with(&prefix)
        || input.target_index != address.index.to_string()
        || input.target_subindex != address.subindex.to_string()
        || input.target_module != module.to_string()
    {
        return Err(bad("The action does not match this booking and deployment.").into());
    }
    let overtime = if input.receive_name == "marketplace.confirmRequest" {
        let parsed: marketplace::ConfirmRequest = concordium_std::from_bytes(parameter)
            .map_err(|_| bad("Invalid specialist confirmation."))?;
        Some(json!(parsed
            .overtime
            .iter()
            .map(|d| json!({"day":d.day,"minutes":d.minutes}))
            .collect::<Vec<_>>()))
    } else {
        None
    };
    let height = i64::try_from(snapshot.head.height).map_err(unavailable)?;
    reserve(
        &w.pool,
        &proposal,
        &snapshot.key,
        &actor.id,
        &input,
        overtime,
        height,
    )
    .await
}

async fn reserve(
    pool: &PgPool,
    proposal: &str,
    deployment: &str,
    actor: &str,
    input: &Prepare,
    overtime: Option<Value>,
    height: i64,
) -> Reply {
    let digest = Sha256::digest(&input.parameter);
    let created=sqlx::query("INSERT INTO public.wallet_attempts(id,proposal_id,deployment,actor,method,target_index,target_subindex,target_module,
       parameter_digest,amount,overtime,after_height)
       SELECT $1::text::uuid,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12
       WHERE NOT EXISTS (SELECT FROM public.wallet_attempts WHERE proposal_id=$2 AND deployment=$3 AND actor=$4 AND state='late')
       ON CONFLICT DO NOTHING")
        .bind(&input.id).bind(proposal).bind(deployment).bind(actor).bind(&input.receive_name)
        .bind(&input.target_index).bind(&input.target_subindex).bind(&input.target_module).bind(&digest[..])
        .bind(&input.amount).bind(overtime).bind(height).execute(pool).await.map_err(unavailable)?;
    if created.rows_affected() == 0 {
        let same:bool=sqlx::query_scalar("SELECT EXISTS (SELECT FROM public.wallet_attempts WHERE id=$1::text::uuid AND proposal_id=$2 AND
            deployment=$3 AND actor=$4 AND method=$5 AND parameter_digest=$6 AND amount=$7 AND target_module=$8 AND target_index=$9 AND target_subindex=$10)")
            .bind(&input.id).bind(proposal).bind(deployment).bind(actor).bind(&input.receive_name).bind(&digest[..]).bind(&input.amount)
            .bind(&input.target_module).bind(&input.target_index).bind(&input.target_subindex).fetch_one(pool).await.map_err(unavailable)?;
        if !same {
            return Err(conflict(
                "Another wallet attempt already exists. Check its result before signing.",
            )
            .into());
        }
    }
    Ok(Json(
        json!({"id":input.id,"created":created.rows_affected()==1}),
    ))
}

async fn update(
    State(w): State<Workspace>,
    Path((proposal, id)): Path<(String, String)>,
    headers: HeaderMap,
    Json(change): Json<Change>,
) -> Reply {
    let actor = owner(&w, &headers).await?;
    if !uuid(&id) {
        return Err(missing().into());
    }
    let deployment = deployment_key()?;
    if let Change::Recover { hash } = &change {
        worker::verify_recovery(&w.pool, &proposal, &deployment, &actor.id, &id, hash).await?;
    }
    change_record(&w.pool, &proposal, &deployment, &actor.id, &id, change).await
}
async fn change_record(
    pool: &PgPool,
    proposal: &str,
    deployment: &str,
    actor: &str,
    id: &str,
    change: Change,
) -> Reply {
    let mut tx = pool.begin().await.map_err(unavailable)?;
    let (status, stored): (String, Option<String>) = sqlx::query_as(
        "SELECT state,tx_hash FROM public.wallet_attempts WHERE id=$1::text::uuid
        AND proposal_id=$2 AND deployment=$3 AND actor=$4 FOR UPDATE",
    )
    .bind(id)
    .bind(proposal)
    .bind(deployment)
    .bind(actor)
    .fetch_optional(&mut *tx)
    .await
    .map_err(unavailable)?
    .ok_or_else(missing)?;
    match change {
        Change::Attach { hash } | Change::Recover { hash } => {
            let hash = hash.to_ascii_lowercase();
            if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(bad("Enter the transaction hash from Wallet.").into());
            }
            if status == "awaiting" || status == "cancelled" {
                sqlx::query("UPDATE public.wallet_attempts SET state=CASE WHEN state='cancelled' THEN 'late' ELSE 'submitted' END,tx_hash=$2,reason=NULL,next_check=clock_timestamp() WHERE id=$1::text::uuid")
                    .bind(id).bind(hash).execute(&mut *tx).await.map_err(unavailable)?;
            } else if stored.as_ref() != Some(&hash) {
                return Err(conflict("The original transaction hash is already recorded. It must be reconciled before a different hash can be considered.").into());
            }
        }
        Change::Cancel if status == "awaiting" => {
            sqlx::query("UPDATE public.wallet_attempts SET state='cancelled',reason=NULL WHERE id=$1::text::uuid")
                .bind(id).execute(&mut *tx).await.map_err(unavailable)?;
        }
        Change::Cancel if status == "cancelled" => (),
        Change::Cancel => {
            return Err(conflict(
                "A submitted transaction must be reconciled before another attempt.",
            )
            .into())
        }
    }
    tx.commit().await.map_err(unavailable)?;
    Ok(Json(history(pool, proposal, deployment, actor).await?))
}
