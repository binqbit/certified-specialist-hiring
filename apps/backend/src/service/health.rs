use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use axum::{
    extract::{Request, State},
    http::{header::CONTENT_TYPE, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde::Serialize;
use sqlx::PgPool;
use tokio::{
    sync::watch,
    time::{self, MissedTickBehavior},
};

use super::dependencies::Dependencies;
use super::metrics::Metrics;

const PROBE_INTERVAL: Duration = Duration::from_secs(5);
const MAX_CHECK_AGE: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub(super) struct Check {
    at: Instant,
    dependencies: BTreeMap<&'static str, bool>,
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

fn status(last_check: Option<&Check>) -> Status {
    match last_check {
        None => Status::Starting,
        Some(check) if check.at.elapsed() >= MAX_CHECK_AGE => Status::Stale,
        Some(check) if check.dependencies.values().all(|passed| *passed) => Status::Ready,
        Some(_) => Status::Unavailable,
    }
}

#[derive(Serialize)]
struct Health {
    status: Status,
}

async fn ready(State(state): State<HttpState>) -> impl IntoResponse {
    let guard = state.last_check.borrow();
    let check = guard.as_ref();
    let status = status(check);
    let code = if status == Status::Ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    let mut body = serde_json::json!({ "status": status });
    if let Some(check) = check.filter(|c| c.dependencies.len() > 1) {
        body["dependencies"] = serde_json::Value::Object(
            check
                .dependencies
                .iter()
                .map(|(name, ok)| {
                    let state = match (&status, ok) {
                        (Status::Stale, _) => "stale",
                        (_, true) => "ready",
                        (_, false) => "unavailable",
                    };
                    (name.to_string(), serde_json::json!(state))
                })
                .collect(),
        );
    }
    (code, Json(body))
}

async fn render_metrics(State(state): State<HttpState>) -> Response {
    let guard = state.last_check.borrow();
    let check = guard.as_ref();
    let state_status = status(check);
    let ready = state_status == Status::Ready;
    if let Some(check) = check {
        for (name, ok) in &check.dependencies {
            state
                .metrics
                .dependency
                .with_label_values(&[*name])
                .set(i64::from(*ok && state_status != Status::Stale));
        }
    }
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

pub(super) async fn measure(
    State(metrics): State<Arc<Metrics>>,
    request: Request,
    next: Next,
) -> Response {
    let start = Instant::now();
    let response = next.run(request).await;
    metrics
        .request_duration
        .with_label_values(&[response.status().as_str()])
        .observe(start.elapsed().as_secs_f64());
    response
}

pub(super) async fn probe(
    dependencies: &Dependencies,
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
        let outcome = dependencies.check(pool, model_name).await;
        if outcome["database"].is_none() {
            if let Some(heartbeat) = &metrics.last_heartbeat {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default();
                heartbeat.set(now.as_secs() as i64);
            }
        }
        checks.send_replace(Some(Check {
            at: Instant::now(),
            dependencies: outcome
                .iter()
                .map(|(name, issue)| (*name, issue.is_none()))
                .collect(),
        }));
        if previous.as_ref() != Some(&outcome) {
            if outcome.values().all(Option::is_none) {
                tracing::info!("service ready");
            } else {
                tracing::warn!(dependencies = ?outcome, "service unavailable");
            }
            previous = Some(outcome);
        }
    }
}

pub(super) fn routes(checks: watch::Receiver<Option<Check>>, metrics: Arc<Metrics>) -> Router {
    Router::new()
        .route(
            "/livez",
            get(|| async {
                Json(Health {
                    status: Status::Alive,
                })
            }),
        )
        .route("/readyz", get(ready))
        .route("/metrics", get(render_metrics))
        .with_state(HttpState {
            last_check: checks,
            metrics,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_success_cannot_keep_a_stalled_service_ready() {
        assert_eq!(status(None), Status::Starting);
        assert_eq!(
            status(Some(&Check {
                at: Instant::now(),
                dependencies: BTreeMap::from([("database", true)])
            })),
            Status::Ready
        );
        assert_eq!(
            status(Some(&Check {
                at: Instant::now(),
                dependencies: BTreeMap::from([("database", true), ("contracts", false)])
            })),
            Status::Unavailable
        );
        assert_eq!(
            status(Some(&Check {
                at: Instant::now() - MAX_CHECK_AGE,
                dependencies: BTreeMap::from([("database", true)])
            })),
            Status::Stale
        );
    }
}
