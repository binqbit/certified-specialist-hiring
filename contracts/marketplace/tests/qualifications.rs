#[allow(dead_code)]
mod common;

use common::*;
use concordium_smart_contract_testing::{Address, Amount, ContractTraceElement, Energy, Signer};
use concordium_std::{PublicKeyEd25519, Serialize};
use marketplace::*;
use sha2::{Digest as _, Sha256};

fn policy_id(policy: &QualificationPolicy) -> Digest {
    Sha256::digest(qualification_message(policy)).into()
}

fn reject_without_booking(f: &mut Fixture, proof: &ConfirmRequest, expected: ContractError) {
    let pending = f.request(proof.id);
    let day = f.day(FIRST_DAY);
    let reserved = f.balance();
    let specialist_balance = f.account_balance(SPECIALIST);
    let error = f
        .call(SPECIALIST, "confirmRequest", SPECIALIST_DEPOSIT, proof)
        .unwrap_err();
    assert_eq!(
        f.account_balance(SPECIALIST),
        specialist_balance - error.transaction_fee
    );
    assert_rejected(error, expected);
    assert_eq!(f.request(proof.id), pending);
    assert_eq!(f.day(FIRST_DAY), day);
    assert_eq!(f.balance(), reserved);
}

fn fresh_market(f: &mut Fixture) {
    let module = f.chain.contracts[&f.address].module_reference;
    f.address = init_instance(&mut f.chain, module, "init_marketplace", &f.config);
}

fn publish(
    f: &mut Fixture,
    account: concordium_std::AccountAddress,
    policy: &QualificationPolicy,
) -> (Digest, Vec<Event>) {
    let receipt = f
        .call(account, "publishQualification", Amount::zero(), policy)
        .unwrap();
    let id = receipt.parse_return_value().unwrap();
    assert_eq!(id, policy_id(policy));
    let events = receipt
        .events()
        .filter(|(address, _)| *address == f.address)
        .flat_map(|(_, events)| events.iter())
        .map(|e| e.parse().unwrap())
        .collect();
    (id, events)
}

fn page(f: &Fixture, start: u32, limit: u8) -> Vec<Digest> {
    f.view("listQualifications", &QualificationPage { start, limit })
        .unwrap()
}

#[test]
fn new_catalogue_is_open_to_independent_publishers_and_pages_are_stable() {
    let mut f = Fixture::new();
    fresh_market(&mut f);
    assert!(page(&f, 0, 32).is_empty());
    // Even with no published qualifications the specialist may open an offer.
    f.set_offer(1, true);
    let mut published = vec![];
    for n in 0..35 {
        let policy = QualificationPolicy {
            qualification_code: format!("COURSE_{n}"),
            ..f.policy.clone()
        };
        let (publisher, retrying_account) = if n % 2 == 0 {
            (BUYER, AUDITOR)
        } else {
            (AUDITOR, OTHER_BUYER)
        };
        let (id, events) = publish(&mut f, publisher, &policy);
        assert_eq!(
            events,
            vec![Event::QualificationPublished {
                id,
                registry: policy.registry
            }]
        );
        let (duplicate, events) = publish(&mut f, retrying_account, &policy);
        assert_eq!(duplicate, id);
        assert!(events.is_empty());
        assert_eq!(
            f.view::<Option<QualificationPolicy>>("viewQualification", &id)
                .unwrap(),
            Some(policy)
        );
        published.push(id);
    }
    assert_eq!(page(&f, 0, 32), published[..32]);
    assert_eq!(page(&f, 32, 32), published[32..]);
    assert_eq!(page(&f, 34, 1), published[34..]);
    for start in [35, 300, u32::MAX] {
        assert!(page(&f, start, 32).is_empty());
    }
    for limit in [0, 33] {
        assert_rejected(
            f.view::<Vec<Digest>>("listQualifications", &QualificationPage { start: 0, limit })
                .unwrap_err(),
            ContractError::InvalidTerms,
        );
    }
}

