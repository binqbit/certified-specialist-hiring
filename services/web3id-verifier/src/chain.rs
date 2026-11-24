use std::{
    collections::btree_map::{BTreeMap, Entry},
    fmt,
    net::IpAddr,
    time::Duration,
};

use crate::discovery::RegistryEvidence;
use anyhow::{ensure, Context, Result};
use concordium_rust_sdk::{
    base::hashes::BlockHash,
    cis4::{Cis4Contract, CredentialStatus, IssuerKey, RegistryMetadata, SchemaRef},
    contract_client::{ContractClient, ViewError},
    smart_contracts::common::{ContractAddress, ModuleReference, OwnedContractName},
    types::{CryptographicParameters, RejectReason},
    v2::{Client, Endpoint, Upward},
    web3id::CredentialHolderId,
};
use ed25519_dalek::VerifyingKey;
use marketplace::{Config, ContractError, QualificationPolicy, Request, RequestStatus};
use tonic::transport::ClientTlsConfig;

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

/// Definitive outcomes from the finalized chain. RPC and decoding failures remain distinct.
#[derive(Clone, Copy, Debug)]
pub enum EligibilityError {
    BookingNotFound,
    BookingClosed,
    CredentialInactive,
}

impl EligibilityError {
    pub fn message(self) -> &'static str {
        match self {
            Self::BookingNotFound => "Booking not found.",
            Self::BookingClosed => "The booking is no longer pending or has expired.",
            Self::CredentialInactive => "The credential is not active.",
        }
    }
}

impl fmt::Display for EligibilityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for EligibilityError {}

fn booking_lookup_error(error: ViewError, market: ContractAddress) -> anyhow::Error {
    if let ViewError::QueryFailed(Upward::Known(RejectReason::RejectedReceive {
        reject_reason,
        contract_address,
        receive_name,
        ..
    })) = &error
    {
        let missing = concordium_std::Reject::from(ContractError::RequestNotFound);
        if *reject_reason == missing.error_code.get()
            && *contract_address == market
            && receive_name.as_receive_name().get_chain_name() == "marketplace.viewRequest"
        {
            return EligibilityError::BookingNotFound.into();
        }
    }
    error.into()
}

#[derive(Clone)]
pub struct Chain {
    client: Client,
    network: [u8; 32],
    marketplace: ContractAddress,
    marketplace_module: ModuleReference,
}

/// All chain data used in a verification comes from this one finalized block.
#[derive(Clone)]
pub struct Booking {
    pub marketplace_module: ModuleReference,
    pub block: BlockHash,
    pub time_ms: u64,
    pub config: Config,
    pub request: Request,
    pub qualification: QualificationPolicy,
    pub global: CryptographicParameters,
    pub issuer: IssuerKey,
    pub registry_name: OwnedContractName,
}

impl Chain {
    pub async fn connect(
        endpoint: &str,
        network: [u8; 32],
        marketplace: ContractAddress,
        marketplace_module: ModuleReference,
    ) -> Result<Self> {
        let mut client = Client::new(node_endpoint(endpoint)?)
            .await
            .context("connect to Concordium node")?;
        let consensus = client.get_consensus_info().await?;
        ensure!(
            consensus.genesis_block.bytes == network,
            "unexpected network genesis"
        );
        Ok(Self {
            client,
            network,
            marketplace,
            marketplace_module,
        })
    }

    pub async fn finalized_market(&self) -> Result<(ContractClient<()>, BlockHash, u64, Config)> {
        let mut client = self.client.clone();
        let consensus = client.get_consensus_info().await?;
        ensure!(
            consensus.genesis_block.bytes == self.network,
            "unexpected network genesis"
        );
        let block = consensus.last_finalized_block;
        let info = client.get_block_info(block).await?.response;
        ensure!(
            info.finalized && info.block_hash == block,
            "block is not finalized"
        );
        let time_ms = u64::try_from(info.block_slot_time.timestamp_millis())?;
        let market_info = client
            .get_instance_info(self.marketplace, block)
            .await?
            .response;
        ensure!(
            market_info.source_module() == self.marketplace_module
                && market_info.name().as_contract_name().contract_name() == "marketplace",
            "unexpected marketplace instance module or contract name"
        );
        let mut market =
            ContractClient::<()>::new(client.clone(), self.marketplace, market_info.name().clone());
        let config = market
            .view::<_, Config, ViewError>("viewConfig", &(), block)
            .await?;
        ensure!(
            config.network == self.network,
            "marketplace network mismatch"
        );
        Ok((market, block, time_ms, config))
    }

    pub async fn request_at(
        market: &mut ContractClient<()>,
        block: BlockHash,
        id: [u8; 32],
    ) -> Result<Option<Request>> {
        match market
            .view::<_, Request, ViewError>("viewRequest", &id, block)
            .await
        {
            Ok(request) => Ok(Some(request)),
            Err(error) => {
                let error = booking_lookup_error(error, market.address);
                if matches!(
                    error.downcast_ref(),
                    Some(EligibilityError::BookingNotFound)
                ) {
                    Ok(None)
                } else {
                    Err(error)
                }
            }
        }
    }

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
        let (mut market, block, _, config) = self.finalized_market().await?;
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

