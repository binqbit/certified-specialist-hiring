//! Participant-scoped eligibility for invitations, quotes and bilateral approval.
use super::{assess, finalized, fit::Demand, policy::Requirements, Eligibility, READ_BUDGET};
use crate::market::{
    actor, error, invalid, missing, offers::Qualification, Actor, Market, Reply, Result,
};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::NaiveDate;
use serde_json::json;
use sqlx::{types::Json as DbJson, PgConnection, PgPool};
use tokio::time::Instant;

#[derive(sqlx::FromRow)]
struct ProposalTerms {
    revision: i32,
    specialist_id: String,
    deadline: NaiveDate,
    selected: Option<DbJson<Qualification>>,
    minutes: Option<i32>,
    quoted_deadline: Option<NaiveDate>,
    quoted_price: Option<i64>,
}
async fn proposal_terms(
    db: &mut PgConnection,
    id: &str,
    actor_id: Option<&str>,
) -> Result<ProposalTerms> {
    sqlx::query_as("SELECT p.revision,p.specialist_id,p.deadline,p.required_qualification AS selected,
       q.minutes,q.deadline AS quoted_deadline,q.price_micro_ccd AS quoted_price FROM public.market_proposals p
       LEFT JOIN LATERAL (SELECT * FROM public.market_quotes WHERE proposal_id=p.id ORDER BY revision DESC LIMIT 1) q ON true
       WHERE p.id=$1 AND ($2::text IS NULL OR $2 IN(p.client_id,p.specialist_id))")
       .bind(id).bind(actor_id).fetch_optional(db).await?.ok_or_else(missing)
}
async fn proposal_fit(p: ProposalTerms, minutes: Option<i32>, due: NaiveDate) -> Eligibility {
    let until = Instant::now() + READ_BUDGET;
    let chain = finalized(p.specialist_id.starts_with("local:"), until).await;
    let qualifications: Vec<_> = p.selected.into_iter().map(|q| q.0).collect();
    let d = Demand {
        due,
        latest: due,
        minutes,
        budget: None,
        quoted_price: p.quoted_price,
        hourly_rate: None,
        rates: &[],
    };
    assess(
        &p.specialist_id,
        &qualifications,
        &d,
        &Requirements::default(),
        chain.as_ref(),
        false,
        until,
    )
    .await
}
pub(in crate::market) async fn view(
    State(m): State<Market>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Reply {
    let owner = actor(&m, &headers).await?;
    Ok(Json(json!(eligibility(&m.pool, &owner, &id).await?)))
}
async fn eligibility(pool: &PgPool, owner: &Actor, id: &str) -> Result<Eligibility> {
    Ok(eligibility_with_revision(pool, owner, id).await?.1)
}
pub(in crate::market) async fn eligibility_with_revision(
    pool: &PgPool,
    owner: &Actor,
    id: &str,
) -> Result<(i32, Eligibility)> {
    let p = proposal_terms(&mut *pool.acquire().await?, id, Some(&owner.id)).await?;
    let revision = p.revision;
    let due = p.quoted_deadline.unwrap_or(p.deadline);
    let minutes = p.minutes;
    Ok((revision, proposal_fit(p, minutes, due).await))
}
/// Calendar for the original funded ordinals, including dates before this block.
pub(in crate::market) enum QuoteEligibility {
    Bookable,
    Infeasible,
    Unknown,
}
pub(in crate::market) async fn quote_eligibility(
    db: &mut PgConnection,
    id: &str,
    minutes: i32,
    deadline: NaiveDate,
) -> Result<QuoteEligibility> {
    let p = proposal_terms(db, id, None).await?;
    if p.specialist_id.starts_with("local:") {
        return Ok(QuoteEligibility::Bookable);
    }
    // Feasibility of the proposed amount is handled by the owner's private
    // budget / mandate. Only the shared credential, date and minutes apply here.
    let fit = proposal_fit(
        ProposalTerms {
            quoted_price: None,
            ..p
        },
        Some(minutes),
        deadline,
    )
    .await;
    Ok(if !fit.result.blockers.is_empty() {
        QuoteEligibility::Infeasible
    } else if !fit.result.unknowns.is_empty() {
        QuoteEligibility::Unknown
    } else {
        QuoteEligibility::Bookable
    })
}
pub(in crate::market) async fn require_bookable(
    db: &mut PgConnection,
    id: &str,
    minutes: i32,
    deadline: NaiveDate,
) -> Result<()> {
    match quote_eligibility(db, id, minutes, deadline).await? {
        QuoteEligibility::Bookable => Ok(()),
        QuoteEligibility::Infeasible => Err(invalid(
            "These terms cannot be booked. Review booking eligibility.",
        )),
        QuoteEligibility::Unknown => Err(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Booking eligibility could not be confirmed. Refresh the proposal before retrying.",
        )),
    }
}

pub(in crate::market) async fn check_invitation(
    db: &mut PgConnection,
    brief: &str,
    revision: i32,
    qualification: Option<&Qualification>,
) -> Result<()> {
    let r=sqlx::query_scalar::<_,DbJson<Requirements>>("SELECT requirements FROM public.market_brief_requirements WHERE brief_id=$1 AND revision=$2")
        .bind(brief).bind(revision).fetch_optional(db).await?.unwrap_or_default();
    if !accepted(&r, qualification) {
        return Err(invalid(
            "Choose a qualification allowed by this brief’s required policies.",
        ));
    }
    Ok(())
}
fn accepted(r: &Requirements, q: Option<&Qualification>) -> bool {
    r.accepted_policy_ids.is_empty()
        || q.and_then(|v| v.policy_id.as_ref())
            .is_some_and(|id| r.accepted_policy_ids.contains(id))
}
pub(in crate::market) async fn client_terms_allowed(
    db: &mut PgConnection,
    id: &str,
    deadline: NaiveDate,
) -> Result<bool> {
    // Serialize brief edits with this agreement, including the original budget check.
    #[derive(sqlx::FromRow)]
    struct Constraints {
        deadline: NaiveDate,
        requirements: DbJson<Requirements>,
        selected: Option<DbJson<Qualification>>,
        specialty: Option<String>,
    }
    let c: Constraints = sqlx::query_as(
       "SELECT b.deadline,coalesce(r.requirements,'{}') AS requirements,p.required_qualification AS selected,
            coalesce(t.specialty,CASE WHEN o.revision=p.offer_revision THEN o.specialty END) AS specialty
        FROM public.market_proposals p JOIN public.market_briefs b ON b.id=p.brief_id JOIN public.market_offers o ON o.id=p.offer_id
        LEFT JOIN public.market_offer_terms t ON (t.offer_id,t.revision)=(p.offer_id,p.offer_revision)
        LEFT JOIN public.market_brief_requirements r ON (r.brief_id,r.revision)=(b.id,b.revision)
        WHERE p.id=$1 FOR UPDATE OF b").bind(id).fetch_one(db).await?;
    let r = c.requirements.0;
    Ok(deadline <= r.latest_deadline.unwrap_or(c.deadline)
        && accepted(&r, c.selected.as_ref().map(|q| &q.0))
        && r.specialty.as_ref().is_none_or(|s| {
            c.specialty
                .as_ref()
                .is_some_and(|label| s.eq_ignore_ascii_case(label))
        }))
}

pub(in crate::market) async fn check_client_terms(
    db: &mut PgConnection,
    id: &str,
    deadline: NaiveDate,
) -> Result<()> {
    if client_terms_allowed(db, id, deadline).await? {
        Ok(())
    } else {
        Err(invalid(
            "The client must review the current brief requirements before agreement.",
        ))
    }
}
