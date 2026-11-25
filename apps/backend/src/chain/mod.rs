//! Pinned Concordium deployment and shared connection.
pub(crate) mod verifier;

use anyhow::{ensure, Context};
use concordium_rust_sdk::{
    constants::TESTNET_GENESIS_BLOCK_HASH,
    smart_contracts::common::{ContractAddress, ModuleReference},
};
use serde_json::{json, Value};
use std::env;

#[derive(Clone, Copy)]
pub(crate) struct Deployment {
    pub market: ContractAddress,
    pub module: ModuleReference,
}

pub(crate) fn deployment() -> anyhow::Result<Option<Deployment>> {
    let settings: Vec<_> = [
        "CSH_MARKET_INDEX",
        "CSH_MARKET_SUBINDEX",
        "CSH_MARKET_MODULE",
    ]
    .iter()
    .map(env::var_os)
    .collect();
    if settings.iter().all(Option::is_none) {
        return Ok(None);
    }
    let setting =
        |name| env::var(name).with_context(|| format!("Set {name} for the testnet deployment"));
    ensure!(
        env::var_os("CSH_NETWORK").is_none() || env::var("CSH_NETWORK").as_deref() == Ok("testnet"),
        "the workspace supports Concordium testnet"
    );
    Ok(Some(Deployment {
        market: ContractAddress::new(
            setting("CSH_MARKET_INDEX")?.parse()?,
            setting("CSH_MARKET_SUBINDEX")?.parse()?,
        ),
        module: setting("CSH_MARKET_MODULE")?.parse()?,
    }))
}

/// Process configuration is fixed at startup. Funding, discovery and recovery
/// use the same connection and independently pin each read to a finalized block.
pub(crate) async fn configured(
) -> anyhow::Result<&'static (Deployment, marketplace_chain::chain::Chain)> {
    static CONNECTION: tokio::sync::OnceCell<(Deployment, marketplace_chain::chain::Chain)> =
        tokio::sync::OnceCell::const_new();
    CONNECTION
        .get_or_try_init(|| async {
            let deployment =
                deployment()?.context("The marketplace deployment is not configured.")?;
            let chain = marketplace_chain::chain::Chain::connect(
                &env::var("CSH_TESTNET_NODE")?,
                TESTNET_GENESIS_BLOCK_HASH,
                deployment.market,
                deployment.module,
            )
            .await?;
            Ok((deployment, chain))
        })
        .await
}

impl Deployment {
    pub(crate) fn key(&self) -> String {
        format!(
            "testnet/{}/{}/{}",
            self.market.index, self.market.subindex, self.module
        )
    }

    fn address(&self) -> Value {
        json!({"index":self.market.index.to_string(), "subindex":self.market.subindex.to_string()})
    }

    fn matches(&self, result: &Value) -> bool {
        result["genesisHash"] == hex::encode(TESTNET_GENESIS_BLOCK_HASH)
            && result["marketplaceModule"] == self.module.to_string()
            && result["marketplace"] == self.address()
    }
}
