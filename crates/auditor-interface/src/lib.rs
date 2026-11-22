#![no_std]

use concordium_std::*;

pub const MAX_LIST_MEMBERS: usize = 128;
pub const MAX_PANEL_MEMBERS: usize = 32;
pub const MAX_LIST_NAME_BYTES: usize = 80;

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeeSchedule {
    pub first_round: Amount,
    pub repeat_round: Amount,
    pub fallback: Amount,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuditorTerms {
    pub revision: u64,
    /// Separate charges in microCCD for each possible review assignment.
    pub fees: FeeSchedule,
    pub terms_hash: [u8; 32],
    pub active: bool,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuditorRef {
    pub account: AccountAddress,
    pub revision: u64,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListKey {
    pub publisher: AccountAddress,
    pub id: u64,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListRef {
    pub key: ListKey,
    pub revision: u64,
}

impl ListRef {
    pub fn canonical(mut self) -> Self {
        self.key.publisher = self.key.publisher.get_alias_unchecked(0);
        self
    }
}

#[derive(Serialize, SchemaType, Clone, Debug, PartialEq, Eq)]
pub struct PublishList {
    pub id: u64,
    pub revision: u64,
    #[concordium(size_length = 1)]
    pub name: String,
    #[concordium(size_length = 1)]
    pub members: Vec<AccountAddress>,
}

#[derive(Serialize, SchemaType, Clone, Debug, PartialEq, Eq)]
pub struct AuditorList {
    #[concordium(size_length = 1)]
    pub name: String,
    /// Canonical account addresses in ascending byte order.
    #[concordium(size_length = 1)]
    pub members: Vec<AccountAddress>,
}

#[derive(Serialize, SchemaType, Clone, Debug, PartialEq, Eq)]
pub struct PanelSelection {
    pub list: ListRef,
    #[concordium(size_length = 1)]
    pub members: Vec<AccountAddress>,
    pub threshold: u8,
    pub fallback: AccountAddress,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuditorQuote {
    pub account: AccountAddress,
    pub revision: u64,
    pub fees: FeeSchedule,
    pub terms_hash: [u8; 32],
}

#[derive(Serialize, SchemaType, Clone, Debug, PartialEq, Eq)]
pub struct PanelQuote {
    pub list: ListRef,
    /// Main reviewers in the order selected by the buyer.
    #[concordium(size_length = 1)]
    pub members: Vec<AuditorQuote>,
    pub threshold: u8,
    pub fallback: AuditorQuote,
    pub first_round_fee: Amount,
    pub repeat_round_fee: Amount,
    /// Upper bound covering both panel rounds and the separately selected arbitrator.
    pub arbitration_budget: Amount,
}
