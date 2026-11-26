mod wallet;
pub(crate) use wallet::actor as wallet_actor;

use anyhow::{Context, Result};
use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{PgExecutor, PgPool, Postgres, Transaction};
use std::{collections::HashMap, env, net::IpAddr, sync::Arc};

const SESSION_COOKIE: &str = "csh_session";
const SESSION_SECONDS: i32 = 8 * 60 * 60;
const LOCAL_PERSONAS: &[(&str, &str)] = &[
    ("local:client", "Maya Chen"),
    ("local:specialist", "Olena Kovalenko"),
    ("local:cloud", "Daniel Okafor"),
    ("local:platform", "Sofia Marin"),
    ("local:observer", "Alex Morgan"),
];

#[derive(Clone, Debug, Serialize)]
pub struct Actor {
    pub id: String,
    pub name: String,
}

fn local_persona(id: &str) -> Option<Actor> {
    LOCAL_PERSONAS
        .iter()
        .find(|(key, _)| *key == id)
        .map(|(key, name)| Actor {
            id: (*key).to_owned(),
            name: (*name).to_owned(),
        })
}

pub fn local_enabled() -> Result<bool> {
    match env::var("CSH_LOCAL_PERSONAS").as_deref() {
        Ok("true") => Ok(true),
        Ok("false") | Err(env::VarError::NotPresent) => Ok(false),
        _ => anyhow::bail!("CSH_LOCAL_PERSONAS must be true or false"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    ReadOnly,
    Local,
    Wallet,
}

impl Mode {
    fn cookie(self) -> &'static str {
        match self {
            Self::Wallet => "__Host-csh_wallet_session",
            _ => SESSION_COOKIE,
        }
    }
}

#[derive(Clone)]
pub struct Settings {
    mode: Mode,
    wallet: Option<Arc<wallet::WalletConfig>>,
}

impl Settings {
    pub fn load() -> Result<Self> {
        let local = local_enabled()?;
        let node = env::var("CSH_TESTNET_NODE").ok().filter(|s| !s.is_empty());
        let origin = env::var("CSH_PUBLIC_ORIGIN").ok().filter(|s| !s.is_empty());
        let (mode, wallet) = match (local, node, origin) {
            (true, None, None) => (Mode::Local, None),
            (false, None, None) => (Mode::ReadOnly, None),
            (false, Some(node), Some(origin)) => {
                let wallet = wallet::WalletConfig::new(&node, &origin)?;
                (Mode::Wallet, Some(Arc::new(wallet)))
            }
            _ => anyhow::bail!(
                "configure local personas or wallet sign-in; wallet sign-in requires \
                 CSH_TESTNET_NODE and CSH_PUBLIC_ORIGIN together"
            ),
        };
        Ok(Self { mode, wallet })
    }

    pub(crate) async fn check_wallet_node(&self) -> Result<()> {
        self.wallet
            .as_ref()
            .context("wallet sign-in is not configured")?
            .finalized_node()
            .await?;
        Ok(())
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }
}

#[derive(Debug)]
pub(crate) struct SessionError {
    pub(crate) status: StatusCode,
    pub(crate) message: &'static str,
}

impl IntoResponse for SessionError {
    fn into_response(self) -> Response {
        (
            self.status,
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({ "error": self.message })),
        )
            .into_response()
    }
}

fn error(status: StatusCode, message: &'static str) -> SessionError {
    SessionError { status, message }
}

fn unavailable(cause: impl std::fmt::Display) -> SessionError {
    tracing::warn!(error = %cause, "session dependency unavailable");
    error(
        StatusCode::SERVICE_UNAVAILABLE,
        "Session service unavailable. Please retry.",
    )
}

fn new_token() -> Result<[u8; 32]> {
    let mut bytes = [0; 32];
    OsRng
        .try_fill_bytes(&mut bytes)
        .context("session token generation failed")?;
    Ok(bytes)
}

fn cookie_token(headers: &HeaderMap, name: &str) -> Option<[u8; 32]> {
    let mut values = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|cookie| cookie.split(';'))
        .filter_map(|s| s.trim().split_once('='))
        .filter(|(k, _)| *k == name)
        .map(|(_, v)| v);
    let value = values.next()?;
    if value.len() != 64 || values.next().is_some() {
        return None;
    }
    let mut bytes = [0; 32];
    hex::decode_to_slice(value, &mut bytes).ok()?;
    Some(bytes)
}

