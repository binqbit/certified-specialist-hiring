use super::*;

#[receive(
    contract = "auditor_registry",
    name = "setAuditor",
    parameter = "AuditorTerms",
    error = "RegistryError",
    mutable,
    enable_logger
)]
fn set_auditor(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), RegistryError> {
    let account = sender(ctx)?;
    let terms: AuditorTerms = parameter(ctx.parameter_cursor())?;
    ensure!(terms.terms_hash != [0; 32], RegistryError::InvalidTerms);
    let state = host.state_mut();
    let revision = terms.revision;
    ensure!(
        revision > state.auditors.get(&account).map_or(0, |r| *r),
        RegistryError::InvalidRevision
    );
    let _ = state.terms.insert(AuditorRef { account, revision }, terms);
    let _ = state.auditors.insert(account, revision);
    logger.log(&RegistryEvent::AuditorPublished { account, revision })?;
    Ok(())
}

pub(super) fn current_terms(state: &State, account: AccountAddress) -> Option<AuditorTerms> {
    let revision = *state.auditors.get(&account)?;
    state
        .terms
        .get(&AuditorRef { account, revision })
        .map(|r| *r)
}

#[receive(
    contract = "auditor_registry",
    name = "viewAuditor",
    parameter = "AccountAddress",
    return_value = "Option<AuditorTerms>",
    error = "RegistryError"
)]
fn view_auditor(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<AuditorTerms>, RegistryError> {
    let account = canonical(parameter(ctx.parameter_cursor())?);
    Ok(current_terms(host.state(), account))
}

#[receive(
    contract = "auditor_registry",
    name = "viewAuditorRevision",
    parameter = "AuditorRef",
    return_value = "Option<AuditorTerms>",
    error = "RegistryError"
)]
fn view_auditor_revision(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<AuditorTerms>, RegistryError> {
    let mut key: AuditorRef = parameter(ctx.parameter_cursor())?;
    key.account = canonical(key.account);
    Ok(host.state().terms.get(&key).map(|terms| *terms))
}
