use super::*;

/// The specialist's account-signed submitDelivery transaction records its half
/// of the statement. The independent access service signs these exact bytes.
pub fn access_receipt_message(
    network: &Digest,
    market: ContractAddress,
    delivery: &DeliveryRef,
    buyer: AccountAddress,
    specialist: AccountAddress,
    granted_at: Timestamp,
) -> Vec<u8> {
    prefixed_message(
        b"CSH:delivery-access:v1",
        &(network, market, delivery, (buyer, specialist, granted_at)),
    )
}

#[receive(
    contract = "marketplace",
    name = "submitDelivery",
    parameter = "SubmitDelivery",
    error = "ContractError",
    mutable,
    enable_logger
)]
fn submit_delivery(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), ContractError> {
    let input: SubmitDelivery = parameter(ctx.parameter_cursor())?;
    let request = confirmed(host.state(), &input.id)?;
    ensure!(
        sender(ctx)? == request.terms.specialist,
        ContractError::Unauthorized
    );
    let mut work = current(host.state(), &input.id, &input.expected_agreement)?;
    ensure!(
        matches!(
            work.phase,
            WorkPhase::Working | WorkPhase::CorrectionRequested
        ),
        ContractError::WrongWorkPhase
    );
    let key = DeliveryKey {
        id: input.id,
        content: input.content,
    };
    ensure!(
        input.previous_delivery == work.latest_delivery.map(|d| d.content)
            && input.content != [0; 32]
            && host.state().deliveries.get(&key).is_none(),
        ContractError::InvalidDelivery
    );
    let delivery = Delivery {
        content: input.content,
        submitted_at: ctx.metadata().slot_time(),
        granted_at: None,
        review_ends: None,
    };
    let _ = host.state_mut().deliveries.insert(
        key,
        VersionedDelivery {
            agreement: work.agreement,
            previous: input.previous_delivery,
            delivery,
            correction: None,
        },
    );
    work.latest_delivery = Some(delivery);
    work.pending_invoice = None;
    work.phase = WorkPhase::AwaitingAccess;
    store(host.state_mut(), input.id, work, logger)
}

#[receive(
    contract = "marketplace",
    name = "attestAccess",
    parameter = "AccessReceipt",
    error = "ContractError",
    mutable,
    enable_logger,
    crypto_primitives
)]
fn attest_access(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
    crypto: &CryptoPrimitives,
) -> Result<(), ContractError> {
    let input: AccessReceipt = parameter(ctx.parameter_cursor())?;
    let request = confirmed(host.state(), &input.id)?;
    let mut work = current(host.state(), &input.id, &input.agreement)?;
    ensure!(
        work.phase == WorkPhase::AwaitingAccess,
        ContractError::WrongWorkPhase
    );
    let delivery = work
        .latest_delivery
        .as_mut()
        .ok_or(ContractError::InvalidDelivery)?;
    let now = ctx.metadata().slot_time();
    ensure!(
        delivery.content == input.content
            && delivery.submitted_at <= input.granted_at
            && input.granted_at <= now,
        ContractError::InvalidAccessReceipt
    );
    let reference = DeliveryRef {
        id: input.id,
        agreement: input.agreement,
        content: input.content,
    };
    let message = access_receipt_message(
        &host.state().config.network,
        ctx.self_address(),
        &reference,
        request.buyer,
        request.terms.specialist,
        input.granted_at,
    );
    ensure!(
        crypto.verify_ed25519_signature(work.policy.delivery_key, input.signature, &message),
        ContractError::InvalidAccessReceipt
    );
    delivery.granted_at = Some(input.granted_at);
    delivery.review_ends = Some(
        now.checked_add(Duration::from_millis(work.policy.review_ms))
            .ok_or(ContractError::ArithmeticOverflow)?,
    );
    host.state_mut()
        .deliveries
        .get_mut(&DeliveryKey {
            id: input.id,
            content: input.content,
        })
        .ok_or(ContractError::InvalidDelivery)?
        .delivery = *delivery;
    work.phase = WorkPhase::Review;
    store(host.state_mut(), input.id, work, logger)
}

#[receive(
    contract = "marketplace",
    name = "requestCorrection",
    parameter = "RequestCorrection",
    error = "ContractError",
    mutable,
    enable_logger
)]
fn request_correction(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), ContractError> {
    let input: RequestCorrection = parameter(ctx.parameter_cursor())?;
    let reference = input.delivery;
    let request = confirmed(host.state(), &reference.id)?;
    ensure!(sender(ctx)? == request.buyer, ContractError::Unauthorized);
    let mut work = current(host.state(), &reference.id, &reference.agreement)?;
    ensure!(
        work.phase == WorkPhase::Review,
        ContractError::WrongWorkPhase
    );
    ensure!(
        work.latest_delivery
            .is_some_and(|d| d.content == reference.content
                && d.review_ends
                    .is_some_and(|t| ctx.metadata().slot_time() < t))
            && work.corrections < work.policy.max_corrections
            && input.reason != [0; 32],
        ContractError::InvalidDelivery
    );
    work.corrections += 1;
    work.correction_reason = Some(input.reason);
    host.state_mut()
        .deliveries
        .get_mut(&DeliveryKey {
            id: reference.id,
            content: reference.content,
        })
        .ok_or(ContractError::InvalidDelivery)?
        .correction = Some(input.reason);
    work.phase = WorkPhase::CorrectionRequested;
    store(host.state_mut(), reference.id, work, logger)
}

#[receive(
    contract = "marketplace",
    name = "viewDelivery",
    parameter = "DeliveryKey",
    return_value = "Option<VersionedDelivery>",
    error = "ContractError"
)]
fn view_delivery(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<VersionedDelivery>, ContractError> {
    let key = parameter(ctx.parameter_cursor())?;
    Ok(host.state().deliveries.get(&key).map(|record| *record))
}
