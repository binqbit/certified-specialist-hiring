//! Project the request, its work and any governed audit case at the same finalized block.
use crate::booking::{amount, terms, work, Snapshot};
use concordium_rust_sdk::contract_client::ViewError;
use marketplace::Request;
use serde_json::{json, Value};

pub(super) async fn work_projection(
    snapshot: &mut Snapshot,
    id: marketplace::Digest,
    request: &Request,
) -> anyhow::Result<(Value, Vec<String>)> {
    if request.status != marketplace::RequestStatus::Confirmed || !snapshot.head.supports_work {
        return Ok((Value::Null, Vec::new()));
    }
    let Some(work) = snapshot
        .head
        .market
        .view::<_, Option<marketplace::WorkRecord>, ViewError>("viewWork", &id, snapshot.head.block)
        .await?
    else {
        return Ok((Value::Null, Vec::new()));
    };
    let mut state = json!({"price":amount(work.price),"minutes":work.minutes,"deadline":terms::timestamp(work.deadline),
        "corrections":work.corrections,"pendingInvoice":work.pending_invoice.map(hex::encode),"reviewEnds":work.latest_delivery.and_then(|d|d.review_ends.map(terms::timestamp)),
        "agreement":hex::encode(work.agreement),"phase":format!("{:?}",work.phase),"outcome":work.outcome.map(work::outcome_name),"version":work.version,
        "delivery":work.latest_delivery.map(|d|hex::encode(d.content)),"case":work.dispute.map(|d|hex::encode(d.key.id))});
    let Some(dispute) = work.dispute else {
        return Ok((state, Vec::new()));
    };
    let (case, replacement) = snapshot.audit_case(&dispute.key).await?;
    state["casePhase"] = json!(work::phase_label(case.phase));
    state["caseDeadline"] = json!(terms::timestamp(case.deadline));
    let reviewers = work::reviewers(&case, &replacement)
        .map(|(member, _)| member.to_string())
        .collect();
    Ok((state, reviewers))
}
