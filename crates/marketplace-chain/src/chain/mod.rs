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
