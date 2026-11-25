//! PostgreSQL projections for wallet requests. Consumers recheck authority and money-moving actions on chain.
mod projection;
mod worker;
pub(crate) use worker::run;

use crate::chain;
use serde_json::Value;
use sqlx::{PgConnection, PgPool};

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

pub(crate) async fn working_history(
    db: &mut PgConnection,
    id: &str,
    deployment: Option<&str>,
) -> sqlx::Result<(i64, i64)> {
    sqlx::query_as("SELECT count(*),count(*) FILTER (WHERE h.block_height IS NOT NULL AND h.block_hash IS NOT NULL AND h.checked_at IS NOT NULL
            AND h.snapshot#>>'{request,status}'='Confirmed' AND h.snapshot#>>'{work,phase}'='Closed'
            AND h.snapshot#>>'{work,outcome}' IN ('Accepted','LateAcceptance'))
         FROM public.market_proposals prior
         JOIN public.market_proposals p ON p.id=$1 AND (prior.client_id,prior.specialist_id)=(p.client_id,p.specialist_id)
         LEFT JOIN public.booking_sync h ON (h.proposal_id,h.deployment)=(prior.id,$2)
         WHERE prior.id<>p.id AND prior.status='agreed'")
        .bind(id).bind(deployment).fetch_one(db).await
}

pub(in crate::booking) async fn reviewer_assignments(
    pool: &PgPool,
    deployment: &str,
    account: &concordium_std::AccountAddress,
) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("SELECT proposal_id FROM public.booking_sync WHERE deployment=$1 AND (snapshot->'reviewers') ? $2 ORDER BY proposal_id")
        .bind(deployment).bind(account.to_string()).fetch_all(pool).await
}

#[cfg(test)]
mod tests;