fn cookie_hash(headers: &HeaderMap, name: &str) -> Option<Vec<u8>> {
    cookie_token(headers, name).map(|bytes| Sha256::digest(bytes).to_vec())
}

async fn session_actor(
    pool: &PgPool,
    headers: &HeaderMap,
    mode: Mode,
) -> Result<Option<Actor>, SessionError> {
    if mode == Mode::ReadOnly {
        return Ok(None);
    }
    let Some(hash) = cookie_hash(headers, mode.cookie()) else {
        return Ok(None);
    };
    let id: Option<String> = sqlx::query_scalar(
        "SELECT actor_id FROM public.web_sessions WHERE token_hash = $1 AND expires_at > clock_timestamp()",
    ).bind(hash).fetch_optional(pool).await.map_err(unavailable)?;
    Ok(id.as_deref().and_then(|id| stored_actor(mode, id)))
}

pub(crate) fn stored_actor(mode: Mode, id: &str) -> Option<Actor> {
    match mode {
        Mode::Local => local_persona(id),
        Mode::Wallet => wallet::actor_from_id(id),
        Mode::ReadOnly => None,
    }
}

fn actor_disagrees(headers: &HeaderMap, actor: &Actor) -> bool {
    headers
        .get("x-csh-actor")
        .is_some_and(|expected| expected.as_bytes() != actor.id.as_bytes())
}

fn changed_actor() -> SessionError {
    error(
        StatusCode::CONFLICT,
        "Your session changed. Check the active account before continuing.",
    )
}

pub async fn require_actor(
    pool: &PgPool,
    headers: &HeaderMap,
    mode: Mode,
) -> Result<Actor, SessionError> {
    let actor = session_actor(pool, headers, mode)
        .await?
        .ok_or_else(|| error(StatusCode::UNAUTHORIZED, "Sign in to open your workspace."))?;
    if actor_disagrees(headers, &actor) {
        return Err(changed_actor());
    }
    Ok(actor)
}

