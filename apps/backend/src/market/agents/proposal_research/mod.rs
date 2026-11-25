//! Evidence research is private to one participant and independent of their mandate.
mod report;
mod worker;

use super::context::{self, assessment};
use crate::market::agents::provider;
use crate::market::agents::worker::available_model;
use crate::market::{mutation::Mutation, *};
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
pub(super) use worker::next;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Request {
    expected_proposal_revision: i32,
    expected_model: String,
}

struct Version {
    revision: i32,
    hash: Vec<u8>,
}

async fn version(db: &mut PgConnection, owner: &Actor, id: &str) -> Result<Version> {
    let ctx = context::snapshot(db, owner, id, None).await?;
    let history = assessment::history_and_workload(db, &ctx, owner, id).await?;
    let hash = fingerprint(&ctx, &json!(history));
    let revision = ctx["revision"]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .ok_or_else(conflict)?;
    Ok(Version { revision, hash })
}

fn fingerprint(ctx: &Value, history: &Value) -> Vec<u8> {
    // Worker heartbeats, poll observation timestamps and model-turn allowances
    // cannot invalidate unrelated read-only research. All referenced economic
    // inputs, statements, discussions, evidence and work aggregates can.
    let inputs = json!({
        "day":Utc::now().date_naive(), "revision":ctx["revision"], "status":ctx["status"],
        "role":ctx["role"], "shared":ctx["shared"], "private":ctx["private"],
        "settings":ctx["settings"], "history":history, "bookingState":ctx["finalizedBooking"]["state"],
    });
    Sha256::digest(inputs.to_string().as_bytes()).to_vec()
}

// Finalized block hashes and observation times advance without changing
// whether the specialist can meet these terms. Compare the material checks.
fn gate_hash(ctx: &Value) -> Vec<u8> {
    let fit = &ctx["eligibility"];
    let judgment = &ctx["assessment"];
    let facts = json!([
        fit["status"],
        fit["blockers"],
        fit["unknowns"],
        judgment["recommendation"],
        judgment["findings"]
    ]);
    Sha256::digest(facts.to_string().as_bytes()).to_vec()
}

pub(super) async fn request(
    State(m): State<Market>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Payload(input): Payload<Request>,
) -> Reply {
    let owner = actor(&m, &headers).await?;
    let mut change = Mutation::begin(
        &m,
        &owner,
        &headers,
        &format!("proposal-research:{id}"),
        &input,
    )
    .await?;
    if let Some(prior) = change.previous {
        return Ok(Json(prior));
    }
    // Serialize all requests for this participant with changes to the invitation.
    sqlx::query("SELECT id FROM public.market_proposals WHERE id=$1 AND $2 IN (specialist_id,client_id) FOR UPDATE")
        .bind(&id).bind(&owner.id).fetch_optional(&mut *change.tx).await?.ok_or_else(missing)?;
    let snapshot = version(&mut change.tx, &owner, &id).await?;
    if snapshot.revision != input.expected_proposal_revision {
        return Err(conflict());
    }
    let model = available_model(&mut change.tx).await?.ok_or_else(|| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "AI evidence research is unavailable. You can review the proposal checks.",
        )
    })?;
    if model != input.expected_model {
        return Err(conflict());
    }
    let existing:Option<String>=sqlx::query_scalar("SELECT id::text FROM public.proposal_research
        WHERE proposal_id=$1 AND owner_id=$2 AND snapshot=$3 AND model=$4 AND status IN ('pending','running')")
        .bind(&id).bind(&owner.id).bind(&snapshot.hash).bind(&model).fetch_optional(&mut *change.tx).await?;
    let job = if let Some(current) = existing {
        current
    } else {
        sqlx::query_scalar("INSERT INTO public.proposal_research(proposal_id,owner_id,snapshot,model) VALUES($1,$2,$3,$4)
            ON CONFLICT(proposal_id,owner_id) DO UPDATE SET id=excluded.id,snapshot=excluded.snapshot,model=excluded.model,
                status='pending',available_at=clock_timestamp(),attempts=0,lease=NULL,checked_at=NULL,report=NULL,gate_hash=NULL RETURNING id::text")
            .bind(&id).bind(&owner.id).bind(&snapshot.hash).bind(&model).fetch_one(&mut *change.tx).await?
    };
    change.finish(json!({"jobId":job})).await
}

#[derive(sqlx::FromRow)]
struct Saved {
    id: String,
    status: String,
    model: String,
    snapshot: Vec<u8>,
    report: Option<Value>,
    gate_hash: Option<Vec<u8>>,
    checked_at: Option<chrono::DateTime<Utc>>,
}

pub(super) async fn get(
    State(m): State<Market>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Reply {
    let owner = actor(&m, &headers).await?;
    let mut tx = m.pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let current = version(&mut tx, &owner, &id).await?;
    let available = available_model(&mut tx).await?;
    let row=sqlx::query_as::<_,Saved>("SELECT id::text,status,model,snapshot,report,checked_at,gate_hash FROM public.proposal_research WHERE proposal_id=$1 AND owner_id=$2")
        .bind(&id).bind(&owner.id).fetch_optional(&mut *tx).await?;
    tx.commit().await?;
    let mut result = json!({"proposalRevision":current.revision,"availableModel":available,"jobId":null,"status":"idle"});
    if let Some(saved) = row {
        result["jobId"] = json!(saved.id);
        result["model"] = json!(saved.model);
        let mut fresh = saved.snapshot == current.hash;
        if fresh && saved.status == "completed" && !owner.id.starts_with("local:") {
            // The only extra chain read occurs when a participant actually opens
            // a completed wallet report. Idle and pending status polls stay local.
            let ctx = assessment::assessed_context(&m.pool, &owner, &id, None).await?;
            fresh = fingerprint(&ctx, &ctx["workHistory"]) == saved.snapshot
                && saved.gate_hash.as_ref() == Some(&gate_hash(&ctx));
            if !fresh {
                sqlx::query(
                    "UPDATE public.proposal_research SET status='stale',report=NULL,gate_hash=NULL
                    WHERE id=$1::text::uuid AND status='completed'",
                )
                .bind(&saved.id)
                .execute(&m.pool)
                .await?;
            }
        }
        if fresh {
            result["status"] = json!(saved.status);
            result["report"] = json!(saved.report);
            result["checkedAt"] = json!(saved.checked_at);
        } else {
            result["status"] = json!("stale");
        }
    }
    Ok(Json(result))
}

#[cfg(test)]
mod tests;
