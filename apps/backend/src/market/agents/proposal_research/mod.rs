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
    legacy_hash: Vec<u8>,
}

async fn version(db: &mut PgConnection, owner: &Actor, id: &str) -> Result<Version> {
    let ctx = context::snapshot(db, owner, id, None).await?;
    let history = assessment::history_and_workload(db, &ctx, owner, id).await?;
    Version::from_context(&ctx, &json!(history))
}

impl Version {
    fn from_context(ctx: &Value, history: &Value) -> Result<Self> {
        let revision = ctx["revision"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .ok_or_else(conflict)?;
        Ok(Self {
            revision,
            hash: fingerprint(ctx, history),
            legacy_hash: legacy_fingerprint(ctx, history),
        })
    }

    fn matches(&self, saved: &[u8]) -> bool {
        self.hash == saved || self.legacy_hash == saved
    }
}

fn legacy_fingerprint(ctx: &Value, history: &Value) -> Vec<u8> {
    // Preserve reports and in-flight jobs created before migration 0025.
    let inputs = json!({
        "day":Utc::now().date_naive(), "revision":ctx["revision"], "status":ctx["status"],
        "role":ctx["role"], "shared":ctx["shared"], "private":ctx["private"],
        "settings":ctx["settings"], "history":history, "bookingState":ctx["finalizedBooking"]["state"],
    });
    Sha256::digest(inputs.to_string().as_bytes()).to_vec()
}

// The assessment reads the owner's price, effort and date limits. Its workload
// query already selects the current date window, and wallet reads check today's
// eligibility separately. A grant change or a UTC rollover alone is immaterial.
fn fingerprint(ctx: &Value, history: &Value) -> Vec<u8> {
    let settings = &ctx["settings"];
    let inputs = json!([
        ctx["revision"],
        ctx["status"],
        ctx["role"],
        ctx["shared"],
        ctx["private"],
        history,
        settings["minPriceMicroCcd"],
        settings["maxPriceMicroCcd"],
        settings["maxMinutes"],
        settings["latestDeadline"],
        ctx["finalizedBooking"]["state"]["request"]["status"] == "Confirmed",
    ]);
    Sha256::digest(inputs.to_string().as_bytes()).to_vec()
}

fn verified_material_hash(ctx: &Value, saved: &[u8]) -> Option<Vec<u8>> {
    let history = &ctx["workHistory"];
    let current = fingerprint(ctx, history);
    (current == saved || legacy_fingerprint(ctx, history) == saved).then_some(current)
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

// An incomplete chain read can hide a saved report for this request. A later
// successful check can restore it without another model call.
fn eligibility_read_incomplete(ctx: &Value) -> bool {
    ctx["assessment"]["finalizedBlock"].is_null()
        || ctx["eligibility"]["unknowns"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|code| {
                matches!(
                    code.as_str(),
                    Some(
                        "offerNotChecked"
                            | "registryUnavailable"
                            | "capacityUnknown"
                            | "alternativeCapacityUnknown"
                    )
                )
            })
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
        WHERE proposal_id=$1 AND owner_id=$2 AND snapshot IN ($3,$5) AND model=$4 AND status IN ('pending','running')")
        .bind(&id).bind(&owner.id).bind(&snapshot.hash).bind(&model).bind(&snapshot.legacy_hash).fetch_optional(&mut *change.tx).await?;
    let job = if let Some(current) = existing {
        current
    } else {
        sqlx::query_scalar("INSERT INTO public.proposal_research(proposal_id,owner_id,snapshot,model) VALUES($1,$2,$3,$4)
            ON CONFLICT(proposal_id,owner_id) DO UPDATE SET id=excluded.id,snapshot=excluded.snapshot,model=excluded.model,
                status='pending',reason=NULL,available_at=clock_timestamp(),attempts=0,lease=NULL,checked_at=NULL,report=NULL,gate_hash=NULL RETURNING id::text")
            .bind(&id).bind(&owner.id).bind(&snapshot.hash).bind(&model).fetch_one(&mut *change.tx).await?
    };
    change.finish(json!({"jobId":job})).await
}

#[derive(sqlx::FromRow)]
struct Saved {
    id: String,
    status: String,
    reason: Option<String>,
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
    let available = available_model(&mut tx).await?;
    let row=sqlx::query_as::<_,Saved>("SELECT id::text,status,reason,model,snapshot,report,checked_at,gate_hash FROM public.proposal_research WHERE proposal_id=$1 AND owner_id=$2")
        .bind(&id).bind(&owner.id).fetch_optional(&mut *tx).await?;
    // Completed reports require the current eligibility. Read the owner's context
    // and workload once, with any node I/O outside the metadata transaction.
    let (current, eligibility) = if row.as_ref().is_some_and(|r| r.status == "completed") {
        tx.commit().await?;
        let ctx = assessment::assessed_context(&m.pool, &owner, &id, None).await?;
        let version = Version::from_context(&ctx, &ctx["workHistory"])?;
        let incomplete = !owner.id.starts_with("local:") && eligibility_read_incomplete(&ctx);
        (version, Some((gate_hash(&ctx), incomplete)))
    } else {
        let version = version(&mut tx, &owner, &id).await?;
        tx.commit().await?;
        (version, None)
    };
    let mut result = json!({"proposalRevision":current.revision,"availableModel":available,"jobId":null,"status":"idle"});
    if let Some(saved) = row {
        result["jobId"] = json!(saved.id);
        result["model"] = json!(saved.model);
        let mut stale = (!current.matches(&saved.snapshot)).then_some("inputsChanged");
        if let Some((gate, incomplete)) = eligibility {
            if stale.is_none() && saved.gate_hash.as_ref() != Some(&gate) {
                if incomplete {
                    result["status"] = json!("unavailable");
                    result["reason"] = json!("eligibilityUnavailable");
                    return Ok(Json(result));
                }
                stale = Some("eligibilityChanged");
            }
            if let Some(reason) = stale {
                sqlx::query(
                    "UPDATE public.proposal_research SET status='stale',reason=$2,report=NULL,gate_hash=NULL
                    WHERE id=$1::text::uuid AND status='completed'",
                )
                .bind(&saved.id)
                .bind(reason)
                .execute(&m.pool)
                .await?;
            }
        }
        // Preserve what happened to a failed request even when later changes
        // to the proposal would invalidate an otherwise successful report.
        if matches!(saved.status.as_str(), "failed" | "unavailable") {
            result["inputsChanged"] = json!(stale.is_some());
        } else if let Some(reason) = stale {
            result["status"] = json!("stale");
            result["reason"] = json!(reason);
            return Ok(Json(result));
        }
        if saved.status == "completed" && saved.snapshot == current.legacy_hash {
            sqlx::query(
                "UPDATE public.proposal_research SET snapshot=$2
                WHERE id=$1::text::uuid AND status='completed' AND snapshot=$3",
            )
            .bind(&saved.id)
            .bind(&current.hash)
            .bind(&saved.snapshot)
            .execute(&m.pool)
            .await?;
        }
        result["status"] = json!(saved.status);
        result["reason"] = json!(saved.reason);
        result["report"] = json!(saved.report);
        result["checkedAt"] = json!(saved.checked_at);
    }
    Ok(Json(result))
}

#[cfg(test)]
mod tests;
