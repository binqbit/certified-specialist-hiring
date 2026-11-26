use super::*;

pub fn invoice_message(
    network: &Digest,
    market: ContractAddress,
    invoice: &ChangeInvoice,
) -> Vec<u8> {
    prefixed_message(b"CSH:change-invoice:v1", &(network, market, invoice))
}

#[receive(
    contract = "marketplace",
    name = "proposeChange",
    parameter = "ChangeInvoice",
    return_value = "Digest",
    error = "ContractError",
    mutable,
    enable_logger,
    crypto_primitives
)]
fn propose_change(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
    crypto: &CryptoPrimitives,
) -> Result<Digest, ContractError> {
    let input: ChangeInvoice = parameter(ctx.parameter_cursor())?;
    let request = confirmed(host.state(), &input.id)?;
    ensure!(
        sender(ctx)? == request.terms.specialist,
        ContractError::Unauthorized
    );
    let mut work = current(host.state(), &input.id, &input.agreement)?;
    ensure!(
        matches!(
            work.phase,
            WorkPhase::Working | WorkPhase::CorrectionRequested
        ),
        ContractError::WrongWorkPhase
    );
    ensure!(
        input.document != [0; 32]
            && input.expected_sequence == work.invoice_sequence
            && input.remaining_minutes <= work.minutes - work.completed_minutes
            && input.deadline > ctx.metadata().slot_time()
            && input
                .deadline
                .checked_add(Duration::from_millis(work.policy.review_ms))
                .and_then(|t| work.windows.deadline_from(t))
                .is_some()
            && input
                .last_day
                .checked_sub(input.first_day)
                .is_some_and(|n| n < capacity::MAX_WINDOW_DAYS)
            && input.overtime.len() <= (input.last_day - input.first_day + 1) as usize
            && input.overtime.windows(2).all(|w| w[0].day < w[1].day)
            && input
                .overtime
                .iter()
                .all(|e| (input.first_day..=input.last_day).contains(&e.day) && e.minutes > 0),
        ContractError::InvalidInvoice
    );
    work.minutes
        .checked_add(input.added_minutes)
        .ok_or(ContractError::ArithmeticOverflow)?;
    work.price
        .checked_add(input.surcharge)
        .ok_or(ContractError::ArithmeticOverflow)?;
    let id = input.id;
    let hash = crypto
        .hash_sha2_256(&invoice_message(
            &host.state().config.network,
            ctx.self_address(),
            &input,
        ))
        .0;
    work.invoice_sequence = work
        .invoice_sequence
        .checked_add(1)
        .ok_or(ContractError::ArithmeticOverflow)?;
    let _ = host.state_mut().invoices.insert(hash, input);
    work.pending_invoice = Some(hash);
    store(host.state_mut(), id, work, logger)?;
    Ok(hash)
}

#[receive(
    contract = "marketplace",
    name = "withdrawChange",
    parameter = "InvoiceRef",
    error = "ContractError",
    mutable,
    enable_logger
)]
fn withdraw_change(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), ContractError> {
    let reference: InvoiceRef = parameter(ctx.parameter_cursor())?;
    let request = confirmed(host.state(), &reference.id)?;
    ensure!(
        sender(ctx)? == request.terms.specialist,
        ContractError::Unauthorized
    );
    let mut work = current(host.state(), &reference.id, &reference.agreement)?;
    ensure!(
        work.pending_invoice == Some(reference.invoice),
        ContractError::InvalidInvoice
    );
    work.pending_invoice = None;
    store(host.state_mut(), reference.id, work, logger)
}

#[receive(
    contract = "marketplace",
    name = "viewChange",
    parameter = "Digest",
    return_value = "Option<ChangeInvoice>",
    error = "ContractError"
)]
fn view_change(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<ChangeInvoice>, ContractError> {
    let id: Digest = parameter(ctx.parameter_cursor())?;
    Ok(host.state().invoices.get(&id).map(|i| i.clone()))
}

#[receive(
    contract = "marketplace",
    name = "approveChange",
    parameter = "InvoiceRef",
    error = "ContractError",
    mutable,
    payable,
    enable_logger
)]
fn approve_change(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    amount: Amount,
    logger: &mut Logger,
) -> Result<(), ContractError> {
    let reference: InvoiceRef = parameter(ctx.parameter_cursor())?;
    let mut request = confirmed(host.state(), &reference.id)?;
    ensure!(sender(ctx)? == request.buyer, ContractError::Unauthorized);
    let mut work = current(host.state(), &reference.id, &reference.agreement)?;
    ensure!(
        matches!(
            work.phase,
            WorkPhase::Working | WorkPhase::CorrectionRequested
        ),
        ContractError::WrongWorkPhase
    );
    ensure!(
        work.pending_invoice == Some(reference.invoice),
        ContractError::InvalidInvoice
    );
    let invoice = host
        .state()
        .invoices
        .get(&reference.invoice)
        .ok_or(ContractError::InvalidInvoice)?
        .clone();
    ensure!(amount == invoice.surcharge, ContractError::WrongAmount);
    let now = ctx.metadata().slot_time();
    ensure!(invoice.deadline > now, ContractError::InvalidInvoice);

    // Elapsed days retain their historical reservations. Temporarily return the
    // unelapsed ordinary allocations of this booking to its schedule. A revert
    // restores the previous calendar, price and every reserve together.
    let state = host.state_mut();
    let specialist = request.terms.specialist;
    let mut allocations = Vec::new();
    for old in &request.allocations {
        let mut day = state
            .days
            .get_mut(&DayKey {
                specialist,
                day: old.day,
            })
            .ok_or(ContractError::InvalidCalendar)?;
        if day.ends_at <= now {
            allocations.push(*old);
        } else {
            day.free_minutes = day
                .free_minutes
                .checked_add(old.ordinary_minutes)
                .ok_or(ContractError::ArithmeticOverflow)?;
            day.reserved_minutes = day
                .reserved_minutes
                .checked_sub(u64::from(old.ordinary_minutes))
                .ok_or(ContractError::ArithmeticOverflow)?;
        }
    }
    let terms = Terms {
        first_day: invoice.first_day,
        last_day: invoice.last_day,
        deadline: invoice.deadline,
        minutes: invoice
            .remaining_minutes
            .checked_add(invoice.added_minutes)
            .ok_or(ContractError::ArithmeticOverflow)?,
        ..request.terms
    };
    let elapsed_days = allocations.len();
    capacity::plan(state, &terms, now, &invoice.overtime, |allocation| {
        allocations.push(allocation)
    })?;
    capacity::reserve(state, specialist, &allocations[elapsed_days..])?;
    request.allocations = allocations;
    request.reserves.work = request
        .reserves
        .work
        .checked_add(amount)
        .ok_or(ContractError::ArithmeticOverflow)?;
    let _ = state.requests.insert(reference.id, request);
    work.version = work
        .version
        .checked_add(1)
        .ok_or(ContractError::ArithmeticOverflow)?;
    work.agreement = reference.invoice;
    work.first_day = invoice.first_day;
    work.last_day = invoice.last_day;
    work.deadline = invoice.deadline;
    work.completed_minutes = work.minutes - invoice.remaining_minutes;
    work.minutes = work
        .minutes
        .checked_add(invoice.added_minutes)
        .ok_or(ContractError::ArithmeticOverflow)?;
    work.price = work
        .price
        .checked_add(amount)
        .ok_or(ContractError::ArithmeticOverflow)?;
    work.latest_delivery = None;
    work.correction_reason = None;
    work.pending_invoice = None;
    work.phase = WorkPhase::Working;
    store(state, reference.id, work, logger)
}
