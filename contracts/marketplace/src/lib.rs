#![cfg_attr(target_arch = "wasm32", no_std)]

use concordium_std::*;
mod auditors;
mod capacity;
mod credential;
mod profile;
mod types;
pub use credential::{attestation_message, qualification_message};
pub use profile::{QualificationClaim, QualificationProfile};
pub use types::*;

#[derive(Serial, DeserialWithState)]
#[concordium(state_parameter = "S")]
struct State<S: HasStateApi = StateApi> {
    config: Config,
    qualifications: StateMap<Digest, QualificationPolicy, S>,
    qualification_index: StateMap<u32, Digest, S>,
    qualification_count: u32,
    profiles: StateMap<AccountAddress, QualificationProfile, S>,
    offers: StateMap<AccountAddress, SetOffer, S>,
    days: StateMap<DayKey, DayCapacity, S>,
    requests: StateMap<Digest, Request, S>,
    consumed_nonces: StateSet<Digest, S>,
}

#[init(
    contract = "marketplace",
    parameter = "Config",
    event = "Event",
    error = "ContractError"
)]
fn init(ctx: &InitContext, builder: &mut StateBuilder) -> Result<State, ContractError> {
    let config: Config = parameter(ctx.parameter_cursor())?;
    ensure!(
        config.network != [0; 32] && config.verifier.0 != [0; 32],
        ContractError::InvalidConfig
    );
    Ok(State {
        config,
        qualifications: builder.new_map(),
        qualification_index: builder.new_map(),
        qualification_count: 0,
        profiles: builder.new_map(),
        offers: builder.new_map(),
        days: builder.new_map(),
        requests: builder.new_map(),
        consumed_nonces: builder.new_set(),
    })
}

fn parameter<T: Deserial>(mut cursor: impl HasParameter) -> Result<T, ContractError> {
    let value = cursor.get()?;
    ensure!(
        cursor.cursor_position() == cursor.size(),
        ContractError::ParseParameter
    );
    Ok(value)
}

fn prefixed_message(domain: &[u8], payload: &impl Serial) -> Vec<u8> {
    let mut bytes = Vec::from(domain);
    payload.serial(&mut bytes).unwrap_abort();
    bytes
}

// All aliases of a Concordium account share custody and one capacity schedule.
fn canonical(account: AccountAddress) -> AccountAddress {
    account.get_alias_unchecked(0)
}

fn sender(ctx: &ReceiveContext) -> Result<AccountAddress, ContractError> {
    match ctx.sender() {
        Address::Account(account) => Ok(canonical(account)),
        Address::Contract(_) => Err(ContractError::Unauthorized),
    }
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
    let buyer = sender(ctx)?;
    let SubmitRequest {
        id,
        salt,
        mut terms,
        panel,
    } = parameter(ctx.parameter_cursor())?;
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
    name = "viewDay",
    parameter = "DayKey",
    return_value = "Option<DayCapacity>",
    error = "ContractError"
)]
fn view_day(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<DayCapacity>, ContractError> {
    let mut key: DayKey = parameter(ctx.parameter_cursor())?;
    key.specialist = canonical(key.specialist);
    Ok(host.state().days.get(&key).map(|day| *day))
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
#[receive(contract = "marketplace", name = "viewConfig", return_value = "Config")]
fn view_config(_: &ReceiveContext, host: &Host<State>) -> ReceiveResult<Config> {
    Ok(host.state().config)
}

#[receive(
    contract = "marketplace",
    name = "viewQualification",
    parameter = "Digest",
    return_value = "Option<QualificationPolicy>",
    error = "ContractError"
)]
fn view_qualification(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<QualificationPolicy>, ContractError> {
    let id = parameter(ctx.parameter_cursor())?;
    Ok(host
        .state()
        .qualifications
        .get(&id)
        .map(|policy| policy.clone()))
}

#[receive(
    contract = "marketplace",
    name = "listQualifications",
    parameter = "QualificationPage",
    return_value = "Vec<Digest>",
    error = "ContractError"
)]
fn list_qualifications(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Vec<Digest>, ContractError> {
    let page: QualificationPage = parameter(ctx.parameter_cursor())?;
    ensure!((1..=32).contains(&page.limit), ContractError::InvalidTerms);
    let state = host.state();
    let end = page
        .start
        .saturating_add(u32::from(page.limit))
        .min(state.qualification_count);
    (page.start..end)
        .map(|i| {
            state
                .qualification_index
                .get(&i)
                .map(|id| *id)
                .ok_or(ContractError::InvalidQualification)
        })
        .collect()
}

#[receive(
    contract = "marketplace",
    name = "publishQualification",
    parameter = "QualificationPolicy",
    return_value = "Digest",
    error = "ContractError",
    mutable,
    enable_logger,
    crypto_primitives
)]
fn publish_qualification(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
    crypto: &CryptoPrimitives,
) -> Result<Digest, ContractError> {
    let policy: QualificationPolicy = parameter(ctx.parameter_cursor())?;
    let id = crypto.hash_sha2_256(&qualification_message(&policy)).0;
    if host.state().qualifications.get(&id).is_some() {
        return Ok(id);
    }
    ensure!(
        policy.registry != host.state().config.auditor_registry
            && policy.issuer_key.0 != [0; 32]
            && policy.schema_hash != [0; 32]
            && !policy.credential_type.trim().is_empty()
            && !matches!(
                policy.credential_type.as_str(),
                "VerifiableCredential" | "ConcordiumVerifiableCredential"
            )
            && !policy.qualification_code.trim().is_empty()
            && policy.qualification_code.len() <= 31,
        ContractError::InvalidQualification
    );
    credential::check_policy_registry(host, &policy)?;
    let registry = policy.registry;
    let state = host.state_mut();
    let index = state.qualification_count;
    state.qualification_count = index
        .checked_add(1)
        .ok_or(ContractError::ArithmeticOverflow)?;
    let _ = state.qualification_index.insert(index, id);
    let _ = state.qualifications.insert(id, policy);
    logger.log(&Event::QualificationPublished { id, registry })?;
    Ok(id)
}
