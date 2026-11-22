use super::*;

fn quote_member(state: &State, account: AccountAddress) -> Result<AuditorQuote, AuditError> {
    let terms = auditors::current_terms(state, account).ok_or(AuditError::UnknownAuditor)?;
    ensure!(terms.active, AuditError::AuditorUnavailable);
    Ok(AuditorQuote {
        account,
        revision: terms.revision,
        fees: terms.fees,
        terms_hash: terms.terms_hash,
    })
}

#[receive(
    contract = "auditor_registry",
    name = "quotePanel",
    parameter = "PanelSelection",
    return_value = "PanelQuote",
    error = "AuditError"
)]
fn quote_panel(ctx: &ReceiveContext, host: &Host<State>) -> Result<PanelQuote, AuditError> {
    let input: PanelSelection = parameter(ctx.parameter_cursor())?;
    let list = input.list.canonical();
    let count = input.members.len();
    ensure!(
        valid_threshold(count, input.threshold),
        AuditError::InvalidPanel
    );
    let state = host.state();
    let candidates = state.lists.get(&list).ok_or(AuditError::UnknownList)?;
    let member_index = |account: &AccountAddress| {
        candidates
            .members
            .binary_search(account)
            .map_err(|_| AuditError::InvalidPanel)
    };
    let fallback_account = canonical(input.fallback);
    let mut selected = [false; MAX_LIST_MEMBERS];
    let mut members = Vec::with_capacity(count);
    let mut first_round_fee = Amount::zero();
    let mut repeat_round_fee = Amount::zero();
    for member in input.members {
        let account = canonical(member);
        let index = member_index(&account)?;
        ensure!(
            !selected[index] && account != fallback_account,
            AuditError::InvalidPanel
        );
        selected[index] = true;
        let quoted = quote_member(state, account)?;
        first_round_fee = first_round_fee
            .checked_add(quoted.fees.first_round)
            .ok_or(AuditError::ArithmeticOverflow)?;
        repeat_round_fee = repeat_round_fee
            .checked_add(quoted.fees.repeat_round)
            .ok_or(AuditError::ArithmeticOverflow)?;
        members.push(quoted);
    }
    member_index(&fallback_account)?;
    let fallback = quote_member(state, fallback_account)?;
    let arbitration_budget = first_round_fee
        .checked_add(repeat_round_fee)
        .and_then(|total| total.checked_add(fallback.fees.fallback))
        .ok_or(AuditError::ArithmeticOverflow)?;
    Ok(PanelQuote {
        list,
        members,
        threshold: input.threshold,
        fallback,
        first_round_fee,
        repeat_round_fee,
        arbitration_budget,
    })
}
