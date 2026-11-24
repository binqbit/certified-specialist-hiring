use super::*;
use auditor_interface::{AuditWindows, CaseKey};
mod types;
pub use types::*;
mod accounting;
mod changes;
mod delivery;
mod direct_settlement;
mod settlement;

pub fn work_policy_message(
    document: &Digest,
    windows: &AuditWindows,
    policy: &WorkPolicy,
) -> Vec<u8> {
    prefixed_message(b"CSH:work-policy:v1", &(document, windows, policy))
}

#[receive(
    contract = "marketplace",
    name = "submitWorkRequest",
    parameter = "SubmitWorkRequest",
    error = "ContractError",
    mutable,
    payable,
    enable_logger,
    crypto_primitives
)]
fn submit_work_request(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    amount: Amount,
    logger: &mut Logger,
    crypto: &CryptoPrimitives,
) -> Result<(), ContractError> {
    let SubmitWorkRequest {
        funding,
        work_policy: policy,
    } = parameter(ctx.parameter_cursor())?;
    let SubmitAuditableRequest {
        request,
        policy_document,
        windows,
    } = funding;
    let id = request.id;
    booking::fund_request(ctx, host, amount, logger, crypto, request)?;
    initialize_work(
        host,
        crypto,
        CommittedWorkPolicy {
            id,
            policy_document,
            windows,
            work_policy: policy,
        },
    )
}

/// Recover the exact execution policy already committed by both parties if the
/// buyer used the plain funding ABI on a compatible instance.
#[receive(
    contract = "marketplace",
    name = "enableCommittedWork",
    parameter = "CommittedWorkPolicy",
    error = "ContractError",
    mutable,
    crypto_primitives
)]
fn enable_committed_work(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    crypto: &CryptoPrimitives,
) -> Result<(), ContractError> {
    let committed: CommittedWorkPolicy = parameter(ctx.parameter_cursor())?;
    initialize_work(host, crypto, committed)
}

fn initialize_work(
    host: &mut Host<State>,
    crypto: &CryptoPrimitives,
    settings: CommittedWorkPolicy,
) -> Result<(), ContractError> {
    let CommittedWorkPolicy {
        id,
        policy_document,
        windows,
        work_policy: policy,
    } = settings;
    ensure!(
        host.state().work.get(&id).is_none(),
        ContractError::WrongWorkPhase
    );
    let req = host
        .state()
        .requests
        .get(&id)
        .ok_or(ContractError::RequestNotFound)?;
    let terms = req.terms;
    let agreement = req.terms_digest;
    let phase = match req.status {
        RequestStatus::Pending => WorkPhase::AwaitingConfirmation,
        RequestStatus::Confirmed => WorkPhase::Working,
        _ => return Err(ContractError::WrongWorkPhase),
    };
    drop(req);
    ensure!(
        policy.delivery_key.0 != [0; 32]
            && policy.delivery_key != host.state().config.verifier
            && policy.review_ms > 0
            && policy_document != [0; 32]
            && terms
                .deadline
                .checked_add(Duration::from_millis(policy.review_ms))
                .and_then(|t| windows.deadline_from(t))
                .is_some()
            && crypto
                .hash_sha2_256(&work_policy_message(&policy_document, &windows, &policy))
                .0
                == terms.policy_hash,
        ContractError::InvalidWorkPolicy
    );
    let _ = host.state_mut().work.insert(
        id,
        WorkRecord {
            policy,
            windows,
            agreement,
            version: 1,
            first_day: terms.first_day,
            last_day: terms.last_day,
            deadline: terms.deadline,
            minutes: terms.minutes,
            price: terms.work_price,
            completed_minutes: 0,
            phase,
            outcome: None,
            latest_delivery: None,
            correction_reason: None,
            corrections: 0,
            invoice_sequence: 0,
            settlement_sequence: 0,
            direct_settlement: None,
            pending_invoice: None,
            dispute: None,
        },
    );
    Ok(())
}

#[receive(
    contract = "marketplace",
    name = "viewWork",
    parameter = "Digest",
    return_value = "Option<WorkRecord>",
    error = "ContractError"
)]
fn view_work(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<WorkRecord>, ContractError> {
    let id: Digest = parameter(ctx.parameter_cursor())?;
    Ok(host.state().work.get(&id).map(|work| work.clone()))
}

fn confirmed(state: &State, id: &Digest) -> Result<Request, ContractError> {
    let req = state
        .requests
        .get(id)
        .ok_or(ContractError::RequestNotFound)?;
    ensure!(
        req.status == RequestStatus::Confirmed,
        ContractError::NotConfirmed
    );
    Ok(req.clone())
}

fn current(state: &State, id: &Digest, agreement: &Digest) -> Result<WorkRecord, ContractError> {
    let work = state.work.get(id).ok_or(ContractError::WorkNotEnabled)?;
    ensure!(&work.agreement == agreement, ContractError::TermsMismatch);
    Ok(work.clone())
}

fn store(
    state: &mut State,
    id: Digest,
    mut work: WorkRecord,
    logger: &mut Logger,
) -> Result<(), ContractError> {
    // A new delivery, amendment, review or dispute supersedes any unaccepted
    // proposal for a direct settlement of the previous work state.
    work.direct_settlement = None;
    logger.log(&Event::WorkUpdated {
        id,
        version: work.version,
        phase: work.phase,
    })?;
    let _ = state.work.insert(id, work);
    Ok(())
}

pub use changes::invoice_message;
pub use delivery::access_receipt_message;
pub use settlement::{financial_question_message, settlement_message};
