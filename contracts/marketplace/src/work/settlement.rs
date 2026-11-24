use super::accounting::{close, sub, Distribution, FeePayer};
use super::*;
use auditor_interface::{
    AuditCase, AuditPanel, BinaryDecision, CaseCommitment, CasePhase, GovernedCase, OpenCase,
};

pub fn financial_question_message(
    network: &Digest,
    market: ContractAddress,
    claimant: AccountAddress,
    input: &OpenWorkDispute,
) -> Vec<u8> {
    prefixed_message(
        b"CSH:financial-question:v1",
        &(network, market, claimant, input),
    )
}

pub fn settlement_message(
    network: &Digest,
    market: ContractAddress,
    agreement: &WorkSettlement,
) -> Vec<u8> {
    prefixed_message(b"CSH:work-settlement:v1", &(network, market, agreement))
}

fn acceptance_hash(
    crypto: &CryptoPrimitives,
    network: &Digest,
    market: ContractAddress,
    reference: &DeliveryRef,
) -> Digest {
    crypto
        .hash_sha2_256(&prefixed_message(
            b"CSH:late-acceptance:v1",
            &(network, market, reference),
        ))
        .0
}

#[receive(
    contract = "marketplace",
    name = "openWorkDispute",
    parameter = "OpenWorkDispute",
    return_value = "CaseKey",
    error = "ContractError",
    mutable,
    enable_logger,
    crypto_primitives
)]
fn open_dispute(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
    crypto: &CryptoPrimitives,
) -> Result<CaseKey, ContractError> {
    let input: OpenWorkDispute = parameter(ctx.parameter_cursor())?;
    let req = confirmed(host.state(), &input.id)?;
    let claimant = sender(ctx)?;
    let respondent = if claimant == req.buyer {
        req.terms.specialist
    } else {
        ensure!(
            claimant == req.terms.specialist,
            ContractError::Unauthorized
        );
        req.buyer
    };
    let mut work = current(host.state(), &input.id, &input.agreement)?;
    ensure!(
        !matches!(work.phase, WorkPhase::Closed | WorkPhase::Disputed),
        ContractError::WrongWorkPhase
    );
    let respondent_deposit = if respondent == req.buyer {
        req.reserves.buyer
    } else {
        req.reserves.specialist
    };
    ensure!(
        input.clause != [0; 32]
            && input.evidence != [0; 32]
            && input.delivery == work.latest_delivery.map(|d| d.content)
            && input.compensation <= sub(respondent_deposit, req.panel.arbitration_budget)?,
        ContractError::InvalidResolution
    );
    let network = host.state().config.network;
    let question = crypto
        .hash_sha2_256(&financial_question_message(
            &network,
            ctx.self_address(),
            claimant,
            &input,
        ))
        .0;
    let case = OpenCase {
        id: crypto
            .hash_sha2_256(&audit_case_message(&input.id, &question))
            .0,
        subject: work.agreement,
        question,
        evidence: input.evidence,
        claimant,
        respondent,
        panel: AuditPanel {
            members: req.panel.members.iter().map(|m| m.account).collect(),
            threshold: req.panel.threshold,
            fallback: req.panel.fallback.account,
        },
        windows: work.windows,
    };
    let expected = CaseKey {
        consumer: ctx.self_address(),
        id: case.id,
    };
    let resolution = match input.ground {
        DisputeGround::Silence => {
            ensure!(
                claimant == req.terms.specialist
                    && work.phase == WorkPhase::Review
                    && work.latest_delivery.is_some_and(|d| d
                        .review_ends
                        .is_some_and(|t| ctx.metadata().slot_time() >= t)),
                ContractError::WrongWorkPhase
            );
            let reference = DeliveryRef {
                id: input.id,
                agreement: input.agreement,
                content: input.delivery.ok_or(ContractError::InvalidDelivery)?,
            };
            let resolution = acceptance_hash(crypto, &network, ctx.self_address(), &reference);
            Some(resolution)
        }
        DisputeGround::Performance => None,
    };
    let key: CaseKey =
        auditors::registry_call(host, "openGovernedCase", &GovernedCase { case, resolution })?;
    let _ = host.state_mut().economic_cases.insert(key.id, input.id);
    ensure!(key == expected, ContractError::AuditCaseRejected);
    work.phase = WorkPhase::Disputed;
    work.pending_invoice = None;
    work.dispute = Some(WorkDispute {
        key,
        clause: input.clause,
        claimant,
        question,
        ground: input.ground,
        delivery: input.delivery,
        compensation: input.compensation,
    });
    store(host.state_mut(), input.id, work, logger)?;
    Ok(key)
}