#[derive(Clone)]
struct SessionState {
    pool: PgPool,
    settings: Settings,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionProfile {
    #[serde(flatten)]
    actor: Actor,
    avatar_url: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionView {
    actor: Option<SessionProfile>,
    local_personas: Vec<SessionProfile>,
    wallet_network: Option<&'static str>,
}

impl SessionState {
    async fn view<'e>(
        &self,
        actor: Option<Actor>,
        executor: impl PgExecutor<'e>,
    ) -> Result<SessionView, SessionError> {
        let local_personas: Vec<_> = if self.settings.mode == Mode::Local {
            LOCAL_PERSONAS
                .iter()
                .map(|&(id, name)| Actor {
                    id: id.to_owned(),
                    name: name.to_owned(),
                })
                .collect()
        } else {
            Vec::new()
        };
        let ids: Vec<&str> = local_personas
            .iter()
            .chain(&actor)
            .map(|a| a.id.as_str())
            .collect();
        let urls: HashMap<String, String> = if ids.is_empty() {
            HashMap::new()
        } else {
            sqlx::query_as::<_, (String, String)>(
                "SELECT actor_id, avatar_url FROM public.profile_avatar_urls WHERE actor_id = ANY($1)",
            ).bind(&ids).fetch_all(executor).await.map_err(unavailable)?.into_iter().collect()
        };
        let profile = |actor: Actor| SessionProfile {
            avatar_url: urls.get(&actor.id).cloned(),
            actor,
        };
        Ok(SessionView {
            actor: actor.map(profile),
            local_personas: local_personas.into_iter().map(profile).collect(),
            wallet_network: (self.settings.mode == Mode::Wallet).then_some("testnet"),
        })
    }
}

async fn current(
    State(state): State<SessionState>,
    headers: HeaderMap,
) -> Result<Json<SessionView>, SessionError> {
    let actor = session_actor(&state.pool, &headers, state.settings.mode).await?;
    Ok(Json(state.view(actor, &state.pool).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalLogin {
    id: String,
}

fn set_cookie(response: &mut Response, name: &str, value: &str, max_age: i32) {
    let scope = if name.starts_with("__Host-") {
        "Secure; Path=/"
    } else {
        "Path=/api"
    };
    let cookie = format!("{name}={value}; HttpOnly; SameSite=Strict; {scope}; Max-Age={max_age}");
    response.headers_mut().append(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie).expect("session cookie contains only fixed ASCII and hex"),
    );
}

fn session_response(
    state: &SessionState,
    view: SessionView,
    value: &str,
    max_age: i32,
) -> Response {
    let mut response = Json(view).into_response();
    set_cookie(&mut response, state.settings.mode.cookie(), value, max_age);
    response
}

async fn establish(
    state: &SessionState,
    headers: &HeaderMap,
    actor: Actor,
    mut txn: Transaction<'_, Postgres>,
) -> Result<Response, SessionError> {
    let token = new_token().map_err(unavailable)?;
    sqlx::query(
        "DELETE FROM public.web_sessions WHERE expires_at <= clock_timestamp() OR token_hash = $1",
    )
    .bind(cookie_hash(headers, state.settings.mode.cookie()))
    .execute(&mut *txn)
    .await
    .map_err(unavailable)?;
    sqlx::query("INSERT INTO public.web_sessions (token_hash, actor_id, expires_at) VALUES ($1, $2, clock_timestamp() + make_interval(secs => $3))")
        .bind(Sha256::digest(token).to_vec()).bind(&actor.id).bind(f64::from(SESSION_SECONDS))
        .execute(&mut *txn).await.map_err(unavailable)?;
    let view = state.view(Some(actor), &mut *txn).await?;
    txn.commit().await.map_err(unavailable)?;
    Ok(session_response(
        state,
        view,
        &hex::encode(token),
        SESSION_SECONDS,
    ))
}

async fn pick_local(
    State(state): State<SessionState>,
    headers: HeaderMap,
    input: Result<Json<LocalLogin>, JsonRejection>,
) -> Result<Response, SessionError> {
    if state.settings.mode != Mode::Local {
        return Err(error(
            StatusCode::NOT_FOUND,
            "Local workspaces are disabled.",
        ));
    }
    let Json(login) = input.map_err(|bad| error(bad.status(), "Supply a local participant id."))?;
    let actor = local_persona(&login.id)
        .ok_or_else(|| error(StatusCode::BAD_REQUEST, "Unknown local participant."))?;
    let txn = state.pool.begin().await.map_err(unavailable)?;
    establish(&state, &headers, actor, txn).await
}

async fn sign_out(
    State(state): State<SessionState>,
    headers: HeaderMap,
) -> Result<Response, SessionError> {
    if session_actor(&state.pool, &headers, state.settings.mode)
        .await?
        .is_some_and(|actor| actor_disagrees(&headers, &actor))
    {
        return Err(changed_actor());
    }
    let view = state.view(None, &state.pool).await?;
    let mut response = session_response(&state, view, "", 0);
    let browser =
        cookie_hash(&headers, wallet::LOGIN_COOKIE).filter(|_| state.settings.mode == Mode::Wallet);
    let token = cookie_hash(&headers, state.settings.mode.cookie());
    if browser.is_some() || token.is_some() {
        let mut tx = state.pool.begin().await.map_err(unavailable)?;
        if let Some(browser) = browser {
            sqlx::query("DELETE FROM public.wallet_challenges WHERE browser_hash=$1")
                .bind(browser)
                .execute(&mut *tx)
                .await
                .map_err(unavailable)?;
            set_cookie(&mut response, wallet::LOGIN_COOKIE, "", 0);
        }
        sqlx::query("DELETE FROM public.web_sessions WHERE token_hash=$1")
            .bind(token)
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
    }
    Ok(response)
}

pub fn router(pool: PgPool, settings: Settings) -> Router {
    Router::new()
        .route("/api/session", get(current).delete(sign_out))
        .route("/api/session/local", post(pick_local))
        .route("/api/session/challenge", post(wallet::challenge))
        .route("/api/session/verify", post(wallet::verify))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .with_state(SessionState { pool, settings })
}

// Credentialed browsers cannot supply custom headers cross-origin without CORS permission.
// Checking the browser origin as well ensures accidental future CORS changes fail closed.
pub async fn protect_request(
    State(settings): State<Settings>,
    request: Request,
    next: Next,
) -> Response {
    let headers = request.headers();
    let path = request.uri().path();
    let session_route = path == "/api/session" || path.starts_with("/api/session/");
    if settings.mode == Mode::Local
        && (session_route || headers.contains_key(header::COOKIE))
        && !loopback_host(headers)
    {
        return error(
            StatusCode::FORBIDDEN,
            "Open the local workspace on localhost.",
        )
        .into_response();
    }
    let mutating = !matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    );
    if let Some(wallet) = &settings.wallet {
        if !wallet.accepts_request(headers, mutating) {
            return error(
                StatusCode::FORBIDDEN,
                "Open the workspace at its configured origin.",
            )
            .into_response();
        }
    }
    if mutating {
        if headers.get("x-csh-request").map(HeaderValue::as_bytes) != Some(b"1")
            || headers
                .get("sec-fetch-site")
                .is_some_and(|site| site == "cross-site")
            || headers
                .get(header::ORIGIN)
                .is_some_and(|origin| !same_origin_authority(origin, headers))
        {
            return error(
                StatusCode::FORBIDDEN,
                "A same-origin workspace request is required.",
            )
            .into_response();
        }
        let proof_route = matches!(path, "/api/chain/challenges" | "/api/chain/presentations");
        if !session_route && !proof_route && !headers.contains_key("x-csh-actor") {
            return error(
                StatusCode::CONFLICT,
                "Refresh your session before changing workspace data.",
            )
            .into_response();
        }
    }
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn loopback_host(headers: &HeaderMap) -> bool {
    let Some(authority) = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<axum::http::uri::Authority>().ok())
    else {
        return false;
    };
    if authority.as_str().contains('@') {
        return false;
    }
    let host = authority.host();
    host.eq_ignore_ascii_case("localhost")
        || host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

fn same_origin_authority(origin: &HeaderValue, headers: &HeaderMap) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|h| h.to_str().ok()) else {
        return false;
    };
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    ["http://", "https://"].iter().any(|scheme| {
        origin
            .strip_prefix(scheme)
            .is_some_and(|authority| authority.eq_ignore_ascii_case(host))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cookie_requires_exactly_one_complete_token() {
        let token = hex::encode([7u8; 32]);
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            format!("preferences=compact; {SESSION_COOKIE}={token}")
                .parse()
                .unwrap(),
        );
        assert_eq!(
            cookie_hash(&h, SESSION_COOKIE),
            Some(Sha256::digest([7u8; 32]).to_vec())
        );
        h.append(
            header::COOKIE,
            format!("{SESSION_COOKIE}={token}").parse().unwrap(),
        );
        assert!(cookie_hash(&h, SESSION_COOKIE).is_none());
        h.insert(header::COOKIE, "csh_session=xx".parse().unwrap());
        assert!(cookie_hash(&h, SESSION_COOKIE).is_none());
    }

    #[test]
    fn origin_checks_include_scheme_form_host_and_port() {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, "127.0.0.1:8080".parse().unwrap());
        assert!(same_origin_authority(
            &"http://127.0.0.1:8080".parse().unwrap(),
            &h
        ));
        for bad in [
            "null",
            "http://elsewhere.example",
            "http://127.0.0.1:8081",
            "http://127.0.0.1:8080/path",
        ] {
            assert!(!same_origin_authority(&bad.parse().unwrap(), &h));
        }
    }

    #[test]
    fn local_identity_requires_a_loopback_host() {
        let mut headers = HeaderMap::new();
        assert!(!loopback_host(&headers));
        for host in [
            "localhost",
            "LOCALHOST:5173",
            "127.0.0.1:8080",
            "[::1]:8080",
        ] {
            headers.insert(header::HOST, host.parse().unwrap());
            assert!(loopback_host(&headers));
        }
        for host in [
            "localhost.example",
            "192.0.2.1",
            "localhost@attacker.example",
            "other@localhost",
            "[::]",
        ] {
            headers.insert(header::HOST, host.parse().unwrap());
            assert!(!loopback_host(&headers));
        }
    }
}
