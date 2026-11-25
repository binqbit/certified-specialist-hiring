use crate::*;
use auditor_interface::{
    AuditCase, CaseActivity, CaseCommitment, CaseKey, ConsumerSettlement, GovernedCase, OpenCase,
};

fn pinned_contract(host: &Host<State>) -> Result<ContractAddress, ContractError> {
    let config = &host.state().config;
    let unavailable = ContractError::AuditorRegistryUnavailable;
    let module = host
        .contract_module_reference(config.auditor_registry)
        .map_err(|_| unavailable)?;
    ensure!(module == config.auditor_registry_module, unavailable);
    Ok(config.auditor_registry)
}

fn decode_response<R: Deserial>(
    result: ReadOnlyCallContractResult<CallResponse>,
    rejected: ContractError,
) -> Result<R, ContractError> {
    let unavailable = ContractError::AuditorRegistryUnavailable;
    let mut response = result
        .map_err(|err| match err {
            CallContractError::LogicReject { .. } => rejected,
            _ => unavailable,
        })?
        .ok_or(unavailable)?;
    let value = response.get().map_err(|_| unavailable)?;
    ensure!(
        response.read(&mut [0]).map_err(|_| unavailable)? == 0,
        unavailable
    );
    Ok(value)
}

fn view<T: Serial, R: Deserial>(
    host: &Host<State>,
    entrypoint: &'static str,
    input: &T,
) -> Result<R, ContractError> {
    let address = pinned_contract(host)?;
    decode_response(
        host.invoke_contract_read_only(
            &address,
            input,
            EntrypointName::new_unchecked(entrypoint),
            Amount::zero(),
        ),
        ContractError::InvalidPanel,
    )
}

pub(crate) fn require_list(host: &Host<State>, list: &ListRef) -> Result<(), ContractError> {
    let exists: bool = view(host, "hasList", list)?;
    ensure!(exists, ContractError::InvalidOffer);
    Ok(())
}

pub(crate) fn booking_quote(
    host: &Host<State>,
    crypto: &CryptoPrimitives,
    buyer: AccountAddress,
    terms: &Terms,
    selection: &PanelSelection,
) -> Result<PanelQuote, ContractError> {
    let quote: PanelQuote = view(host, "quotePanel", selection)?;
    for auditor in quote
        .members
        .iter()
        .chain(core::iter::once(&quote.fallback))
    {
        ensure!(
            auditor.account != buyer && auditor.account != terms.specialist,
            ContractError::InvalidPanel
        );
    }
    let config = &host.state().config;
    let encoded_quote = prefixed_message(
        b"CSH:panel:v1",
        &(
            config.auditor_registry,
            config.auditor_registry_module,
            &quote,
        ),
    );
    ensure!(
        crypto.hash_sha2_256(&encoded_quote).0 == terms.panel_digest,
        ContractError::PanelQuoteChanged
    );
    ensure!(
        terms.buyer_deposit >= quote.arbitration_budget
            && terms.specialist_deposit >= quote.arbitration_budget,
        ContractError::InsufficientDisputeDeposit
    );
    Ok(quote)
}

pub(super) fn open_case(host: &mut Host<State>, case: &OpenCase) -> Result<CaseKey, ContractError> {
    update(host, "openCase", case)
}

fn update<T: Serial, R: Deserial>(
    host: &mut Host<State>,
    method: &'static str,
    input: &T,
) -> Result<R, ContractError> {
    let address = pinned_contract(host)?;
    let result = host
        .invoke_contract(
            &address,
            input,
            EntrypointName::new_unchecked(method),
            Amount::zero(),
        )
        .map(|(_, response)| response);
    decode_response(result, ContractError::AuditCaseRejected)
}

pub(crate) fn case(host: &Host<State>, key: &CaseKey) -> Result<Option<AuditCase>, ContractError> {
    view(host, "viewCase", key)
}

pub(crate) fn case_activity(
    host: &Host<State>,
    key: &CaseKey,
) -> Result<CaseActivity, ContractError> {
    view(host, "viewCaseActivity", key)
}

pub(crate) fn open_governed_case(
    host: &mut Host<State>,
    case: &GovernedCase,
) -> Result<CaseKey, ContractError> {
    update(host, "openGovernedCase", case)
}

pub(crate) fn agree_settlement(
    host: &mut Host<State>,
    settlement: &ConsumerSettlement,
) -> Result<(), ContractError> {
    update(host, "agreeConsumerSettlement", settlement)
}

pub(crate) fn settle_conditional(
    host: &mut Host<State>,
    commitment: &CaseCommitment,
) -> Result<(), ContractError> {
    update(host, "settleConditional", commitment)
}
