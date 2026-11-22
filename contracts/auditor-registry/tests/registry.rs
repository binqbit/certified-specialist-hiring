use std::path::{Path, PathBuf};

use auditor_registry::*;
use concordium_smart_contract_testing::*;
use concordium_std::{Deserial, Serial};

#[path = "cases/mod.rs"]
mod cases;

const fn account(id: u8) -> AccountAddress {
    AccountAddress([id; 32]).get_alias_unchecked(0)
}

const PUBLISHER: AccountAddress = account(1);
const OTHER_PUBLISHER: AccountAddress = account(2);
const AUDITOR_A: AccountAddress = account(3);
const AUDITOR_B: AccountAddress = account(4);
const AUDITOR_C: AccountAddress = account(5);
const FALLBACK: AccountAddress = account(6);
const SIGNER: Signer = Signer::with_one_key();

struct Registry {
    chain: Chain,
    address: ContractAddress,
}

fn init_registry(chain: &mut Chain, module: ModuleReference) -> ContractAddress {
    chain
        .contract_init(
            SIGNER,
            PUBLISHER,
            Energy::from(500_000),
            InitContractPayload {
                mod_ref: module,
                init_name: OwnedContractName::new_unchecked("init_auditor_registry".into()),
                param: OwnedParameter::empty(),
                amount: Amount::zero(),
            },
        )
        .expect("initialize auditor registry")
        .contract_address
}

impl Registry {
    fn new() -> Self {
        let mut chain = Chain::new();
        for owner in [
            PUBLISHER,
            OTHER_PUBLISHER,
            AUDITOR_A,
            AUDITOR_B,
            AUDITOR_C,
            FALLBACK,
        ] {
            chain.create_account(Account::new(owner, Amount::from_ccd(200)));
        }
        let module_path = std::env::var_os(CONTRACT_MODULE_OUTPUT_PATH_ENV_VAR)
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../target/concordium/auditor-registry.wasm.v1")
            });
        let module = chain
            .module_deploy_v1(
                SIGNER,
                PUBLISHER,
                module_load_v1(module_path).expect("load auditor registry Wasm"),
            )
            .expect("deploy auditor registry");
        let address = init_registry(&mut chain, module.module_reference);
        Self { chain, address }
    }

    fn payload(&self, entrypoint: &str, input: &impl Serial) -> UpdateContractPayload {
        UpdateContractPayload {
            address: self.address,
            receive_name: OwnedReceiveName::new(format!("auditor_registry.{entrypoint}")).unwrap(),
            message: OwnedParameter::from_serial(input).unwrap(),
            amount: Amount::zero(),
        }
    }

    fn update(
        &mut self,
        sender: AccountAddress,
        entrypoint: &str,
        input: &impl Serial,
    ) -> Result<ContractInvokeSuccess, ContractInvokeError> {
        self.chain.contract_update(
            SIGNER,
            sender,
            Address::Account(sender),
            Energy::from(500_000),
            self.payload(entrypoint, input),
        )
    }

    fn assert_event(&self, update: &ContractInvokeSuccess, expected: RegistryEvent) {
        let events: Vec<RegistryEvent> = update
            .events()
            .filter(|(address, _)| *address == self.address)
            .flat_map(|(_, events)| events.iter())
            .map(|event| event.parse().unwrap())
            .collect();
        assert_eq!(events, [expected]);
    }

    fn view<T: Deserial>(
        &self,
        entrypoint: &str,
        input: &impl Serial,
    ) -> Result<T, ContractInvokeError> {
        self.chain
            .contract_invoke(
                PUBLISHER,
                Address::Account(PUBLISHER),
                Energy::from(500_000),
                self.payload(entrypoint, input),
            )
            .map(|outcome| outcome.parse_return_value().expect("decode registry view"))
    }
}

fn rejected<T: std::fmt::Debug>(result: Result<T, ContractInvokeError>, expected: RegistryError) {
    let error = result.expect_err("expected registry rejection");
    assert_eq!(error.parse_return_value(), Ok(expected), "{error:?}");
}

fn terms(revision: u64, fee: u64) -> AuditorTerms {
    AuditorTerms {
        revision,
        fees: FeeSchedule {
            first_round: Amount::from_micro_ccd(fee),
            repeat_round: Amount::from_micro_ccd(fee / 3),
            fallback: Amount::from_micro_ccd(fee.saturating_mul(2)),
        },
        terms_hash: [revision as u8; 32],
        active: true,
    }
}

