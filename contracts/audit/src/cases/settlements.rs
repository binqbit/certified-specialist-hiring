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
    let CaseCommitment { key, digest } = parameter(ctx.parameter_cursor())?;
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
