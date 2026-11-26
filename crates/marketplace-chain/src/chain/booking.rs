use super::{
    qualifications::{check_registry, check_schema},
    Chain, FinalizedMarket,
};
use anyhow::{ensure, Context, Result};
use concordium_rust_sdk::{
    base::hashes::BlockHash,
    cis4::{Cis4Contract, CredentialStatus, IssuerKey},
    contract_client::{ContractClient, ViewError},
    smart_contracts::common::{ContractAddress, ModuleReference, OwnedContractName},
    types::{CryptographicParameters, RejectReason},
    v2::Upward,
    web3id::CredentialHolderId,
};
use ed25519_dalek::VerifyingKey;
use marketplace::{Config, ContractError, QualificationPolicy, Request, RequestStatus};
use std::fmt;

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

    pub async fn booking(&self, id: [u8; 32]) -> Result<Booking> {
        let FinalizedMarket {
            mut market,
            block,
            time_ms,
            config,
            ..
        } = self.finalized_market().await?;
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
