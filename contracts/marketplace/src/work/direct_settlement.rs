use super::accounting::{close, sub, Distribution, FeePayer};
use super::*;

#[receive(
    contract = "marketplace",
    name = "proposeDirectSettlement",
    parameter = "DirectSettlement",
    return_value = "Digest",
    error = "ContractError",
    mutable,
    enable_logger,
    crypto_primitives
)]
fn propose(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
    crypto: &CryptoPrimitives,
) -> Result<Digest, ContractError> {
    let input: DirectSettlement = parameter(ctx.parameter_cursor())?;
    let req = confirmed(host.state(), &input.id)?;
    let owner = sender(ctx)?;
    ensure!(
        owner == req.buyer || owner == req.terms.specialist,
        ContractError::Unauthorized
    );
    let mut work = current(host.state(), &input.id, &input.agreement)?;
    ensure!(
        !matches!(work.phase, WorkPhase::Closed | WorkPhase::Disputed),
        ContractError::WrongWorkPhase
    );
    ensure!(
        input.expected_sequence == work.settlement_sequence
            && input.specialist_work <= req.reserves.work
            && input.buyer_compensation_paid
                <= sub(req.reserves.buyer, req.panel.arbitration_budget)?
            && input.specialist_compensation_paid
                <= sub(req.reserves.specialist, req.panel.arbitration_budget)?,
        ContractError::InvalidResolution
    );
    let hash = crypto
        .hash_sha2_256(&prefixed_message(
            b"CSH:direct-settlement:v1",
            &(
                &host.state().config.network,
                ctx.self_address(),
                owner,
                &input,
            ),
        ))
        .0;
    work.settlement_sequence = work
        .settlement_sequence
        .checked_add(1)
        .ok_or(ContractError::ArithmeticOverflow)?;
    work.direct_settlement = Some(SettlementProposal {
        terms: input,
        digest: hash,
        proposer: owner,
    });
    logger.log(&Event::DirectSettlementOffered {
        id: input.id,
        sequence: work.settlement_sequence,
    })?;
    let _ = host.state_mut().work.insert(input.id, work);
    Ok(hash)
}

#[receive(
    contract = "marketplace",
    name = "withdrawDirectSettlement",
    parameter = "SettlementRef",
    error = "ContractError",
    mutable,
    enable_logger
)]
fn withdraw(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), ContractError> {
    let input: SettlementRef = parameter(ctx.parameter_cursor())?;
    let work = current(host.state(), &input.id, &input.agreement)?;
    let offer = work
        .direct_settlement
        .ok_or(ContractError::InvalidResolution)?;
    ensure!(
        offer.digest == input.digest,
        ContractError::InvalidResolution
    );
    ensure!(sender(ctx)? == offer.proposer, ContractError::Unauthorized);
    store(host.state_mut(), input.id, work, logger)
}

#[receive(
    contract = "marketplace",
    name = "acceptDirectSettlement",
    parameter = "SettlementRef",
    error = "ContractError",
    mutable,
    enable_logger
)]
fn accept(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), ContractError> {
    let input: SettlementRef = parameter(ctx.parameter_cursor())?;
    let req = confirmed(host.state(), &input.id)?;
    let owner = sender(ctx)?;
    let work = current(host.state(), &input.id, &input.agreement)?;
    let offer = work
        .direct_settlement
        .ok_or(ContractError::InvalidResolution)?;
    ensure!(
        offer.digest == input.digest,
        ContractError::InvalidResolution
    );
    ensure!(
        owner != offer.proposer && (owner == req.buyer || owner == req.terms.specialist),
        ContractError::Unauthorized
    );
    let dist = Distribution {
        specialist_work: offer.terms.specialist_work,
        fees: FeePayer::Equal,
        buyer_compensation_paid: offer.terms.buyer_compensation_paid,
        specialist_compensation_paid: offer.terms.specialist_compensation_paid,
    };
    close(
        host,
        input.id,
        work,
        &req,
        dist,
        WorkOutcome::Settlement(offer.digest),
        logger,
    )
}
