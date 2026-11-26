use super::*;

use anyhow::ensure;
use chrono::{DateTime, Utc};
use concordium_rust_sdk::{
    base::transactions::{verify_data_signature, AccountAccessStructure},
    common::types::{AccountAddress, CredentialIndex, KeyIndex, Signature},
    constants::TESTNET_GENESIS_BLOCK_HASH,
    signatures::calculate_message_hash,
    v2::{AccountIdentifier, Client, Endpoint, Upward},
};
use std::{collections::BTreeMap, time::Duration};
use tokio::sync::OnceCell;
use tonic::transport::ClientTlsConfig;
use url::{Position, Url};

pub(super) const LOGIN_COOKIE: &str = "__Host-csh_login";
const CHALLENGE_SECONDS: i32 = 300;
const WALLET_PREFIX: &str = "wallet:testnet:";

pub(super) struct WalletConfig {
    origin: String,
    authority: String,
    endpoint: Endpoint,
    client: OnceCell<Client>,
}

fn transport_url(raw: &str) -> Result<Url> {
    let url = Url::parse(raw)?;
    ensure!(
        url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none(),
        "enter an origin with a host and optional port only"
    );
    let host = url.host_str().unwrap_or("").trim_matches(['[', ']']);
    let loopback = host == "localhost" || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    ensure!(
        url.scheme() == "https" || (url.scheme() == "http" && loopback),
        "use HTTPS, or HTTP on loopback"
    );
    Ok(url)
}

impl WalletConfig {
    pub(super) fn new(node: &str, origin: &str) -> Result<Self> {
        let origin_url = transport_url(origin).context("invalid CSH_PUBLIC_ORIGIN")?;
        let node = transport_url(node).context("invalid CSH_TESTNET_NODE")?;
        let mut endpoint = Endpoint::from_shared(node.origin().ascii_serialization())?
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(8));
        if node.scheme() == "https" {
            endpoint = endpoint.tls_config(ClientTlsConfig::new().with_enabled_roots())?;
        }
        Ok(Self {
            origin: origin_url.origin().ascii_serialization(),
            authority: origin_url[Position::BeforeHost..Position::AfterPort].to_owned(),
            endpoint,
            client: OnceCell::new(),
        })
    }

    pub(super) fn accepts_request(&self, headers: &HeaderMap, mutating: bool) -> bool {
        headers
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .is_some_and(|h| h.eq_ignore_ascii_case(&self.authority))
            && (!mutating
                || headers.get(header::ORIGIN).map(HeaderValue::as_bytes)
                    == Some(self.origin.as_bytes()))
    }

    pub(super) async fn finalized_node(
        &self,
    ) -> Result<(Client, concordium_rust_sdk::base::hashes::BlockHash)> {
        let mut client = self
            .client
            .get_or_try_init(|| Client::new(self.endpoint.clone()))
            .await?
            .clone();
        let chain = client.get_consensus_info().await?;
        ensure!(
            chain.genesis_block.bytes == TESTNET_GENESIS_BLOCK_HASH,
            "node is not on Concordium testnet"
        );
        let hash = chain.last_finalized_block;
        let block = client.get_block_info(hash).await?.response;
        ensure!(
            block.finalized && block.block_hash == hash,
            "expected finalized block"
        );
        marketplace_chain::chain::check_finalized_time(
            block.block_slot_time.timestamp_millis().try_into()?,
            Utc::now().timestamp_millis().try_into()?,
        )?;
        Ok((client, hash))
    }

    async fn account_keys(
        &self,
        account: AccountAddress,
    ) -> Result<Option<AccountAccessStructure>> {
        let (mut client, hash) = self.finalized_node().await?;
        let info = match client
            .get_account_info(&AccountIdentifier::Address(account), hash)
            .await
        {
            Ok(info) => info,
            Err(e) if e.is_not_found() => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        ensure!(
            info.block_hash == hash && info.response.account_address.is_alias(&account),
            "node returned a different account or block"
        );
        let keys = Upward::<AccountAccessStructure>::from(&info.response)
            .known_or_else(|_| anyhow::anyhow!("unsupported account credential"))?;
        Ok(Some(keys))
    }
}

pub(crate) fn actor(account: AccountAddress) -> Actor {
    let name = account.get_alias_unchecked(0).to_string();
    Actor {
        id: format!("{WALLET_PREFIX}{name}"),
        name,
    }
}

pub(super) fn actor_from_id(id: &str) -> Option<Actor> {
    let result = actor(id.strip_prefix(WALLET_PREFIX)?.parse().ok()?);
    (id == result.id).then_some(result)
}

fn wallet_disabled() -> SessionError {
    error(StatusCode::NOT_FOUND, "Wallet sign-in is disabled.")
}

fn retry_challenge() -> SessionError {
    error(
        StatusCode::CONFLICT,
        "This sign-in request has expired or was already used. Request a new signature.",
    )
}

