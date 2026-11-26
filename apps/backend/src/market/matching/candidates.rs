//! Public candidate pages and the assessed selection used by private candidate research.
use super::{
    assess, finalized,
    fit::Demand,
    policy::{DeadlineRate, Requirements},
    Eligibility, Finalized, READ_BUDGET,
};
use crate::market::{
    actor, error, evidence::Evidence, missing, offers::Qualification, Actor, Market, Reply, Result,
};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{types::Json as DbJson, PgPool};
use std::sync::Arc;
use tokio::time::Instant;

pub(in crate::market) const PAGE_SIZE: usize = 8;

#[derive(sqlx::FromRow)]
pub(in crate::market) struct Candidate {
    pub(in crate::market) id: String,
    pub(in crate::market) revision: i32,
    pub(in crate::market) title: String,
    pub(in crate::market) description: String,
    pub(in crate::market) specialist_id: String,
    pub(in crate::market) specialty: String,
    pub(in crate::market) hourly_rate_micro_ccd: i64,
    pub(in crate::market) deadline_rates: DbJson<Vec<DeadlineRate>>,
    pub(in crate::market) evidence: DbJson<Vec<Evidence>>,
    pub(in crate::market) qualifications: DbJson<Vec<Qualification>>,
}
#[derive(sqlx::FromRow)]
pub(in crate::market) struct BriefTerms {
    pub(in crate::market) title: String,
    pub(in crate::market) description: String,
    pub(in crate::market) criteria: String,
    pub(in crate::market) revision: i32,
    pub(in crate::market) deadline: NaiveDate,
    pub(in crate::market) remaining: i64,
    pub(in crate::market) requirements: DbJson<Requirements>,
}
#[derive(Deserialize)]
pub(in crate::market) struct Page {
    after: Option<String>,
}
pub(in crate::market) async fn matches(
    State(m): State<Market>,
    Path(id): Path<String>,
    Query(page): Query<Page>,
    headers: HeaderMap,
) -> Reply {
    let owner = actor(&m, &headers).await?;
    candidates(&m.pool, &owner, &id, page.after.as_deref())
        .await
        .map(Json)
}

/// Scope all private filters to the authenticated brief owner. Keep the database
/// snapshot short while gathering the independent finalized chain evidence.
async fn candidates(pool: &PgPool, owner: &Actor, id: &str, after: Option<&str>) -> Result<Value> {
    let (brief, next, rows) = candidate_page(pool, owner, id, after, None).await?;
    let candidates = if rows.is_empty() {
        Vec::new()
    } else {
        CandidateChecks::start(owner)
            .await
            .assess(&brief, rows)
            .await?
    };
    let items: Vec<_> = candidates
        .into_iter()
        .map(|(row, result)| {
            json!({
                "offerId":row.id,"offerRevision":row.revision,"title":row.title,
                "specialistId":row.specialist_id,"declaredQualifications":row.qualifications,
                "suppliedEvidence":row.evidence,"assessment":result
            })
        })
        .collect();
    Ok(json!({"briefRevision":brief.revision,"items":items,"next":next}))
}

// Used by the ordinary search and the explicitly requested private analysis.
pub(in crate::market) async fn candidate_page(
    pool: &PgPool,
    owner: &Actor,
    id: &str,
    after: Option<&str>,
    selected: Option<&[String]>,
) -> Result<(BriefTerms, Option<String>, Vec<Candidate>)> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let brief=sqlx::query_as::<_,BriefTerms>("SELECT b.title,b.description,b.criteria,b.revision,b.deadline,
      greatest(b.budget_micro_ccd-coalesce(spent.cost,0),0)::bigint AS remaining,coalesce(r.requirements,'{}') AS requirements
      FROM public.market_briefs b LEFT JOIN public.market_agreed_costs spent ON spent.brief_id=b.id
      LEFT JOIN public.market_brief_requirements r ON (r.brief_id,r.revision)=(b.id,b.revision)
      WHERE b.id=$1 AND b.owner_id=$2")
      .bind(id).bind(&owner.id).fetch_optional(&mut *tx).await?.ok_or_else(missing)?;
    let local = owner.id.starts_with("local:");
    let mut rows=sqlx::query_as::<_,Candidate>("SELECT o.id,o.revision,o.title,o.description,o.specialty,o.owner_id AS specialist_id,o.qualifications,
        o.hourly_rate_micro_ccd,coalesce(t.deadline_rates,'[]') AS deadline_rates,coalesce(t.evidence,'[]') AS evidence
        FROM public.market_offers o LEFT JOIN public.market_offer_terms t ON (t.offer_id,t.revision)=(o.id,o.revision)
        WHERE o.published AND o.owner_id<>$1 AND (o.owner_id LIKE 'local:%')=$2 AND ($3::text IS NULL OR o.id>$3)
          AND ($4::text[] IS NULL OR o.id=ANY($4))
        ORDER BY o.id LIMIT $5").bind(&owner.id).bind(local).bind(after).bind(selected).bind(PAGE_SIZE as i64 + 1).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    if let Some(ids) = selected {
        rows.sort_by_key(|row| ids.iter().position(|id| id == &row.id));
    }
    let more = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    let next = more.then(|| rows.last().expect("full page").id.clone());
    Ok((brief, next, rows))
}

pub(in crate::market) struct CandidateChecks {
    chain: Option<Arc<Finalized>>,
    until: Instant,
}

impl CandidateChecks {
    pub(in crate::market) async fn start(owner: &Actor) -> Self {
        let until = Instant::now() + READ_BUDGET;
        let chain = finalized(owner.id.starts_with("local:"), until)
            .await
            .map(Arc::new);
        Self { chain, until }
    }

    pub(in crate::market) fn expired(&self) -> bool {
        Instant::now() >= self.until
    }

    /// Every batch in one search observes the same finalized block and shares
    /// the same RPC deadline, including slower legacy calendar reads.
    pub(in crate::market) async fn assess(
        &self,
        brief: &BriefTerms,
        rows: Vec<Candidate>,
    ) -> Result<Vec<(Candidate, Eligibility)>> {
        let until = self.until;
        let mut reads = tokio::task::JoinSet::new();
        for (index, row) in rows.into_iter().enumerate() {
            let r = brief.requirements.0.clone();
            let (due, remaining) = (brief.deadline, brief.remaining);
            let chain = self.chain.clone();
            reads.spawn(async move {
                let demand = Demand {
                    due,
                    latest: r.latest_deadline.unwrap_or(due),
                    minutes: r.estimated_minutes,
                    budget: Some(remaining),
                    quoted_price: None,
                    hourly_rate: Some(row.hourly_rate_micro_ccd),
                    rates: &row.deadline_rates,
                };
                let mut result = assess(
                    &row.specialist_id,
                    &row.qualifications,
                    &demand,
                    &r,
                    chain.as_deref(),
                    true,
                    until,
                )
                .await;
                if r.specialty
                    .as_ref()
                    .is_some_and(|s| !s.eq_ignore_ascii_case(&row.specialty))
                {
                    result.result.blockers.push("specialtyMismatch");
                    result.status = "infeasible";
                    result.result.option = None;
                    result.result.alternative = None;
                }
                (index, (row, result))
            });
        }
        let mut ordered = Vec::new();
        while let Some(read) = reads.join_next().await {
            ordered.push(read.map_err(|_| {
                error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "The offer checks could not be completed.",
                )
            })?);
        }
        ordered.sort_by_key(|(index, _)| *index);
        let items = ordered.into_iter().map(|(_, row)| row).collect();
        Ok(items)
    }
}
