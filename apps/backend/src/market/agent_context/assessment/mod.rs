//! A private, read-only decision for one participant at one proposal revision.
mod facts;
mod limits;
pub(in crate::market) use limits::quote_limit_issue;

use super::*;
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Finding {
    state: &'static str,
    topic: &'static str,
    detail: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Recommendation {
    role: String,
    proposal_revision: i32,
    checked_at: chrono::DateTime<Utc>,
    finalized_block: Value,
    recommendation: &'static str,
    summary: String,
    findings: Vec<Finding>,
    sources: Vec<Value>,
}

pub(in crate::market) async fn view(
    State(market): State<Market>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Reply {
    let owner = actor(&market, &headers).await?;
    let mut ctx = assessed_context(&market.pool, &owner, &id, None).await?;
    Ok(Json(ctx["assessment"].take()))
}

pub(in crate::market) async fn assessed_context(
    pool: &PgPool,
    owner: &Actor,
    id: &str,
    authorization: Option<(&str, Option<&str>)>,
) -> Result<Value> {
    // Resolve registry and calendar outside the transaction. An invitation modified
    // during the read cannot combine a newer quote with the earlier eligibility.
    let (revision, fit) = matching::eligibility_with_revision(pool, owner, id).await?;
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let mut ctx = super::snapshot(&mut tx, owner, id, authorization).await?;
    if ctx["revision"] != revision {
        return Err(conflict());
    }
    let fit = json!(fit);
    let history = history_and_workload(&mut tx, &ctx, owner, id).await?;
    tx.commit().await?;
    let local = owner.id.starts_with("local:");
    let eligibility = json!({"mode":if local {"synthetic"} else {"testnet"},
        "status":fit["status"],"blockers":fit["blockers"],"unknowns":fit["unknowns"],"checkedAt":fit["checkedAt"]});
    ctx["assessment"] = json!(facts::assess(&ctx, &fit, local, &history));
    ctx["workHistory"] = json!(history);
    ctx["eligibility"] = eligibility;
    Ok(ctx)
}

#[derive(Serialize)]
pub(in crate::market) struct WorkHistory {
    pub engagements: i64,
    pub accepted: i64,
    pub workload: Option<(i64, i64)>,
}
pub(in crate::market) async fn history_and_workload(
    tx: &mut PgConnection,
    ctx: &Value,
    owner: &Actor,
    id: &str,
) -> Result<WorkHistory> {
    let specialist = ctx["role"] == "specialist";
    let latest = ctx["shared"]["quotes"]
        .as_array()
        .and_then(|rows| rows.last());
    let due = latest
        .and_then(|q| q["deadline"].as_str())
        .or_else(|| ctx["shared"]["brief"]["deadline"].as_str())
        .ok_or_else(conflict)?;
    let deployment = crate::chain::deployment()
        .map_err(|_| invalid("Invalid deployment configuration."))?
        .map(|deployment| deployment.key());
    let history = working_history(&mut *tx, id, deployment.as_deref()).await?;
    let workload: Option<(i64, i64)> =
        if specialist {
            // Agreed hours are a workload signal only. Closed work can still fall in
            // this window. Bookable capacity comes exclusively from the live calendar.
            Some(sqlx::query_as(
            "SELECT count(*),coalesce(sum(q.minutes),0)::bigint FROM public.market_proposals p
             JOIN public.market_quotes q ON (q.proposal_id,q.revision)=(p.id,p.revision-1)
             WHERE p.specialist_id=$1 AND p.status='agreed' AND p.id<>$2
                   AND q.deadline BETWEEN (now() AT TIME ZONE 'UTC')::date AND $3::text::date"
        ).bind(&owner.id).bind(id).bind(due).fetch_one(&mut *tx).await?)
        } else {
            None
        };
    Ok(WorkHistory {
        engagements: history.0,
        accepted: history.1,
        workload,
    })
}

async fn working_history(
    db: &mut PgConnection,
    id: &str,
    deployment: Option<&str>,
) -> Result<(i64, i64)> {
    Ok(sqlx::query_as("SELECT count(*),count(*) FILTER (WHERE h.block_height IS NOT NULL AND h.block_hash IS NOT NULL AND h.checked_at IS NOT NULL
            AND h.snapshot#>>'{request,status}'='Confirmed' AND h.snapshot#>>'{work,phase}'='Closed'
            AND h.snapshot#>>'{work,outcome}' IN ('Accepted','LateAcceptance'))
         FROM public.market_proposals prior
         JOIN public.market_proposals p ON p.id=$1 AND (prior.client_id,prior.specialist_id)=(p.client_id,p.specialist_id)
         LEFT JOIN public.booking_sync h ON (h.proposal_id,h.deployment)=(prior.id,$2)
         WHERE prior.id<>p.id AND prior.status='agreed'")
        .bind(id).bind(deployment).fetch_one(db).await?)
}
#[cfg(test)]
mod tests;
