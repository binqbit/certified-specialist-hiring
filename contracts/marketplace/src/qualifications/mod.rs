//! Published issuer policies, specialist profiles and booking-specific credential checks.
mod credential;
mod profile;
use super::*;
pub use credential::{attestation_message, qualification_message};
pub(crate) use credential::{check_policy_registry, verify};
pub use profile::{QualificationClaim, QualificationProfile};

#[receive(
    contract = "marketplace",
    name = "viewQualification",
    parameter = "Digest",
    return_value = "Option<QualificationPolicy>",
    error = "ContractError"
)]
fn view_qualification(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<QualificationPolicy>, ContractError> {
    let id = parameter(ctx.parameter_cursor())?;
    Ok(host
        .state()
        .qualifications
        .get(&id)
        .map(|policy| policy.clone()))
}

#[receive(
    contract = "marketplace",
    name = "listQualifications",
    parameter = "QualificationPage",
    return_value = "Vec<Digest>",
    error = "ContractError"
)]
fn list_qualifications(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Vec<Digest>, ContractError> {
    let page: QualificationPage = parameter(ctx.parameter_cursor())?;
    ensure!((1..=32).contains(&page.limit), ContractError::InvalidTerms);
    let state = host.state();
    let end = page
        .start
        .saturating_add(u32::from(page.limit))
        .min(state.qualification_count);
    (page.start..end)
        .map(|i| {
            state
                .qualification_index
                .get(&i)
                .map(|id| *id)
                .ok_or(ContractError::InvalidQualification)
        })
        .collect()
}

#[receive(
    contract = "marketplace",
    name = "publishQualification",
    parameter = "QualificationPolicy",
    return_value = "Digest",
    error = "ContractError",
    mutable,
    enable_logger,
    crypto_primitives
)]
fn publish_qualification(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
    crypto: &CryptoPrimitives,
) -> Result<Digest, ContractError> {
    let policy: QualificationPolicy = parameter(ctx.parameter_cursor())?;
    let id = crypto.hash_sha2_256(&qualification_message(&policy)).0;
    if host.state().qualifications.get(&id).is_some() {
        return Ok(id);
    }
    ensure!(
        policy.registry != host.state().config.auditor_registry
            && policy.issuer_key.0 != [0; 32]
            && policy.schema_hash != [0; 32]
            && !policy.credential_type.trim().is_empty()
            && !matches!(
                policy.credential_type.as_str(),
                "VerifiableCredential" | "ConcordiumVerifiableCredential"
            )
            && !policy.qualification_code.trim().is_empty()
            && policy.qualification_code.len() <= 31,
        ContractError::InvalidQualification
    );
    check_policy_registry(host, &policy)?;
    let registry = policy.registry;
    let state = host.state_mut();
    let index = state.qualification_count;
    state.qualification_count = index
        .checked_add(1)
        .ok_or(ContractError::ArithmeticOverflow)?;
    let _ = state.qualification_index.insert(index, id);
    let _ = state.qualifications.insert(id, policy);
    logger.log(&Event::QualificationPublished { id, registry })?;
    Ok(id)
}
