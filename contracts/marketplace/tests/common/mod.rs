#[allow(dead_code)]
pub mod audit;

use std::path::{Path, PathBuf};

use auditor_interface::{
    AuditorTerms, FeeSchedule, ListKey, ListRef, PanelQuote, PanelSelection, PublishList,
};
use concordium_smart_contract_testing::*;
use concordium_std::{to_bytes, Deserial, PublicKeyEd25519, Serial, Serialize, SignatureEd25519};
use ed25519_dalek::{Signer as _, SigningKey};
use marketplace::*;
use sha2::{Digest as _, Sha256};

pub const ISSUER: AccountAddress = AccountAddress([1; 32]).get_alias_unchecked(0);
pub const BUYER: AccountAddress = AccountAddress([2; 32]).get_alias_unchecked(0);
pub const SPECIALIST: AccountAddress = AccountAddress([3; 32]).get_alias_unchecked(0);
pub const OTHER_BUYER: AccountAddress = AccountAddress([4; 32]).get_alias_unchecked(0);
pub const AUDITOR: AccountAddress = AccountAddress([5; 32]).get_alias_unchecked(0);
pub const FALLBACK: AccountAddress = AccountAddress([6; 32]).get_alias_unchecked(0);
pub const LIST: ListRef = ListRef {
    key: ListKey {
        publisher: ISSUER,
        id: 1,
    },
    revision: 1,
};
pub const FIRST_DAY: u32 = 20_000;
pub const DAY_MS: u64 = 86_400_000;
pub const WORK: Amount = Amount::from_micro_ccd(320_000);
pub const BUYER_DEPOSIT: Amount = Amount::from_micro_ccd(30_000);
pub const SPECIALIST_DEPOSIT: Amount = Amount::from_micro_ccd(40_000);
pub const INITIAL_PAYMENT: Amount = Amount::from_micro_ccd(350_000);
const TX_SIGNER: Signer = Signer::with_one_key();

fn energy() -> Energy {
    Energy::from(500_000)
}

pub const fn start_of(day: u32) -> Timestamp {
    Timestamp::from_timestamp_millis(day as u64 * DAY_MS)
}

pub fn payload(
    address: ContractAddress,
    receive_name: &str,
    amount: Amount,
    input: &impl Serial,
) -> UpdateContractPayload {
    UpdateContractPayload {
        address,
        receive_name: OwnedReceiveName::new(receive_name.into()).expect("receive name"),
        message: OwnedParameter::from_serial(input).expect("valid parameter encoding"),
        amount,
    }
}

fn initialize(
    chain: &mut Chain,
    module: impl AsRef<Path>,
    name: &str,
    input: &impl Serial,
) -> ContractAddress {
    let deployed = chain
        .module_deploy_v1(
            TX_SIGNER,
            ISSUER,
            module_load_v1(module).expect("load V1 Wasm module"),
        )
        .expect("deploy Wasm module");
    init_instance(chain, deployed.module_reference, name, input)
}

pub fn init_instance(
    chain: &mut Chain,
    module: ModuleReference,
    name: &str,
    input: &impl Serial,
) -> ContractAddress {
    chain
        .contract_init(
            TX_SIGNER,
            ISSUER,
            energy(),
            InitContractPayload {
                mod_ref: module,
                init_name: OwnedContractName::new(name.into()).expect("init name"),
                param: OwnedParameter::from_serial(input).expect("init parameter"),
                amount: Amount::zero(),
            },
        )
        .expect("initialize contract")
        .contract_address
}

// This is the public CIS-4 encoding used by the pinned Concordium fixture.
#[derive(Serialize)]
struct MetadataUrl {
    #[concordium(size_length = 2)]
    url: String,
    hash: Option<[u8; 32]>,
}

impl MetadataUrl {
    fn registry() -> Self {
        Self {
            url: "https://example.invalid/certification.json".into(),
            hash: Some([5; 32]),
        }
    }
}

#[derive(Serialize)]
struct RegistryInit {
    issuer_metadata: MetadataUrl,
    #[concordium(size_length = 1)]
    credential_type: String,
    schema: MetadataUrl,
    issuer_account: Option<AccountAddress>,
    issuer_key: PublicKeyEd25519,
    #[concordium(size_length = 1)]
    revocation_keys: Vec<PublicKeyEd25519>,
}

pub fn registry_parameters(
    issuer_account: Option<AccountAddress>,
    issuer_key: PublicKeyEd25519,
    credential_type: &str,
) -> impl Serial {
    RegistryInit {
        issuer_metadata: MetadataUrl::registry(),
        credential_type: credential_type.to_owned(),
        schema: MetadataUrl::registry(),
        issuer_account,
        issuer_key,
        revocation_keys: vec![],
    }
}

