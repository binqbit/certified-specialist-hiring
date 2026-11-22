use anyhow::{bail, ensure, Context, Result};
use concordium_rust_sdk::{
    base::contracts_common::{AccountAddress, ContractAddress},
    cis4::IssuerKey,
    id::{
        constants::ArCurve,
        id_proof_types::{AtomicProof, AtomicStatement},
        types::GlobalContext,
    },
    web3id::{did::Network, CredentialProof, CredentialsInputs, Presentation, Web3IdAttribute},
};

/// Original Web3 ID presentation returned by requestVerifiablePresentation in the browser wallet.
pub type WalletPresentation = Presentation<ArCurve, Web3IdAttribute>;

pub const REVEALED_TAGS: [&str; 3] = [
    "qualificationCode",
    "specialistAccountPrefix",
    "specialistAccountSuffix",
];

pub struct ExpectedQualification<'a> {
    pub challenge: [u8; 32],
    pub network: Network,
    pub registry: ContractAddress,
    pub credential_type: &'a str,
    pub qualification_code: &'a str,
    pub specialist: AccountAddress,
}

/// Checks the booking policy and the issuer/holder cryptographic proofs. The caller obtains the
/// issuer key, registry type/schema, credential status and global parameters from its pinned chain.
pub fn verify(
    presentation: &WalletPresentation,
    expected: &ExpectedQualification<'_>,
    global: &GlobalContext<ArCurve>,
    issuer_pk: IssuerKey,
) -> Result<[u8; 32]> {
    ensure!(
        presentation.presentation_context == expected.challenge.into(),
        "unexpected booking challenge"
    );
    let [CredentialProof::Web3Id {
        holder,
        network,
        contract,
        ty,
        proofs,
        ..
    }] = presentation.verifiable_credential.as_slice()
    else {
        bail!("one issuer-backed Web3 ID credential is required");
    };
    ensure!(
        *network == expected.network && *contract == expected.registry,
        "unexpected credential issuer or network"
    );
    ensure!(
        ty.len() == 3
            && ty.contains("VerifiableCredential")
            && ty.contains("ConcordiumVerifiableCredential")
            && ty.contains(expected.credential_type)
            && !matches!(
                expected.credential_type,
                "" | "VerifiableCredential" | "ConcordiumVerifiableCredential"
            ),
        "unexpected credential type"
    );
    ensure!(
        !issuer_pk.public_key.is_weak() && !holder.public_key.is_weak(),
        "invalid credential key"
    );
    ensure!(
        proofs.len() == REVEALED_TAGS.len(),
        "unexpected number of attribute statements"
    );

    // Original Web3 ID string attributes hold at most 31 bytes. The two issuer-signed ASCII
    // components together cover the entire canonical Base58Check address, including its checksum.
    let account = expected.specialist.get_alias_unchecked(0).to_string();
    let (prefix, suffix) = account.split_at(25);
    let values = [expected.qualification_code, prefix, suffix];
    for ((tag, value), (statement, proof)) in REVEALED_TAGS.iter().zip(values).zip(proofs) {
        let (
            AtomicStatement::RevealAttribute { statement },
            AtomicProof::RevealAttribute {
                attribute: Web3IdAttribute::String(attribute),
                ..
            },
        ) = (statement, proof)
        else {
            bail!("a string attribute disclosure is required");
        };
        ensure!(
            statement.attribute_tag == *tag && attribute.as_ref() == value,
            "credential does not satisfy the required attribute"
        );
    }

    let input = CredentialsInputs::Web3 { issuer_pk };
    presentation
        .verify(global, std::iter::once(&input))
        .context("Web3 ID cryptographic verification failed")?;
    Ok(holder.public_key.to_bytes())
}
