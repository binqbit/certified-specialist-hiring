use super::settlement::disputed;
use super::*;
use auditor_interface::{CaseActivity, CaseKey};

fn plus(a: Amount, b: Amount) -> Result<Amount, ContractError> {
    a.checked_add(b).ok_or(ContractError::ArithmeticOverflow)
}
pub(super) fn sub(a: Amount, b: Amount) -> Result<Amount, ContractError> {
    a.checked_sub(b).ok_or(ContractError::InvalidResolution)
}
fn credit(
    state: &mut State,
    id: Digest,
    account: AccountAddress,
    amount: Amount,
) -> Result<(), ContractError> {
    if amount > Amount::zero() {
        let key = ClaimKey { id, account };
        let mut balance = state
            .claims
            .get(&key)
            .map_or(ClaimBalance::default(), |v| *v);
        balance.credited = plus(balance.credited, amount)?;
        let _ = state.claims.insert(key, balance);
    }
    Ok(())
}

fn incurred(
    host: &Host<State>,
    req: &Request,
    key: CaseKey,
) -> Result<Vec<(AccountAddress, Amount)>, ContractError> {
    let activity: CaseActivity = auditors::registry_view(host, "viewCaseActivity", &key)?;
    earned_fees(req, activity)
}

fn earned_fees(
    req: &Request,
    activity: CaseActivity,
) -> Result<Vec<(AccountAddress, Amount)>, ContractError> {
    ensure!(
        activity.members.len() == req.panel.members.len(),
        ContractError::InvalidResolution
    );
    let mut fees = Vec::new();
    for (member, record) in req.panel.members.iter().zip(activity.members) {
        ensure!(
            member.account == record.account,
            ContractError::InvalidResolution
        );
        let mut fee = Amount::zero();
        if record.first {
            fee = member.fees.first_round;
        }
        if record.repeat {
            fee = plus(fee, member.fees.repeat_round)?;
        }
        fees.push((member.account, fee));
    }
    if activity.fallback {
        fees.push((req.panel.fallback.account, req.panel.fallback.fees.fallback));
    }
    if let Some(replacement) = activity.paid_replacement {
        fees.push((replacement.auditor.account, replacement.fee));
    }
    Ok(fees)
}

pub(super) enum FeePayer {
    Buyer,
    Specialist,
    Equal,
}

pub(super) struct Distribution {
    pub(super) specialist_work: Amount,
    pub(super) fees: FeePayer,
    pub(super) buyer_compensation_paid: Amount,
    pub(super) specialist_compensation_paid: Amount,
}

impl Distribution {
    pub(super) fn accepted(work: Amount, fees: FeePayer) -> Self {
        Self {
            specialist_work: work,
            fees,
            buyer_compensation_paid: Amount::zero(),
            specialist_compensation_paid: Amount::zero(),
        }
    }
}

/// Move all three reserve buckets to booking-local pull balances. Every
/// distribution conserves principal, actual review fees and both deposits.
pub(super) fn close(
    host: &mut Host<State>,
    id: Digest,
    mut work: WorkRecord,
    req: &Request,
    dist: Distribution,
    outcome: WorkOutcome,
    logger: &mut Logger,
) -> Result<(), ContractError> {
    ensure!(
        dist.buyer_compensation_paid <= sub(req.reserves.buyer, req.panel.arbitration_budget)?
            && dist.specialist_compensation_paid
                <= sub(req.reserves.specialist, req.panel.arbitration_budget)?,
        ContractError::InvalidResolution
    );
    let fees = if let Some(case) = work.dispute {
        incurred(host, req, case.key)?
    } else {
        Vec::new()
    };
    let total = fees
        .iter()
        .try_fold(Amount::zero(), |sum, (_, fee)| plus(sum, *fee))?;
    ensure!(
        total <= req.panel.arbitration_budget,
        ContractError::InvalidResolution
    );
    let buyer_fees = match dist.fees {
        FeePayer::Buyer => total,
        FeePayer::Specialist => Amount::zero(),
        FeePayer::Equal => Amount::from_micro_ccd(total.micro_ccd / 2),
    };
    let specialist_fees = sub(total, buyer_fees)?;
    let buyer_return = sub(
        sub(req.reserves.buyer, buyer_fees)?,
        dist.buyer_compensation_paid,
    )?;
    let specialist_return = sub(
        sub(req.reserves.specialist, specialist_fees)?,
        dist.specialist_compensation_paid,
    )?;
    let buyer = plus(
        plus(sub(req.reserves.work, dist.specialist_work)?, buyer_return)?,
        dist.specialist_compensation_paid,
    )?;
    let specialist = plus(
        plus(dist.specialist_work, specialist_return)?,
        dist.buyer_compensation_paid,
    )?;
    let state = host.state_mut();
    credit(state, id, req.buyer, buyer)?;
    credit(state, id, req.terms.specialist, specialist)?;
    for (account, fee) in fees {
        credit(state, id, account, fee)?;
    }
    state
        .requests
        .get_mut(&id)
        .ok_or(ContractError::RequestNotFound)?
        .reserves = Reserves {
        work: Amount::zero(),
        buyer: Amount::zero(),
        specialist: Amount::zero(),
    };
    work.phase = WorkPhase::Closed;
    work.outcome = Some(outcome);
    work.pending_invoice = None;
    store(state, id, work, logger)
}

