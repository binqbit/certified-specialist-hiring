use std::{
    future::{Future, IntoFuture},
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result};
use axum::{
    extract::{Request, State},
    http::{header::CONTENT_TYPE, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde::Serialize;
use sqlx::PgPool;
use tokio::{
    net::TcpListener,
    sync::watch,
    time::{self, MissedTickBehavior},
};

use crate::{booking, chain, database, identity, market, metrics::Metrics, model, Role};

const PROBE_INTERVAL: Duration = Duration::from_secs(5);
const MAX_CHECK_AGE: Duration = Duration::from_secs(15);

#[derive(Clone, Copy)]
struct Check {
    at: Instant,
    passed: bool,
}

#[derive(Clone)]
struct HttpState {
    last_check: watch::Receiver<Option<Check>>,
    metrics: Arc<Metrics>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Alive,
    Starting,
    Stale,
    Ready,
    Unavailable,
}

fn status(last_check: Option<Check>) -> Status {
    match last_check {
        None => Status::Starting,
        Some(check) if check.at.elapsed() >= MAX_CHECK_AGE => Status::Stale,
        Some(check) if check.passed => Status::Ready,
        Some(_) => Status::Unavailable,
    }
}

#[derive(Serialize)]
struct Health {
    status: Status,
}

async fn ready(State(state): State<HttpState>) -> impl IntoResponse {
    let status = status(*state.last_check.borrow());
    let code = if status == Status::Ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (code, Json(Health { status }))
}

async fn metrics(State(state): State<HttpState>) -> Response {
    let ready = status(*state.last_check.borrow()) == Status::Ready;
    match state.metrics.render(ready) {
        Ok(body) => (
            [(CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8")],
            body,
        )
            .into_response(),
        Err(error) => {
            tracing::error!(%error, "could not encode metrics");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

async fn measure(State(state): State<HttpState>, request: Request, next: Next) -> Response {
    let start = Instant::now();
    let response = next.run(request).await;
    state
        .metrics
        .request_duration
        .with_label_values(&[response.status().as_str()])
        .observe(start.elapsed().as_secs_f64());
    response
}

async fn probe(
    role: Role,
    pool: &PgPool,
    checks: watch::Sender<Option<Check>>,
    metrics: &Metrics,
    model_name: Option<&str>,
) {
    let mut timer = time::interval(PROBE_INTERVAL);
    timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut previous = None;

    loop {
        timer.tick().await;
        let result = time::timeout(
            database::PROBE_TIMEOUT,
            database::check(pool, role, model_name),
        )
        .await;
        let outcome = match result {
            Ok(check) => check.map_err(|error| format!("{error:#}")),
            Err(_) => Err("database probe timed out".to_owned()),
        };
        let passed = outcome.is_ok();
        if passed {
            if let Some(heartbeat) = &metrics.last_heartbeat {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default();
                heartbeat.set(now.as_secs() as i64);
            }
        }
        checks.send_replace(Some(Check {
            at: Instant::now(),
            passed,
        }));
        if previous.as_ref() != Some(&outcome) {
            match &outcome {
                Err(error) => tracing::warn!(service = role.name(), %error, "service unavailable"),
                Ok(()) => tracing::info!(service = role.name(), "service ready"),
            }
            previous = Some(outcome);
        }
    }
}

#[cfg(unix)]
fn shutdown_signal() -> Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{signal, SignalKind};
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {},
            _ = terminate.recv() => {},
        }
    })
}

#[cfg(not(unix))]
fn shutdown_signal() -> Result<impl Future<Output = ()>> {
    Ok(async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::error!(%error, "could not listen for shutdown");
        }
    })
}

pub async fn serve(role: Role, address: SocketAddr, pool: PgPool) -> Result<()> {
    let listener = TcpListener::bind(address)
        .await
        .context("bind backend listener")?;
    let (tx, rx) = watch::channel(None);
    let telemetry = Arc::new(Metrics::new(role)?);
    let state = HttpState {
        last_check: rx,
        metrics: telemetry.clone(),
    };
    let operations = Router::new()
        .route(
            "/livez",
            get(|| async {
                Json(Health {
                    status: Status::Alive,
                })
            }),
        )
        .route("/readyz", get(ready))
        .route("/metrics", get(metrics))
        .with_state(state.clone());
    let mut router = operations;
    if role == Role::Api {
        let settings = identity::Settings::load()?;
        let mode = settings.mode();
        let product = identity::router(pool.clone(), settings.clone())
            .merge(market::router(pool.clone(), mode))
            .merge(chain::router()?)
            .merge(booking::router(pool.clone(), mode))
            .route(
                "/api/qualifications/recommendations",
                get(|| async {
                    (
                        [(CONTENT_TYPE, "application/json")],
                        include_str!(
                            "../../../services/web3id-verifier/catalog/recommendations.json"
                        ),
                    )
                }),
            )
            .layer(middleware::from_fn_with_state(
                settings,
                identity::protect_request,
            ));
        router = router.merge(product);
        if let Some(dir) = std::env::var_os("CSH_WEB_DIR") {
            let dir = std::path::PathBuf::from(dir);
            anyhow::ensure!(
                dir.join("index.html").is_file(),
                "CSH_WEB_DIR has no index.html"
            );
            router = router.fallback_service(crate::web::files(dir));
        }
    }
    let router = router.layer(middleware::from_fn_with_state(state, measure));
    let server = axum::serve(listener, router).with_graceful_shutdown(shutdown_signal()?);
    tracing::info!(service = role.name(), %address, "backend listening");
    let mode = identity::Settings::load()?.mode();
    let model = if role == Role::Worker {
        model::Client::from_env()?
    } else {
        None
    };
    tokio::select! {
        result = server.into_future() => result.context("serve backend HTTP")?,
        () = probe(role, &pool, tx, &telemetry, model.as_ref().map(model::Client::name)) => anyhow::bail!("dependency monitor stopped"),
        () = market::agent_jobs::run(&pool,mode,model.as_ref()), if role==Role::Worker => anyhow::bail!("agent queue stopped"),
        () = market::matching::analysis::run(&pool,mode,model.as_ref()), if role==Role::Worker => anyhow::bail!("candidate analysis queue stopped"),
        () = market::proposal_research::run(&pool,mode,model.as_ref()), if role==Role::Worker => anyhow::bail!("proposal research queue stopped"),
        () = market::brief_draft::run(&pool,mode,model.as_ref()), if role==Role::Worker => anyhow::bail!("brief draft queue stopped"),
        () = booking::sync::run(&pool,mode), if role==Role::Worker => anyhow::bail!("booking reconciliation stopped"),
    }
    if time::timeout(Duration::from_secs(3), pool.close())
        .await
        .is_err()
    {
        tracing::warn!("database pool close timed out");
    }
    tracing::info!(service = role.name(), "backend shutdown complete");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_success_cannot_keep_a_stalled_service_ready() {
        assert_eq!(status(None), Status::Starting);
        assert_eq!(
            status(Some(Check {
                at: Instant::now(),
                passed: true
            })),
            Status::Ready
        );
        assert_eq!(
            status(Some(Check {
                at: Instant::now(),
                passed: false
            })),
            Status::Unavailable
        );
        assert_eq!(
            status(Some(Check {
                at: Instant::now() - MAX_CHECK_AGE,
                passed: true
            })),
            Status::Stale
        );
    }
}
