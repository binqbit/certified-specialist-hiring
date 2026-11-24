//! Adjudication for any consumer contract. The consumer owns its subject and funds.
use super::*;

mod replacement;
mod reviews;
mod settlements;

fn deadline(start: Timestamp, span_ms: u64) -> Result<Timestamp, AuditError> {
    start
        .checked_add(Duration::from_millis(span_ms))
        .ok_or(AuditError::ArithmeticOverflow)
}

// A completed round can advance early; a timed-out round always ends at its
// agreed deadline, independent of when anyone next reads or updates the case.
fn advance(case: &mut AuditCase, at: Timestamp) -> Result<(), AuditError> {
    let (next, span_ms) = match case.phase {
        CasePhase::Response => (CasePhase::Panel(ReviewRound::First), case.windows.first_ms),
        CasePhase::Panel(ReviewRound::First) => (
            CasePhase::Panel(ReviewRound::Repeat),
            case.windows.repeat_ms,
        ),
        CasePhase::Panel(ReviewRound::Repeat) => (CasePhase::Fallback, case.windows.fallback_ms),
        CasePhase::Fallback => {
            case.phase = CasePhase::Unresolved;
            return Ok(());
        }
        _ => return Err(AuditError::WrongPhase),
    };
    case.phase = next;
    case.deadline = deadline(at, span_ms)?;
    Ok(())
}

fn advance_elapsed(case: &mut AuditCase, now: Timestamp) -> Result<(), AuditError> {
    while now >= case.deadline
        && matches!(
            case.phase,
            CasePhase::Response | CasePhase::Panel(_) | CasePhase::Fallback
        )
    {
        advance(case, case.deadline)?;
    }
    Ok(())
}

fn validate_panel(
    state: &State,
    panel: &mut AuditPanel,
    claimant: AccountAddress,
    respondent: AccountAddress,
) -> Result<(), AuditError> {
    let count = panel.members.len();
    ensure!(
        valid_threshold(count, panel.threshold),
        AuditError::InvalidPanel
    );
    panel.fallback = canonical(panel.fallback);
    for member in &mut panel.members {
        *member = canonical(*member);
    }
    for (index, account) in panel.members.iter().chain([&panel.fallback]).enumerate() {
        ensure!(
            *account != claimant
                && *account != respondent
                && !panel.members[..index].contains(account),
            AuditError::InvalidPanel
        );
        // Changes to availability and rates do not revoke an earlier appointment.
        ensure!(
            state.auditors.get(account).is_some(),
            AuditError::UnknownAuditor
        );
    }
    Ok(())
}

#[receive(
    contract = "auditor_registry",
    name = "openCase",
    parameter = "OpenCase",
    return_value = "CaseKey",
    error = "AuditError",
    mutable,
    enable_logger
)]
fn open_case(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<CaseKey, AuditError> {
    let input: OpenCase = parameter(ctx.parameter_cursor())?;
    create(ctx, host, logger, input)
}

#[receive(
    contract = "auditor_registry",
    name = "openGovernedCase",
    parameter = "GovernedCase",
    return_value = "CaseKey",
    error = "AuditError",
    mutable,
    enable_logger
)]
fn open_governed_case(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<CaseKey, AuditError> {
    let input: GovernedCase = parameter(ctx.parameter_cursor())?;
    ensure!(input.resolution != Some([0; 32]), AuditError::InvalidCase);
    let key = create(ctx, host, logger, input.case)?;
    if let Some(resolution) = input.resolution {
        let _ = host
            .state_mut()
            .conditional_resolution
            .insert(key, resolution);
    }
    host.state_mut().governed.insert(key);
    Ok(key)
}

fn create(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
    mut input: OpenCase,
) -> Result<CaseKey, AuditError> {
    let Address::Contract(consumer) = ctx.sender() else {
        return Err(AuditError::Unauthorized);
    };
    let key = CaseKey {
        consumer,
        id: input.id,
    };
    let claimant = canonical(input.claimant);
    let respondent = canonical(input.respondent);
    ensure!(
        claimant != respondent
            && input.subject != [0; 32]
            && input.question != [0; 32]
            && input.evidence != [0; 32],
        AuditError::InvalidCase
    );
    let now = ctx.metadata().slot_time();
    ensure!(
        input.windows.deadline_from(now).is_some(),
        AuditError::InvalidCase
    );
    let deadline = deadline(now, input.windows.response_ms)?;
    let state = host.state_mut();
    ensure!(state.cases.get(&key).is_none(), AuditError::CaseExists);
    validate_panel(state, &mut input.panel, claimant, respondent)?;
    let case = AuditCase {
        subject: input.subject,
        question: input.question,
        evidence: input.evidence,
        claimant,
        respondent,
        panel: input.panel,
        windows: input.windows,
        response: None,
        phase: CasePhase::Response,
        deadline,
        first: RoundTally::default(),
        repeat: RoundTally::default(),
        fallback_report: None,
        settlement_offer: None,
    };
    let _ = state.cases.insert(key, case);
    logger.log(&AuditEvent::CaseOpened { key })?;
    Ok(key)
}

#[receive(
    contract = "auditor_registry",
    name = "respondCase",
    parameter = "CaseCommitment",
    error = "AuditError",
    mutable,
    enable_logger
)]
fn respond_case(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), AuditError> {
    let respondent = sender(ctx)?;
    let CaseCommitment { key, digest } = parameter(ctx.parameter_cursor())?;
    ensure!(digest != [0; 32], AuditError::InvalidCase);
    let mut case = host
        .state_mut()
        .cases
        .get_mut(&key)
        .ok_or(AuditError::UnknownCase)?;
    ensure!(respondent == case.respondent, AuditError::Unauthorized);
    ensure!(
        case.phase == CasePhase::Response && ctx.metadata().slot_time() < case.deadline,
        AuditError::WrongPhase
    );
    ensure!(case.response.is_none(), AuditError::AlreadyResponded);
    case.response = Some(digest);
    logger.log(&AuditEvent::ResponseRecorded { key })?;
    Ok(())
}

#[receive(
    contract = "auditor_registry",
    name = "viewCase",
    parameter = "CaseKey",
    return_value = "Option<AuditCase>",
    error = "AuditError"
)]
fn view_case(ctx: &ReceiveContext, host: &Host<State>) -> Result<Option<AuditCase>, AuditError> {
    let key = parameter(ctx.parameter_cursor())?;
    let Some(stored) = host.state().cases.get(&key) else {
        return Ok(None);
    };
    let mut case = stored.clone();
    advance_elapsed(&mut case, ctx.metadata().slot_time())?;
    Ok(Some(case))
}
