use concordium_rust_sdk::{
    base::pedersen_commitment::Randomness,
    id::{
        constants::{ArCurve, AttributeKind},
        id_proof_types::{AtomicStatement, RevealAttributeStatement},
        types::GlobalContext,
    },
    web3id::{CommitmentInputs, CredentialStatement, Request, SignedCommitments, Web3IdAttribute},
};
use ed25519_dalek::SigningKey;
use std::collections::BTreeMap;
use web3id_verifier::proof::{ExpectedQualification, WalletPresentation, REVEALED_TAGS};

pub struct IssuedAttributes {
    pub values: BTreeMap<String, Web3IdAttribute>,
    pub randomness: BTreeMap<String, Randomness<ArCurve>>,
    pub signature: ed25519_dalek::Signature,
}

pub fn issue(
    global: &GlobalContext<ArCurve>,
    expected: &ExpectedQualification<'_>,
    issuer: &SigningKey,
    holder: &SigningKey,
) -> IssuedAttributes {
    let holder_id = holder.verifying_key().into();
    let account = expected.specialist.get_alias_unchecked(0).to_string();
    let (prefix, suffix) = account.split_at(25);
    let values: BTreeMap<_, _> = REVEALED_TAGS
        .into_iter()
        .zip([expected.qualification_code, prefix, suffix])
        .map(|(tag, value)| {
            let value = AttributeKind::try_new(value.to_owned()).expect("bounded test value");
            (tag.to_owned(), Web3IdAttribute::String(value))
        })
        .collect();
    let mut rng = rand::thread_rng();
    let randomness = values
        .keys()
        .map(|tag| (tag.clone(), Randomness::generate(&mut rng)))
        .collect();
    let signed = SignedCommitments::from_secrets(
        global,
        &values,
        &randomness,
        &holder_id,
        issuer,
        expected.registry,
    )
    .expect("issuer signs credential commitments");
    IssuedAttributes {
        values,
        randomness,
        signature: signed.signature,
    }
}

/// Issue synthetic attribute commitments and use the SDK wallet prover to answer a fresh request.
pub fn presentation(
    global: &GlobalContext<ArCurve>,
    expected: &ExpectedQualification<'_>,
    issuer: &SigningKey,
    holder: &SigningKey,
) -> WalletPresentation {
    let issued = issue(global, expected, issuer, holder);
    let attributes = CommitmentInputs::Web3Issuer {
        signer: holder,
        values: &issued.values,
        randomness: &issued.randomness,
        signature: issued.signature,
    };
    let request = Request {
        challenge: expected.challenge.into(),
        credential_statements: vec![CredentialStatement::Web3Id {
            ty: [
                "VerifiableCredential",
                "ConcordiumVerifiableCredential",
                expected.credential_type,
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            network: expected.network,
            contract: expected.registry,
            credential: holder.verifying_key().into(),
            statement: REVEALED_TAGS
                .into_iter()
                .map(|tag| AtomicStatement::RevealAttribute {
                    statement: RevealAttributeStatement {
                        attribute_tag: tag.to_owned(),
                    },
                })
                .collect(),
        }],
    };
    request
        .prove(global, std::iter::once(attributes))
        .expect("holder proves qualification")
}