#[receive(
    contract = "marketplace",
    name = "acceptDelivery",
    parameter = "DeliveryRef",
    error = "ContractError",
    mutable,
    enable_logger,
    crypto_primitives
)]
fn accept_delivery(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
    crypto: &CryptoPrimitives,
) -> Result<(), ContractError> {
    let reference: DeliveryRef = parameter(ctx.parameter_cursor())?;
    let req = confirmed(host.state(), &reference.id)?;
    ensure!(sender(ctx)? == req.buyer, ContractError::Unauthorized);
    let work = current(host.state(), &reference.id, &reference.agreement)?;
    ensure!(
        work.latest_delivery
            .is_some_and(|d| d.content == reference.content && d.granted_at.is_some()),
        ContractError::InvalidDelivery
    );
    let (outcome, fees, closure) = match work.phase {
        WorkPhase::Review => (WorkOutcome::Accepted, FeePayer::Equal, None),
        WorkPhase::Disputed => {
            let dispute = work.dispute.ok_or(ContractError::InvalidResolution)?;
            ensure!(
                dispute.ground == DisputeGround::Silence
                    && dispute.delivery == Some(reference.content),
                ContractError::WrongWorkPhase
            );
            let digest = acceptance_hash(
                crypto,
                &host.state().config.network,
                ctx.self_address(),
                &reference,
            );
            (
                WorkOutcome::LateAcceptance,
                FeePayer::Equal,
                Some(CaseCommitment {
                    key: dispute.key,
                    digest,
                }),
            )
        }
        _ => return Err(ContractError::WrongWorkPhase),
    };
    close(
        host,
        reference.id,
        work,
        &req,
        Distribution::accepted(req.reserves.work, fees),
        outcome,
        logger,
    )?;
    // The consumer and audit transition are atomic. A verdict that finalized
    // first rejects this closure and rolls back the allocation, including fees.
    if let Some(statement) = closure {
        auditors::registry_call::<_, ()>(host, "settleConditional", &statement)?;
    }
    Ok(())
}

pub(super) fn disputed(
    state: &State,
    id: &Digest,
) -> Result<(WorkRecord, WorkDispute), ContractError> {
    let work = state
        .work
        .get(id)
        .ok_or(ContractError::WorkNotEnabled)?
        .clone();
    ensure!(
        work.phase == WorkPhase::Disputed,
        ContractError::WrongWorkPhase
    );
    let dispute = work.dispute.ok_or(ContractError::InvalidResolution)?;
    Ok((work, dispute))
}

