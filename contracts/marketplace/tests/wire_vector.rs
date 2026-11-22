use concordium_std::{
    from_bytes, to_bytes, AccountAddress, ContractAddress, PublicKeyEd25519, SignatureEd25519,
    Timestamp,
};
use ed25519_dalek::{Signature, VerifyingKey};
use marketplace::{attestation_message, Attestation, Config, Terms};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Independent Node.js encoding, shared with browser and verifier implementations.
#[test]
fn signed_confirmation_wire_format_matches_published_vector() {
    let v: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/confirmation-v1.json")).unwrap();
    let bytes = |key: &str| hex::decode(v[key].as_str().unwrap()).unwrap();
    let word = |key| <[u8; 32]>::try_from(bytes(key)).unwrap();
    let address = |key: &str| ContractAddress {
        index: v[key]["index"].as_u64().unwrap(),
        subindex: v[key]["subindex"].as_u64().unwrap(),
    };

    let buyer = AccountAddress(word("buyer"));
    let terms: Terms = from_bytes(&bytes("terms_abi")).unwrap();
    assert_eq!(
        terms.specialist,
        AccountAddress([3; 32]).get_alias_unchecked(0)
    );
    assert_eq!(terms.minutes, 360);
    assert_eq!(terms.work_price.micro_ccd(), 320_000);
    assert_eq!(terms.buyer_deposit.micro_ccd(), 30_000);
    assert_eq!(terms.specialist_deposit.micro_ccd(), 40_000);
    let digest = Sha256::digest(to_bytes(&(buyer, terms)));
    assert_eq!(digest.as_slice(), word("terms_digest"));
    let id = Sha256::new()
        .chain_update(b"CSH:request:v1")
        .chain_update(buyer.0)
        .chain_update(word("salt"))
        .finalize();
    assert_eq!(id.as_slice(), word("request_id"));

    let config = Config {
        network: word("network"),
        registry: address("registry"),
        registry_module: [0; 32].into(),
        scope: word("scope"),
        verifier: PublicKeyEd25519(word("verifier")),
    };
    let proof = Attestation {
        holder: PublicKeyEd25519(word("holder")),
        nonce: word("nonce"),
        expires_at: Timestamp::from_timestamp_millis(v["expires_at"].as_u64().unwrap()),
        signature: SignatureEd25519(bytes("signature").try_into().unwrap()),
    };
    let message = attestation_message(
        &config,
        address("marketplace"),
        id.into(),
        digest.into(),
        &proof,
    );
    assert_eq!(message, bytes("message"));
    VerifyingKey::from_bytes(&config.verifier.0)
        .unwrap()
        .verify_strict(&message, &Signature::from_bytes(&proof.signature.0))
        .unwrap();
}
