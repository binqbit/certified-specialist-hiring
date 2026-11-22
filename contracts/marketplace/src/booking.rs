use super::*;
use auditor_interface::AuditWindows;

#[derive(Serialize, SchemaType, Clone, Debug)]
pub struct SubmitAuditableRequest {
    pub request: SubmitRequest,
    pub policy_document: Digest,
    pub windows: AuditWindows,
}

#[receive(
    contract = "marketplace",
    name = "setOffer",
    parameter = "SetOffer",
    error = "ContractError",
    mutable,
    enable_logger
)]
fn set_offer(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), ContractError> {
    let specialist = sender(ctx)?;
    let mut offer: SetOffer = parameter(ctx.parameter_cursor())?;
    offer.trusted_list = offer.trusted_list.canonical();
    ensure!(
        offer.revision
            > host
                .state()
                .offers
                .get(&specialist)
                .map_or(0, |old| old.revision),
        ContractError::InvalidOffer
    );
    if offer.enabled {
        auditors::require_list(host, &offer.trusted_list)?;
    }
    let _ = host.state_mut().offers.insert(specialist, offer);
    logger.log(&Event::OfferSet {
        specialist,
        revision: offer.revision,
        enabled: offer.enabled,
    })?;
    Ok(())
}

#[receive(
    contract = "marketplace",
    name = "submitRequest",
    parameter = "SubmitRequest",
    error = "ContractError",
    mutable,
    payable,
    enable_logger,
    crypto_primitives
)]
fn submit_request(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    amount: Amount,
    logger: &mut Logger,
    crypto: &CryptoPrimitives,
) -> Result<(), ContractError> {
    let request = parameter(ctx.parameter_cursor())?;
    fund_request(ctx, host, amount, logger, crypto, request)
}

#[receive(
    contract = "marketplace",
    name = "submitAuditableRequest",
    parameter = "SubmitAuditableRequest",
    error = "ContractError",
    mutable,
    payable,
    enable_logger,
    crypto_primitives
)]
fn submit_auditable_request(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    amount: Amount,
    logger: &mut Logger,
    crypto: &CryptoPrimitives,
) -> Result<(), ContractError> {
    let input: SubmitAuditableRequest = parameter(ctx.parameter_cursor())?;
    audit_cases::check_audit_policy(
        crypto,
        input.request.terms.policy_hash,
        &input.policy_document,
        &input.windows,
    )?;
    ensure!(
        input
            .windows
            .deadline_from(input.request.terms.deadline)
            .is_some(),
        ContractError::AuditPolicyMismatch
    );
    fund_request(ctx, host, amount, logger, crypto, input.request)
}

fn fund_request(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    amount: Amount,
    logger: &mut Logger,
    crypto: &CryptoPrimitives,
    request: SubmitRequest,
) -> Result<(), ContractError> {
    let buyer = sender(ctx)?;
    let SubmitRequest {
        id,
        salt,
        mut terms,
        panel,
    } = request;
    terms.specialist = canonical(terms.specialist);
    let mut identifier = Vec::from(&b"CSH:request:v1"[..]);
    identifier.extend_from_slice(&buyer.0);
    identifier.extend_from_slice(&salt);
    ensure!(
        id == crypto.hash_sha2_256(&identifier).0,
        ContractError::InvalidTerms
    );
    ensure!(
        host.state().requests.get(&id).is_none(),
        ContractError::RequestExists
    );
    let now = ctx.metadata().slot_time();
    ensure!(
        terms.specialist != buyer
            && terms.minutes > 0
            && terms.work_price > Amount::zero()
            && terms.agreement_hash != [0; 32]
            && terms.policy_hash != [0; 32]
            && now < terms.expires_at
            && terms.expires_at <= terms.deadline
            && terms.expires_at.timestamp_millis() - now.timestamp_millis() <= 48 * 3_600_000
            && terms
                .last_day
                .checked_sub(terms.first_day)
                .is_some_and(|span| span < capacity::MAX_WINDOW_DAYS),
        ContractError::InvalidTerms
    );
    let offer = host
        .state()
        .offers
        .get(&terms.specialist)
        .ok_or(ContractError::InvalidOffer)?;
    ensure!(
        offer.enabled && offer.revision == terms.offer_revision,
        ContractError::InvalidOffer
    );
    ensure!(
        amount
            == terms
                .work_price
                .checked_add(terms.buyer_deposit)
                .ok_or(ContractError::ArithmeticOverflow)?,
        ContractError::WrongAmount
    );
    ensure!(
        panel.list.canonical() == offer.trusted_list,
        ContractError::InvalidPanel
    );
    let qualification = host
        .state()
        .qualifications
        .get(&terms.qualification)
        .ok_or(ContractError::InvalidQualification)?;
    capacity::plan(host.state(), &terms, now, &[], |_| {})?;
    credential::check_policy_registry(host, &qualification)?;
    let panel = auditors::booking_quote(host, crypto, buyer, &terms, &panel)?;
    let encoded_terms = prefixed_message(b"CSH:terms:v3", &(buyer, &terms));
    let terms_digest = crypto.hash_sha2_256(&encoded_terms).0;
    let reserves = Reserves {
        work: terms.work_price,
        buyer: terms.buyer_deposit,
        specialist: Amount::zero(),
    };
    let request = Request {
        buyer,
        terms,
        terms_digest,
        status: RequestStatus::Pending,
        reserves,
        allocations: Vec::new(),
        panel,
    };
    let _ = host.state_mut().requests.insert(id, request);
    logger.log(&Event::RequestSubmitted {
        id,
        buyer,
        specialist: terms.specialist,
        terms_digest,
        work: reserves.work,
        buyer_deposit: reserves.buyer,
    })?;
    Ok(())
}

