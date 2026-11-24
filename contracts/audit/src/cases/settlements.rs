use super::*;

#[receive(
    contract = "auditor_registry",
    name = "agreeSettlement",
    parameter = "CaseCommitment",
    error = "AuditError",
    mutable,
    enable_logger
)]
fn agree_settlement(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), AuditError> {
    let party = sender(ctx)?;
    let commitment: CaseCommitment = parameter(ctx.parameter_cursor())?;
    ensure!(
        !host.state().governed.contains(&commitment.key),
        AuditError::Unauthorized
    );
    record_settlement(ctx, host, logger, commitment, party)
}

#[receive(
    contract = "auditor_registry",
    name = "agreeConsumerSettlement",
    parameter = "ConsumerSettlement",
    error = "AuditError",
    mutable,
    enable_logger
)]
fn consumer_settlement(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), AuditError> {
    let ConsumerSettlement { commitment, party } = parameter(ctx.parameter_cursor())?;
    ensure!(
        ctx.sender() == Address::Contract(commitment.key.consumer)
            && host.state().governed.contains(&commitment.key),
        AuditError::Unauthorized
    );
    record_settlement(ctx, host, logger, commitment, canonical(party))
}

fn record_settlement(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
    commitment: CaseCommitment,
    party: AccountAddress,
) -> Result<(), AuditError> {
    let CaseCommitment { key, digest } = commitment;
    ensure!(digest != [0; 32], AuditError::InvalidCase);
    let mut case = host
        .state_mut()
        .cases
        .get_mut(&key)
        .ok_or(AuditError::UnknownCase)?;
    ensure!(
        party == case.claimant || party == case.respondent,
        AuditError::Unauthorized
    );
    advance_elapsed(&mut case, ctx.metadata().slot_time())?;
    ensure!(
        !matches!(case.phase, CasePhase::Decided(_) | CasePhase::Settled(_)),
        AuditError::WrongPhase
    );
    if case
        .settlement_offer
        .is_some_and(|offer| offer.proposer != party && offer.digest == digest)
    {
        case.phase = CasePhase::Settled(digest);
        case.settlement_offer = None;
        logger.log(&AuditEvent::CaseSettled { key, digest })?;
    } else {
        let offer = SettlementOffer {
            proposer: party,
            digest,
        };
        case.settlement_offer = Some(offer);
        logger.log(&AuditEvent::SettlementProposed { key, offer })?;
    }
    Ok(())
}

#[receive(
    contract = "auditor_registry",
    name = "withdrawSettlement",
    parameter = "CaseKey",
    error = "AuditError",
    mutable,
    enable_logger
)]
fn withdraw_settlement(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), AuditError> {
    let party = sender(ctx)?;
    let key: CaseKey = parameter(ctx.parameter_cursor())?;
    let mut case = host
        .state_mut()
        .cases
        .get_mut(&key)
        .ok_or(AuditError::UnknownCase)?;
    ensure!(
        case.settlement_offer
            .is_some_and(|offer| offer.proposer == party),
        AuditError::Unauthorized
    );
    case.settlement_offer = None;
    logger.log(&AuditEvent::SettlementWithdrawn { key })?;
    Ok(())
}

#[receive(
    contract = "auditor_registry",
    name = "settleConditional",
    parameter = "CaseCommitment",
    error = "AuditError",
    mutable,
    enable_logger
)]
fn settle_conditional(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), AuditError> {
    let CaseCommitment { key, digest } = parameter(ctx.parameter_cursor())?;
    ensure!(
        ctx.sender() == Address::Contract(key.consumer),
        AuditError::Unauthorized
    );
    ensure!(
        host.state()
            .conditional_resolution
            .get(&key)
            .is_some_and(|expected| *expected == digest),
        AuditError::InvalidCase
    );
    let mut case = host
        .state_mut()
        .cases
        .get_mut(&key)
        .ok_or(AuditError::UnknownCase)?;
    advance_elapsed(&mut case, ctx.metadata().slot_time())?;
    ensure!(
        !matches!(case.phase, CasePhase::Decided(_) | CasePhase::Settled(_)),
        AuditError::WrongPhase
    );
    case.phase = CasePhase::Settled(digest);
    case.settlement_offer = None;
    logger.log(&AuditEvent::CaseSettled { key, digest })?;
    Ok(())
}
