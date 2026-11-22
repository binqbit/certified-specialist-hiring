use super::*;

#[receive(
    contract = "auditor_registry",
    name = "agreeSettlement",
    parameter = "CaseCommitment",
    error = "RegistryError",
    mutable,
    enable_logger
)]
fn agree_settlement(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), RegistryError> {
    let party = sender(ctx)?;
    let CaseCommitment { key, digest } = parameter(ctx.parameter_cursor())?;
    ensure!(digest != [0; 32], RegistryError::InvalidCase);
    let mut case = host
        .state_mut()
        .cases
        .get_mut(&key)
        .ok_or(RegistryError::UnknownCase)?;
    ensure!(
        party == case.claimant || party == case.respondent,
        RegistryError::Unauthorized
    );
    advance_elapsed(&mut case, ctx.metadata().slot_time())?;
    ensure!(
        !matches!(case.phase, CasePhase::Decided(_) | CasePhase::Settled(_)),
        RegistryError::WrongPhase
    );
    if case
        .settlement_offer
        .is_some_and(|offer| offer.proposer != party && offer.digest == digest)
    {
        case.phase = CasePhase::Settled(digest);
        case.settlement_offer = None;
        logger.log(&RegistryEvent::CaseSettled { key, digest })?;
    } else {
        let offer = SettlementOffer {
            proposer: party,
            digest,
        };
        case.settlement_offer = Some(offer);
        logger.log(&RegistryEvent::SettlementProposed { key, offer })?;
    }
    Ok(())
}

#[receive(
    contract = "auditor_registry",
    name = "withdrawSettlement",
    parameter = "CaseKey",
    error = "RegistryError",
    mutable,
    enable_logger
)]
fn withdraw_settlement(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), RegistryError> {
    let party = sender(ctx)?;
    let key: CaseKey = parameter(ctx.parameter_cursor())?;
    let mut case = host
        .state_mut()
        .cases
        .get_mut(&key)
        .ok_or(RegistryError::UnknownCase)?;
    ensure!(
        case.settlement_offer
            .is_some_and(|offer| offer.proposer == party),
        RegistryError::Unauthorized
    );
    case.settlement_offer = None;
    logger.log(&RegistryEvent::SettlementWithdrawn { key })?;
    Ok(())
}