#[derive(Serialize)]
struct RegisterCredential {
    holder_id: PublicKeyEd25519,
    holder_revocable: bool,
    valid_from: Timestamp,
    valid_until: Option<Timestamp>,
    metadata_url: MetadataUrl,
    #[concordium(size_length = 2)]
    auxiliary_data: Vec<u8>,
}

#[derive(Serialize)]
struct RevokeCredential {
    credential_id: PublicKeyEd25519,
    reason: Option<RevocationReason>,
    #[concordium(size_length = 2)]
    auxiliary_data: Vec<u8>,
}

#[derive(Serialize)]
struct RevocationReason {
    #[concordium(size_length = 1)]
    reason: String,
}

pub fn assert_rejected(result: ContractInvokeError, expected: ContractError) {
    assert_eq!(result.parse_return_value(), Ok(expected), "{result:?}");
}

pub struct Fixture {
    pub chain: Chain,
    pub address: ContractAddress,
    pub config: Config,
    pub holder: PublicKeyEd25519,
    pub qualification: Digest,
    pub policy: QualificationPolicy,
    pub registry: ContractAddress,
    verifier: SigningKey,
}

impl Fixture {
    pub fn new() -> Self {
        let mut chain = Chain::new_with_time(start_of(FIRST_DAY));
        for account in [ISSUER, BUYER, SPECIALIST, OTHER_BUYER, AUDITOR, FALLBACK] {
            chain.create_account(Account::new(account, Amount::from_ccd(100)));
        }

        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let registry = initialize(
            &mut chain,
            repo.join("tests/fixtures/cis4/credential-registry.wasm.v1"),
            "init_credential_registry",
            &registry_parameters(
                None,
                PublicKeyEd25519(SigningKey::from_bytes(&[7; 32]).verifying_key().to_bytes()),
                "SyntheticQualification",
            ),
        );
        let auditors = initialize(
            &mut chain,
            repo.join("target/concordium/audit.wasm.v1"),
            "init_auditor_registry",
            &(),
        );
        let verifier = SigningKey::from_bytes(&[9; 32]);
        let policy = QualificationPolicy {
            registry,
            registry_module: chain.contracts[&registry].module_reference,
            issuer_key: PublicKeyEd25519(
                SigningKey::from_bytes(&[7; 32]).verifying_key().to_bytes(),
            ),
            schema_hash: [5; 32],
            credential_type: "SyntheticQualification".into(),
            qualification_code: "DATA_QA_V1".into(),
        };
        let qualification = Sha256::digest(qualification_message(&policy)).into();
        let config = Config {
            network: [8; 32],
            auditor_registry: auditors,
            auditor_registry_module: chain.contracts[&auditors].module_reference,
            verifier: PublicKeyEd25519(verifier.verifying_key().to_bytes()),
        };
        let marketplace_module = std::env::var_os(CONTRACT_MODULE_OUTPUT_PATH_ENV_VAR)
            .map(PathBuf::from)
            .unwrap_or_else(|| repo.join("target/concordium/marketplace.wasm.v1"));
        let address = initialize(&mut chain, marketplace_module, "init_marketplace", &config);
        let holder = PublicKeyEd25519(SigningKey::from_bytes(&[6; 32]).verifying_key().to_bytes());
        let mut fixture = Self {
            chain,
            address,
            config,
            holder,
            registry,
            qualification,
            policy,
            verifier,
        };
        for code in ["DATA_QA_V1", "OTHER_V1"] {
            let item = QualificationPolicy {
                qualification_code: code.into(),
                ..fixture.policy.clone()
            };
            fixture
                .call(ISSUER, "publishQualification", Amount::zero(), &item)
                .expect("publish CIS-4 program");
        }
        fixture.register(holder, start_of(FIRST_DAY), None);
        fixture.set_auditor(AUDITOR, 1, [700, 400, 1_000]);
        fixture.set_auditor(FALLBACK, 1, [900, 500, 1_200]);
        fixture.publish_list(LIST, vec![AUDITOR, FALLBACK]);
        fixture.set_offer(1, true);
        fixture
    }

    pub fn registry_call(
        &mut self,
        actor: AccountAddress,
        endpoint: &str,
        value: &impl Serial,
    ) -> ContractInvokeSuccess {
        self.chain
            .contract_update(
                TX_SIGNER,
                actor,
                Address::Account(actor),
                energy(),
                payload(
                    self.config.auditor_registry,
                    &format!("auditor_registry.{endpoint}"),
                    Amount::zero(),
                    value,
                ),
            )
            .expect("update the auditor registry")
    }

