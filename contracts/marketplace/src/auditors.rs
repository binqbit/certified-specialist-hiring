use super::*;
use auditor_interface::{CaseKey, OpenCase};

fn pinned_registry(host: &Host<State>) -> Result<ContractAddress, ContractError> {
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

pub(super) fn registry_view<T: Serial, R: Deserial>(
    host: &Host<State>,
    entrypoint: &'static str,
    input: &T,
) -> Result<R, ContractError> {
    let address = pinned_registry(host)?;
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

pub(super) fn require_list(host: &Host<State>, list: &ListRef) -> Result<(), ContractError> {
    let exists: bool = registry_view(host, "hasList", list)?;
    ensure!(exists, ContractError::InvalidOffer);
    Ok(())
}

pub(super) fn booking_quote(
    host: &Host<State>,
    crypto: &CryptoPrimitives,
    buyer: AccountAddress,
    terms: &Terms,
    selection: &PanelSelection,
) -> Result<PanelQuote, ContractError> {
    let quote: PanelQuote = registry_view(host, "quotePanel", selection)?;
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
    registry_call(host, "openCase", case)
}

pub(super) fn registry_call<T: Serial, R: Deserial>(
    host: &mut Host<State>,
    method: &'static str,
    input: &T,
) -> Result<R, ContractError> {
    let address = pinned_registry(host)?;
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
