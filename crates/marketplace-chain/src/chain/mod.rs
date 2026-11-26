//! Reads from a pinned Concordium deployment at finalized blocks.
mod booking;
mod qualifications;

pub use booking::{Booking, EligibilityError};

use anyhow::{ensure, Context, Result};
use concordium_rust_sdk::{
    base::hashes::BlockHash,
    contract_client::{ContractClient, ViewError},
    smart_contracts::common::{ContractAddress, ModuleReference},
    v2::{Client, Endpoint},
};
use marketplace::Config;
use std::{net::IpAddr, time::Duration};
use tonic::transport::ClientTlsConfig;

#[derive(Clone)]
pub struct Chain {
    client: Client,
    network: [u8; 32],
    marketplace: ContractAddress,
    marketplace_module: ModuleReference,
}

/// Deployment metadata observed together at the verified finalized block.
pub struct FinalizedMarket {
    pub market: ContractClient<()>,
    pub block: BlockHash,
    pub height: u64,
    pub time_ms: u64,
    pub config: Config,
    pub supports_work: bool,
    pub bulk_calendar: bool,
}

/// Interactive actions require a recent finalized observation. Allow modest clock skew.
pub fn check_finalized_time(time_ms: u64, now_ms: u64) -> Result<()> {
    ensure!(
        time_ms <= now_ms.saturating_add(30_000) && now_ms <= time_ms.saturating_add(300_000),
        "node has no recent finalized block"
    );
    Ok(())
}

impl Chain {
    pub fn module_reference(&self) -> ModuleReference {
        self.marketplace_module
    }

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

    pub async fn finalized_market(&self) -> Result<FinalizedMarket> {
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
        check_finalized_time(
            time_ms,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_millis()
                .try_into()?,
        )?;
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
        let has_entrypoint = |name: &str| {
            market_info
                .entrypoints()
                .iter()
                .any(|entry| entry.as_receive_name().get_chain_name() == name)
        };
        Ok(FinalizedMarket {
            market,
            block,
            height: info.block_height.height,
            time_ms,
            config,
            supports_work: has_entrypoint("marketplace.submitWorkRequest"),
            bulk_calendar: has_entrypoint("marketplace.viewBookingCalendar"),
        })
    }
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

    #[test]
    fn stale_or_future_finalized_heads_are_unavailable() {
        for timestamp in [700_000, 1_000_000, 1_030_000] {
            assert!(check_finalized_time(timestamp, 1_000_000).is_ok());
        }
        for timestamp in [699_999, 1_030_001] {
            assert!(check_finalized_time(timestamp, 1_000_000).is_err());
        }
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
