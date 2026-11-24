//! Private preparation of one party's negotiation context. Shared participant text and
//! qualification claims are evidence for analysis. They confer no permission to act.

use super::*;
use axum::extract::{Path, State};
use sqlx::PgConnection;

pub(super) async fn context(
    State(market): State<Market>,
    Path(proposal_id): Path<String>,
    headers: HeaderMap,
) -> Reply {
    let owner = actor(&market, &headers).await?;
    read(&market.pool, &owner, &proposal_id).await.map(Json)
}

/// Read the owner's complete envelope, including the permission versions used by the intent gate.
pub(crate) async fn read(pool: &PgPool, owner: &Actor, proposal_id: &str) -> Result<Value> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let mut result = build(&mut tx, proposal_id, &owner.id).await?;
    let settings = super::agent_settings::load(&mut tx, proposal_id, &owner.id).await?;
    result["settings"] = json!(settings);
    tx.commit().await?;
    Ok(result)
}

/// The caller supplies an authenticated owner, never an owner ID from a model.
/// Read the frozen invitation, immutable quotes and this owner's current budget in
/// one statement so a concurrent agreement cannot mix a quote with an older balance.
async fn build(db: &mut PgConnection, proposal_id: &str, owner_id: &str) -> Result<Value> {
    let query = concat!(
        "WITH proposal AS (", include_str!("proposal_snapshot.sql"), ")
         SELECT jsonb_build_object(
            'proposalId', p.id, 'revision', p.revision, 'status', p.status,
            'role', CASE WHEN p.client_id = $1 THEN 'client' ELSE 'specialist' END,
            'shared', jsonb_build_object(
                'brief', jsonb_build_object(
                    'id', p.brief_id, 'revision', p.brief_revision, 'title', p.title,
                    'description', p.description, 'criteria', p.criteria, 'deadline', p.deadline),
                'offer', jsonb_build_object(
                    'id', p.offer_id, 'revision', p.offer_revision,
                    'title', p.offer_title, 'specialistName', p.specialist_name),
                'qualifications', jsonb_build_object(
                    'source', 'specialistDeclaration', 'holderProof', 'notEvaluated',
                    'listed', p.qualifications, 'required', p.required_qualification),
                'quotes', p.versions),
            'private', CASE WHEN b.id IS NOT NULL THEN jsonb_build_object(
                'briefRevision', b.revision, 'budgetMicroCcd', b.budget_micro_ccd,
                'targetBudgetMicroCcd', b.target_budget_micro_ccd,
                'remainingBudgetMicroCcd', greatest(b.budget_micro_ccd - coalesce(spent.cost, 0), 0)::bigint)
                END)
         FROM proposal p
         LEFT JOIN public.market_briefs b ON b.id = p.brief_id AND b.owner_id = $1 AND p.client_id = $1
         LEFT JOIN public.market_agreed_costs spent ON spent.brief_id = b.id"
    );
    sqlx::query_scalar(query)
        .bind(owner_id)
        .bind(proposal_id)
        .fetch_optional(db)
        .await?
        .ok_or_else(missing)
}
