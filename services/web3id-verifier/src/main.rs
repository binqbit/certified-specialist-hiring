use anyhow::{Context, Result};
use concordium_rust_sdk::{
    constants::{MAINNET_GENESIS_BLOCK_HASH, TESTNET_GENESIS_BLOCK_HASH},
    web3id::did::Network,
};
use concordium_std::{ContractAddress, ModuleReference};
use ed25519_dalek::SigningKey;
use std::{env, fs, path::PathBuf, sync::Arc};
use tower_http::services::ServeDir;
use web3id_verifier::{chain::Chain, http};
use zeroize::Zeroizing;

fn setting(name: &str) -> Result<String> {
    env::var(name).with_context(|| format!("Set {name}"))
}

#[tokio::main]
async fn main() -> Result<()> {
    let network: Network = setting("CSH_NETWORK")?.parse()?;
    let genesis = match network {
        Network::Testnet => TESTNET_GENESIS_BLOCK_HASH,
        Network::Mainnet => MAINNET_GENESIS_BLOCK_HASH,
    };
    let market = ContractAddress::new(
        setting("CSH_MARKET_INDEX")?.parse()?,
        setting("CSH_MARKET_SUBINDEX")?.parse()?,
    );
    let module: ModuleReference = setting("CSH_MARKET_MODULE")?.parse()?;
    let path = setting("CSH_VERIFIER_KEY_FILE")?;
    let key = Zeroizing::new(fs::read_to_string(path).context("read verifier signing seed file")?);
    let mut seed = Zeroizing::new([0u8; 32]);
    hex::decode_to_slice(key.trim(), &mut seed[..])
        .context("expected a 32-byte hex-encoded verifier seed")?;
    let signer = SigningKey::from_bytes(&seed);
    drop(seed);
    drop(key);
    let chain = Chain::connect(&setting("CSH_NODE_URL")?, genesis, market, module).await?;
    let mut app = http::router(Arc::new(chain), market, network, signer);
    if let Some(path) = env::var_os("CSH_WALLET_DIST") {
        let path = PathBuf::from(path);
        anyhow::ensure!(
            path.join("index.html").is_file(),
            "CSH_WALLET_DIST must contain the built wallet index.html"
        );
        app = app.fallback_service(ServeDir::new(path));
    }
    let bind = env::var("CSH_LISTEN").unwrap_or_else(|_| "127.0.0.1:8080".into());
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