#[receive(
    contract = "marketplace",
    name = "viewClaimable",
    parameter = "ClaimKey",
    return_value = "Amount",
    error = "ContractError"
)]
fn view_claimable(ctx: &ReceiveContext, host: &Host<State>) -> Result<Amount, ContractError> {
    let balance = read_claim(host, parameter(ctx.parameter_cursor())?);
    sub(balance.credited, balance.withdrawn)
}

#[receive(
    contract = "marketplace",
    name = "withdraw",
    parameter = "Digest",
    error = "ContractError",
    mutable,
    enable_logger
)]
fn withdraw(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), ContractError> {
    let id: Digest = parameter(ctx.parameter_cursor())?;
    let owner = sender(ctx)?;
    let key = ClaimKey { id, account: owner };
    let mut balance = read_claim(host, key);
    let amount = sub(balance.credited, balance.withdrawn)?;
    ensure!(amount > Amount::zero(), ContractError::NothingClaimable);
    balance.withdrawn = balance.credited;
    let _ = host.state_mut().claims.insert(key, balance);
    host.invoke_transfer(&owner, amount)?;
    logger.log(&Event::ClaimWithdrawn { id, owner, amount })?;
    Ok(())
}

#[receive(
    contract = "marketplace",
    name = "viewReplacementLimit",
    parameter = "auditor_interface::ReplacementLimitQuery",
    return_value = "Amount",
    error = "ContractError"
)]
fn replacement_limit(ctx: &ReceiveContext, host: &Host<State>) -> Result<Amount, ContractError> {
    let query: auditor_interface::ReplacementLimitQuery = parameter(ctx.parameter_cursor())?;
    ensure!(
        ctx.sender() == Address::Contract(host.state().config.auditor_registry)
            && query.key.consumer == ctx.self_address(),
        ContractError::Unauthorized
    );
    let id = host
        .state()
        .economic_cases
        .get(&query.key.id)
        .ok_or(ContractError::InvalidResolution)?;
    let req = confirmed(host.state(), &id)?;
    let (_, case) = disputed(host.state(), &id)?;
    ensure!(case.key == query.key, ContractError::InvalidResolution);
    let fees = earned_fees(&req, query.activity)?
        .into_iter()
        .try_fold(Amount::zero(), |total, (_, fee)| plus(total, fee))?;
    sub(req.panel.arbitration_budget, fees)
}

fn read_claim(host: &Host<State>, mut key: ClaimKey) -> ClaimBalance {
    key.account = canonical(key.account);
    host.state()
        .claims
        .get(&key)
        .map_or(ClaimBalance::default(), |v| *v)
}
#[receive(
    contract = "marketplace",
    name = "viewClaimBalance",
    parameter = "ClaimKey",
    return_value = "ClaimBalance",
    error = "ContractError"
)]
fn view_claim_balance(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<ClaimBalance, ContractError> {
    Ok(read_claim(host, parameter(ctx.parameter_cursor())?))
}
