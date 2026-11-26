use super::{Chain, FinalizedMarket};
use crate::discovery::RegistryEvidence;
use anyhow::{ensure, Context, Result};
use concordium_rust_sdk::{
    base::hashes::BlockHash,
    cis4::{Cis4Contract, IssuerKey, RegistryMetadata, SchemaRef},
    contract_client::{ContractClient, ViewError},
    v2::Client,
};
use marketplace::QualificationPolicy;
use std::collections::btree_map::{BTreeMap, Entry};

enum RegistrySnapshot {
    Read(Box<(RegistryMetadata, IssuerKey)>),
    ModuleMismatch,
    Unknown,
}

impl RegistrySnapshot {
    async fn at(mut client: Client, block: BlockHash, policy: &QualificationPolicy) -> Self {
        let Ok(info) = client.get_instance_info(policy.registry, block).await else {
            return Self::Unknown;
        };
        let info = info.response;
        if info.source_module() != policy.registry_module {
            return Self::ModuleMismatch;
        }
        let mut registry = Cis4Contract::new(client, policy.registry, info.name().clone());
        let mut key_reader = registry.clone();
        match tokio::try_join!(registry.registry_metadata(block), key_reader.issuer(block)) {
            Ok(records) => Self::Read(Box::new(records)),
            Err(_) => Self::Unknown,
        }
    }

    fn evidence(&self, policy: &QualificationPolicy) -> RegistryEvidence {
        match self {
            Self::Unknown => RegistryEvidence::Unknown,
            Self::ModuleMismatch => RegistryEvidence::Mismatch,
            Self::Read(records) => {
                let (metadata, issuer) = records.as_ref();
                if check_registry(policy, metadata, *issuer).is_err() {
                    return RegistryEvidence::Mismatch;
                }
                RegistryEvidence::Matched {
                    issuer_metadata_url: metadata.issuer_metadata.url().to_owned(),
                    issuer_metadata_hash: metadata
                        .issuer_metadata
                        .hash()
                        .map(|hash| hash.to_string()),
                    schema_url: metadata.credential_schema.schema_ref.url().to_owned(),
                    schema_hash: hex::encode(policy.schema_hash),
                }
            }
        }
    }
}

impl Chain {
    /// Programme and issuer-registry evidence for one immutable policy ID at
    /// the caller's finalized marketplace block. Possession is proved at booking.
    pub async fn programme_at(
        market: &mut ContractClient<()>,
        block: BlockHash,
        id: [u8; 32],
    ) -> Result<Option<(QualificationPolicy, RegistryEvidence)>> {
        let policy = market
            .view::<_, Option<QualificationPolicy>, ViewError>("viewQualification", &id, block)
            .await?;
        let Some(policy) = policy else {
            return Ok(None);
        };
        let evidence = RegistrySnapshot::at(market.client.clone(), block, &policy)
            .await
            .evidence(&policy);
        Ok(Some((policy, evidence)))
    }

    pub async fn profile(
        &self,
        account: concordium_std::AccountAddress,
    ) -> Result<crate::discovery::Portfolio> {
        use crate::discovery::{Listing, Portfolio};
        use marketplace::{QualificationClaim, QualificationProfile};
        let FinalizedMarket {
            mut market,
            block,
            config,
            ..
        } = self.finalized_market().await?;
        let profile = market
            .view::<_, Option<QualificationProfile>, ViewError>(
                "viewQualifications",
                &account,
                block,
            )
            .await?;
        let revision = profile.as_ref().map(|p| p.revision);
        let mut claims = Vec::new();
        let mut registries = BTreeMap::new();
        if let Some(profile) = profile {
            for claim in profile.claims {
                claims.push(match claim {
                    QualificationClaim::External {
                        title,
                        issuer,
                        verification_url,
                    } => Listing::External {
                        title,
                        issuer,
                        verification_url,
                    },
                    QualificationClaim::Web3Id { qualification } => {
                        let policy = market
                            .view::<_, Option<QualificationPolicy>, ViewError>(
                                "viewQualification",
                                &qualification,
                                block,
                            )
                            .await?
                            .context("profile refers to missing policy")?;
                        // Several qualification codes can refer to the same issuer contract.
                        let key = (policy.registry, policy.registry_module);
                        let snapshot = match registries.entry(key) {
                            Entry::Occupied(entry) => entry.into_mut(),
                            Entry::Vacant(entry) => entry.insert(
                                RegistrySnapshot::at(self.client.clone(), block, &policy).await,
                            ),
                        };
                        Listing::Web3Id {
                            id: qualification,
                            registry_evidence: snapshot.evidence(&policy),
                            policy: Box::new(policy),
                        }
                    }
                });
            }
        }
        Ok(Portfolio {
            marketplace: self.marketplace,
            marketplace_module: self.marketplace_module,
            block: block.bytes,
            genesis: config.network,
            revision,
            claims,
        })
    }
}