fn message(origin: &str, account: &str, nonce: &str, expires: i64) -> String {
    let expires = DateTime::from_timestamp(expires, 0)
        .expect("database expiry is within current epoch")
        .to_rfc3339();
    let genesis = hex::encode(TESTNET_GENESIS_BLOCK_HASH);
    format!("Sign in to Certified Specialist Hiring\n\nSite: {origin}\nNetwork: Concordium testnet ({genesis})\nAccount: {account}\nChallenge: {nonce}\nExpires (UTC): {expires}\n\nAuthorize a private workspace session. No transaction or transfer is requested.")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ChallengeInput {
    account: AccountAddress,
}

pub(super) async fn challenge(
    State(state): State<SessionState>,
    headers: HeaderMap,
    input: Result<Json<ChallengeInput>, JsonRejection>,
) -> Result<Response, SessionError> {
    let wallet = state.settings.wallet.as_ref().ok_or_else(wallet_disabled)?;
    let Json(input) =
        input.map_err(|e| error(e.status(), "Enter a valid Concordium account address."))?;
    let account = input.account.to_string();
    let nonce = new_token().map_err(unavailable)?;
    let browser = match cookie_token(&headers, LOGIN_COOKIE) {
        Some(token) => token,
        None => new_token().map_err(unavailable)?,
    };
    let mut tx = state.pool.begin().await.map_err(unavailable)?;
    sqlx::query("DELETE FROM public.wallet_challenges WHERE expires_at <= clock_timestamp()")
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
    let expires: i64 = sqlx::query_scalar(
        "INSERT INTO public.wallet_challenges (nonce,browser_hash,account,origin) VALUES ($1,$2,$3,$4)
         ON CONFLICT (browser_hash) DO UPDATE SET nonce=excluded.nonce, account=excluded.account, origin=excluded.origin, expires_at=excluded.expires_at
         RETURNING floor(extract(epoch FROM expires_at))::bigint")
        .bind(nonce.as_slice()).bind(Sha256::digest(browser).to_vec())
        .bind(&account).bind(&wallet.origin).fetch_one(&mut *tx).await.map_err(unavailable)?;
    tx.commit().await.map_err(unavailable)?;
    let nonce = hex::encode(nonce);
    let mut response = Json(json!({
        "challenge":nonce, "message":message(&wallet.origin,&account,&nonce,expires),
        "genesisHash":hex::encode(TESTNET_GENESIS_BLOCK_HASH)
    }))
    .into_response();
    set_cookie(
        &mut response,
        LOGIN_COOKIE,
        &hex::encode(browser),
        CHALLENGE_SECONDS,
    );
    Ok(response)
}

type WalletSignature = BTreeMap<CredentialIndex, BTreeMap<KeyIndex, Signature>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct VerifyInput {
    challenge: String,
    signature: WalletSignature,
}

fn valid_signature(
    account: AccountAddress,
    message: &str,
    keys: &AccountAccessStructure,
    signature: &WalletSignature,
) -> bool {
    verify_data_signature(keys, &calculate_message_hash(message, account), signature)
}

pub(super) async fn verify(
    State(state): State<SessionState>,
    headers: HeaderMap,
    input: Result<Json<VerifyInput>, JsonRejection>,
) -> Result<Response, SessionError> {
    let wallet = state.settings.wallet.as_ref().ok_or_else(wallet_disabled)?;
    let Json(input) =
        input.map_err(|e| error(e.status(), "Supply the wallet signature and challenge."))?;
    verify_challenge(&state, &headers, input, &wallet.origin, async |account| {
        wallet.account_keys(account).await
    })
    .await
}

async fn verify_challenge(
    state: &SessionState,
    headers: &HeaderMap,
    input: VerifyInput,
    origin: &str,
    account_keys: impl AsyncFnOnce(AccountAddress) -> Result<Option<AccountAccessStructure>>,
) -> Result<Response, SessionError> {
    let mut nonce = [0; 32];
    hex::decode_to_slice(&input.challenge, &mut nonce).map_err(|_| retry_challenge())?;
    let browser = cookie_hash(headers, LOGIN_COOKIE).ok_or_else(retry_challenge)?;
    let (account, expires): (String, i64) = sqlx::query_as(
        "SELECT account,floor(extract(epoch FROM expires_at))::bigint FROM public.wallet_challenges
         WHERE nonce=$1 AND browser_hash=$2 AND origin=$3 AND expires_at > clock_timestamp()",
    )
    .bind(nonce.as_slice())
    .bind(&browser)
    .bind(origin)
    .fetch_optional(&state.pool)
    .await
    .map_err(unavailable)?
    .ok_or_else(retry_challenge)?;
    let signed_message = message(origin, &account, &hex::encode(nonce), expires);
    let account = account.parse::<AccountAddress>().map_err(unavailable)?;
    let keys = account_keys(account).await.map_err(unavailable)?;
    if !keys.is_some_and(|keys| valid_signature(account, &signed_message, &keys, &input.signature))
    {
        return Err(error(
            StatusCode::UNAUTHORIZED,
            "The account did not authorize this sign-in.",
        ));
    }
    // The node read runs outside the transaction. Consume and issue together so concurrent
    // verification, a newer challenge, logout, or expiry can never reuse this authorization.
    let mut tx = state.pool.begin().await.map_err(unavailable)?;
    let consumed = sqlx::query("DELETE FROM public.wallet_challenges WHERE nonce=$1 AND browser_hash=$2 AND origin=$3 AND expires_at > clock_timestamp()")
        .bind(nonce.as_slice()).bind(browser).bind(origin).execute(&mut *tx).await.map_err(unavailable)?;
    if consumed.rows_affected() != 1 {
        return Err(retry_challenge());
    }
    establish(state, headers, actor(account), tx).await
}

#[cfg(test)]
mod tests;
