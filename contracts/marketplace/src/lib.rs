#![cfg_attr(target_arch = "wasm32", no_std)]

use concordium_std::*;
mod audit_cases;
mod auditors;
mod booking;
mod capacity;
mod credential;
mod profile;
mod qualifications;
mod types;
mod work;
pub use audit_cases::{audit_case_message, audit_policy_message, OpenBookingAudit};
pub use booking::SubmitAuditableRequest;
pub use capacity::{deadline_in_calendar, BookingCalendarQuery, BookingDay};
pub use credential::{attestation_message, qualification_message};
pub use profile::{QualificationClaim, QualificationProfile};
pub use types::*;
pub use work::*;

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
    work: StateMap<Digest, WorkRecord, S>,
    deliveries: StateMap<DeliveryKey, VersionedDelivery, S>,
    invoices: StateMap<Digest, ChangeInvoice, S>,
    claims: StateMap<ClaimKey, ClaimBalance, S>,
    economic_cases: StateMap<Digest, Digest, S>,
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
        work: builder.new_map(),
        deliveries: builder.new_map(),
        invoices: builder.new_map(),
        claims: builder.new_map(),
        economic_cases: builder.new_map(),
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

#[receive(contract = "marketplace", name = "viewConfig", return_value = "Config")]
fn view_config(_: &ReceiveContext, host: &Host<State>) -> ReceiveResult<Config> {
    Ok(host.state().config)
}
