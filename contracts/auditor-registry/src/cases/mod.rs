//! Adjudication for any consumer contract. The consumer owns its subject and funds.
use super::*;

mod reviews;
mod settlements;

fn deadline(start: Timestamp, span_ms: u64) -> Result<Timestamp, RegistryError> {
    start
        .checked_add(Duration::from_millis(span_ms))
        .ok_or(RegistryError::ArithmeticOverflow)
}

// A completed round can advance early; a timed-out round always ends at its
// agreed deadline, independent of when anyone next reads or updates the case.
fn advance(case: &mut AuditCase, at: Timestamp) -> Result<(), RegistryError> {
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
        _ => return Err(RegistryError::WrongPhase),
    };
    case.phase = next;
    case.deadline = deadline(at, span_ms)?;
    Ok(())
}

fn advance_elapsed(case: &mut AuditCase, now: Timestamp) -> Result<(), RegistryError> {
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
) -> Result<(), RegistryError> {
    let count = panel.members.len();
    ensure!(
        valid_threshold(count, panel.threshold),
        RegistryError::InvalidPanel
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
            RegistryError::InvalidPanel
        );
        // Changes to availability and rates do not revoke an earlier appointment.
        ensure!(
            state.auditors.get(account).is_some(),
            RegistryError::UnknownAuditor
        );
    }
    Ok(())
}

#[receive(
    contract = "auditor_registry",
    name = "openCase",
    parameter = "OpenCase",
    return_value = "CaseKey",
    error = "RegistryError",
    mutable,
    enable_logger
)]
fn open_case(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<CaseKey, RegistryError> {
    let Address::Contract(consumer) = ctx.sender() else {
        return Err(RegistryError::Unauthorized);
    };
    let mut input: OpenCase = parameter(ctx.parameter_cursor())?;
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
        RegistryError::InvalidCase
    );
    let now = ctx.metadata().slot_time();
    ensure!(
        input.windows.deadline_from(now).is_some(),
        RegistryError::InvalidCase
    );
    let deadline = deadline(now, input.windows.response_ms)?;
    let state = host.state_mut();
    ensure!(state.cases.get(&key).is_none(), RegistryError::CaseExists);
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
    logger.log(&RegistryEvent::CaseOpened { key })?;
    Ok(key)
}

#[receive(
    contract = "auditor_registry",
    name = "respondCase",
    parameter = "CaseCommitment",
    error = "RegistryError",
    mutable,
    enable_logger
)]
fn respond_case(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), RegistryError> {
    let respondent = sender(ctx)?;
    let CaseCommitment { key, digest } = parameter(ctx.parameter_cursor())?;
    ensure!(digest != [0; 32], RegistryError::InvalidCase);
    let mut case = host
        .state_mut()
        .cases
        .get_mut(&key)
        .ok_or(RegistryError::UnknownCase)?;
    ensure!(respondent == case.respondent, RegistryError::Unauthorized);
    ensure!(
        case.phase == CasePhase::Response && ctx.metadata().slot_time() < case.deadline,
        RegistryError::WrongPhase
    );
    ensure!(case.response.is_none(), RegistryError::AlreadyResponded);
    case.response = Some(digest);
    logger.log(&RegistryEvent::ResponseRecorded { key })?;
    Ok(())
}

#[receive(
    contract = "auditor_registry",
    name = "viewCase",
    parameter = "CaseKey",
    return_value = "Option<AuditCase>",
    error = "RegistryError"
)]
fn view_case(ctx: &ReceiveContext, host: &Host<State>) -> Result<Option<AuditCase>, RegistryError> {
    let key = parameter(ctx.parameter_cursor())?;
    let Some(stored) = host.state().cases.get(&key) else {
        return Ok(None);
    };
    let mut case = stored.clone();
    advance_elapsed(&mut case, ctx.metadata().slot_time())?;
    Ok(Some(case))
}