#[receive(
    contract = "marketplace",
    name = "applyVerdict",
    parameter = "Digest",
    error = "ContractError",
    mutable,
    enable_logger
)]
fn apply_verdict(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), ContractError> {
    let id: Digest = parameter(ctx.parameter_cursor())?;
    let req = confirmed(host.state(), &id)?;
    let (work, dispute) = disputed(host.state(), &id)?;
    let case: Option<AuditCase> = auditors::registry_view(host, "viewCase", &dispute.key)?;
    let case = case.ok_or(ContractError::InvalidResolution)?;
    let CasePhase::Decided(verdict) = case.phase else {
        return Err(ContractError::InvalidResolution);
    };
    ensure!(
        verdict.key == dispute.key
            && verdict.subject == work.agreement
            && verdict.question == dispute.question
            && case.claimant == dispute.claimant,
        ContractError::InvalidResolution
    );
    let upheld = verdict.decision == BinaryDecision::Yes;
    let buyer_wins = if upheld {
        case.claimant == req.buyer
    } else {
        case.respondent == req.buyer
    };
    let mut dist = Distribution::accepted(
        if buyer_wins {
            Amount::zero()
        } else {
            req.reserves.work
        },
        if buyer_wins {
            FeePayer::Specialist
        } else {
            FeePayer::Buyer
        },
    );
    if upheld {
        if buyer_wins {
            dist.specialist_compensation_paid = dispute.compensation;
        } else {
            dist.buyer_compensation_paid = dispute.compensation;
        }
    }
    close(
        host,
        id,
        work,
        &req,
        dist,
        WorkOutcome::Verdict(verdict.decision),
        logger,
    )
}

#[receive(
    contract = "marketplace",
    name = "applySettlement",
    parameter = "WorkSettlement",
    error = "ContractError",
    mutable,
    enable_logger,
    crypto_primitives
)]
fn apply_settlement(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
    crypto: &CryptoPrimitives,
) -> Result<(), ContractError> {
    let input: WorkSettlement = parameter(ctx.parameter_cursor())?;
    let req = confirmed(host.state(), &input.id)?;
    let (work, dispute) = disputed(host.state(), &input.id)?;
    ensure!(
        input.case == dispute.key && input.agreement == work.agreement,
        ContractError::InvalidResolution
    );
    let digest = crypto
        .hash_sha2_256(&settlement_message(
            &host.state().config.network,
            ctx.self_address(),
            &input,
        ))
        .0;
    let case: Option<AuditCase> = auditors::registry_view(host, "viewCase", &dispute.key)?;
    ensure!(
        case.is_some_and(|c| c.subject == work.agreement
            && c.question == dispute.question
            && c.phase == CasePhase::Settled(digest)),
        ContractError::InvalidResolution
    );
    let dist = Distribution {
        specialist_work: input.specialist_work,
        fees: FeePayer::Equal,
        buyer_compensation_paid: input.buyer_compensation_paid,
        specialist_compensation_paid: input.specialist_compensation_paid,
    };
    close(
        host,
        input.id,
        work,
        &req,
        dist,
        WorkOutcome::Settlement(digest),
        logger,
    )
}

/// Only the marketplace can attest a financial settlement consent to its audit case. Both transactions validate the same payable preimage.
#[receive(
    contract = "marketplace",
    name = "agreeWorkSettlement",
    parameter = "WorkSettlement",
    error = "ContractError",
    mutable,
    crypto_primitives
)]
fn agree_work_settlement(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    crypto: &CryptoPrimitives,
) -> Result<(), ContractError> {
    let input: WorkSettlement = parameter(ctx.parameter_cursor())?;
    let req = confirmed(host.state(), &input.id)?;
    let (work, case) = disputed(host.state(), &input.id)?;
    let party = sender(ctx)?;
    ensure!(
        party == req.buyer || party == req.terms.specialist,
        ContractError::Unauthorized
    );
    ensure!(
        input.agreement == work.agreement
            && case.key == input.case
            && input.specialist_work <= req.reserves.work
            && input.buyer_compensation_paid
                <= sub(req.reserves.buyer, req.panel.arbitration_budget)?
            && input.specialist_compensation_paid
                <= sub(req.reserves.specialist, req.panel.arbitration_budget)?,
        ContractError::InvalidResolution
    );
    let digest = crypto
        .hash_sha2_256(&settlement_message(
            &host.state().config.network,
            ctx.self_address(),
            &input,
        ))
        .0;
    auditors::registry_call(
        host,
        "agreeConsumerSettlement",
        &auditor_interface::ConsumerSettlement {
            commitment: CaseCommitment {
                key: case.key,
                digest,
            },
            party,
        },
    )
}