#[receive(
    contract = "marketplace",
    name = "confirmRequest",
    parameter = "ConfirmRequest",
    error = "ContractError",
    mutable,
    payable,
    enable_logger,
    crypto_primitives
)]
fn confirm_request(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    amount: Amount,
    logger: &mut Logger,
    crypto: &CryptoPrimitives,
) -> Result<(), ContractError> {
    let input: ConfirmRequest = parameter(ctx.parameter_cursor())?;
    let specialist = sender(ctx)?;
    let request = host
        .state()
        .requests
        .get(&input.id)
        .ok_or(ContractError::RequestNotFound)?;
    ensure!(
        request.status == RequestStatus::Pending,
        ContractError::NotPending
    );
    ensure!(
        request.terms.specialist == specialist,
        ContractError::Unauthorized
    );
    ensure!(
        request.terms_digest == input.terms_digest,
        ContractError::TermsMismatch
    );
    let now = ctx.metadata().slot_time();
    ensure!(
        now < request.terms.expires_at,
        ContractError::RequestExpired
    );
    ensure!(
        amount == request.terms.specialist_deposit,
        ContractError::WrongAmount
    );
    credential::verify(ctx, host, crypto, &input, request.terms.qualification)?;
    let mut allocations = Vec::new();
    capacity::plan(
        host.state(),
        &request.terms,
        now,
        &input.overtime,
        |allocation| allocations.push(allocation),
    )?;
    let state = host.state_mut();
    for allocation in allocations.iter().filter(|a| a.ordinary_minutes > 0) {
        let mut day = state
            .days
            .get_mut(&DayKey {
                specialist,
                day: allocation.day,
            })
            .ok_or(ContractError::InvalidCalendar)?;
        day.free_minutes -= allocation.ordinary_minutes;
        day.reserved_minutes = day
            .reserved_minutes
            .checked_add(u64::from(allocation.ordinary_minutes))
            .ok_or(ContractError::ArithmeticOverflow)?;
    }
    state.consumed_nonces.insert(input.attestation.nonce);
    let mut request = state
        .requests
        .get_mut(&input.id)
        .ok_or(ContractError::RequestNotFound)?;
    request.reserves.specialist = amount;
    request.allocations = allocations;
    request.status = RequestStatus::Confirmed;
    logger.log(&Event::RequestConfirmed {
        id: input.id,
        terms_digest: input.terms_digest,
        specialist_deposit: amount,
    })?;
    Ok(())
}

fn close_pending(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
    status: RequestStatus,
) -> Result<(), ContractError> {
    let id: Digest = parameter(ctx.parameter_cursor())?;
    let mut request = host
        .state_mut()
        .requests
        .get_mut(&id)
        .ok_or(ContractError::RequestNotFound)?;
    ensure!(
        request.status == RequestStatus::Pending,
        ContractError::NotPending
    );
    if status == RequestStatus::Withdrawn {
        ensure!(
            ctx.metadata().slot_time() < request.terms.expires_at,
            ContractError::RequestExpired
        );
        ensure!(sender(ctx)? == request.buyer, ContractError::Unauthorized);
    } else {
        ensure!(
            ctx.metadata().slot_time() >= request.terms.expires_at,
            ContractError::TooEarly
        );
    }
    let refunded = request
        .reserves
        .work
        .checked_add(request.reserves.buyer)
        .ok_or(ContractError::ArithmeticOverflow)?;
    let buyer = request.buyer;
    request.status = status;
    request.reserves.work = Amount::zero();
    request.reserves.buyer = Amount::zero();
    drop(request);
    host.invoke_transfer(&buyer, refunded)?;
    logger.log(&Event::RequestClosed {
        id,
        status,
        refunded,
    })?;
    Ok(())
}

#[receive(
    contract = "marketplace",
    name = "withdrawRequest",
    parameter = "Digest",
    error = "ContractError",
    mutable,
    enable_logger
)]
fn withdraw_request(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), ContractError> {
    close_pending(ctx, host, logger, RequestStatus::Withdrawn)
}
#[receive(
    contract = "marketplace",
    name = "expireRequest",
    parameter = "Digest",
    error = "ContractError",
    mutable,
    enable_logger
)]
fn expire_request(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), ContractError> {
    close_pending(ctx, host, logger, RequestStatus::Expired)
}

#[receive(
    contract = "marketplace",
    name = "viewRequest",
    parameter = "Digest",
    return_value = "Request",
    error = "ContractError"
)]
fn view_request(ctx: &ReceiveContext, host: &Host<State>) -> Result<Request, ContractError> {
    let id: Digest = parameter(ctx.parameter_cursor())?;
    host.state()
        .requests
        .get(&id)
        .map(|r| r.clone())
        .ok_or(ContractError::RequestNotFound)
}

#[receive(
    contract = "marketplace",
    name = "viewOffer",
    parameter = "AccountAddress",
    return_value = "Option<SetOffer>",
    error = "ContractError"
)]
fn view_offer(ctx: &ReceiveContext, host: &Host<State>) -> Result<Option<SetOffer>, ContractError> {
    let account = canonical(parameter(ctx.parameter_cursor())?);
    Ok(host.state().offers.get(&account).map(|offer| *offer))
}