fn list_ref(publisher: AccountAddress, id: u64, revision: u64) -> ListRef {
    ListRef {
        key: ListKey { publisher, id },
        revision,
    }
}

fn publication(id: u64, revision: u64, members: &[AccountAddress]) -> PublishList {
    PublishList {
        id,
        revision,
        name: "Software assurance".into(),
        members: members.to_vec(),
    }
}

fn selection() -> PanelSelection {
    PanelSelection {
        list: list_ref(PUBLISHER, 8, 1),
        members: vec![AUDITOR_A, AUDITOR_B, AUDITOR_C],
        threshold: 2,
        fallback: FALLBACK,
    }
}

fn quoted(account: AccountAddress, terms: &AuditorTerms) -> AuditorQuote {
    AuditorQuote {
        account,
        revision: terms.revision,
        fees: terms.fees,
        terms_hash: terms.terms_hash,
    }
}

impl Registry {
    fn with_auditors() -> Self {
        let mut registry = Self::new();
        for (account, fee) in [
            (AUDITOR_A, 12),
            (AUDITOR_B, 18),
            (AUDITOR_C, 30),
            (FALLBACK, 55),
        ] {
            registry
                .update(account, "setAuditor", &terms(1, fee))
                .unwrap();
        }
        registry
    }

    fn with_list() -> Self {
        let mut registry = Self::with_auditors();
        registry
            .update(
                PUBLISHER,
                "publishList",
                &publication(8, 1, &[AUDITOR_C, AUDITOR_A, FALLBACK, AUDITOR_B]),
            )
            .unwrap();
        registry
    }
}

#[test]
fn auditors_control_their_own_versioned_terms_across_aliases() {
    let mut registry = Registry::new();
    let alias = AUDITOR_A.get_alias_unchecked(7);
    assert_eq!(
        registry
            .view::<Option<AuditorTerms>>("viewAuditor", &alias)
            .unwrap(),
        None
    );
    let original = terms(1, 25);
    let result = registry.update(alias, "setAuditor", &original).unwrap();
    registry.assert_event(
        &result,
        RegistryEvent::AuditorPublished {
            account: AUDITOR_A,
            revision: 1,
        },
    );
    let retired = AuditorTerms {
        active: false,
        ..terms(2, 10)
    };
    registry.update(AUDITOR_A, "setAuditor", &retired).unwrap();
    let other = terms(1, 0);
    registry.update(AUDITOR_B, "setAuditor", &other).unwrap();
    for revision in [1, 2] {
        rejected(
            registry.update(alias, "setAuditor", &terms(revision, 150)),
            RegistryError::InvalidRevision,
        );
    }
    rejected(
        registry.update(
            alias,
            "setAuditor",
            &AuditorTerms {
                terms_hash: [0; 32],
                ..terms(3, 5)
            },
        ),
        RegistryError::InvalidTerms,
    );
    assert_eq!(
        registry
            .view::<Option<AuditorTerms>>("viewAuditor", &alias)
            .unwrap(),
        Some(retired)
    );
    assert_eq!(
        registry
            .view::<Option<AuditorTerms>>("viewAuditor", &AUDITOR_B)
            .unwrap(),
        Some(other)
    );
    assert_eq!(
        registry
            .view::<Option<AuditorTerms>>(
                "viewAuditorRevision",
                &AuditorRef {
                    account: alias,
                    revision: 1
                }
            )
            .unwrap(),
        Some(original)
    );
    assert_eq!(
        registry
            .view::<Option<AuditorTerms>>(
                "viewAuditorRevision",
                &AuditorRef {
                    account: alias,
                    revision: 3
                }
            )
            .unwrap(),
        None
    );
}

