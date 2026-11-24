use crate::WorkPhase;
pub use auditor_interface::{
    AuditorQuote, FeeSchedule, ListKey, ListRef, PanelQuote, PanelSelection,
};
use concordium_std::*;

pub type Digest = [u8; 32];

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    pub network: Digest,
    pub verifier: PublicKeyEd25519,
    pub auditor_registry: ContractAddress,
    pub auditor_registry_module: ModuleReference,
}

#[derive(Serialize, SchemaType, Clone, Debug, PartialEq, Eq)]
pub struct QualificationPolicy {
    pub registry: ContractAddress,
    pub registry_module: ModuleReference,
    pub issuer_key: PublicKeyEd25519,
    #[concordium(size_length = 1)]
    pub credential_type: String,
    pub schema_hash: Digest,
    #[concordium(size_length = 1)]
    pub qualification_code: String,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug)]
pub struct QualificationPage {
    pub start: u32,
    pub limit: u8,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetOffer {
    pub revision: u64,
    pub enabled: bool,
    pub trusted_list: ListRef,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DayKey {
    pub specialist: AccountAddress,
    pub day: u32,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DayAvailability {
    pub day: u32,
    pub starts_at: Timestamp,
    pub ends_at: Timestamp,
    pub free_minutes: u32,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DayCapacity {
    pub starts_at: Timestamp,
    pub ends_at: Timestamp,
    pub free_minutes: u32,
    pub reserved_minutes: u64,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Terms {
    pub specialist: AccountAddress,
    pub offer_revision: u64,
    pub agreement_hash: Digest,
    pub policy_hash: Digest,
    pub first_day: u32,
    pub last_day: u32,
    pub deadline: Timestamp,
    pub expires_at: Timestamp,
    pub minutes: u32,
    pub work_price: Amount,
    pub buyer_deposit: Amount,
    pub specialist_deposit: Amount,
    pub panel_digest: Digest,
    pub qualification: Digest,
}

#[derive(Serialize, SchemaType, Clone, Debug)]
pub struct SubmitRequest {
    pub id: Digest,
    pub salt: Digest,
    pub terms: Terms,
    pub panel: PanelSelection,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug)]
pub struct Attestation {
    pub holder: PublicKeyEd25519,
    pub nonce: Digest,
    pub expires_at: Timestamp,
    pub signature: SignatureEd25519,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Overtime {
    pub day: u32,
    pub minutes: u32,
}

#[derive(Serialize, SchemaType, Clone, Debug)]
pub struct ConfirmRequest {
    pub id: Digest,
    pub terms_digest: Digest,
    pub attestation: Attestation,
    pub overtime: Vec<Overtime>,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allocation {
    pub day: u32,
    pub ordinary_minutes: u32,
    pub overtime_minutes: u32,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reserves {
    pub work: Amount,
    pub buyer: Amount,
    pub specialist: Amount,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestStatus {
    Pending,
    Confirmed,
    Withdrawn,
    Expired,
}

#[derive(Serialize, SchemaType, Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub buyer: AccountAddress,
    pub terms: Terms,
    pub terms_digest: Digest,
    pub status: RequestStatus,
    pub reserves: Reserves,
    pub allocations: Vec<Allocation>,
    pub panel: PanelQuote,
}

/// V1 events. Append future variants to preserve these wire tags.
#[derive(Serialize, SchemaType, Debug, PartialEq, Eq)]
pub enum Event {
    OfferSet {
        specialist: AccountAddress,
        revision: u64,
        enabled: bool,
    },
    DayAvailabilitySet {
        specialist: AccountAddress,
        day: u32,
        free_minutes: u32,
    },
    RequestSubmitted {
        id: Digest,
        buyer: AccountAddress,
        specialist: AccountAddress,
        terms_digest: Digest,
        work: Amount,
        buyer_deposit: Amount,
    },
    RequestConfirmed {
        id: Digest,
        terms_digest: Digest,
        specialist_deposit: Amount,
    },
    RequestClosed {
        id: Digest,
        status: RequestStatus,
        refunded: Amount,
    },
    QualificationPublished {
        id: Digest,
        registry: ContractAddress,
    },
    ProfileQualificationsSet {
        specialist: AccountAddress,
        revision: u64,
    },
    WorkUpdated {
        id: Digest,
        version: u32,
        phase: WorkPhase,
    },
    DirectSettlementOffered {
        id: Digest,
        sequence: u32,
    },
    ClaimWithdrawn {
        id: Digest,
        owner: AccountAddress,
        amount: Amount,
    },
}

#[derive(Serialize, SchemaType, Reject, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContractError {
    #[from(ParseError)]
    ParseParameter,
    Unauthorized,
    InvalidConfig,
    InvalidOffer,
    InvalidCalendar,
    InvalidTerms,
    WrongAmount,
    RequestExists,
    RequestNotFound,
    NotPending,
    RequestExpired,
    TooEarly,
    TermsMismatch,
    InsufficientCapacity,
    InvalidOvertime,
    InvalidAttestation,
    AttestationExpired,
    NonceUsed,
    RegistryUnavailable,
    CredentialInactive,
    ArithmeticOverflow,
    #[from(TransferError)]
    TransferFailed,
    #[from(LogError)]
    LogFailed,
    AuditorRegistryUnavailable,
    InvalidPanel,
    PanelQuoteChanged,
    InsufficientDisputeDeposit,
    InvalidQualification,
    InvalidProfile,
    NotConfirmed,
    AuditPolicyMismatch,
    AuditCaseRejected,
    WorkNotEnabled,
    InvalidWorkPolicy,
    WrongWorkPhase,
    InvalidDelivery,
    InvalidAccessReceipt,
    InvalidInvoice,
    InvalidResolution,
    NothingClaimable,
}
