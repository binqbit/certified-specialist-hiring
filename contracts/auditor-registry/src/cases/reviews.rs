use super::*;

fn decide(
    case: &mut AuditCase,
    key: CaseKey,
    decision: BinaryDecision,
    source: VerdictSource,
    logger: &mut Logger,
) -> Result<(), RegistryError> {
    let verdict = AuditVerdict {
        key,
        subject: case.subject,
        question: case.question,
        decision,
        source,
    };
    case.settlement_offer = None;
    case.phase = CasePhase::Decided(verdict);
    logger.log(&RegistryEvent::VerdictIssued { verdict })?;
    Ok(())
}

#[receive(
    contract = "auditor_registry",
    name = "submitReview",
    parameter = "SubmitReview",
    error = "RegistryError",
    mutable,
    enable_logger
)]
fn submit_review(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), RegistryError> {
    let auditor = sender(ctx)?;
    let SubmitReview {
        key,
        round,
        answer,
        report,
    } = parameter(ctx.parameter_cursor())?;
    ensure!(report != [0; 32], RegistryError::InvalidCase);
    let state = host.state_mut();
    let mut case = state
        .cases
        .get_mut(&key)
        .ok_or(RegistryError::UnknownCase)?;
    let now = ctx.metadata().slot_time();
    advance_elapsed(&mut case, now)?;
    ensure!(
        case.phase == CasePhase::Panel(round),
        RegistryError::WrongPhase
    );
    ensure!(
        case.panel.members.contains(&auditor),
        RegistryError::Unauthorized
    );
    let review = ReviewKey {
        key,
        round,
        auditor,
    };
    let vacant = state
        .reviews
        .entry(review)
        .vacant_or(RegistryError::DuplicateReview)?;
    vacant.insert(ReviewRecord { answer, report });
    logger.log(&RegistryEvent::ReviewSubmitted { review })?;

    let threshold = case.panel.threshold;
    let count = case.panel.members.len();
    let tally = match round {
        ReviewRound::First => &mut case.first,
        ReviewRound::Repeat => &mut case.repeat,
    };
    match answer {
        AuditAnswer::Yes => tally.yes += 1,
        AuditAnswer::No => tally.no += 1,
        AuditAnswer::Insufficient => tally.insufficient += 1,
    }
    if tally.yes == threshold {
        decide(
            &mut case,
            key,
            BinaryDecision::Yes,
            VerdictSource::Panel(round),
            logger,
        )?;
    } else if tally.no == threshold {
        decide(
            &mut case,
            key,
            BinaryDecision::No,
            VerdictSource::Panel(round),
            logger,
        )?;
    } else if usize::from(tally.yes + tally.no + tally.insufficient) == count {
        advance(&mut case, now)?;
    }
    Ok(())
}

#[receive(
    contract = "auditor_registry",
    name = "submitFallback",
    parameter = "SubmitFallback",
    error = "RegistryError",
    mutable,
    enable_logger
)]
fn submit_fallback(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), RegistryError> {
    let account = sender(ctx)?;
    let SubmitFallback {
        key,
        decision,
        report,
    } = parameter(ctx.parameter_cursor())?;
    ensure!(report != [0; 32], RegistryError::InvalidCase);
    let mut case = host
        .state_mut()
        .cases
        .get_mut(&key)
        .ok_or(RegistryError::UnknownCase)?;
    advance_elapsed(&mut case, ctx.metadata().slot_time())?;
    ensure!(case.phase == CasePhase::Fallback, RegistryError::WrongPhase);
    ensure!(case.panel.fallback == account, RegistryError::Unauthorized);
    case.fallback_report = Some(report);
    decide(
        &mut case,
        key,
        decision,
        VerdictSource::Fallback(account),
        logger,
    )
}

#[receive(
    contract = "auditor_registry",
    name = "viewVerdict",
    parameter = "CaseKey",
    return_value = "Option<AuditVerdict>",
    error = "RegistryError"
)]
fn view_verdict(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<AuditVerdict>, RegistryError> {
    let key = parameter(ctx.parameter_cursor())?;
    Ok(host
        .state()
        .cases
        .get(&key)
        .and_then(|case| match case.phase {
            CasePhase::Decided(verdict) => Some(verdict),
            _ => None,
        }))
}

#[receive(
    contract = "auditor_registry",
    name = "viewReview",
    parameter = "ReviewKey",
    return_value = "Option<ReviewRecord>",
    error = "RegistryError"
)]
fn view_review(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<ReviewRecord>, RegistryError> {
    let mut review: ReviewKey = parameter(ctx.parameter_cursor())?;
    review.auditor = canonical(review.auditor);
    Ok(host.state().reviews.get(&review).map(|record| *record))
}
