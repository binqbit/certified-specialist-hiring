//! Private preparation of one party's negotiation context. Shared participant text and
//! qualification claims are evidence for analysis. They confer no permission to act.

pub(super) mod assessment;

use super::negotiation::{model, settings};
use crate::market::*;
use axum::extract::{Path, State};
use sqlx::PgConnection;

pub(super) async fn context(
    State(market): State<Market>,
    Path(proposal_id): Path<String>,
    headers: HeaderMap,
) -> Reply {
    let owner = actor(&market, &headers).await?;
    read(&market.pool, &owner, &proposal_id, None)
        .await
        .map(Json)
}

/// Read the owner's complete envelope, including the permission versions used by the intent gate.
pub(super) async fn read(
    pool: &PgPool,
    owner: &Actor,
    proposal_id: &str,
    model_session: Option<(&str, Option<&str>)>,
) -> Result<Value> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let result = snapshot(&mut tx, owner, proposal_id, model_session).await?;
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn snapshot(
    tx: &mut PgConnection,
    owner: &Actor,
    proposal_id: &str,
    model_session: Option<(&str, Option<&str>)>,
) -> Result<Value> {
    let mut result = build(tx, proposal_id, &owner.id).await?;
    let settings = settings::load(tx, proposal_id, &owner.id).await?;
    if let Some((generation, model)) = model_session {
        model::check(tx, proposal_id, &owner.id, generation, model, &settings).await?;
    } else {
        result["modelNegotiation"] = model::state(tx, proposal_id, &owner.id, &settings).await?;
    }
    result["settings"] = json!(settings);
    result["finalizedBooking"] = json!(crate::booking::index::for_proposal(tx, proposal_id).await?);
    Ok(result)
}

/// The caller supplies an authenticated owner, never an owner ID from a model.
/// Read the frozen invitation, immutable quotes and this owner's current budget in
/// one statement so a concurrent agreement cannot mix a quote with an older balance.
async fn build(db: &mut PgConnection, proposal_id: &str, owner_id: &str) -> Result<Value> {
    let query = concat!(
        "WITH proposal AS (", include_str!("../../proposals/snapshot.sql"), ")
         SELECT jsonb_build_object(
            'proposalId', p.id, 'revision', p.revision, 'status', p.status,
            'role', CASE WHEN p.client_id = $1 THEN 'client' ELSE 'specialist' END,
            'shared', jsonb_build_object(
                'brief', jsonb_build_object(
                    'id', p.brief_id, 'revision', p.brief_revision, 'clientId', p.client_id,
                    'evidence', coalesce((SELECT requirements->'sharedEvidence' FROM public.market_brief_requirements WHERE brief_id=p.brief_id AND revision=p.brief_revision),'[]'::jsonb), 'title', p.title,
                    'description', p.description, 'criteria', p.criteria, 'deadline', p.deadline),
                'offer', jsonb_build_object(
                    'id', p.offer_id, 'revision', p.offer_revision, 'specialistId', p.specialist_id,
                    'evidence', coalesce(ot.evidence,'[]'::jsonb), 'deadlineRates',coalesce(ot.deadline_rates,'[]'::jsonb),
                    'specialty',coalesce(ot.specialty,o.specialty), 'hourlyRateMicroCcd',coalesce(ot.hourly_rate_micro_ccd,o.hourly_rate_micro_ccd),
                    'title', p.offer_title, 'description', coalesce(p.offer_description,o.description), 'specialistName', p.specialist_name),
                'qualifications', jsonb_build_object(
                    'source', 'specialistDeclaration', 'holderProof', 'notEvaluated',
                    'listed', p.qualifications, 'required', p.required_qualification),
                'quotes', p.versions,
                'clarifications', coalesce((SELECT jsonb_agg(jsonb_build_object(
                    'id', c.id,'proposalRevision', c.proposal_revision,'askedBy',c.asked_by,'topic',c.topic,'humanQuestion',c.human_question,'questionText',c.question_text,
                    'answer',c.answer,'answeredBy',c.answered_by,'askedAt',c.asked_at,
                    'answeredAt',c.answered_at,'humanReply',c.human_reply,'note',c.note,'sourceUrl',c.source_url) ORDER BY c.asked_at,c.id)
                    FROM public.agent_clarifications c WHERE c.proposal_id=p.id),'[]'::jsonb)),
            'ownerReviews', coalesce((SELECT jsonb_agg(jsonb_build_object(
                'id',r.id,'proposalRevision',r.proposal_revision,'reason',r.reason,'terms',r.terms) ORDER BY r.id)
                FROM public.agent_owner_reviews r WHERE r.proposal_id=p.id AND r.owner_id=$1
                   AND r.resolution IS NULL),'[]'::jsonb),
            'private', CASE WHEN b.id IS NOT NULL THEN jsonb_build_object(
                'briefRevision', b.revision,'deadline',b.deadline, 'matching',coalesce(r.requirements,'{}'::jsonb), 'budgetMicroCcd', b.budget_micro_ccd,
                'targetBudgetMicroCcd', b.target_budget_micro_ccd,
                'remainingBudgetMicroCcd', greatest(b.budget_micro_ccd - coalesce(spent.cost, 0), 0)::bigint)
                END)
         FROM proposal p
         LEFT JOIN public.market_briefs b ON b.id = p.brief_id AND b.owner_id = $1 AND p.client_id = $1
         LEFT JOIN public.market_brief_requirements r ON (r.brief_id,r.revision)=(b.id,b.revision)
         LEFT JOIN public.market_offers o ON (o.id,o.revision)=(p.offer_id,p.offer_revision)
         LEFT JOIN public.market_offer_terms ot ON (ot.offer_id,ot.revision)=(p.offer_id,p.offer_revision)
         LEFT JOIN public.market_agreed_costs spent ON spent.brief_id = b.id"
    );
    sqlx::query_scalar(query)
        .bind(owner_id)
        .bind(proposal_id)
        .fetch_optional(db)
        .await?
        .ok_or_else(missing)
}
