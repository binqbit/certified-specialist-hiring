#![cfg_attr(target_arch = "wasm32", no_std)]

pub use auditor_interface::*;
use concordium_std::*;

#[derive(Serial, DeserialWithState)]
#[concordium(state_parameter = "S")]
struct State<S: HasStateApi = StateApi> {
    auditors: StateMap<AccountAddress, u64, S>,
    terms: StateMap<AuditorRef, AuditorTerms, S>,
    latest_lists: StateMap<ListKey, u64, S>,
    lists: StateMap<ListRef, AuditorList, S>,
}

#[derive(Serialize, SchemaType, Debug, PartialEq, Eq)]
pub enum RegistryEvent {
    AuditorPublished {
        account: AccountAddress,
        revision: u64,
    },
    ListPublished {
        list: ListRef,
    },
}

#[derive(Serialize, SchemaType, Reject, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegistryError {
    #[from(ParseError)]
    ParseParameter,
    Unauthorized,
    InvalidRevision,
    InvalidTerms,
    InvalidList,
    UnknownAuditor,
    UnknownList,
    InvalidPanel,
    AuditorUnavailable,
    ArithmeticOverflow,
    #[from(LogError)]
    LogFailed,
}

#[init(
    contract = "auditor_registry",
    event = "RegistryEvent",
    error = "RegistryError"
)]
fn init(ctx: &InitContext, builder: &mut StateBuilder) -> Result<State, RegistryError> {
    parameter::<()>(ctx.parameter_cursor())?;
    Ok(State {
        auditors: builder.new_map(),
        terms: builder.new_map(),
        latest_lists: builder.new_map(),
        lists: builder.new_map(),
    })
}

fn parameter<T: Deserial>(mut input: impl HasParameter) -> Result<T, RegistryError> {
    let value = input.get()?;
    ensure!(
        input.cursor_position() == input.size(),
        RegistryError::ParseParameter
    );
    Ok(value)
}

fn canonical(account: AccountAddress) -> AccountAddress {
    account.get_alias_unchecked(0)
}

fn sender(ctx: &ReceiveContext) -> Result<AccountAddress, RegistryError> {
    match ctx.sender() {
        Address::Account(account) => Ok(canonical(account)),
        Address::Contract(_) => Err(RegistryError::Unauthorized),
    }
}

#[receive(
    contract = "auditor_registry",
    name = "setAuditor",
    parameter = "AuditorTerms",
    error = "RegistryError",
    mutable,
    enable_logger
)]
fn set_auditor(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), RegistryError> {
    let account = sender(ctx)?;
    let terms: AuditorTerms = parameter(ctx.parameter_cursor())?;
    ensure!(terms.terms_hash != [0; 32], RegistryError::InvalidTerms);
    let state = host.state_mut();
    let revision = terms.revision;
    ensure!(
        revision > state.auditors.get(&account).map_or(0, |r| *r),
        RegistryError::InvalidRevision
    );
    let _ = state.terms.insert(AuditorRef { account, revision }, terms);
    let _ = state.auditors.insert(account, revision);
    logger.log(&RegistryEvent::AuditorPublished { account, revision })?;
    Ok(())
}

#[receive(
    contract = "auditor_registry",
    name = "publishList",
    parameter = "PublishList",
    error = "RegistryError",
    mutable,
    enable_logger
)]
fn publish_list(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), RegistryError> {
    let publisher = sender(ctx)?;
    let PublishList {
        id,
        revision,
        name,
        mut members,
    } = parameter(ctx.parameter_cursor())?;
    ensure!(
        !name.trim().is_empty()
            && name.len() <= MAX_LIST_NAME_BYTES
            && !members.is_empty()
            && members.len() <= MAX_LIST_MEMBERS,
        RegistryError::InvalidList
    );
    let key = ListKey { publisher, id };
    let state = host.state_mut();
    ensure!(
        revision > state.latest_lists.get(&key).map_or(0, |r| *r),
        RegistryError::InvalidRevision
    );

    for member in &mut members {
        *member = canonical(*member);
    }
    members.sort_unstable();
    ensure!(
        members.windows(2).all(|pair| pair[0] != pair[1]),
        RegistryError::InvalidList
    );
    ensure!(
        members
            .iter()
            .all(|account| state.auditors.get(account).is_some()),
        RegistryError::UnknownAuditor
    );
    let list = ListRef { key, revision };
    let _ = state.lists.insert(list, AuditorList { name, members });
    let _ = state.latest_lists.insert(key, revision);
    logger.log(&RegistryEvent::ListPublished { list })?;
    Ok(())
}