    pub fn set_auditor(&mut self, account: AccountAddress, revision: u64, rates: [u64; 3]) {
        self.registry_call(
            account,
            "setAuditor",
            &AuditorTerms {
                revision,
                fees: FeeSchedule {
                    first_round: Amount::from_micro_ccd(rates[0]),
                    repeat_round: Amount::from_micro_ccd(rates[1]),
                    fallback: Amount::from_micro_ccd(rates[2]),
                },
                terms_hash: [account.0[0]; 32],
                active: true,
            },
        );
    }

    pub fn publish_list(&mut self, list: ListRef, members: Vec<AccountAddress>) {
        self.registry_call(
            list.key.publisher,
            "publishList",
            &PublishList {
                id: list.key.id,
                revision: list.revision,
                name: "Technical reviewers".to_owned(),
                members,
            },
        );
    }

    pub fn selection(&self) -> PanelSelection {
        PanelSelection {
            list: LIST,
            members: vec![AUDITOR],
            threshold: 1,
            fallback: FALLBACK,
        }
    }

    pub fn quote(&self, selection: &PanelSelection) -> PanelQuote {
        self.chain
            .contract_invoke(
                BUYER,
                Address::Account(BUYER),
                energy(),
                payload(
                    self.config.auditor_registry,
                    "auditor_registry.quotePanel",
                    Amount::zero(),
                    selection,
                ),
            )
            .expect("quote available panel")
            .parse_return_value()
            .expect("decode panel quote")
    }

    pub fn quote_digest(&self, selection: &PanelSelection) -> Digest {
        Sha256::new()
            .chain_update(b"CSH:panel:v1")
            .chain_update(to_bytes(&(
                self.config.auditor_registry,
                self.config.auditor_registry_module,
                self.quote(selection),
            )))
            .finalize()
            .into()
    }

    pub fn call(
        &mut self,
        actor: AccountAddress,
        endpoint: &str,
        amount: Amount,
        input: &impl Serial,
    ) -> Result<ContractInvokeSuccess, ContractInvokeError> {
        self.chain.contract_update(
            TX_SIGNER,
            actor,
            Address::Account(actor),
            energy(),
            payload(
                self.address,
                &format!("marketplace.{endpoint}"),
                amount,
                input,
            ),
        )
    }

    pub fn register(
        &mut self,
        holder_id: PublicKeyEd25519,
        valid_from: Timestamp,
        valid_until: Option<Timestamp>,
    ) {
        self.register_with_issuer(self.registry, ISSUER, holder_id, valid_from, valid_until);
    }

    pub fn register_with_issuer(
        &mut self,
        registry: ContractAddress,
        issuer: AccountAddress,
        holder_id: PublicKeyEd25519,
        valid_from: Timestamp,
        valid_until: Option<Timestamp>,
    ) {
        self.chain
            .contract_update(
                TX_SIGNER,
                issuer,
                Address::Account(issuer),
                energy(),
                payload(
                    registry,
                    "credential_registry.registerCredential",
                    Amount::zero(),
                    &RegisterCredential {
                        holder_id,
                        holder_revocable: false,
                        valid_from,
                        valid_until,
                        metadata_url: MetadataUrl::registry(),
                        auxiliary_data: vec![],
                    },
                ),
            )
            .expect("issue a synthetic CIS-4 credential through the issuer");
    }

    pub fn revoke(&mut self) {
        self.chain
            .contract_update(
                TX_SIGNER,
                ISSUER,
                Address::Account(ISSUER),
                energy(),
                payload(
                    self.registry,
                    "credential_registry.revokeCredentialIssuer",
                    Amount::zero(),
                    &RevokeCredential {
                        credential_id: self.holder,
                        reason: None,
                        auxiliary_data: vec![],
                    },
                ),
            )
            .expect("issuer can revoke the credential");
    }

    pub fn set_offer(&mut self, revision: u64, enabled: bool) {
        self.call(
            SPECIALIST,
            "setOffer",
            Amount::zero(),
            &SetOffer {
                revision,
                enabled,
                trusted_list: LIST,
            },
        )
        .expect("publish offer");
    }

    pub fn set_day(&mut self, day: u32, free_minutes: u32) {
        self.call(
            SPECIALIST,
            "setDayAvailability",
            Amount::zero(),
            &DayAvailability {
                day,
                starts_at: start_of(day),
                ends_at: start_of(day + 1),
                free_minutes,
            },
        )
        .expect("publish availability");
    }

    pub fn terms(&self, last_day: u32, minutes: u32) -> Terms {
        Terms {
            specialist: SPECIALIST,
            offer_revision: 1,
            agreement_hash: [0xa; 32],
            policy_hash: [0xb; 32],
            first_day: FIRST_DAY,
            last_day,
            deadline: start_of(last_day + 1),
            expires_at: self
                .chain
                .block_time()
                .checked_add(Duration::from_hours(1))
                .unwrap(),
            minutes,
            work_price: WORK,
            buyer_deposit: BUYER_DEPOSIT,
            specialist_deposit: SPECIALIST_DEPOSIT,
            panel_digest: self.quote_digest(&self.selection()),
            qualification: self.qualification,
        }
    }

