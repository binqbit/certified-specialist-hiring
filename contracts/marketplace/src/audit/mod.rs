//! Marketplace commitments for audit cases and the pinned audit contract client.
mod client;
use super::*;
use auditor_interface::{AuditPanel, AuditWindows, CaseKey, OpenCase};
pub(super) use client::{
    agree_settlement, booking_quote, case, case_activity, open_governed_case, require_list,
    settle_conditional,
};

#[derive(Serialize, SchemaType, Clone, Copy, Debug)]
pub struct OpenBookingAudit {
    pub id: Digest,
    /// Hash of the case statement specifying the agreement clause and binary question.
    pub question: Digest,
    /// Hash of the private evidence manifest at opening.
    pub evidence: Digest,
    pub policy_document: Digest,
    pub windows: AuditWindows,
}

/// Hash these bytes into Terms.policy_hash before either party funds the booking.
pub fn audit_policy_message(policy_document: &Digest, windows: &AuditWindows) -> Vec<u8> {
    prefixed_message(b"CSH:audit-policy:v1", &(policy_document, windows))
}

pub(super) fn check_audit_policy(
    crypto: &CryptoPrimitives,
    expected: Digest,
    document: &Digest,
    windows: &AuditWindows,
) -> Result<(), ContractError> {
    let message = audit_policy_message(document, windows);
    ensure!(
        *document != [0; 32] && crypto.hash_sha2_256(&message).0 == expected,
        ContractError::AuditPolicyMismatch
    );
    Ok(())
}

/// The auditor contract namespaces the resulting digest by the calling marketplace address.
pub fn audit_case_message(booking: &Digest, question: &Digest) -> Vec<u8> {
    prefixed_message(b"CSH:audit-case:v1", &(booking, question))
}

#[receive(
    contract = "marketplace",
    name = "openAuditCase",
    parameter = "OpenBookingAudit",
    return_value = "CaseKey",
    error = "ContractError",
    mutable,
    crypto_primitives
)]
fn open_booking_audit(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    crypto: &CryptoPrimitives,
) -> Result<CaseKey, ContractError> {
    let claimant = sender(ctx)?;
    let input: OpenBookingAudit = parameter(ctx.parameter_cursor())?;
    ensure!(
        host.state().work.get(&input.id).is_none(),
        ContractError::WrongWorkPhase
    );
    let request = host
        .state()
        .requests
        .get(&input.id)
        .ok_or(ContractError::RequestNotFound)?;
    ensure!(
        request.status == RequestStatus::Confirmed,
        ContractError::NotConfirmed
    );
    let respondent = if claimant == request.buyer {
        request.terms.specialist
    } else {
        ensure!(
            claimant == request.terms.specialist,
            ContractError::Unauthorized
        );
        request.buyer
    };
    check_audit_policy(
        crypto,
        request.terms.policy_hash,
        &input.policy_document,
        &input.windows,
    )?;
    let case = OpenCase {
        id: crypto
            .hash_sha2_256(&audit_case_message(&input.id, &input.question))
            .0,
        subject: request.terms_digest,
        claimant,
        respondent,
        question: input.question,
        evidence: input.evidence,
        windows: input.windows,
        panel: AuditPanel {
            members: request
                .panel
                .members
                .iter()
                .map(|member| member.account)
                .collect(),
            threshold: request.panel.threshold,
            fallback: request.panel.fallback.account,
        },
    };
    let key = client::open_case(host, &case)?;
    ensure!(
        key.consumer == ctx.self_address() && key.id == case.id,
        ContractError::AuditorRegistryUnavailable
    );
    Ok(key)
}
