use std::{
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

use super::metrics::Metrics;
use crate::{database, Role};

const PROBE_INTERVAL: Duration = Duration::from_secs(5);
const MAX_CHECK_AGE: Duration = Duration::from_secs(15);

#[derive(Clone, Copy)]
pub(super) struct Check {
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

async fn render_metrics(State(state): State<HttpState>) -> Response {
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
