//! Approval, withdrawal and the client's budget check for a specific revision.
use super::{find, lock_version, Current};
use crate::market::{
    actor, conflict, current_deadline, forbidden, invalid, matching, mutation::Mutation, Market,
    Payload, Reply, Result,
};
use axum::{
    extract::{Path, State},
    http::HeaderMap,
    Json,
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum DecisionKind {
    Agree,
    Decline,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::market) struct Decision {
    expected_revision: i32,
    decision: DecisionKind,
}

pub(super) async fn approve(
    db: &mut PgConnection,
    id: &str,
    revision: i32,
    party: &str,
) -> Result<bool> {
    Ok(sqlx::query(
        "INSERT INTO public.market_quote_approvals(proposal_id,quote_revision,party)
         VALUES ($1,$2,$3) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(revision)
    .bind(party)
    .execute(db)
    .await?
    .rows_affected()
        == 1)
}

// Sibling agreements and edits to the private budget follow this same brief lock.
// A specialist who confirms last sees only that the client must review the terms.
async fn validate_budget(
    db: &mut PgConnection,
    id: &str,
    current: &Current,
    revision: i32,
    client: bool,
) -> Result<()> {
    let ceiling: i64 = sqlx::query_scalar(
        "SELECT budget_micro_ccd FROM public.market_briefs WHERE id=$1 FOR UPDATE",
    )
    .bind(&current.brief_id)
    .fetch_one(&mut *db)
    .await?;
    let (due, affordable): (String, bool) = sqlx::query_as(
        "SELECT to_char(q.deadline,'YYYY-MM-DD'),
            q.price_micro_ccd + coalesce(spent.cost, 0)
              - CASE WHEN p.status='legacyReview' AND EXISTS (
                    SELECT FROM public.booking_keys k WHERE k.proposal_id=p.id)
                THEN q.price_micro_ccd ELSE 0 END <= $3::bigint
         FROM public.market_quotes q
         JOIN public.market_proposals p ON p.id=q.proposal_id
         LEFT JOIN public.market_agreed_costs spent ON spent.brief_id=p.brief_id
         WHERE q.proposal_id=$1 AND q.revision=$2",
    )
    .bind(id)
    .bind(revision)
    .bind(ceiling)
    .fetch_one(db)
    .await?;
    current_deadline(&due)?;
    if !affordable {
        return Err(invalid(if client {
            "This quote exceeds the remaining private budget. Review your brief before agreeing."
        } else {
            "The client must review this proposal before it can be agreed."
        }));
    }
    Ok(())
}

pub(in crate::market) async fn decide(
    State(m): State<Market>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Payload(input): Payload<Decision>,
) -> Reply {
    let participant = actor(&m, &headers).await?;
    let mut change = Mutation::begin(
        &m,
        &participant,
        &headers,
        &format!("decision:{id}"),
        &input,
    )
    .await?;
    if let Some(v) = change.previous {
        return Ok(Json(v));
    }
    let current = lock_version(&mut change.tx, &id, &participant, input.expected_revision).await?;
    let legacy = current.status == "legacyReview";
    if !legacy && !matches!(current.status.as_str(), "invited" | "quoted") {
        return Err(conflict());
    }
    match input.decision {
        DecisionKind::Agree => {
            if current.status == "invited" {
                return Err(conflict());
            }
            let client = participant.id == current.client_id;
            let quote_revision = current.revision - i32::from(legacy);
            if !approve(
                &mut change.tx,
                &id,
                quote_revision,
                if client { "client" } else { "specialist" },
            )
            .await?
            {
                return Err(if client { conflict() } else { forbidden() });
            }
            let (minutes,due):(i32,NaiveDate)=sqlx::query_as("SELECT minutes,deadline FROM public.market_quotes WHERE proposal_id=$1 AND revision=$2")
                .bind(&id).bind(quote_revision).fetch_one(&mut *change.tx).await?;
            matching::require_bookable(&mut change.tx, &id, minutes, due).await?;
            matching::check_client_terms(&mut change.tx, &id, due).await?;
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM public.market_quote_approvals WHERE proposal_id=$1 AND quote_revision=$2",
            ).bind(&id).bind(quote_revision).fetch_one(&mut *change.tx).await?;
            if client || count == 2 {
                validate_budget(&mut change.tx, &id, &current, quote_revision, client).await?;
            }
            if count == 2 {
                sqlx::query(
                    "UPDATE public.market_proposals SET status='agreed',revision=$2 WHERE id=$1",
                )
                .bind(&id)
                .bind(quote_revision + 1)
                .execute(&mut *change.tx)
                .await?;
            }
        }
        DecisionKind::Decline => {
            let written = sqlx::query(
                "UPDATE public.market_proposals SET status='declined',revision=revision+1
                 WHERE id=$1 AND (status<>'legacyReview' OR NOT EXISTS (
                     SELECT FROM public.booking_keys WHERE proposal_id=$1))",
            )
            .bind(&id)
            .execute(&mut *change.tx)
            .await?;
            if written.rows_affected() == 0 {
                return Err(invalid(
                    "A wallet funding request was already prepared for this historical agreement.",
                ));
            }
        }
    }
    let item = find(&mut change.tx, &id, &participant.id).await?;
    change.finish(json!(item)).await
}