#[test]
fn first_publication_requires_the_real_module_issuer_type_and_schema_hash() {
    let mut f = Fixture::new();
    let initial = page(&f, 0, 32);
    let policy = f.policy.clone();
    for (wrong, error) in [
        (
            QualificationPolicy {
                issuer_key: f.config.verifier,
                ..policy.clone()
            },
            ContractError::InvalidQualification,
        ),
        (
            QualificationPolicy {
                credential_type: "UnrelatedCredential".into(),
                ..policy.clone()
            },
            ContractError::InvalidQualification,
        ),
        (
            QualificationPolicy {
                schema_hash: [0x44; 32],
                ..policy.clone()
            },
            ContractError::InvalidQualification,
        ),
        (
            QualificationPolicy {
                registry_module: [0x44; 32].into(),
                ..policy.clone()
            },
            ContractError::RegistryUnavailable,
        ),
        (
            QualificationPolicy {
                registry: concordium_std::ContractAddress::new(9000, 0),
                ..policy.clone()
            },
            ContractError::RegistryUnavailable,
        ),
        (
            QualificationPolicy {
                qualification_code: "".into(),
                ..policy.clone()
            },
            ContractError::InvalidQualification,
        ),
    ] {
        let id = policy_id(&wrong);
        assert_rejected(
            f.call(OTHER_BUYER, "publishQualification", Amount::zero(), &wrong)
                .unwrap_err(),
            error,
        );
        assert_eq!(
            f.view::<Option<QualificationPolicy>>("viewQualification", &id)
                .unwrap(),
            None
        );
    }
    assert_eq!(page(&f, 0, 32), initial);
}

#[test]
fn clients_select_independent_issuers_of_the_same_code_without_changing_the_offer() {
    let mut f = Fixture::new();
    f.set_day(FIRST_DAY, 120);
    let original_policy = f.policy.clone();
    let original_offer = f
        .view::<Option<SetOffer>>("viewOffer", &SPECIALIST)
        .unwrap();
    let terms = f.terms(FIRST_DAY, 60);
    let unknown = f.request_params(
        BUYER,
        1,
        Terms {
            qualification: [0xff; 32],
            ..terms
        },
    );
    assert_rejected(
        f.call(BUYER, "submitRequest", INITIAL_PAYMENT, &unknown)
            .unwrap_err(),
        ContractError::InvalidQualification,
    );
    assert_rejected(
        f.view::<Request>("viewRequest", &unknown.id).unwrap_err(),
        ContractError::RequestNotFound,
    );
    assert_eq!(f.balance(), Amount::zero());

    let one = f.submit(BUYER, 1, terms);
    let first_request = f.request(one);
    let first_authorization = f.confirm_params(one, 1);

    let second_key = PublicKeyEd25519(
        ed25519_dalek::SigningKey::from_bytes(&[22; 32])
            .verifying_key()
            .to_bytes(),
    );
    let second_registry = init_instance(
        &mut f.chain,
        original_policy.registry_module,
        "init_credential_registry",
        &registry_parameters(
            Some(OTHER_BUYER),
            second_key,
            &original_policy.credential_type,
        ),
    );
    let second_policy = QualificationPolicy {
        registry: second_registry,
        issuer_key: second_key,
        ..original_policy.clone()
    };
    let (second_id, _) = publish(&mut f, AUDITOR, &second_policy);
    assert_ne!(second_id, f.qualification);
    assert_eq!(
        f.view::<Option<QualificationPolicy>>("viewQualification", &f.qualification)
            .unwrap(),
        Some(original_policy)
    );
    assert_eq!(
        f.view::<Option<QualificationPolicy>>("viewQualification", &second_id)
            .unwrap(),
        Some(second_policy)
    );
    assert_eq!(
        f.view::<Option<SetOffer>>("viewOffer", &SPECIALIST)
            .unwrap(),
        original_offer
    );
    assert_eq!(f.request(one), first_request);
    let second_holder = PublicKeyEd25519(
        ed25519_dalek::SigningKey::from_bytes(&[23; 32])
            .verifying_key()
            .to_bytes(),
    );
    f.register_with_issuer(
        second_registry,
        OTHER_BUYER,
        second_holder,
        start_of(FIRST_DAY),
        None,
    );
    let two = f.submit(
        OTHER_BUYER,
        1,
        Terms {
            qualification: second_id,
            ..terms
        },
    );
    // The request and quoted terms match, but this authorization covers only the first issuer.
    let wrong_scope = f.confirm_params(two, 2);
    reject_without_booking(&mut f, &wrong_scope, ContractError::InvalidAttestation);
    f.confirm(&first_authorization);
    f.qualification = second_id;
    let mut second_authorization = f.confirm_params(two, 2);
    second_authorization.attestation.holder = second_holder;
    f.sign(&mut second_authorization, &f.config, f.address);
    f.confirm(&second_authorization);
    assert_eq!(f.request(one).terms, first_request.terms);
    assert_eq!(f.request(two).terms.qualification, second_id);
}

