use super::*;

fn read_replacement(state: &State, key: &CaseKey) -> ReplacementState {
    state
        .replacements
        .get(key)
        .map_or(ReplacementState::default(), |v| *v)
}

fn store_replacement(
    state: &mut State,
    key: CaseKey,
    mut value: ReplacementState,
    logger: &mut Logger,
) -> Result<(), AuditError> {
    value.revision = value
        .revision
        .checked_add(1)
        .ok_or(AuditError::ArithmeticOverflow)?;
    let _ = state.replacements.insert(key, value);
    logger.log(&AuditEvent::ReplacementChanged {
        key,
        revision: value.revision,
    })?;
    Ok(())
}

#[receive(
    contract = "auditor_registry",
    name = "viewReplacement",
    parameter = "CaseKey",
    return_value = "ReplacementState",
    error = "AuditError"
)]
fn view(ctx: &ReceiveContext, host: &Host<State>) -> Result<ReplacementState, AuditError> {
    let key: CaseKey = parameter(ctx.parameter_cursor())?;
    let case = host
        .state()
        .cases
        .get(&key)
        .ok_or(AuditError::UnknownCase)?;
    let mut record = read_replacement(host.state(), &key);
    if matches!(case.phase, CasePhase::Decided(_) | CasePhase::Settled(_)) {
        record.proposal = None;
    }
    Ok(record)
}

fn check_limit(host: &Host<State>, key: CaseKey, fee: Amount) -> Result<(), AuditError> {
    if host.state().governed.contains(&key) {
        let query = ReplacementLimitQuery {
            key,
            activity: reviews::activity(host.state(), key)?,
        };
        let mut result = host
            .invoke_contract_read_only(
                &key.consumer,
                &query,
                EntrypointName::new_unchecked("viewReplacementLimit"),
                Amount::zero(),
            )
            .map_err(|_| AuditError::InvalidTerms)?
            .ok_or(AuditError::InvalidTerms)?;
        let limit: Amount = result.get().map_err(|_| AuditError::InvalidTerms)?;
        ensure!(
            fee <= limit
                && result
                    .read(&mut [0])
                    .map_err(|_| AuditError::InvalidTerms)?
                    == 0,
            AuditError::InvalidTerms
        );
    }
    Ok(())
}

#[receive(
    contract = "auditor_registry",
    name = "agreeReplacement",
    parameter = "ReplacementConsent",
    error = "AuditError",
    mutable,
    enable_logger
)]
fn agree(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), AuditError> {
    let ReplacementConsent {
        key,
        expected_revision,
        mut terms,
    } = parameter(ctx.parameter_cursor())?;
    let owner = sender(ctx)?;
    let mut record = read_replacement(host.state(), &key);
    ensure!(
        record.revision == expected_revision,
        AuditError::InvalidRevision
    );
    let mut case = host
        .state()
        .cases
        .get(&key)
        .ok_or(AuditError::UnknownCase)?
        .clone();
    ensure!(
        owner == case.claimant || owner == case.respondent,
        AuditError::Unauthorized
    );
    let now = ctx.metadata().slot_time();
    advance_elapsed(&mut case, now)?;
    ensure!(case.phase == CasePhase::Unresolved, AuditError::WrongPhase);
    let account = canonical(terms.auditor.account);
    terms.auditor.account = account;
    ensure!(
        terms.window_ms > 0
            && account != case.claimant
            && account != case.respondent
            && account != case.panel.fallback
            && !case.panel.members.contains(&account)
            && !host.state().appointed.contains(&(key, account)),
        AuditError::InvalidPanel
    );
    let current = host
        .state()
        .auditors
        .get(&account)
        .ok_or(AuditError::UnknownAuditor)?;
    ensure!(
        *current == terms.auditor.revision,
        AuditError::InvalidRevision
    );
    let published = host
        .state()
        .terms
        .get(&terms.auditor)
        .ok_or(AuditError::UnknownAuditor)?;
    ensure!(
        published.active && published.fees.fallback == terms.fee,
        AuditError::InvalidTerms
    );
    check_limit(host, key, terms.fee)?;
    if record
        .proposal
        .is_some_and(|proposal| proposal.proposer != owner && proposal.terms == terms)
    {
        record.proposal = None;
        record.active = Some(terms);
        case.phase = CasePhase::Fallback;
        case.deadline = deadline(now, terms.window_ms)?;
        // A previously proposed compromise applied to the old procedural state.
        case.settlement_offer = None;
        host.state_mut().appointed.insert((key, account));
    } else {
        record.proposal = Some(ReplacementOffer {
            proposer: owner,
            terms,
        });
    }
    let _ = host.state_mut().cases.insert(key, case);
    store_replacement(host.state_mut(), key, record, logger)
}

#[receive(
    contract = "auditor_registry",
    name = "withdrawReplacement",
    parameter = "ReplacementRef",
    error = "AuditError",
    mutable,
    enable_logger
)]
fn withdraw(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), AuditError> {
    let ReplacementRef {
        key,
        expected_revision,
    } = parameter(ctx.parameter_cursor())?;
    let case = host
        .state()
        .cases
        .get(&key)
        .ok_or(AuditError::UnknownCase)?;
    ensure!(
        !matches!(case.phase, CasePhase::Decided(_) | CasePhase::Settled(_)),
        AuditError::WrongPhase
    );
    let owner = sender(ctx)?;
    let mut r = read_replacement(host.state(), &key);
    ensure!(r.revision == expected_revision, AuditError::InvalidRevision);
    ensure!(
        r.proposal.is_some_and(|p| p.proposer == owner),
        AuditError::Unauthorized
    );
    r.proposal = None;
    store_replacement(host.state_mut(), key, r, logger)
}
