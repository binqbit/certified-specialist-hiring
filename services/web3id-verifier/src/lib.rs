pub use marketplace_chain::{chain, discovery};
pub mod http;
pub mod proof;

use concordium_std::{ContractAddress, PublicKeyEd25519, SignatureEd25519, Timestamp};
use ed25519_dalek::{Signer, SigningKey};
use marketplace::{attestation_message, Attestation, Config, ConfirmRequest, Digest};

pub struct ConfirmationContext {
    pub id: Digest,
    pub terms_digest: Digest,
    pub qualification: Digest,
    pub market: ContractAddress,
    pub challenge: Digest,
    pub expires_at: Timestamp,
}

pub fn sign_confirmation(
    key: &SigningKey,
    config: &Config,
    context: &ConfirmationContext,
    verified_holder: Digest,
) -> ConfirmRequest {
    let mut attestation = Attestation {
        holder: PublicKeyEd25519(verified_holder),
        nonce: context.challenge,
        expires_at: context.expires_at,
        signature: SignatureEd25519([0; 64]),
    };
    let bytes = attestation_message(
        config,
        context.market,
        context.id,
        context.terms_digest,
        context.qualification,
        &attestation,
    );
    attestation.signature = SignatureEd25519(key.sign(&bytes).to_bytes());
    ConfirmRequest {
        id: context.id,
        terms_digest: context.terms_digest,
        attestation,
        overtime: Vec::new(),
    }
}