#[test]
fn publishers_have_independent_lists_and_cannot_replace_prior_versions() {
    let mut registry = Registry::with_auditors();
    let first = publication(5, 1, &[AUDITOR_B, AUDITOR_A.get_alias_unchecked(7)]);
    let other = publication(5, 1, &[FALLBACK]);
    registry.update(PUBLISHER, "publishList", &first).unwrap();
    registry
        .update(OTHER_PUBLISHER, "publishList", &other)
        .unwrap();
    registry
        .update(PUBLISHER, "publishList", &publication(7, 1, &[AUDITOR_C]))
        .unwrap();
    let publisher_alias = PUBLISHER.get_alias_unchecked(15);
    let mut next = publication(5, 3, &[AUDITOR_C, FALLBACK]);
    next.name = "Updated review team".into();
    let result = registry
        .update(publisher_alias, "publishList", &next)
        .unwrap();
    registry.assert_event(
        &result,
        RegistryEvent::ListPublished {
            list: list_ref(PUBLISHER, 5, 3),
        },
    );
    rejected(
        registry.update(PUBLISHER, "publishList", &first),
        RegistryError::InvalidRevision,
    );
    for (reference, name, members) in [
        (
            list_ref(publisher_alias, 5, 1),
            first.name.as_str(),
            vec![AUDITOR_A, AUDITOR_B],
        ),
        (
            list_ref(PUBLISHER, 5, 3),
            next.name.as_str(),
            vec![AUDITOR_C, FALLBACK],
        ),
        (
            list_ref(OTHER_PUBLISHER, 5, 1),
            other.name.as_str(),
            vec![FALLBACK],
        ),
        (
            list_ref(PUBLISHER, 7, 1),
            first.name.as_str(),
            vec![AUDITOR_C],
        ),
    ] {
        assert!(registry.view::<bool>("hasList", &reference).unwrap());
        assert_eq!(
            registry
                .view::<Option<AuditorList>>("viewList", &reference)
                .unwrap(),
            Some(AuditorList {
                name: name.into(),
                members
            })
        );
    }
    for missing in [
        list_ref(PUBLISHER, 5, 2),
        list_ref(OTHER_PUBLISHER, 5, 2),
        list_ref(OTHER_PUBLISHER, 7, 1),
    ] {
        assert!(!registry.view::<bool>("hasList", &missing).unwrap());
    }
    for (publisher, tip) in [(PUBLISHER, 3), (OTHER_PUBLISHER, 1)] {
        assert_eq!(
            registry
                .view::<Option<u64>>("viewListRevision", &ListKey { publisher, id: 5 })
                .unwrap(),
            Some(tip)
        );
    }
}

#[test]
fn malformed_list_revisions_leave_the_previous_tip_intact() {
    let mut registry = Registry::with_list();
    let valid = publication(8, 2, &[AUDITOR_A, AUDITOR_B]);
    for invalid in [
        PublishList {
            name: "  ".into(),
            ..valid.clone()
        },
        PublishList {
            name: "я".repeat(41),
            ..valid.clone()
        },
        PublishList {
            members: vec![],
            ..valid.clone()
        },
        PublishList {
            members: vec![AUDITOR_A, AUDITOR_A.get_alias_unchecked(17)],
            ..valid.clone()
        },
        PublishList {
            members: vec![AUDITOR_A; 129],
            ..valid.clone()
        },
    ] {
        rejected(
            registry.update(PUBLISHER, "publishList", &invalid),
            RegistryError::InvalidList,
        );
        assert_eq!(
            registry
                .view::<Option<u64>>("viewListRevision", &selection().list.key)
                .unwrap(),
            Some(1)
        );
        assert_eq!(
            registry
                .view::<Option<AuditorList>>("viewList", &list_ref(PUBLISHER, 8, 2))
                .unwrap(),
            None
        );
    }
    rejected(
        registry.update(
            PUBLISHER,
            "publishList",
            &PublishList {
                members: vec![OTHER_PUBLISHER],
                ..valid.clone()
            },
        ),
        RegistryError::UnknownAuditor,
    );
    registry.update(PUBLISHER, "publishList", &valid).unwrap();
}

