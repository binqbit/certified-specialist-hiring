//! A participant can opt into external model analysis for this proposal and mandate only.
mod decision;
mod dialogue;

use super::settings::{self, Settings};
use crate::market::agents::worker::available_model;
use crate::market::*;
use axum::extract::{Path, State};
pub(super) use decision::{decide, DecisionError};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Authorization {
    enabled: bool,
    expected_model: Option<String>,
    expected_proposal_revision: i32,
    expected_policy_revision: i32,
    expected_mandate_revision: i32,
}

pub(in crate::market::agents) async fn state(
    db: &mut PgConnection,
    id: &str,
    owner: &str,
    settings: &Settings,
) -> Result<Value> {
    let provider = available_model(&mut *db).await?;
    let active: Option<(i32, String)> = sqlx::query_as(
        "SELECT remaining,model FROM public.agent_model_sessions s
         WHERE proposal_id=$1 AND owner_id=$2 AND enabled
           AND policy_revision=$3 AND mandate_revision=$4
           AND (remaining>0 OR EXISTS(SELECT FROM public.agent_jobs j
                WHERE j.proposal_id=s.proposal_id AND j.owner_id=s.owner_id
                  AND j.model_generation=s.generation AND j.status IN ('pending','running')))",
    )
    .bind(id)
    .bind(owner)
    .bind(settings.policy_revision)
    .bind(settings.mandate_revision)
    .fetch_optional(&mut *db)
    .await?;
    let active = active.filter(|_| settings.can_propose_quote || settings.can_clarify);
    let authorized_model = active.as_ref().map(|(_, name)| name);
    let enabled =
        authorized_model.is_some() && (provider.is_none() || authorized_model == provider.as_ref());
    Ok(
        json!({"availableModel":provider,"authorizedModel":authorized_model,"enabled":enabled,
              "remainingTurns":active.as_ref().map_or(0, |(count, _)| *count)}),
    )
}

pub(super) async fn authorize(
    State(market): State<Market>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Payload(input): Payload<Authorization>,
) -> Reply {
    let owner = actor(&market, &headers).await?;
    let mut change = mutation::Mutation::begin(
        &market,
        &owner,
        &headers,
        &format!("model-authorization:{id}"),
        &input,
    )
    .await?;
    if let Some(previous) = change.previous {
        return Ok(Json(previous));
    }
    // Revocation can overtake a quote. The proposal lock serializes it with applying a decision.
    let (revision, specialist, status): (i32, String, String) = sqlx::query_as(
        "SELECT revision,specialist_id,status FROM public.market_proposals
         WHERE id=$1 AND $2 IN (client_id,specialist_id) FOR UPDATE",
    )
    .bind(&id)
    .bind(&owner.id)
    .fetch_optional(&mut *change.tx)
    .await?
    .ok_or_else(missing)?;
    let settings = settings::load(&mut change.tx, &id, &owner.id).await?;
    if input.enabled {
        if revision != input.expected_proposal_revision
            || settings.policy_revision != input.expected_policy_revision
            || settings.mandate_revision != input.expected_mandate_revision
            || !matches!(status.as_str(), "invited" | "quoted")
        {
            return Err(conflict());
        }
        if !settings.can_propose_quote && !settings.can_clarify {
            return Err(invalid(
                "An active negotiation mandate is required to enable OpenAI turns.",
            ));
        }
        let current = state(&mut change.tx, &id, &owner.id, &settings).await?;
        let chosen_model = current["availableModel"].as_str().ok_or_else(|| {
            error(
                StatusCode::SERVICE_UNAVAILABLE,
                "The model worker is unavailable.",
            )
        })?;
        if input.expected_model.as_deref() != Some(chosen_model) {
            return Err(conflict());
        }
        if current["enabled"] == true {
            return change.finish(current).await;
        }
        sqlx::query("INSERT INTO public.agent_model_sessions(proposal_id,owner_id,policy_revision,mandate_revision,model,enabled,remaining)
            VALUES($1,$2,$3,$4,$5,true,3) ON CONFLICT(proposal_id,owner_id) DO UPDATE SET
            generation=gen_random_uuid(),model=excluded.model,enabled=true,remaining=3,policy_revision=excluded.policy_revision,mandate_revision=excluded.mandate_revision")
            .bind(&id).bind(&owner.id).bind(settings.policy_revision).bind(settings.mandate_revision).bind(chosen_model)
            .execute(&mut *change.tx).await?;
        // A client may opt in before inviting the first specialist turn; the first shared
        // quote or clarification wakes them. Existing incoming questions can be answered immediately.
        let ready: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM public.agent_clarifications
             WHERE proposal_id=$1 AND proposal_revision=$2 AND asked_by<>$3 AND answer IS NULL)
             OR coalesce((SELECT (proposed_by='clientAgent')=$4 FROM public.market_quotes
                           WHERE proposal_id=$1 AND revision=$2),$4)",
        )
        .bind(&id)
        .bind(revision)
        .bind(&owner.id)
        .bind(specialist == owner.id)
        .fetch_one(&mut *change.tx)
        .await?;
        if ready {
            sqlx::query("SELECT public.schedule_model_turn($1,$2,$3)")
                .bind(&id)
                .bind(&owner.id)
                .bind(revision)
                .execute(&mut *change.tx)
                .await?;
        }
    } else {
        stop(&mut change.tx, &id, &owner.id, None).await?;
    }
    let status = state(&mut change.tx, &id, &owner.id, &settings).await?;
    change.finish(status).await
}

pub(super) async fn stop(
    db: &mut PgConnection,
    id: &str,
    owner: &str,
    generation: Option<&str>,
) -> Result<()> {
    sqlx::query(
        "UPDATE public.agent_model_sessions SET enabled=false,remaining=0
      WHERE proposal_id=$1 AND owner_id=$2 AND ($3::text IS NULL OR generation=$3::text::uuid)",
    )
    .bind(id)
    .bind(owner)
    .bind(generation)
    .execute(db)
    .await?;
    Ok(())
}

pub(in crate::market::agents) async fn check(
    db: &mut PgConnection,
    id: &str,
    owner: &str,
    generation: &str,
    model: Option<&str>,
    settings: &Settings,
) -> Result<()> {
    let valid: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM public.agent_model_sessions
        WHERE proposal_id=$1 AND owner_id=$2 AND generation=$3::text::uuid
        AND enabled AND policy_revision=$4 AND mandate_revision=$5 AND model=$6
        AND model=(SELECT openai_model FROM public.worker_heartbeat WHERE id=1))",
    )
    .bind(id)
    .bind(owner)
    .bind(generation)
    .bind(settings.policy_revision)
    .bind(settings.mandate_revision)
    .bind(model)
    .fetch_one(db)
    .await?;
    if !valid || (!settings.can_propose_quote && !settings.can_clarify) {
        return Err(conflict());
    }
    Ok(())
}