    pub fn request_params(
        &self,
        buyer: AccountAddress,
        salt_byte: u8,
        terms: Terms,
    ) -> SubmitRequest {
        let salt = [salt_byte; 32];
        let id = Sha256::new()
            .chain_update(b"CSH:request:v1")
            .chain_update(buyer.get_alias_unchecked(0).0)
            .chain_update(salt)
            .finalize()
            .into();
        SubmitRequest {
            id,
            salt,
            terms,
            panel: self.selection(),
        }
    }

    pub fn submit(&mut self, buyer: AccountAddress, salt: u8, terms: Terms) -> [u8; 32] {
        let input = self.request_params(buyer, salt, terms);
        let outcome = self
            .call(buyer, "submitRequest", INITIAL_PAYMENT, &input)
            .expect("submit pending request");
        let stored = self.request(input.id);
        let expected_terms: Digest = Sha256::new()
            .chain_update(b"CSH:terms:v3")
            .chain_update(to_bytes(&(
                buyer.get_alias_unchecked(0),
                Terms {
                    specialist: terms.specialist.get_alias_unchecked(0),
                    ..terms
                },
            )))
            .finalize()
            .into();
        assert_eq!(stored.terms_digest, expected_terms);

        let expected = Event::RequestSubmitted {
            id: input.id,
            buyer: buyer.get_alias_unchecked(0),
            specialist: SPECIALIST,
            terms_digest: stored.terms_digest,
            work: WORK,
            buyer_deposit: BUYER_DEPOSIT,
        };
        self.assert_event(&outcome, expected);

        input.id
    }

    pub fn confirm_params(&self, id: [u8; 32], nonce: u8) -> ConfirmRequest {
        let mut input = ConfirmRequest {
            id,
            terms_digest: self.request(id).terms_digest,
            attestation: Attestation {
                holder: self.holder,
                nonce: [nonce; 32],
                expires_at: self
                    .chain
                    .block_time()
                    .checked_add(Duration::from_minutes(1))
                    .unwrap(),
                signature: SignatureEd25519([0; 64]),
            },
            overtime: vec![],
        };
        self.sign(&mut input, &self.config, self.address);
        input
    }

    pub fn sign(&self, input: &mut ConfirmRequest, config: &Config, contract: ContractAddress) {
        let bytes = attestation_message(
            config,
            contract,
            input.id,
            input.terms_digest,
            self.qualification,
            &input.attestation,
        );
        input.attestation.signature = SignatureEd25519(self.verifier.sign(&bytes).to_bytes());
    }

    pub fn confirm(&mut self, input: &ConfirmRequest) -> ContractInvokeSuccess {
        let outcome = self
            .call(SPECIALIST, "confirmRequest", SPECIALIST_DEPOSIT, input)
            .expect("confirm booking");
        self.assert_event(
            &outcome,
            Event::RequestConfirmed {
                id: input.id,
                terms_digest: input.terms_digest,
                specialist_deposit: SPECIALIST_DEPOSIT,
            },
        );
        outcome
    }

    pub fn assert_event(&self, outcome: &ContractInvokeSuccess, expected: Event) {
        let events: Vec<Event> = outcome
            .events()
            .filter(|(address, _)| *address == self.address)
            .flat_map(|(_, events)| events.iter())
            .map(|event| event.parse().expect("decode marketplace event"))
            .collect();
        assert_eq!(events, vec![expected]);
    }

    pub fn balance(&self) -> Amount {
        self.chain
            .contract_balance(self.address)
            .expect("contract balance")
    }

    pub fn account_balance(&self, buyer: AccountAddress) -> Amount {
        self.chain
            .account_balance_available(buyer)
            .expect("account balance")
    }

    pub fn view<T: Deserial>(
        &self,
        endpoint: &str,
        input: &impl Serial,
    ) -> Result<T, ContractInvokeError> {
        self.chain
            .contract_invoke(
                BUYER,
                Address::Account(BUYER),
                energy(),
                payload(
                    self.address,
                    &format!("marketplace.{endpoint}"),
                    Amount::zero(),
                    input,
                ),
            )
            .map(|outcome| outcome.parse_return_value().expect("decode read result"))
    }

    pub fn request(&self, id: [u8; 32]) -> Request {
        self.view("viewRequest", &id).expect("request")
    }

    pub fn day(&self, day: u32) -> DayCapacity {
        self.view::<Option<DayCapacity>>(
            "viewDay",
            &DayKey {
                specialist: SPECIALIST,
                day,
            },
        )
        .expect("day read")
        .expect("published day")
    }
}
