use super::{market, proof_fixture};
use concordium_rust_sdk::{
    id::{constants::ArCurve, types::GlobalContext},
    web3id::did::Network,
};
use concordium_smart_contract_testing::{Address, Amount, Duration, Energy};
use concordium_std::PublicKeyEd25519;
use ed25519_dalek::{SigningKey, VerifyingKey};
use market::{Fixture, BUYER};
use marketplace::{ConfirmRequest, QualificationPolicy};
use web3id_verifier::{
    proof::{self, ExpectedQualification},
    sign_confirmation, ConfirmationContext,
};

pub fn verified_confirmation(
    fixture: &Fixture,
    global: &GlobalContext<ArCurve>,
    id: [u8; 32],
    nonce: u8,
) -> ConfirmRequest {
    let request = fixture.request(id);
    let policy = fixture
        .view::<Option<QualificationPolicy>>("viewQualification", &request.terms.qualification)
        .unwrap()
        .unwrap();
    let expected = ExpectedQualification {
        challenge: [nonce; 32],
        network: Network::Testnet,
        registry: policy.registry,
        credential_type: &policy.credential_type,
        qualification_code: &policy.qualification_code,
        specialist: request.terms.specialist,
    };
    let presentation = proof_fixture::presentation(
        global,
        &expected,
        &SigningKey::from_bytes(&[7; 32]),
        &SigningKey::from_bytes(&[6; 32]),
    );
    let issuer: PublicKeyEd25519 = fixture
        .chain
        .contract_invoke(
            BUYER,
            Address::Account(BUYER),
            Energy::from(1_000_000),
            market::payload(
                policy.registry,
                "credential_registry.issuer",
                Amount::zero(),
                &(),
            ),
        )
        .unwrap()
        .parse_return_value()
        .unwrap();
    assert_eq!(issuer, policy.issuer_key);
    let verified_holder = proof::verify(
        &presentation,
        &expected,
        global,
        VerifyingKey::from_bytes(&issuer.0).unwrap().into(),
    )
    .unwrap();
    let context = ConfirmationContext {
        id,
        terms_digest: request.terms_digest,
        qualification: request.terms.qualification,
        market: fixture.address,
        challenge: expected.challenge,
        expires_at: fixture
            .chain
            .block_time()
            .checked_add(Duration::from_minutes(1))
            .unwrap(),
    };
    sign_confirmation(
        &SigningKey::from_bytes(&[9; 32]),
        &fixture.config,
        &context,
        verified_holder,
    )
}