    pub async fn booking(&self, id: [u8; 32]) -> Result<Booking> {
        let (mut market, block, time_ms, config) = self.finalized_market().await?;
        let mut client = self.client.clone();
        let request = market
            .view::<_, Request, ViewError>("viewRequest", &id, block)
            .await
            .map_err(|error| booking_lookup_error(error, self.marketplace))?;
        ensure!(
            request.status == RequestStatus::Pending
                && time_ms < request.terms.expires_at.timestamp_millis(),
            EligibilityError::BookingClosed
        );
        let qualification = market
            .view::<_, Option<QualificationPolicy>, ViewError>(
                "viewQualification",
                &request.terms.qualification,
                block,
            )
            .await?
            .context("qualification is not published in the marketplace")?;

        let registry_info = client
            .get_instance_info(qualification.registry, block)
            .await?
            .response;
        ensure!(
            registry_info.source_module() == qualification.registry_module,
            "issuer registry module changed"
        );
        let registry_name = registry_info.name().clone();
        let mut registry = Cis4Contract::new(
            client.clone(),
            qualification.registry,
            registry_name.clone(),
        );
        let metadata = registry.registry_metadata(block).await?;
        let issuer = registry.issuer(block).await?;
        check_registry(&qualification, &metadata, issuer)?;
        let global = client.get_cryptographic_parameters(block).await?.response;
        Ok(Booking {
            marketplace_module: self.marketplace_module,
            block,
            time_ms,
            config,
            request,
            qualification,
            global,
            issuer,
            registry_name,
        })
    }

    pub async fn active_holder(&self, booking: &Booking, holder: [u8; 32]) -> Result<()> {
        let key = CredentialHolderId::new(VerifyingKey::from_bytes(&holder)?);
        let mut registry = Cis4Contract::new(
            self.client.clone(),
            booking.qualification.registry,
            booking.registry_name.clone(),
        );
        let entry = registry.credential_entry(key, booking.block).await?;
        ensure!(
            entry.credential_info.holder_id == key,
            "registry returned another credential"
        );
        check_schema(&entry.schema_ref, booking.qualification.schema_hash)?;
        ensure!(
            registry.credential_status(key, booking.block).await? == CredentialStatus::Active,
            EligibilityError::CredentialInactive
        );
        Ok(())
    }
}

fn check_schema(reference: &SchemaRef, expected: [u8; 32]) -> Result<()> {
    ensure!(
        reference
            .schema_ref
            .hash()
            .is_some_and(|hash| hash.bytes == expected),
        "credential schema hash does not match the booking qualification"
    );
    Ok(())
}

fn check_registry(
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

fn node_endpoint(uri: &str) -> Result<Endpoint> {
    let endpoint = Endpoint::from_shared(uri.to_owned())?
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(12));
    if endpoint.uri().scheme_str() == Some("https") {
        return Ok(endpoint.tls_config(ClientTlsConfig::new().with_enabled_roots())?);
    }
    let host = endpoint.uri().host().unwrap_or("").trim_matches(['[', ']']);
    ensure!(
        endpoint.uri().scheme_str() == Some("http")
            && (host == "localhost" || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())),
        "use HTTPS for a remote node, or HTTP on loopback"
    );
    Ok(endpoint)
}

#[cfg(test)]
mod tests {
    use super::*;
    use concordium_rust_sdk::cis4::{CredentialType, MetadataUrl};
    use ed25519_dalek::SigningKey;

    #[test]
    fn only_the_booking_views_missing_request_rejection_means_not_found() {
        use concordium_std::{OwnedParameter, OwnedReceiveName, Reject};
        let market = ContractAddress::new(17, 0);
        let error = |name: &str, code: ContractError| {
            let error = ViewError::QueryFailed(Upward::Known(RejectReason::RejectedReceive {
                reject_reason: Reject::from(code).error_code.get(),
                contract_address: market,
                receive_name: OwnedReceiveName::new(name.into()).unwrap(),
                parameter: OwnedParameter::empty(),
            }));
            booking_lookup_error(error, market)
        };
        assert!(matches!(
            error("marketplace.viewRequest", ContractError::RequestNotFound)
                .downcast_ref::<EligibilityError>(),
            Some(EligibilityError::BookingNotFound)
        ));
        assert!(
            !error("marketplace.viewConfig", ContractError::RequestNotFound)
                .is::<EligibilityError>()
        );
        assert!(
            !error("marketplace.viewRequest", ContractError::ParseParameter)
                .is::<EligibilityError>()
        );
    }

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

    #[test]
    fn node_connection_requires_a_trusted_channel() {
        for remote in [
            "http://example.com:20000",
            "http://127.0.0.1.example.com:20000",
        ] {
            assert!(node_endpoint(remote).is_err());
        }
        for local in [
            "http://localhost:20000",
            "http://127.0.0.1:20000",
            "http://[::1]:20000",
        ] {
            assert!(node_endpoint(local).is_ok());
        }
    }
}
