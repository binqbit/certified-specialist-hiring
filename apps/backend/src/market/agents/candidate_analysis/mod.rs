//! Private, opt-in analysis of the most relevant offers across the published catalogue.
mod report;
mod shortlist;
mod worker;

use crate::market::agents::provider;
use crate::market::agents::worker::available_model;
use crate::market::matching::{BriefTerms, Candidate, Eligibility, PAGE_SIZE};
use crate::market::mutation::Mutation;
use crate::market::*;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use shortlist::{checked_offers, snapshot};
pub(super) use worker::next;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Request {
    expected_brief_revision: i32,
    expected_model: String,
}

type CheckedOffers = Vec<(Candidate, Eligibility)>;

fn gate_hash(items: &CheckedOffers) -> Vec<u8> {
    let material: Vec<_> = items
        .iter()
        .map(|(offer, fit)| {
            json!([
                offer.id,
                offer.revision,
                fit.status,
                fit.result,
                fit.programmes,
                fit.preferred_policies
            ])
        })
        .collect();
    Sha256::digest(json!(material).to_string().as_bytes()).to_vec()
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
        &format!("match-analysis:{id}"),
        &input,
    )
    .await?;
    if let Some(result) = change.previous {
        return Ok(Json(result));
    }
    // Brief writes and simultaneous requests for this brief serialize here.
    sqlx::query("SELECT id FROM public.market_briefs WHERE id=$1 AND owner_id=$2 FOR UPDATE")
        .bind(&id)
        .bind(&owner.id)
        .fetch_optional(&mut *change.tx)
        .await?
        .ok_or_else(missing)?;
    let version = snapshot(&mut change.tx, &id, &owner.id).await?;
    if version["briefRevision"] != input.expected_brief_revision {
        return Err(conflict());
    }
    let available = available_model(&mut change.tx).await?.ok_or_else(|| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "AI analysis is unavailable. You can still compare the matching checks.",
        )
    })?;
    if input.expected_model != available {
        return Err(conflict());
    }
    let active: Option<(String, Value, String)> = sqlx::query_as(
        "SELECT id::text,snapshot,model FROM public.match_analyses WHERE brief_id=$1
           AND status IN ('pending','running') FOR UPDATE",
    )
    .bind(&id)
    .fetch_optional(&mut *change.tx)
    .await?;
    if let Some((job, previous, model)) = active {
        if previous == version && model == available {
            return change
                .finish(json!({"jobId":job,"availableModel":available}))
                .await;
        }
        // A later snapshot replaces an in-flight report; its lease can no longer
        // publish a stale result if the preceding worker finishes afterward.
        sqlx::query(
            "UPDATE public.match_analyses SET status='stale',lease=NULL WHERE id=$1::text::uuid",
        )
        .bind(job)
        .execute(&mut *change.tx)
        .await?;
    }
    let job = sqlx::query_scalar::<_, String>(
        "INSERT INTO public.match_analyses(brief_id,owner_id,snapshot,model)
         VALUES($1,$2,$3,$4) RETURNING id::text",
    )
    .bind(&id)
    .bind(&owner.id)
    .bind(&version)
    .bind(&available)
    .fetch_one(&mut *change.tx)
    .await?;
    change
        .finish(json!({"jobId":job,"availableModel":available}))
        .await
}

#[derive(sqlx::FromRow)]
struct Saved {
    id: String,
    status: String,
    snapshot: Value,
    model: String,
    checked_at: Option<chrono::DateTime<Utc>>,
    result: Option<Value>,
    gate_hash: Option<Vec<u8>>,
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
    let current = snapshot(&mut tx, &id, &owner.id).await?;
    let available = available_model(&mut tx).await?;
    let saved = sqlx::query_as::<_, Saved>(
        "SELECT id::text,status,snapshot,model,checked_at,result,gate_hash
            FROM public.match_analyses WHERE brief_id=$1 AND owner_id=$2
            ORDER BY created_at DESC,id DESC LIMIT 1",
    )
    .bind(&id)
    .bind(&owner.id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    let mut result = json!({"candidateCount":current["candidateCount"],"emptyReason":current["emptyReason"],"assessedCount":current["candidateCount"].as_u64().map(|n| n.min(PAGE_SIZE as u64)),"briefRevision":current["briefRevision"],"status":"idle","jobId":null,"availableModel":available});
    if let Some(saved) = saved {
        result["jobId"] = json!(saved.id);
        result["model"] = json!(saved.model);
        // Deadline pricing and remaining calendar days change at midnight UTC
        // even if neither the offer nor the brief has been edited.
        let prior_day = saved
            .checked_at
            .is_some_and(|at| at.date_naive() < Utc::now().date_naive());
        let mut stale = saved.snapshot != current || prior_day;
        if !stale
            && saved.status == "completed"
            && !owner.id.starts_with("local:")
            && current["candidateCount"].as_u64().is_some_and(|n| n > 0)
        {
            let prefix = saved
                .result
                .as_ref()
                .and_then(|report| report["examinedCount"].as_u64());
            let checks = checked_offers(&m.pool, &owner, &id, &current, prefix).await?;
            stale = match checks {
                Some(scan) => scan.changed_since(prefix, saved.gate_hash.as_deref())?,
                None => true,
            };
            if !stale {
                let mut db = m.pool.acquire().await?;
                stale = snapshot(&mut db, &id, &owner.id).await? != current;
            }
            if stale {
                sqlx::query("UPDATE public.match_analyses SET status='stale',result=NULL,gate_hash=NULL WHERE id=$1::text::uuid AND status='completed'")
                    .bind(&saved.id).execute(&m.pool).await?;
            }
        }
        if stale {
            result["status"] = json!("stale");
        } else {
            result["status"] = json!(saved.status);
            result["checkedAt"] = json!(saved.checked_at);
            if let Some(report) = saved.result {
                result["items"] = report["items"].clone();
                result["examinedCount"] = report["examinedCount"].clone();
            }
        }
    }
    Ok(Json(result))
}

#[cfg(test)]
mod tests;
