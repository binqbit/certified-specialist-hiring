#[path = "common/proof_fixture.rs"]
mod proof_fixture;

use concordium_rust_sdk::{
    base::contracts_common::{AccountAddress, ContractAddress},
    cis4::IssuerKey,
    id::{constants::ArCurve, types::GlobalContext},
    web3id::{did::Network, CredentialProof},
};
use ed25519_dalek::SigningKey;
use web3id_verifier::proof::{self, ExpectedQualification, WalletPresentation};

fn policy() -> ExpectedQualification<'static> {
    ExpectedQualification {
        challenge: [42; 32],
        network: Network::Testnet,
        registry: ContractAddress::new(151, 0),
        credential_type: "ProfessionalQualification",
        qualification_code: "example-cloud-foundations",
        specialist: AccountAddress([11; 32]).get_alias_unchecked(0),
    }
}

fn wallet_fixture() -> (GlobalContext<ArCurve>, IssuerKey, WalletPresentation) {
    let global = GlobalContext::generate_size("synthetic network parameters".into(), 1);
    let issuer = SigningKey::from_bytes(&[23; 32]);
    let holder = SigningKey::from_bytes(&[37; 32]);
    let proof = proof_fixture::presentation(&global, &policy(), &issuer, &holder);
    // Exercise the JSON wire format that the original browser wallet posts to the verifier.
    let serialized = serde_json::to_vec(&proof).unwrap();
    (
        global,
        issuer.verifying_key().into(),
        serde_json::from_slice(&serialized).unwrap(),
    )
}

#[test]
fn proof_requires_the_trusted_issuer_exact_qualification_booking_and_account() {
    let (global, issuer, presentation) = wallet_fixture();
    let holder = SigningKey::from_bytes(&[37; 32]).verifying_key().to_bytes();
    assert_eq!(
        proof::verify(&presentation, &policy(), &global, issuer).unwrap(),
        holder
    );
    let alias = ExpectedQualification {
        specialist: policy().specialist.get_alias_unchecked(321),
        ..policy()
    };
    assert_eq!(
        proof::verify(&presentation, &alias, &global, issuer).unwrap(),
        holder
    );
    let mut another_account = policy().specialist;
    another_account.0[27] = 24; // Retain the same address prefix. The suffix must still match.
    for wrong in [
        ExpectedQualification {
            specialist: another_account,
            ..policy()
        },
        ExpectedQualification {
            qualification_code: "example-advanced",
            ..policy()
        },
        ExpectedQualification {
            credential_type: "AnotherType",
            ..policy()
        },
        ExpectedQualification {
            challenge: [43; 32],
            ..policy()
        },
        ExpectedQualification {
            network: Network::Mainnet,
            ..policy()
        },
        ExpectedQualification {
            registry: ContractAddress::new(151, 1),
            ..policy()
        },
    ] {
        assert!(proof::verify(&presentation, &wrong, &global, issuer).is_err());
    }
    let other_issuer = SigningKey::from_bytes(&[24; 32]).verifying_key().into();
    assert!(proof::verify(&presentation, &policy(), &global, other_issuer).is_err());
    let other_global = GlobalContext::generate_size("another network".into(), 1);
    assert!(proof::verify(&presentation, &policy(), &other_global, issuer).is_err());
}

#[test]
fn rejects_altered_credential_sets_disclosures_and_missing_holder_signature() {
    let (global, issuer, presentation) = wallet_fixture();
    let invalid =
        |p: &WalletPresentation| assert!(proof::verify(p, &policy(), &global, issuer).is_err());
    let encoded = serde_json::to_vec(&presentation).unwrap();
    let original = || serde_json::from_slice::<WalletPresentation>(&encoded).unwrap();
    let mut edited = original();
    edited.verifiable_credential.clear();
    invalid(&edited);
    edited.verifiable_credential = vec![presentation.verifiable_credential[0].clone(); 2];
    invalid(&edited);
    let mut unsigned = serde_json::to_value(&presentation).unwrap();
    unsigned["proof"]["proofValue"] = serde_json::json!([]);
    invalid(&serde_json::from_value(unsigned).unwrap());
    let mut edited = original();
    let CredentialProof::Web3Id { proofs, .. } = &mut edited.verifiable_credential[0] else {
        unreachable!()
    };
    proofs.swap(0, 1);
    invalid(&edited);
    let mut edited = presentation;
    let CredentialProof::Web3Id { proofs, .. } = &mut edited.verifiable_credential[0] else {
        unreachable!()
    };
    proofs.pop();
    invalid(&edited);
}

#[test]
#[ignore = "cross-stack test: install the pinned packages/booking-wallet npm dependencies and run with --ignored"]
fn js_wallet_prover_answers_the_booking_statement_for_the_native_verifier() {
    use serde_json::json;
    use std::{
        path::Path,
        process::{Command, Stdio},
    };
    let expected = policy();
    let global = GlobalContext::generate_size("JS prover interoperability".into(), 1);
    let issuer = SigningKey::generate(&mut rand::thread_rng());
    let holder = SigningKey::generate(&mut rand::thread_rng());
    let credential = proof_fixture::issue(&global, &expected, &issuer, &holder);
    let fixture = json!({
        "challenge": hex::encode(expected.challenge), "network": expected.network,
        "registry": {"index": expected.registry.index.to_string(), "subindex": expected.registry.subindex.to_string()},
        "credentialType": expected.credential_type, "holder": hex::encode(holder.verifying_key().as_bytes()),
        "globalContext": global, "credential": {
            "type": "web3Issuer", "signer": hex::encode(holder.to_bytes()),
            "signature": hex::encode(credential.signature.to_bytes()),
            "values": credential.values, "randomness": credential.randomness,
        }
    });
    let mut node = Command::new("node")
        .arg("test-interop/prove.mjs")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/booking-wallet"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("Node.js 24");
    serde_json::to_writer(node.stdin.take().unwrap(), &fixture).unwrap();
    let output = node.wait_with_output().unwrap();
    assert!(output.status.success(), "JS SDK proof generation failed");
    let presentation =
        serde_json::from_slice(&output.stdout).expect("parse JS wallet presentation bytes");
    let verified = proof::verify(
        &presentation,
        &expected,
        &global,
        issuer.verifying_key().into(),
    )
    .unwrap();
    assert_eq!(verified, holder.verifying_key().to_bytes());
}
