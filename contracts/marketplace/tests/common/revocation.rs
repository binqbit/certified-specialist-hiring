use super::common::{energy, payload, Fixture, ISSUER, TX_SIGNER};
use concordium_smart_contract_testing::{Address, Amount};
use concordium_std::{PublicKeyEd25519, Serialize};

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

impl Fixture {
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
}
