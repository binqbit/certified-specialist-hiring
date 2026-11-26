//! Deterministic pricing, capacity and qualification checks for marketplace decisions.
mod candidates;
mod fit;
mod funding;
mod live;
pub(super) mod policy;
mod proposals;

pub(super) use candidates::{
    candidate_page, matches, BriefTerms, Candidate, CandidateChecks, PAGE_SIZE,
};
pub(crate) use funding::{calendar_at, funding_feasible};
pub(super) use proposals::{
    check_client_terms, check_invitation, client_terms_allowed, eligibility_with_revision,
    quote_eligibility, require_bookable, view, QuoteEligibility,
};

use crate::market::offers::Qualification;
use chrono::Utc;
use concordium_std::AccountAddress;
use fit::Demand;
pub(super) use fit::Fit;
use live::Finalized;
pub(super) use live::Programme;
use marketplace_chain::discovery::RegistryEvidence;
use policy::Requirements;
use serde::Serialize;
use tokio::time::{timeout_at, Duration, Instant};

const READ_BUDGET: Duration = Duration::from_secs(12);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Eligibility {
    pub(super) status: &'static str,
    #[serde(flatten)]
    pub(super) result: Fit,
    pub(super) finalized_block: Option<String>,
    pub(super) checked_at: Option<chrono::DateTime<Utc>>,
    pub(super) programmes: Vec<Programme>,
    pub(super) holder_proof: &'static str,
    pub(super) preferred_policies: Vec<String>,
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
