use super::*;

fn decide(
    case: &mut AuditCase,
    key: CaseKey,
    decision: BinaryDecision,
    source: VerdictSource,
    logger: &mut Logger,
) -> Result<(), AuditError> {
    let verdict = AuditVerdict {
        key,
        subject: case.subject,
        question: case.question,
        decision,
        source,
    };
    case.settlement_offer = None;
    case.phase = CasePhase::Decided(verdict);
    logger.log(&AuditEvent::VerdictIssued { verdict })?;
    Ok(())
}

#[receive(
    contract = "auditor_registry",
    name = "submitReview",
    parameter = "SubmitReview",
    error = "AuditError",
    mutable,
    enable_logger
)]
fn submit_review(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), AuditError> {
    let auditor = sender(ctx)?;
    let SubmitReview {
        key,
        round,
        answer,
        report,
    } = parameter(ctx.parameter_cursor())?;
    ensure!(report != [0; 32], AuditError::InvalidCase);
    let state = host.state_mut();
    let mut case = state.cases.get_mut(&key).ok_or(AuditError::UnknownCase)?;
    let now = ctx.metadata().slot_time();
    advance_elapsed(&mut case, now)?;
    ensure!(
        case.phase == CasePhase::Panel(round),
        AuditError::WrongPhase
    );
    ensure!(
        case.panel.members.contains(&auditor),
        AuditError::Unauthorized
    );
    let review = ReviewKey {
        key,
        round,
        auditor,
    };
    let vacant = state
        .reviews
        .entry(review)
        .vacant_or(AuditError::DuplicateReview)?;
    vacant.insert(ReviewRecord { answer, report });
    logger.log(&AuditEvent::ReviewSubmitted { review })?;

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
    error = "AuditError",
    mutable,
    enable_logger
)]
fn submit_fallback(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), AuditError> {
    let account = sender(ctx)?;
    let SubmitFallback {
        key,
        decision,
        report,
    } = parameter(ctx.parameter_cursor())?;
    ensure!(report != [0; 32], AuditError::InvalidCase);
    let replacement = host.state().replacements.get(&key).and_then(|v| v.active);
    let mut case = host
        .state_mut()
        .cases
        .get_mut(&key)
        .ok_or(AuditError::UnknownCase)?;
    advance_elapsed(&mut case, ctx.metadata().slot_time())?;
    ensure!(case.phase == CasePhase::Fallback, AuditError::WrongPhase);
    ensure!(
        replacement.map_or(case.panel.fallback, |r| r.auditor.account) == account,
        AuditError::Unauthorized
    );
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
    error = "AuditError"
)]
fn view_verdict(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<AuditVerdict>, AuditError> {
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
    error = "AuditError"
)]
fn view_review(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<ReviewRecord>, AuditError> {
    let mut review: ReviewKey = parameter(ctx.parameter_cursor())?;
    review.auditor = canonical(review.auditor);
    Ok(host.state().reviews.get(&review).map(|record| *record))
}

/// One bounded lookup returns who actually supplied each paid service. The
/// consumer applies prices from its own booking-time quote.
#[receive(
    contract = "auditor_registry",
    name = "viewCaseActivity",
    parameter = "CaseKey",
    return_value = "CaseActivity",
    error = "AuditError"
)]
fn view_case_activity(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<CaseActivity, AuditError> {
    let key: CaseKey = parameter(ctx.parameter_cursor())?;
    activity(host.state(), key)
}

pub(super) fn activity(state: &State, key: CaseKey) -> Result<CaseActivity, AuditError> {
    let case = state.cases.get(&key).ok_or(AuditError::UnknownCase)?;
    let members = case
        .panel
        .members
        .iter()
        .map(|&account| {
            let reported = |round| {
                state
                    .reviews
                    .get(&ReviewKey {
                        key,
                        round,
                        auditor: account,
                    })
                    .is_some()
            };
            ReviewerActivity {
                account,
                first: reported(ReviewRound::First),
                repeat: reported(ReviewRound::Repeat),
            }
        })
        .collect();
    let replacement = state.replacements.get(&key).and_then(|s| s.active);
    let submitted = case.fallback_report.is_some();
    Ok(CaseActivity {
        members,
        fallback: submitted && replacement.is_none(),
        paid_replacement: replacement.filter(|_| submitted),
    })
}