fn current_terms(state: &State, account: AccountAddress) -> Option<AuditorTerms> {
    let revision = *state.auditors.get(&account)?;
    state
        .terms
        .get(&AuditorRef { account, revision })
        .map(|r| *r)
}

fn quote_member(state: &State, account: AccountAddress) -> Result<AuditorQuote, RegistryError> {
    let terms = current_terms(state, account).ok_or(RegistryError::UnknownAuditor)?;
    ensure!(terms.active, RegistryError::AuditorUnavailable);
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
    error = "RegistryError"
)]
fn quote_panel(ctx: &ReceiveContext, host: &Host<State>) -> Result<PanelQuote, RegistryError> {
    let input: PanelSelection = parameter(ctx.parameter_cursor())?;
    let list = input.list.canonical();
    let count = input.members.len();
    let threshold = usize::from(input.threshold);
    ensure!(
        count <= MAX_PANEL_MEMBERS && threshold > count / 2 && threshold <= count,
        RegistryError::InvalidPanel
    );
    let state = host.state();
    let candidates = state.lists.get(&list).ok_or(RegistryError::UnknownList)?;
    let member_index = |account: &AccountAddress| {
        candidates
            .members
            .binary_search(account)
            .map_err(|_| RegistryError::InvalidPanel)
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
            RegistryError::InvalidPanel
        );
        selected[index] = true;
        let quoted = quote_member(state, account)?;
        first_round_fee = first_round_fee
            .checked_add(quoted.fees.first_round)
            .ok_or(RegistryError::ArithmeticOverflow)?;
        repeat_round_fee = repeat_round_fee
            .checked_add(quoted.fees.repeat_round)
            .ok_or(RegistryError::ArithmeticOverflow)?;
        members.push(quoted);
    }
    member_index(&fallback_account)?;
    let fallback = quote_member(state, fallback_account)?;
    let arbitration_budget = first_round_fee
        .checked_add(repeat_round_fee)
        .and_then(|total| total.checked_add(fallback.fees.fallback))
        .ok_or(RegistryError::ArithmeticOverflow)?;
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

#[receive(
    contract = "auditor_registry",
    name = "viewAuditor",
    parameter = "AccountAddress",
    return_value = "Option<AuditorTerms>",
    error = "RegistryError"
)]
fn view_auditor(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<AuditorTerms>, RegistryError> {
    let account = canonical(parameter(ctx.parameter_cursor())?);
    Ok(current_terms(host.state(), account))
}

#[receive(
    contract = "auditor_registry",
    name = "viewAuditorRevision",
    parameter = "AuditorRef",
    return_value = "Option<AuditorTerms>",
    error = "RegistryError"
)]
fn view_auditor_revision(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<AuditorTerms>, RegistryError> {
    let mut key: AuditorRef = parameter(ctx.parameter_cursor())?;
    key.account = canonical(key.account);
    Ok(host.state().terms.get(&key).map(|terms| *terms))
}

#[receive(
    contract = "auditor_registry",
    name = "viewListRevision",
    parameter = "ListKey",
    return_value = "Option<u64>",
    error = "RegistryError"
)]
fn view_list_revision(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<u64>, RegistryError> {
    let mut key: ListKey = parameter(ctx.parameter_cursor())?;
    key.publisher = canonical(key.publisher);
    Ok(host
        .state()
        .latest_lists
        .get(&key)
        .map(|revision| *revision))
}

#[receive(
    contract = "auditor_registry",
    name = "viewList",
    parameter = "ListRef",
    return_value = "Option<AuditorList>",
    error = "RegistryError"
)]
fn view_list(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<AuditorList>, RegistryError> {
    let list = parameter::<ListRef>(ctx.parameter_cursor())?.canonical();
    Ok(host.state().lists.get(&list).map(|value| value.clone()))
}

#[receive(
    contract = "auditor_registry",
    name = "hasList",
    parameter = "ListRef",
    return_value = "bool",
    error = "RegistryError"
)]
fn has_list(ctx: &ReceiveContext, host: &Host<State>) -> Result<bool, RegistryError> {
    let list = parameter::<ListRef>(ctx.parameter_cursor())?.canonical();
    let state = host.state();
    let Some(latest) = state.latest_lists.get(&list.key) else {
        return Ok(false);
    };
    // The current revision was written atomically with its list. Older revisions can have gaps.
    Ok(list.revision == *latest || (list.revision < *latest && state.lists.get(&list).is_some()))
}
