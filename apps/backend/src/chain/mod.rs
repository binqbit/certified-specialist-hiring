use std::{env, net::IpAddr, time::Duration};

use anyhow::{ensure, Context};
use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, Path, State},
    http::{header::CONTENT_TYPE, StatusCode},
    routing::{get, post},
    Json, Router,
};
use concordium_rust_sdk::{
    constants::TESTNET_GENESIS_BLOCK_HASH,
    smart_contracts::common::{AccountAddress, ContractAddress, ModuleReference},
};
use reqwest::{redirect::Policy, Client};
use serde::Deserialize;
use serde_json::{json, Value};
use url::Url;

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

fn verifier_origin(raw: &str) -> anyhow::Result<Url> {
    let url = Url::parse(raw).context("invalid CSH_VERIFIER_URL")?;
    let host = url
        .host_str()
        .context("missing verifier host")?
        .trim_matches(['[', ']']);
    let loopback = host == "localhost" || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    ensure!(
        (url.scheme() == "https" || (url.scheme() == "http" && loopback))
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none(),
        "CSH_VERIFIER_URL must be an HTTPS origin, or HTTP on loopback"
    );
    Ok(url)
}

#[derive(Clone)]
struct Gateway {
    deployment: Option<Deployment>,
    origin: Option<Url>,
    client: Client,
}

pub(crate) fn router() -> anyhow::Result<Router> {
    let deployment = deployment()?;
    let origin = env::var_os("CSH_VERIFIER_URL")
        .map(|value| verifier_origin(value.to_str().context("invalid verifier URL encoding")?))
        .transpose()?;
    ensure!(
        origin.is_none() || deployment.is_some(),
        "CSH_VERIFIER_URL requires a pinned marketplace deployment"
    );
    let client = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(60))
        .build()?;
    Ok(Router::new()
        .route("/api/chain", get(manifest))
        .route("/api/chain/challenges", post(challenge))
        .route("/api/chain/presentations", post(presentation))
        .route(
            "/api/chain/specialists/:account/qualifications",
            get(portfolio),
        )
        .layer(DefaultBodyLimit::max(RESPONSE_LIMIT))
        .with_state(Gateway {
            deployment,
            origin,
            client,
        }))
}

const RESPONSE_LIMIT: usize = 128 * 1024;
type Failure = (StatusCode, Json<Value>);
type Reply = Result<Json<Value>, Failure>;

fn failure(code: StatusCode, message: &str) -> Failure {
    (code, Json(json!({ "error": message })))
}

fn upstream_error() -> Failure {
    failure(
        StatusCode::BAD_GATEWAY,
        "Could not validate the configured qualification verifier response.",
    )
}

async fn manifest(State(gateway): State<Gateway>) -> Json<Value> {
    Json(json!({
        "network": "testnet",
        "genesisHash": hex::encode(TESTNET_GENESIS_BLOCK_HASH),
        "marketplace": gateway.deployment.map(|d| d.address()),
        "marketplaceModule": gateway.deployment.map(|d| d.module.to_string()),
        "configured": gateway.origin.is_some(),
    }))
}

impl Gateway {
    // The three handlers construct the exact upstream path. No caller-provided URL,
    // cookies, authorization headers or redirects cross the service boundary.
    async fn read(&self, path: &str, body: Option<Value>) -> Result<(Deployment, Value), Failure> {
        let pins = self.deployment.ok_or_else(unconfigured)?;
        let mut url = self.origin.clone().ok_or_else(unconfigured)?;
        url.set_path(path);
        let req = match body {
            Some(value) => self
                .client
                .post(url)
                .header(CONTENT_TYPE, "application/json")
                .body(value.to_string()),
            None => self.client.get(url),
        };
        let mut response = req.send().await.map_err(|_| {
            failure(
                StatusCode::SERVICE_UNAVAILABLE,
                "The qualification verifier is unavailable.",
            )
        })?;
        let status = response.status();
        if !status.is_success() {
            let message = match status {
                StatusCode::NOT_FOUND => "The verifier could not find this booking or record.",
                StatusCode::CONFLICT => "Booking terms, credential status or challenge changed. Review the booking again.",
                StatusCode::UNPROCESSABLE_ENTITY => "The presentation did not prove the required qualification and account.",
                StatusCode::BAD_REQUEST | StatusCode::UNSUPPORTED_MEDIA_TYPE => "The verifier could not read this request.",
                StatusCode::TOO_MANY_REQUESTS => "The verifier is busy. Try again later.",
                StatusCode::SERVICE_UNAVAILABLE => "The verifier could not read the required finalized chain evidence.",
                _ => return Err(upstream_error()),
            };
            return Err(failure(status, message));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| upstream_error())? {
            if chunk.len() > RESPONSE_LIMIT - bytes.len() {
                return Err(upstream_error());
            }
            bytes.extend_from_slice(&chunk);
        }
        let result = serde_json::from_slice(&bytes).map_err(|_| upstream_error())?;
        Ok((pins, result))
    }
}