pub(super) fn check_schema(reference: &SchemaRef, expected: [u8; 32]) -> Result<()> {
    ensure!(
        reference
            .schema_ref
            .hash()
            .is_some_and(|hash| hash.bytes == expected),
        "credential schema hash does not match the booking qualification"
    );
    Ok(())
}

pub(super) fn check_registry(
    policy: &QualificationPolicy,
    metadata: &RegistryMetadata,
    issuer: IssuerKey,
) -> Result<()> {
    ensure!(
        issuer.public_key.as_bytes() == &policy.issuer_key.0,
        "registry issuer key mismatch"
    );
    ensure!(
        metadata.credential_type.credential_type == policy.credential_type,
        "registry credential type mismatch"
    );
    check_schema(&metadata.credential_schema, policy.schema_hash)
}

#[cfg(test)]
mod tests {
    use super::*;
    use concordium_rust_sdk::cis4::{CredentialType, MetadataUrl};
    use concordium_std::ContractAddress;
    use ed25519_dalek::SigningKey;

    #[test]
    fn registry_type_issuer_and_schema_digest_are_independent_pins() {
        let issuer = IssuerKey::new(SigningKey::from_bytes(&[11; 32]).verifying_key());
        let policy = QualificationPolicy {
            registry: ContractAddress::new(17, 0),
            registry_module: [5; 32].into(),
            issuer_key: concordium_std::PublicKeyEd25519(issuer.public_key.to_bytes()),
            credential_type: "SpecialistQualification".into(),
            schema_hash: [6; 32],
            qualification_code: "TEST-QUAL".into(),
        };
        let schema = |hash: Option<[u8; 32]>| SchemaRef {
            schema_ref: MetadataUrl::new(
                "https://example.invalid/schema.json".into(),
                hash.map(Into::into),
            )
            .unwrap(),
        };
        let mut metadata = RegistryMetadata {
            issuer_metadata: MetadataUrl::new("https://example.invalid/issuer.json".into(), None)
                .unwrap(),
            credential_type: CredentialType {
                credential_type: policy.credential_type.clone(),
            },
            credential_schema: schema(Some(policy.schema_hash)),
        };
        check_registry(&policy, &metadata, issuer).unwrap();
        let snapshot = RegistrySnapshot::Read(Box::new((metadata.clone(), issuer)));
        assert!(matches!(snapshot.evidence(&policy),
            RegistryEvidence::Matched { issuer_metadata_url, schema_url, schema_hash, issuer_metadata_hash: None }
                if issuer_metadata_url == "https://example.invalid/issuer.json"
                    && schema_url == "https://example.invalid/schema.json"
                    && schema_hash == hex::encode(policy.schema_hash)));
        let other_policy = QualificationPolicy {
            schema_hash: [9; 32],
            ..policy.clone()
        };
        assert!(matches!(
            snapshot.evidence(&other_policy),
            RegistryEvidence::Mismatch
        ));
        assert!(matches!(
            RegistrySnapshot::ModuleMismatch.evidence(&policy),
            RegistryEvidence::Mismatch
        ));
        assert!(matches!(
            RegistrySnapshot::Unknown.evidence(&policy),
            RegistryEvidence::Unknown
        ));
        let other = IssuerKey::new(SigningKey::from_bytes(&[12; 32]).verifying_key());
        assert!(check_registry(&policy, &metadata, other).is_err());
        for digest in [None, Some([7; 32])] {
            metadata.credential_schema = schema(digest);
            assert!(check_registry(&policy, &metadata, issuer).is_err());
        }
        metadata.credential_schema = schema(Some(policy.schema_hash));
        metadata.credential_type.credential_type = "OtherQualification".into();
        assert!(check_registry(&policy, &metadata, issuer).is_err());
    }
}
