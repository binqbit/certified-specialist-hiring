//! Owner-approved limits and explicit permission for the internal negotiator.
//! Every writer (including an intent) locks the same proposal before reading these rows.
use crate::market::mutation::Mutation;
use crate::market::*;
use axum::extract::{Path, State};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub(in crate::market::agents) struct Settings {
    pub policy_revision: i32,
    pub mandate_revision: i32,
    pub min_price_micro_ccd: Option<i64>,
    pub max_price_micro_ccd: Option<i64>,
    pub max_minutes: Option<i32>,
    pub latest_deadline: Option<NaiveDate>,
    pub expires_at: Option<DateTime<Utc>>,
    pub can_propose_quote: bool,
    pub can_clarify: bool,
}

pub(in crate::market::agents) async fn load(
    db: &mut PgConnection,
    id: &str,
    owner: &str,
) -> Result<Settings> {
    sqlx::query_as(
        "SELECT coalesce(policy.revision,0) AS policy_revision,
           coalesce(mandate.revision,0) AS mandate_revision,
           policy.min_price_micro_ccd, policy.max_price_micro_ccd, policy.max_minutes,
           policy.latest_deadline, mandate.expires_at,
           coalesce(valid_grant.active AND mandate.allow_propose_quote,false) AS can_propose_quote,
           coalesce(valid_grant.active AND mandate.allow_clarification,false) AS can_clarify
         FROM public.market_proposals p
         LEFT JOIN LATERAL (SELECT * FROM public.agent_quote_policies
             WHERE proposal_id=p.id AND owner_id=$2 ORDER BY revision DESC LIMIT 1) policy ON true
         LEFT JOIN LATERAL (SELECT * FROM public.agent_quote_mandates
             WHERE proposal_id=p.id AND owner_id=$2 ORDER BY revision DESC LIMIT 1) mandate ON true
         LEFT JOIN public.market_quotes granted_quote ON granted_quote.proposal_id=p.id AND granted_quote.revision=mandate.proposal_revision
         CROSS JOIN LATERAL (SELECT p.status IN ('invited','quoted') AND mandate.policy_revision=policy.revision
             AND mandate.expires_at>clock_timestamp() AND NOT EXISTS (
                 SELECT FROM public.market_quotes q WHERE q.proposal_id=p.id AND q.revision>mandate.proposal_revision
                 AND (q.scope,q.criteria) IS DISTINCT FROM
                    (coalesce(granted_quote.scope,p.description),coalesce(granted_quote.criteria,p.criteria))) AS active) valid_grant
         WHERE p.id=$1 AND $2 IN (p.client_id,p.specialist_id)",
    )
    .bind(id)
    .bind(owner)
    .fetch_optional(db)
    .await?
    .ok_or_else(missing)
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Policy {
    expected_proposal_revision: i32,
    expected_policy_revision: i32,
    min_price_micro_ccd: i64,
    max_price_micro_ccd: i64,
    max_minutes: i32,
    latest_deadline: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Mandate {
    expected_proposal_revision: i32,
    expected_policy_revision: i32,
    expected_mandate_revision: i32,
    allow_propose_quote: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    allow_clarification: bool,
    expires_at: Option<DateTime<Utc>>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

async fn lock_owner(
    db: &mut PgConnection,
    id: &str,
    owner: &str,
    expected_open_revision: Option<i32>,
) -> Result<i32> {
    let (version, status): (i32, String) = sqlx::query_as(
        "SELECT revision, status FROM public.market_proposals
         WHERE id=$1 AND $2 IN (client_id,specialist_id) FOR UPDATE",
    )
    .bind(id)
    .bind(owner)
    .fetch_optional(db)
    .await?
    .ok_or_else(missing)?;
    if expected_open_revision.is_some_and(|expected| {
        expected != version || !matches!(status.as_str(), "invited" | "quoted")
    }) {
        return Err(conflict());
    }
    Ok(version)
}

pub(super) async fn set_policy(
    State(m): State<Market>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Payload(input): Payload<Policy>,
) -> Reply {
    let owner = actor(&m, &headers).await?;
    let mut change =
        Mutation::begin(&m, &owner, &headers, &format!("agent-policy:{id}"), &input).await?;
    if let Some(v) = change.previous {
        return Ok(Json(v));
    }
    lock_owner(
        &mut change.tx,
        &id,
        &owner.id,
        Some(input.expected_proposal_revision),
    )
    .await?;
    let settings = load(&mut change.tx, &id, &owner.id).await?;
    if settings.policy_revision != input.expected_policy_revision {
        return Err(conflict());
    }
    amount(input.min_price_micro_ccd)?;
    amount(input.max_price_micro_ccd)?;
    if input.min_price_micro_ccd > input.max_price_micro_ccd || input.max_minutes < 1 {
        return Err(invalid(
            "Set an ordered price range and a positive limit in minutes.",
        ));
    }
    let deadline = current_deadline(&input.latest_deadline)?;
    sqlx::query("INSERT INTO public.agent_quote_policies
        (proposal_id,owner_id,revision,min_price_micro_ccd,max_price_micro_ccd,max_minutes,latest_deadline)
        VALUES ($1,$2,$3+1,$4,$5,$6,$7)")
        .bind(&id).bind(&owner.id).bind(settings.policy_revision).bind(input.min_price_micro_ccd)
        .bind(input.max_price_micro_ccd).bind(input.max_minutes).bind(deadline)
        .execute(&mut *change.tx).await?;
    let updated = load(&mut change.tx, &id, &owner.id).await?;
    change.finish(json!(updated)).await
}

pub(super) async fn set_mandate(
    State(m): State<Market>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Payload(input): Payload<Mandate>,
) -> Reply {
    let owner = actor(&m, &headers).await?;
    let mut change =
        Mutation::begin(&m, &owner, &headers, &format!("agent-mandate:{id}"), &input).await?;
    if let Some(v) = change.previous {
        return Ok(Json(v));
    }
    // Revocation targets an existing mandate. A newer quote must not force the
    // owner to race the agent to withdraw that same permission.
    let granting = input.allow_propose_quote || input.allow_clarification;
    let revision = lock_owner(
        &mut change.tx,
        &id,
        &owner.id,
        granting.then_some(input.expected_proposal_revision),
    )
    .await?;
    let settings = load(&mut change.tx, &id, &owner.id).await?;
    if settings.mandate_revision != input.expected_mandate_revision
        || (granting && settings.policy_revision != input.expected_policy_revision)
    {
        return Err(conflict());
    }
    if settings.policy_revision == 0 {
        return Err(invalid("Save the private quote limits first."));
    }
    if granting != input.expires_at.is_some() {
        return Err(invalid("Specify an expiry only when granting permission."));
    }
    let written = sqlx::query(
        "INSERT INTO public.agent_quote_mandates
        (proposal_id,owner_id,revision,policy_revision,allow_propose_quote,expires_at,proposal_revision,allow_clarification)
        SELECT $1,$2,$3+1,$4,$5,$6::timestamptz,$7,$8 WHERE $6 IS NULL OR $6>clock_timestamp()",
    )
    .bind(&id)
    .bind(&owner.id)
    .bind(settings.mandate_revision)
    .bind(settings.policy_revision)
    .bind(input.allow_propose_quote)
    .bind(input.expires_at)
    .bind(revision)
    .bind(input.allow_clarification)
    .execute(&mut *change.tx)
    .await?
    .rows_affected();
    if written == 0 {
        return Err(invalid("Choose a future expiry for the permission."));
    }
    let updated = load(&mut change.tx, &id, &owner.id).await?;
    change.finish(json!(updated)).await
}

pub(super) async fn history(
    State(m): State<Market>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Reply {
    let owner = actor(&m, &headers).await?;
    let items: Value = sqlx::query_scalar(
        "SELECT coalesce((SELECT jsonb_agg(entries.item ORDER BY entries.created_at DESC, entries.request_key)
           FROM (SELECT m.response AS item,
                        r.created_at, r.request_key
                 FROM public.agent_intent_receipts r JOIN public.market_mutations m
                   ON m.actor_id=r.owner_id AND m.request_key=r.request_key
                 WHERE r.proposal_id=p.id AND r.owner_id=$2
                 ORDER BY r.created_at DESC,r.request_key LIMIT 50) entries), '[]'::jsonb)
         FROM public.market_proposals p WHERE p.id=$1 AND $2 IN (p.client_id,p.specialist_id)",
    ).bind(&id).bind(&owner.id).fetch_optional(&m.pool).await?.ok_or_else(missing)?;
    Ok(Json(json!({"items":items})))
}
