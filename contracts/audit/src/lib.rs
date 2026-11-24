#![cfg_attr(target_arch = "wasm32", no_std)]

mod auditors;
mod cases;
mod lists;
mod quotes;

pub use auditor_interface::*;
use concordium_std::*;

#[derive(Serial, DeserialWithState)]
#[concordium(state_parameter = "S")]
struct State<S: HasStateApi = StateApi> {
    auditors: StateMap<AccountAddress, u64, S>,
    terms: StateMap<AuditorRef, AuditorTerms, S>,
    latest_lists: StateMap<ListKey, u64, S>,
    lists: StateMap<ListRef, AuditorList, S>,
    cases: StateMap<CaseKey, AuditCase, S>,
    reviews: StateMap<ReviewKey, ReviewRecord, S>,
    conditional_resolution: StateMap<CaseKey, [u8; 32], S>,
    governed: StateSet<CaseKey, S>,
    replacements: StateMap<CaseKey, ReplacementState, S>,
    appointed: StateSet<(CaseKey, AccountAddress), S>,
}

#[derive(Serialize, SchemaType, Debug, PartialEq, Eq)]
pub enum AuditEvent {
    AuditorPublished {
        account: AccountAddress,
        revision: u64,
    },
    ListPublished {
        list: ListRef,
    },
    CaseOpened {
        key: CaseKey,
    },
    ResponseRecorded {
        key: CaseKey,
    },
    ReviewSubmitted {
        review: ReviewKey,
    },
    VerdictIssued {
        verdict: AuditVerdict,
    },
    SettlementProposed {
        key: CaseKey,
        offer: SettlementOffer,
    },
    CaseSettled {
        key: CaseKey,
        digest: [u8; 32],
    },
    SettlementWithdrawn {
        key: CaseKey,
    },
    ReplacementChanged {
        key: CaseKey,
        revision: u32,
    },
}

#[derive(Serialize, SchemaType, Reject, Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuditError {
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
    InvalidCase,
    CaseExists,
    UnknownCase,
    WrongPhase,
    DuplicateReview,
    AlreadyResponded,
}

#[init(
    contract = "auditor_registry",
    event = "AuditEvent",
    error = "AuditError"
)]
fn init(ctx: &InitContext, builder: &mut StateBuilder) -> Result<State, AuditError> {
    parameter::<()>(ctx.parameter_cursor())?;
    Ok(State {
        auditors: builder.new_map(),
        terms: builder.new_map(),
        latest_lists: builder.new_map(),
        lists: builder.new_map(),
        cases: builder.new_map(),
        reviews: builder.new_map(),
        conditional_resolution: builder.new_map(),
        governed: builder.new_set(),
        replacements: builder.new_map(),
        appointed: builder.new_set(),
    })
}

fn parameter<T: Deserial>(mut input: impl HasParameter) -> Result<T, AuditError> {
    let value = input.get()?;
    ensure!(
        input.cursor_position() == input.size(),
        AuditError::ParseParameter
    );
    Ok(value)
}

fn canonical(account: AccountAddress) -> AccountAddress {
    account.get_alias_unchecked(0)
}

fn sender(ctx: &ReceiveContext) -> Result<AccountAddress, AuditError> {
    match ctx.sender() {
        Address::Account(account) => Ok(canonical(account)),
        Address::Contract(_) => Err(AuditError::Unauthorized),
    }
}

fn valid_threshold(count: usize, threshold: u8) -> bool {
    let threshold = usize::from(threshold);
    count <= MAX_PANEL_MEMBERS && threshold > count / 2 && threshold <= count
}
