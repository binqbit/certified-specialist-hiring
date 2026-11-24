use super::*;
use auditor_interface::{AuditWindows, CaseKey};

/// Independent service signing key and delivery conditions agreed at funding.
#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkPolicy {
    pub delivery_key: PublicKeyEd25519,
    pub review_ms: u64,
    pub max_corrections: u16,
}

#[derive(Serialize, SchemaType, Clone, Debug)]
pub struct SubmitWorkRequest {
    pub funding: SubmitAuditableRequest,
    pub work_policy: WorkPolicy,
}

#[derive(Serialize, SchemaType, Clone, Debug)]
pub struct CommittedWorkPolicy {
    pub id: Digest,
    pub policy_document: Digest,
    pub windows: AuditWindows,
    pub work_policy: WorkPolicy,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkPhase {
    AwaitingConfirmation,
    Working,
    AwaitingAccess,
    Review,
    CorrectionRequested,
    Disputed,
    Closed,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub content: Digest,
    pub submitted_at: Timestamp,
    pub granted_at: Option<Timestamp>,
    pub review_ends: Option<Timestamp>,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeliveryKey {
    pub id: Digest,
    pub content: Digest,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct VersionedDelivery {
    pub agreement: Digest,
    pub previous: Option<Digest>,
    pub delivery: Delivery,
    pub correction: Option<Digest>,
}

/// The original signed booking in viewRequest remains immutable. This view
/// carries its current version and the separately accounted execution state.
#[derive(Serialize, SchemaType, Clone, Debug, PartialEq, Eq)]
pub struct WorkRecord {
    pub policy: WorkPolicy,
    pub windows: AuditWindows,
    pub agreement: Digest,
    pub version: u32,
    pub first_day: u32,
    pub last_day: u32,
    pub deadline: Timestamp,
    pub minutes: u32,
    pub price: Amount,
    pub completed_minutes: u32,
    pub phase: WorkPhase,
    pub outcome: Option<WorkOutcome>,
    pub latest_delivery: Option<Delivery>,
    pub corrections: u16,
    pub correction_reason: Option<Digest>,
    pub invoice_sequence: u32,
    pub settlement_sequence: u32,
    pub direct_settlement: Option<SettlementProposal>,
    pub pending_invoice: Option<Digest>,
    pub dispute: Option<WorkDispute>,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug)]
pub struct SubmitDelivery {
    pub id: Digest,
    pub expected_agreement: Digest,
    pub previous_delivery: Option<Digest>,
    pub content: Digest,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug)]
pub struct DeliveryRef {
    pub id: Digest,
    pub agreement: Digest,
    pub content: Digest,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug)]
pub struct AccessReceipt {
    pub id: Digest,
    pub agreement: Digest,
    pub content: Digest,
    pub granted_at: Timestamp,
    pub signature: SignatureEd25519,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug)]
pub struct RequestCorrection {
    pub delivery: DeliveryRef,
    pub reason: Digest,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClaimKey {
    pub id: Digest,
    pub account: AccountAddress,
}

/// Private change terms and any evidence are committed in 'document'.
/// The parties explicitly agree how many existing minutes still require scheduling.
#[derive(Serialize, SchemaType, Clone, Debug, PartialEq, Eq)]
pub struct ChangeInvoice {
    pub id: Digest,
    pub agreement: Digest,
    pub expected_sequence: u32,
    pub document: Digest,
    pub remaining_minutes: u32,
    pub added_minutes: u32,
    pub surcharge: Amount,
    pub first_day: u32,
    pub last_day: u32,
    pub deadline: Timestamp,
    pub overtime: Vec<Overtime>,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug)]
pub struct InvoiceRef {
    pub id: Digest,
    pub agreement: Digest,
    pub invoice: Digest,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisputeGround {
    Silence,
    Performance,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenWorkDispute {
    pub id: Digest,
    pub agreement: Digest,
    pub delivery: Option<Digest>,
    pub ground: DisputeGround,
    pub clause: Digest,
    pub evidence: Digest,
    /// The binary question includes the remedy claimed. A No decision dismisses the claim.
    pub compensation: Amount,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkDispute {
    pub key: CaseKey,
    pub claimant: AccountAddress,
    pub clause: Digest,
    pub question: Digest,
    pub ground: DisputeGround,
    pub delivery: Option<Digest>,
    pub compensation: Amount,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkOutcome {
    Accepted,
    LateAcceptance,
    Verdict(auditor_interface::BinaryDecision),
    Settlement(Digest),
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkSettlement {
    pub id: Digest,
    pub agreement: Digest,
    pub case: CaseKey,
    pub specialist_work: Amount,
    pub buyer_compensation_paid: Amount,
    pub specialist_compensation_paid: Amount,
}

/// A split of this booking's three reserves approved by both account holders.
/// Amounts are native microCCD, and the parties keep any unused deposits.
#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectSettlement {
    pub id: Digest,
    pub agreement: Digest,
    pub expected_sequence: u32,
    pub specialist_work: Amount,
    pub buyer_compensation_paid: Amount,
    pub specialist_compensation_paid: Amount,
}
#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettlementProposal {
    pub terms: DirectSettlement,
    pub digest: Digest,
    pub proposer: AccountAddress,
}
#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettlementRef {
    pub id: Digest,
    pub agreement: Digest,
    pub digest: Digest,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClaimBalance {
    pub credited: Amount,
    pub withdrawn: Amount,
}