#[derive(Serialize)]
struct SchemaRef {
    #[concordium(size_length = 2)]
    url: String,
    hash: Option<[u8; 32]>,
}

fn publish_schema(f: &mut Fixture, hash: Option<Digest>) {
    f.chain
        .contract_update(
            Signer::with_one_key(),
            ISSUER,
            Address::Account(ISSUER),
            Energy::from(500_000),
            payload(
                f.registry,
                "credential_registry.updateCredentialSchema",
                Amount::zero(),
                &SchemaRef {
                    url: "https://example.invalid/moved-schema.json".into(),
                    hash,
                },
            ),
        )
        .unwrap();
}

#[test]
fn funding_requires_the_selected_registry_to_still_match_the_published_policy() {
    let mut f = Fixture::new();
    f.set_day(FIRST_DAY, 60);
    let input = f.request_params(BUYER, 1, f.terms(FIRST_DAY, 60));
    let initial_day = f.day(FIRST_DAY);
    let policy_id = f.qualification;
    let policy = f.policy.clone();

    publish_schema(&mut f, Some([0x55; 32]));
    let buyer_before = f.account_balance(BUYER);
    let error = f
        .call(BUYER, "submitRequest", INITIAL_PAYMENT, &input)
        .unwrap_err();
    assert_eq!(
        f.account_balance(BUYER),
        buyer_before - error.transaction_fee
    );
    assert_rejected(error, ContractError::InvalidQualification);
    assert_eq!(f.balance(), Amount::zero());
    assert_eq!(f.day(FIRST_DAY), initial_day);
    assert_rejected(
        f.view::<Request>("viewRequest", &input.id).unwrap_err(),
        ContractError::RequestNotFound,
    );
    assert_eq!(
        f.view::<Option<QualificationPolicy>>("viewQualification", &policy_id)
            .unwrap(),
        Some(policy.clone())
    );

    publish_schema(&mut f, Some(policy.schema_hash));
    f.call(BUYER, "submitRequest", INITIAL_PAYMENT, &input)
        .unwrap();
    assert_eq!(f.request(input.id).status, RequestStatus::Pending);
    assert_eq!(f.balance(), INITIAL_PAYMENT);
}

#[test]
fn confirmation_rechecks_the_issuer_schema_after_attestation_and_can_retry_the_same_nonce() {
    let mut f = Fixture::new();
    f.set_day(FIRST_DAY, 60);
    let id = f.submit(BUYER, 1, f.terms(FIRST_DAY, 60));
    let proof = f.confirm_params(id, 1);
    for changed in [Some([0x55; 32]), None] {
        publish_schema(&mut f, changed);
        reject_without_booking(&mut f, &proof, ContractError::InvalidQualification);
    }
    let pinned = f.policy.schema_hash;
    publish_schema(&mut f, Some(pinned));
    let result = f.confirm(&proof);
    let calls: Vec<_> = result
        .effective_trace_elements()
        .filter_map(|event| match event {
            ContractTraceElement::Updated { data } if data.address == f.registry => {
                Some(data.receive_name.as_receive_name().entrypoint_name())
            }
            _ => None,
        })
        .collect();
    for expected in [
        "issuer",
        "registryMetadata",
        "credentialEntry",
        "credentialStatus",
    ] {
        assert!(
            calls.contains(&concordium_std::EntrypointName::new_unchecked(expected)),
            "missing CIS-4 call to {expected}"
        );
    }
    assert_eq!(f.request(id).status, RequestStatus::Confirmed);
}