#[test]
fn quotes_pin_list_revision_panel_order_threshold_and_each_current_fee() {
    let mut registry = Registry::with_list();
    let mut choice = selection();
    choice.members = vec![AUDITOR_C.get_alias_unchecked(42), AUDITOR_A, AUDITOR_B];
    choice.fallback = FALLBACK.get_alias_unchecked(1);
    choice.threshold = 3;
    let quote: PanelQuote = registry.view("quotePanel", &choice).unwrap();
    assert_eq!(
        quote,
        PanelQuote {
            list: selection().list,
            members: vec![
                quoted(AUDITOR_C, &terms(1, 30)),
                quoted(AUDITOR_A, &terms(1, 12)),
                quoted(AUDITOR_B, &terms(1, 18))
            ],
            threshold: 3,
            fallback: quoted(FALLBACK, &terms(1, 55)),
            first_round_fee: Amount::from_micro_ccd(60),
            repeat_round_fee: Amount::from_micro_ccd(20),
            arbitration_budget: Amount::from_micro_ccd(190),
        }
    );
    let replacement = publication(8, 2, &[AUDITOR_C, FALLBACK]);
    registry
        .update(PUBLISHER, "publishList", &replacement)
        .unwrap();
    assert_eq!(
        registry.view::<PanelQuote>("quotePanel", &choice).unwrap(),
        quote
    );
    let second_list = PanelSelection {
        list: list_ref(PUBLISHER, 8, 2),
        ..choice.clone()
    };
    rejected(
        registry.view::<PanelQuote>("quotePanel", &second_list),
        RegistryError::InvalidPanel,
    );
    registry
        .update(AUDITOR_A, "setAuditor", &terms(2, 16))
        .unwrap();
    let new_quote: PanelQuote = registry.view("quotePanel", &choice).unwrap();
    assert_eq!(new_quote.members[1], quoted(AUDITOR_A, &terms(2, 16)));
    assert_eq!(new_quote.first_round_fee, Amount::from_micro_ccd(64));
    assert_eq!(new_quote.repeat_round_fee, Amount::from_micro_ccd(21));
    assert_eq!(new_quote.arbitration_budget, Amount::from_micro_ccd(195));
    assert_eq!(new_quote.fallback, quote.fallback);
    assert_eq!(
        registry.chain.contract_balance(registry.address),
        Some(Amount::zero())
    );
}

#[test]
fn quotes_validate_nonempty_distinct_members_fallback_membership_and_strict_majority() {
    let registry = Registry::with_list();
    let chosen = selection();
    for (members, threshold, fallback) in [
        (vec![], 0, FALLBACK),
        (vec![AUDITOR_A, AUDITOR_B], 1, FALLBACK),
        (vec![AUDITOR_A, AUDITOR_B, AUDITOR_C], 4, FALLBACK),
        (
            vec![AUDITOR_A, AUDITOR_A.get_alias_unchecked(1)],
            2,
            FALLBACK,
        ),
        (vec![AUDITOR_B], 1, AUDITOR_B.get_alias_unchecked(99)),
        (vec![PUBLISHER], 1, FALLBACK),
        (vec![AUDITOR_C], 1, PUBLISHER),
    ] {
        let invalid = PanelSelection {
            list: chosen.list,
            members,
            threshold,
            fallback,
        };
        rejected(
            registry.view::<PanelQuote>("quotePanel", &invalid),
            RegistryError::InvalidPanel,
        );
    }
    for (members, threshold) in [
        (vec![AUDITOR_B], 1),
        (vec![AUDITOR_A, AUDITOR_B], 2),
        (vec![AUDITOR_C, AUDITOR_A, AUDITOR_B], 2),
    ] {
        let valid = PanelSelection {
            list: chosen.list,
            members,
            threshold,
            fallback: FALLBACK,
        };
        let quote: PanelQuote = registry.view("quotePanel", &valid).unwrap();
        assert_eq!(quote.members.len(), valid.members.len());
        assert_eq!(quote.threshold, threshold);
    }
}

#[test]
fn unavailable_auditors_in_either_role_stop_new_quotes() {
    let mut registry = Registry::with_list();
    let choice = selection();
    for account in [AUDITOR_A, FALLBACK] {
        registry
            .update(
                account,
                "setAuditor",
                &AuditorTerms {
                    active: false,
                    ..terms(2, 8)
                },
            )
            .unwrap();
        rejected(
            registry.view::<PanelQuote>("quotePanel", &choice),
            RegistryError::AuditorUnavailable,
        );
        let overlapping_roles = PanelSelection {
            members: vec![account],
            threshold: 1,
            fallback: account.get_alias_unchecked(15),
            list: choice.list,
        };
        rejected(
            registry.view::<PanelQuote>("quotePanel", &overlapping_roles),
            RegistryError::InvalidPanel,
        );
        registry
            .update(account, "setAuditor", &terms(3, 8))
            .unwrap();
        assert!(registry.view::<PanelQuote>("quotePanel", &choice).is_ok());
    }
}

