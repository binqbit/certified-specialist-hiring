//! Typed participant questions and the owner's private review inbox.
use super::agent_intents::{Intent, NumericTerms};
use super::agent_settings;
use super::mutation::Mutation;
use super::*;
use axum::extract::{Path, State};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum ReviewReason {
    ReviewTerms,
    MissingEvidence,
    ClarifyScope,
    ClarifyDeadline,
    OwnerDecision,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Topic {
    Scope,
    AcceptanceCriteria,
    Deadline,
    Effort,
    Qualification,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Answer {
    Confirmed,
    NeedsRevision,
}

pub(super) async fn open_review(
    change: &mut Mutation<'_>,
    id: &str,
    owner: &str,
    revision: i32,
    settings: &agent_settings::Settings,
    reason: impl Serialize,
    terms: Option<&NumericTerms>,
) -> Result<String> {
    let key = change.key().to_owned();
    Ok(sqlx::query_scalar(
        "INSERT INTO public.agent_owner_reviews(owner_id,request_key,proposal_id,proposal_revision,
            policy_revision,mandate_revision,reason,terms)
         VALUES ($1,$2,$3,$4,$5,$6,$7::jsonb #>> '{}',$8) RETURNING id",
    )
    .bind(owner)
    .bind(key)
    .bind(id)
    .bind(revision)
    .bind(settings.policy_revision)
    .bind(settings.mandate_revision)
    .bind(json!(reason))
    .bind(terms.map(|t| json!(t)))
    .fetch_one(&mut *change.tx)
    .await?)
}

// Ask only one instance of each approved question for a particular shared version.
pub(super) async fn ask(
    db: &mut PgConnection,
    id: &str,
    owner: &str,
    revision: i32,
    topic: Topic,
    expiry: DateTime<Utc>,
) -> Result<Option<String>> {
    let question: Option<String> = sqlx::query_scalar(
        "INSERT INTO public.agent_clarifications(proposal_id,proposal_revision,asked_by,topic)
         SELECT $1,$2,$3,$4::jsonb #>> '{}' WHERE clock_timestamp()<$5
         ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(id)
    .bind(revision)
    .bind(owner)
    .bind(json!(topic))
    .bind(expiry)
    .fetch_optional(&mut *db)
    .await?;
    if question.is_none() {
        let exists:bool=sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM public.agent_clarifications WHERE proposal_id=$1 AND proposal_revision=$2
                AND asked_by=$3 AND topic=($4::jsonb #>> '{}'))"
        ).bind(id).bind(revision).bind(owner).bind(json!(topic)).fetch_one(db).await?;
        if exists {
            return Err(conflict());
        }
    }
    Ok(question)
}

pub(super) async fn answer(
    db: &mut PgConnection,
    id: &str,
    owner: &str,
    revision: i32,
    question: &str,
    response: Answer,
    expiry: DateTime<Utc>,
) -> Result<bool> {
    let updated = sqlx::query(
        "UPDATE public.agent_clarifications SET answer=$1::jsonb #>> '{}',
         answered_by=$2,answered_at=clock_timestamp()
         WHERE id=$3 AND proposal_id=$4 AND proposal_revision=$5 AND asked_by<>$2 AND answer IS NULL
           AND clock_timestamp()<$6",
    )
    .bind(json!(response))
    .bind(owner)
    .bind(question)
    .bind(id)
    .bind(revision)
    .bind(expiry)
    .execute(&mut *db)
    .await?;
    if updated.rows_affected() == 1 {
        return Ok(true);
    }
    let expired: bool = sqlx::query_scalar("SELECT clock_timestamp()>=$1")
        .bind(expiry)
        .fetch_one(db)
        .await?;
    if expired {
        Ok(false)
    } else {
        Err(conflict())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Resolve {
    expected_proposal_revision: i32,
    resolution: Resolution,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    next_intent: Option<Intent>,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Resolution {
    Resume,
    End,
}

pub(super) async fn resolve(
    State(m): State<Market>,
    Path((id, review)): Path<(String, String)>,
    headers: HeaderMap,
    Payload(input): Payload<Resolve>,
) -> Reply {
    let owner = actor(&m, &headers).await?;
    let mut change = Mutation::begin(
        &m,
        &owner,
        &headers,
        &format!("agent-resolve:{id}:{review}"),
        &input,
    )
    .await?;
    if let Some(v) = change.previous {
        return Ok(Json(v));
    }

    // Serialize owner decisions with quote publication and permission changes.
    let current = super::proposals::lock_version(
        &mut change.tx,
        &id,
        &owner,
        input.expected_proposal_revision,
    )
    .await?;
    let stored: i32 = sqlx::query_scalar(
        "SELECT proposal_revision FROM public.agent_owner_reviews
         WHERE id=$1 AND proposal_id=$2 AND owner_id=$3 AND resolution IS NULL FOR UPDATE",
    )
    .bind(&review)
    .bind(&id)
    .bind(&owner.id)
    .fetch_optional(&mut *change.tx)
    .await?
    .ok_or_else(missing)?;
    if input.resolution == Resolution::Resume && (stored != current.revision || !current.is_open())
    {
        return Err(conflict());
    }
    let job = if let Some(next) = &input.next_intent {
        if input.resolution != Resolution::Resume {
            return Err(invalid("A closed review cannot schedule an action."));
        }
        let settings = agent_settings::load(&mut change.tx, &id, &owner.id).await?;
        next.check_versions(current.revision, &settings)?;
        Some(super::agent_jobs::enqueue_in(&mut change.tx, &id, &owner.id, next).await?)
    } else if input.resolution == Resolution::Resume {
        return Err(invalid(
            "Choose the next action to resume this negotiation.",
        ));
    } else {
        None
    };
    sqlx::query("UPDATE public.agent_owner_reviews SET resolution=$1::jsonb #>> '{}',resolved_at=clock_timestamp(),followup_job_id=$3::text::uuid
            WHERE id=$2").bind(json!(input.resolution)).bind(&review).bind(&job).execute(&mut *change.tx).await?;
    change
        .finish(json!({"reviewId":review,"resolution":input.resolution,"jobId":job}))
        .await
}
