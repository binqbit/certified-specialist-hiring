pub(crate) mod analysis;
mod fit;
mod live;
pub(super) mod policy;

use super::offers::Qualification;
use super::*;
use axum::extract::{Path, Query, State};
use chrono::NaiveDate;
use concordium_std::AccountAddress;
use fit::{Demand, Fit};
use live::{Finalized, Programme};
use policy::{DeadlineRate, Evidence, Requirements};
use serde::{Deserialize, Serialize};
use sqlx::{types::Json as DbJson, PgConnection};
use tokio::time::{timeout_at, Duration, Instant};
use marketplace_chain::discovery::RegistryEvidence;

const READ_BUDGET: Duration = Duration::from_secs(12);

#[derive(sqlx::FromRow)]
struct Candidate {
    id: String,
    revision: i32,
    title: String,
    description: String,
    specialist_id: String,
    specialty: String,
    hourly_rate_micro_ccd: i64,
    deadline_rates: DbJson<Vec<DeadlineRate>>,
    evidence: DbJson<Vec<Evidence>>,
    qualifications: DbJson<Vec<Qualification>>,
}
#[derive(sqlx::FromRow)]
struct BriefTerms {
    title: String,
    description: String,
    criteria: String,
    revision: i32,
    deadline: NaiveDate,
    remaining: i64,
    requirements: DbJson<Requirements>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Eligibility {
    status: &'static str,
    #[serde(flatten)]
    result: Fit,
    finalized_block: Option<String>,
    checked_at: Option<chrono::DateTime<Utc>>,
    programmes: Vec<Programme>,
    holder_proof: &'static str,
    preferred_policies: Vec<String>,
}

async fn finalized(local: bool, until: Instant) -> Option<Finalized> {
    if local {
        return None;
    }
    match timeout_at(until, Finalized::load()).await {
        Ok(Ok(state)) => Some(state),
        Err(_) => None,
        Ok(Err(error)) => {
            tracing::warn!(%error,"finalized marketplace snapshot unavailable");
            None
        }
    }
}
async fn assess(
    specialist_id: &str,
    qualifications: &[Qualification],
    demand: &Demand<'_>,
    requirements: &Requirements,
    chain: Option<&Finalized>,
    alternatives: bool,
    until: Instant,
) -> Eligibility {
    let account = specialist_id
        .strip_prefix("wallet:testnet:")
        .and_then(|s| s.parse::<AccountAddress>().ok())
        .map(|a| a.get_alias_unchecked(0));
    let today = chain.map_or_else(|| Utc::now().date_naive(), |s| s.today);
    let now = chain.map_or(0, |s| s.now);
    let requested = (demand.due - today).num_days();
    let days = if alternatives {
        366
    } else {
        u32::try_from(requested + 1).unwrap_or_default()
    };
    let need_calendar = demand.minutes.is_some() && (0..366).contains(&requested);
    let mut enabled = None;
    let mut calendar = None;
    if let (Some(s), Some(account)) = (chain, account) {
        let (offer, capacity) = tokio::join!(timeout_at(until, s.enabled(account)), async {
            if need_calendar {
                timeout_at(until, s.calendar(account, days))
                    .await
                    .ok()?
                    .ok()
            } else {
                None
            }
        });
        enabled = offer.ok().and_then(|v| v.ok());
        calendar = capacity;
    }
    let mut fit = fit::evaluate(demand, today, now, calendar.as_deref());
    match enabled {
        Some(false) => fit.blockers.push("offerDisabled"),
        None => fit.unknowns.push("offerNotChecked"),
        _ => {}
    }
    let mut ids: Vec<&str> = qualifications
        .iter()
        .filter_map(|c| c.policy_id.as_deref())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    if !requirements.accepted_policy_ids.is_empty() {
        ids.retain(|id| requirements.accepted_policy_ids.iter().any(|v| v == id));
    }
    let mut programmes = Vec::new();
    let mut unknown = false;
    if ids.is_empty() {
        fit.blockers
            .push(if requirements.accepted_policy_ids.is_empty() {
                "web3IdPolicyRequired"
            } else {
                "noAcceptedPolicy"
            });
    } else if let Some(chain) = chain {
        for id in ids {
            match timeout_at(until, chain.programme(id)).await {
                Ok(Ok(Some(p))) => {
                    unknown |= matches!(p.registry_evidence, RegistryEvidence::Unknown);
                    programmes.push(p);
                }
                Ok(Ok(None)) => {}
                _ => unknown = true,
            }
        }
        if !programmes
            .iter()
            .any(|p| matches!(p.registry_evidence, RegistryEvidence::Matched { .. }))
        {
            if unknown {
                fit.unknowns.push("registryUnavailable")
            } else {
                fit.blockers.push("registryMismatchOrMissing")
            }
        }
    } else {
        fit.unknowns.push("registryUnavailable");
    }
    if account.is_some() && std::env::var_os("CSH_VERIFIER_URL").is_none() {
        fit.unknowns.push("verifierUnconfigured");
    }
    if fit.blockers.iter().any(|code| {
        matches!(
            *code,
            "offerDisabled"
                | "web3IdPolicyRequired"
                | "noAcceptedPolicy"
                | "registryMismatchOrMissing"
        )
    }) || !fit.unknowns.is_empty()
    {
        fit.option = None;
        fit.alternative = None;
    }
    let preferred_policies = programmes
        .iter()
        .filter(|p| {
            matches!(p.registry_evidence, RegistryEvidence::Matched { .. })
                && requirements.preferred_policy_ids.contains(&p.policy_id)
        })
        .map(|p| p.policy_id.clone())
        .collect();
    Eligibility {
        status: fit.status(),
        result: fit,
        finalized_block: chain.map(|s| s.block.to_string()),
        checked_at: chain.and_then(|s| chrono::DateTime::from_timestamp_millis(s.now as i64)),
        programmes,
        holder_proof: "presentationRequiredAtBooking",
        preferred_policies,
    }
}

#[derive(Deserialize)]
pub(super) struct Page {
    after: Option<String>,
}
pub(super) async fn matches(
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
pub(crate) async fn candidates(
    pool: &PgPool,
    owner: &Actor,
    id: &str,
    after: Option<&str>,
) -> Result<Value> {
    let (brief, next, candidates) = assessed_page(pool, owner, id, after, None).await?;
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
async fn assessed_page(
    pool: &PgPool,
    owner: &Actor,
    id: &str,
    after: Option<&str>,
    selected: Option<&[String]>,
) -> Result<(BriefTerms, Option<String>, Vec<(Candidate, Eligibility)>)> {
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
        ORDER BY o.id LIMIT 9").bind(&owner.id).bind(local).bind(after).bind(selected).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    if let Some(ids) = selected {
        rows.sort_by_key(|row| ids.iter().position(|id| id == &row.id));
    }
    let more = rows.len() > 8;
    rows.truncate(8);
    let next = more.then(|| rows.last().expect("full page").id.clone());
    if rows.is_empty() {
        return Ok((brief, next, Vec::new()));
    }
    let until = Instant::now() + READ_BUDGET;
    let chain = finalized(local, until).await.map(std::sync::Arc::new);
    let mut reads = tokio::task::JoinSet::new();
    for (index, row) in rows.into_iter().enumerate() {
        let r = brief.requirements.0.clone();
        let (due, remaining) = (brief.deadline, brief.remaining);
        let chain = chain.clone();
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
    Ok((brief, next, items))
}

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
pub(super) async fn view(
    State(m): State<Market>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Reply {
    let owner = actor(&m, &headers).await?;
    Ok(Json(json!(eligibility(&m.pool, &owner, &id).await?)))
}
pub(crate) async fn eligibility(pool: &PgPool, owner: &Actor, id: &str) -> Result<Eligibility> {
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
pub(crate) async fn calendar_at(
    market: concordium_rust_sdk::contract_client::ContractClient<()>,
    block: concordium_rust_sdk::base::hashes::BlockHash,
    now: u64,
    specialist: AccountAddress,
    first: u32,
    last: u32,
) -> anyhow::Result<Vec<marketplace::BookingDay>> {
    tokio::time::timeout(READ_BUDGET, async {
        Finalized::at(market, block, now)
            .await?
            .range(specialist, first, last)
            .await
    })
    .await?
}

/// Recheck both external eligibility inputs against the precise block used to
/// prepare the wallet call. An unreadable registry must remain distinct from a mismatch.
pub(crate) async fn funding_feasible(
    market: concordium_rust_sdk::contract_client::ContractClient<()>,
    block: concordium_rust_sdk::base::hashes::BlockHash,
    now: u64,
    terms: &marketplace::Terms,
) -> anyhow::Result<bool> {
    let checks = async {
        let mut registry = market.clone();
        let (programme, calendar) = tokio::try_join!(
            marketplace_chain::chain::Chain::programme_at(&mut registry, block, terms.qualification),
            calendar_at(
                market,
                block,
                now,
                terms.specialist,
                terms.first_day,
                terms.last_day
            ),
        )?;
        let registry_matches = match programme.map(|(_, evidence)| evidence) {
            Some(RegistryEvidence::Unknown) => anyhow::bail!("registry evidence unavailable"),
            Some(RegistryEvidence::Matched { .. }) => true,
            _ => false,
        };
        let free: u64 = calendar
            .iter()
            .filter_map(|d| d.capacity)
            .filter(|c| c.ends_at.timestamp_millis() > now && c.starts_at < terms.deadline)
            .map(|c| u64::from(c.free_minutes))
            .sum();
        Ok(registry_matches
            && calendar.last().is_some_and(|d| d.utc_deadline_valid)
            && free >= u64::from(terms.minutes))
    };
    tokio::time::timeout(READ_BUDGET, checks).await?
}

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