#[test]
fn every_selected_round_fits_the_budget_and_unused_rates_do_not_enter_the_sum() {
    let mut registry = Registry::with_list();
    let choice = selection();
    let limit = Amount::from_micro_ccd(u64::MAX);
    let free = Amount::zero();
    let schedule = |revision, first_round, repeat_round, fallback| AuditorTerms {
        fees: FeeSchedule {
            first_round,
            repeat_round,
            fallback,
        },
        ..terms(revision, 0)
    };
    // Main members never charge their fallback fee; the alternate never charges panel fees.
    registry
        .update(AUDITOR_A, "setAuditor", &schedule(2, free, free, limit))
        .unwrap();
    registry
        .update(FALLBACK, "setAuditor", &schedule(2, limit, limit, free))
        .unwrap();
    let quote: PanelQuote = registry.view("quotePanel", &choice).unwrap();
    assert_eq!(quote.arbitration_budget, Amount::from_micro_ccd(64));
    for (revision, first, repeat) in [(3, limit, free), (4, free, limit)] {
        registry
            .update(
                AUDITOR_A,
                "setAuditor",
                &schedule(revision, first, repeat, free),
            )
            .unwrap();
        rejected(
            registry.view::<PanelQuote>("quotePanel", &choice),
            RegistryError::ArithmeticOverflow,
        );
    }
    registry
        .update(AUDITOR_A, "setAuditor", &schedule(5, free, free, free))
        .unwrap();
    registry
        .update(FALLBACK, "setAuditor", &schedule(3, free, free, limit))
        .unwrap();
    rejected(
        registry.view::<PanelQuote>("quotePanel", &choice),
        RegistryError::ArithmeticOverflow,
    );
}

#[test]
fn panel_size_limit_accepts_distinct_members_at_the_boundary() {
    let mut registry = Registry::new();
    let mut list_members: Vec<_> = (10..137).map(account).collect();
    for &auditor in &list_members {
        registry
            .chain
            .create_account(Account::new(auditor, Amount::from_ccd(200)));
        registry
            .update(auditor, "setAuditor", &terms(1, 1))
            .unwrap();
    }
    registry
        .update(FALLBACK, "setAuditor", &terms(1, 3))
        .unwrap();
    let members = list_members.iter().rev().take(33).copied().collect();
    list_members.push(FALLBACK);
    registry
        .update(PUBLISHER, "publishList", &publication(8, 1, &list_members))
        .unwrap();
    let mut proposed = PanelSelection {
        list: selection().list,
        members,
        threshold: 17,
        fallback: FALLBACK,
    };
    rejected(
        registry.view::<PanelQuote>("quotePanel", &proposed),
        RegistryError::InvalidPanel,
    );
    proposed.members.pop();
    let quote: PanelQuote = registry.view("quotePanel", &proposed).unwrap();
    assert_eq!(quote.members.len(), 32);
    assert_eq!(quote.first_round_fee, Amount::from_micro_ccd(32));
    assert_eq!(quote.repeat_round_fee, Amount::zero());
    assert_eq!(quote.arbitration_budget, Amount::from_micro_ccd(38));
}

#[test]
fn account_roles_cannot_be_published_by_a_contract_on_behalf_of_its_invoker() {
    let mut registry = Registry::with_list();
    let role = registry.payload("setAuditor", &terms(1, 500));
    let list = registry.payload("publishList", &publication(8, 2, &[AUDITOR_A]));
    for action in [role, list] {
        rejected(
            registry.chain.contract_update(
                SIGNER,
                PUBLISHER,
                Address::Contract(registry.address),
                Energy::from(500_000),
                action,
            ),
            RegistryError::Unauthorized,
        );
    }
    assert_eq!(
        registry
            .view::<Option<AuditorTerms>>("viewAuditor", &PUBLISHER)
            .unwrap(),
        None
    );
    assert_eq!(
        registry
            .view::<Option<u64>>("viewListRevision", &selection().list.key)
            .unwrap(),
        Some(1)
    );
}