fn unconfigured() -> Failure {
    failure(
        StatusCode::SERVICE_UNAVAILABLE,
        "A testnet qualification verifier has not been configured.",
    )
}

fn digest(input: &str) -> bool {
    input.len() == 64 && input.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChallengeInput {
    request_id: String,
}

fn bad_json(error: JsonRejection) -> Failure {
    failure(
        error.status(),
        "Supply a JSON request in the expected format.",
    )
}

async fn challenge(
    State(gateway): State<Gateway>,
    input: Result<Json<ChallengeInput>, JsonRejection>,
) -> Reply {
    let Json(input) = input.map_err(bad_json)?;
    if !digest(&input.request_id) {
        return Err(failure(
            StatusCode::BAD_REQUEST,
            "Supply a 32-byte hexadecimal booking request ID.",
        ));
    }
    let id = input.request_id.to_ascii_lowercase();
    let (pins, challenge) = gateway
        .read("/v1/challenges", Some(json!({"requestId": id})))
        .await?;
    if !pins.matches(&challenge)
        || challenge["network"] != "testnet"
        || challenge["requestId"] != id
    {
        return Err(upstream_error());
    }
    Ok(Json(challenge))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PresentationInput {
    challenge: String,
    presentation: Value,
}

async fn presentation(
    State(gateway): State<Gateway>,
    input: Result<Json<PresentationInput>, JsonRejection>,
) -> Reply {
    let Json(input) = input.map_err(bad_json)?;
    if !digest(&input.challenge) || !input.presentation.is_object() {
        return Err(failure(
            StatusCode::BAD_REQUEST,
            "Supply the challenge and wallet presentation.",
        ));
    }
    let (pins, result) = gateway
        .read(
            "/v1/presentations",
            Some(json!({
                "challenge":input.challenge, "presentation":input.presentation
            })),
        )
        .await?;
    if !pins.matches(&result) {
        return Err(upstream_error());
    }
    Ok(Json(result))
}

async fn portfolio(State(gateway): State<Gateway>, Path(input): Path<String>) -> Reply {
    let account: AccountAddress = input.parse().map_err(|_| {
        failure(
            StatusCode::BAD_REQUEST,
            "Supply a Concordium account address.",
        )
    })?;
    let account = account.get_alias_unchecked(0).to_string();
    let (pins, evidence) = gateway
        .read(&format!("/v1/specialists/{account}/qualifications"), None)
        .await?;
    if !pins.matches(&evidence) || evidence["account"] != account {
        return Err(upstream_error());
    }
    Ok(Json(evidence))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_fixed_https_or_loopback_origins_can_receive_presentations() {
        assert!(verifier_origin("https://verifier.example").is_ok());
        assert!(verifier_origin("http://[::1]:8081").is_ok());
        for invalid in [
            "http://verifier.example",
            "https://user:pass@verifier.example",
            "https://verifier.example/v1/other",
            "https://verifier.example/?upstream=https://other.example",
        ] {
            assert!(verifier_origin(invalid).is_err());
        }
    }

    #[tokio::test]
    async fn only_matching_request_and_deployment_pins_reach_the_wallet() {
        let pins = Deployment {
            market: ContractAddress::new(10, 2),
            module: [3; 32].into(),
        };
        let mock = Router::new().route(
            "/v1/challenges",
            post(move |Json(body): Json<Value>| async move {
                let requested = &body["requestId"];
                let network = hex::encode(TESTNET_GENESIS_BLOCK_HASH);
                let mut result = json!({
                    "requestId":requested, "genesisHash":network, "network":"testnet",
                    "marketplace":pins.address(), "marketplaceModule":pins.module.to_string(),
                    "challenge":hex::encode([9;32]),
                });
                match requested.as_str().unwrap().chars().next().unwrap() {
                    '1' => result["marketplaceModule"] = json!(hex::encode([1; 32])),
                    '2' => result["marketplace"]["index"] = json!("3"),
                    '3' => result["genesisHash"] = json!(hex::encode([3; 32])),
                    '4' => result["requestId"] = json!(hex::encode([5; 32])),
                    _ => {}
                }
                Json(result)
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
        let gateway = Gateway {
            deployment: Some(pins),
            origin: Some(url),
            client: Client::builder().no_proxy().build().unwrap(),
        };
        for nibble in ["0", "1", "2", "3", "4"] {
            let input = Json(ChallengeInput {
                request_id: nibble.repeat(64),
            });
            let reply = challenge(State(gateway.clone()), Ok(input)).await;
            if nibble == "0" {
                assert_eq!(reply.unwrap().0["challenge"], hex::encode([9; 32]));
            } else {
                assert_eq!(reply.unwrap_err().0, StatusCode::BAD_GATEWAY);
            }
        }
        server.abort();
    }
}
