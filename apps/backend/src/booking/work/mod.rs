use super::*;
use auditor_interface::{AuditCase, CasePhase, ReplacementState, ReviewRound};
use axum::{extract::DefaultBodyLimit, routing::put};
use concordium_std::{AccountAddress, Cursor, Serial};
use marketplace::{Digest, WorkRecord};

mod materials;
pub(in crate::booking) mod signing;
mod view;

pub(super) fn outcome_name(value: marketplace::WorkOutcome) -> &'static str {
    use auditor_interface::BinaryDecision;
    use marketplace::WorkOutcome;
    match value {
        WorkOutcome::Accepted => "Accepted",
        WorkOutcome::LateAcceptance => "LateAcceptance",
        WorkOutcome::Settlement(_) => "Settlement",
        WorkOutcome::Verdict(BinaryDecision::Yes) => "VerdictYes",
        WorkOutcome::Verdict(BinaryDecision::No) => "VerdictNo",
    }
}

pub(super) fn routes() -> Router<Workspace> {
    Router::new()
        .route("/api/proposals/:id/work", get(view::read))
        .route(
            "/api/proposals/:id/work/materials/:agreement/:kind/:digest",
            put(materials::upload).layer(DefaultBodyLimit::max(storage::MAX_BYTES)),
        )
        .route(
            "/api/proposals/:id/work/materials/:digest",
            get(materials::download),
        )
        .route("/api/work/assignments", get(view::assignments))
}

pub(super) fn raw<T: SchemaType + Serial>(value: &T) -> ApiResult<Value> {
    T::get_type()
        .to_json(&mut Cursor::new(to_bytes(value)))
        .map_err(unavailable)
}
fn hidden() -> Error {
    Error(StatusCode::NOT_FOUND, "Work record not found.".into())
}

struct Work {
    snapshot: Snapshot,
    id: Digest,
    request: Request,
    record: WorkRecord,
    case: Option<(AuditCase, ReplacementState)>,
    account: AccountAddress,
    role: &'static str,
}

pub(super) fn phase_label(phase: CasePhase) -> &'static str {
    match phase {
        CasePhase::Response => "Response",
        CasePhase::Panel(ReviewRound::First) => "First",
        CasePhase::Panel(ReviewRound::Repeat) => "Repeat",
        CasePhase::Fallback => "Fallback",
        CasePhase::Decided(_) => "Decided",
        CasePhase::Settled(_) => "Settled",
        CasePhase::Unresolved => "Unresolved",
    }
}

pub(super) fn reviewers<'a>(
    case: &'a AuditCase,
    replacement: &ReplacementState,
) -> impl Iterator<Item = (AccountAddress, &'static str)> + 'a {
    let fallback_active = matches!(case.phase, CasePhase::Fallback | CasePhase::Unresolved)
        || case.fallback_report.is_some()
        || replacement.active.is_some();
    let fallback = fallback_active.then(|| {
        replacement
            .active
            .map_or(case.panel.fallback, |r| r.auditor.account)
    });
    case.panel
        .members
        .iter()
        .map(|account| (*account, "panel"))
        .chain(fallback.map(|account| (account, "fallback")))
}

// Resource access for reviewers is derived from a case opened by this
// marketplace, in the same finalized block as the booking and its work record.
async fn resolve(w: &Workspace, actor: &Actor, proposal: &str) -> ApiResult<Option<Work>> {
    if actor.id.starts_with("local:") {
        market::agreed(&w.pool, proposal, actor)
            .await
            .map_err(|_| hidden())?;
        return Ok(None);
    }
    let account = terms::account(&actor.id)?;
    let deployment = chain::deployment().map_err(unavailable)?.map(|d| d.key());
    let row:Option<(String,String,Option<Vec<u8>>)>=sqlx::query_as(
       "SELECT p.client_id,p.specialist_id,k.salt FROM public.market_proposals p LEFT JOIN public.booking_keys k
        ON k.proposal_id=p.id AND k.deployment=$2 WHERE p.id=$1")
       .bind(proposal).bind(deployment).fetch_optional(&w.pool).await.map_err(unavailable)?;
    let (client, specialist, salt) = row.ok_or_else(hidden)?;
    let buyer = terms::account(&client)?;
    let specialist = terms::account(&specialist)?;
    let participant = account == buyer || account == specialist;
    let absent = || if participant { Ok(None) } else { Err(hidden()) };
    let Some(salt) = salt else { return absent() };
    let mut s = w.snapshot().await?;
    if !s.supports_work().await? {
        return absent();
    }
    let id = terms::request_id(
        buyer,
        salt.try_into()
            .map_err(|_| unavailable("invalid booking salt"))?,
    );
    let Some(request) = Chain::request_at(&mut s.market, s.block, id)
        .await
        .map_err(unavailable)?
    else {
        return absent();
    };
    if request.buyer != buyer || request.terms.specialist != specialist {
        return Err(hidden());
    }
    if request.status != marketplace::RequestStatus::Confirmed {
        return absent();
    }
    let linked:bool=sqlx::query_scalar("SELECT EXISTS (SELECT FROM public.booking_reviews
        WHERE proposal_id=$1 AND deployment=$2 AND terms_digest=$3 AND review->>'agreementHash'=$4)")
        .bind(proposal).bind(&s.key).bind(request.terms_digest.as_slice()).bind(hex::encode(request.terms.agreement_hash))
        .fetch_one(&w.pool).await.map_err(unavailable)?;
    if !linked {
        return absent();
    }
    let Some(record) = s
        .market
        .view::<_, Option<WorkRecord>, ViewError>("viewWork", &id, s.block)
        .await
        .map_err(unavailable)?
    else {
        return absent();
    };
    let case = if let Some(dispute) = record.dispute {
        let mut audit = s.audit().await?;
        if dispute.key.consumer != s.market.address {
            return Err(unavailable("case consumer mismatch"));
        }
        let case = audit
            .view::<_, Option<AuditCase>, ViewError>("viewCase", &dispute.key, s.block)
            .await
            .map_err(unavailable)?
            .ok_or_else(|| unavailable("missing governed audit case"))?;
        let replacement = audit
            .view::<_, ReplacementState, ViewError>("viewReplacement", &dispute.key, s.block)
            .await
            .map_err(unavailable)?;
        Some((case, replacement))
    } else {
        None
    };
    let role = if account == buyer {
        "buyer"
    } else if account == specialist {
        "specialist"
    } else if let Some((case, replacement)) = &case {
        reviewers(case, replacement)
            .find_map(|(member, role)| (member == account).then_some(role))
            .ok_or_else(hidden)?
    } else {
        return Err(hidden());
    };
    Ok(Some(Work {
        snapshot: s,
        id,
        request,
        record,
        case,
        account,
        role,
    }))
}

impl Work {
    fn party(&self) -> bool {
        matches!(self.role, "buyer" | "specialist")
    }
    fn case_id(&self) -> Option<String> {
        self.record.dispute.map(|d| hex::encode(d.key.id))
    }
}
