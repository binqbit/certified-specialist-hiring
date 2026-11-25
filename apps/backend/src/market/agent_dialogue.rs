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
    PortfolioContribution,
    ProjectMaterials,
}

impl Topic {
    pub(super) fn check_recipient(self, buyer: bool) -> Result<()> {
        if matches!(
            (self, buyer),
            (Self::PortfolioContribution, false) | (Self::ProjectMaterials, true)
        ) {
            return Err(invalid(
                "This question belongs to the other participant’s role.",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Answer {
    Confirmed,
    NeedsRevision,
    NotKnown,
}

pub(super) fn blocks_model_quote(topic: &str, answer: Option<&str>) -> bool {
    answer.is_none()
        || (matches!(answer, Some("notKnown" | "needsRevision"))
            && !matches!(topic, "deadline" | "effort"))
}

/// A new owner question can arrive while the provider is thinking without
/// changing the quote revision. Check it under the proposal lock before publication.
pub(super) async fn check_model_quote(
    db: &mut PgConnection,
    id: &str,
    revision: i32,
) -> Result<()> {
    let questions:Vec<(String,Option<String>)>=sqlx::query_as(
        "SELECT topic,answer FROM public.agent_clarifications WHERE proposal_id=$1 AND proposal_revision=$2"
    ).bind(id).bind(revision).fetch_all(db).await?;
    if questions
        .iter()
        .any(|(topic, answer)| blocks_model_quote(topic, answer.as_deref()))
    {
        return Err(conflict());
    }
    Ok(())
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
    expiry: Option<DateTime<Utc>>,
    question_text: Option<&str>,
) -> Result<Option<String>> {
    let question: Option<String> = sqlx::query_scalar(
        "INSERT INTO public.agent_clarifications(proposal_id,proposal_revision,asked_by,topic,human_question,question_text)
         SELECT $1,$2,$3,$4::jsonb #>> '{}',$5::timestamptz IS NULL,$6 WHERE $5 IS NULL OR clock_timestamp()<$5
         ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(id)
    .bind(revision)
    .bind(owner)
    .bind(json!(topic))
    .bind(expiry)
    .bind(question_text)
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

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ParticipantQuestion {
    expected_proposal_revision: i32,
    topic: Topic,
    question_text: Option<String>,
}

pub(super) async fn question(
    State(m): State<Market>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Payload(input): Payload<ParticipantQuestion>,
) -> Reply {
    let owner = actor(&m, &headers).await?;
    if let Some(text) = &input.question_text {
        field(text, 1200, "Question details")?;
    }
    let mut change = Mutation::begin(
        &m,
        &owner,
        &headers,
        &format!("clarification-question:{id}"),
        &input,
    )
    .await?;
    if let Some(previous) = change.previous {
        return Ok(Json(previous));
    }
    let current = proposals::lock(
        &mut change.tx,
        &id,
        &owner,
        input.expected_proposal_revision,
    )
    .await?;
    input
        .topic
        .check_recipient(owner.id != current.specialist_id)?;
    let question = ask(
        &mut change.tx,
        &id,
        &owner.id,
        input.expected_proposal_revision,
        input.topic,
        None,
        input.question_text.as_deref(),
    )
    .await?
    .ok_or_else(conflict)?;
    change.finish(json!({"clarificationId":question,"proposalRevision":input.expected_proposal_revision,"topic":input.topic})).await
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ParticipantReply {
    expected_proposal_revision: i32,
    answer: Answer,
    note: Option<String>,
    source_url: Option<String>,
}

/// The human can reply directly to a question addressed to them. No delegated
/// authority is needed to intentionally share their own note and evidence.
pub(super) async fn reply(
    State(m): State<Market>,
    Path((id, question)): Path<(String, String)>,
    headers: HeaderMap,
    Payload(input): Payload<ParticipantReply>,
) -> Reply {
    let owner = actor(&m, &headers).await?;
    if let Some(note) = &input.note {
        field(note, 1200, "Shared reply")?;
    }
    if let Some(source) = &input.source_url {
        if input.note.is_none()
            || source.len() > 2048
            || !url::Url::parse(source).is_ok_and(|u| {
                u.scheme() == "https"
                    && u.has_host()
                    && u.username().is_empty()
                    && u.password().is_none()
            })
        {
            return Err(invalid(
                "Include a shared note for an HTTPS source link without embedded credentials.",
            ));
        }
    }
    let mut change = Mutation::begin(
        &m,
        &owner,
        &headers,
        &format!("clarification-reply:{id}:{question}"),
        &input,
    )
    .await?;
    if let Some(previous) = change.previous {
        return Ok(Json(previous));
    }
    proposals::lock(
        &mut change.tx,
        &id,
        &owner,
        input.expected_proposal_revision,
    )
    .await?;
    let updated=sqlx::query(
        "UPDATE public.agent_clarifications SET answer=$5::jsonb #>> '{}',answered_by=$2,
           answered_at=clock_timestamp(),human_reply=true,note=$6,source_url=$7
         WHERE id=$4 AND proposal_id=$1 AND proposal_revision=$3 AND asked_by<>$2 AND answer IS NULL")
        .bind(&id).bind(&owner.id).bind(input.expected_proposal_revision).bind(&question)
        .bind(json!(input.answer)).bind(input.note).bind(input.source_url)
        .execute(&mut *change.tx).await?;
    if updated.rows_affected() != 1 {
        return Err(conflict());
    }
    change.finish(json!({"clarificationId":question,"proposalRevision":input.expected_proposal_revision,"answer":input.answer})).await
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
           AND question_text IS NULL AND clock_timestamp()<$6",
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
