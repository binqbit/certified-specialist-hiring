//! Lifecycle and HTTP composition for the API and first-party worker binaries.
mod api;
mod dependencies;
mod health;
mod metrics;
mod web;

use anyhow::{Context, Result};
use axum::middleware;
use sqlx::PgPool;
use std::{
    future::{Future, IntoFuture},
    net::SocketAddr,
    sync::Arc,
    time::Duration,
};
use tokio::{net::TcpListener, sync::watch, time};

use crate::{
    booking, identity,
    market::agents::{self, provider},
    Role,
};
use metrics::Metrics;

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
    let settings = identity::Settings::load()?;
    let mode = settings.mode();
    let dependencies = dependencies::Dependencies::new(role, settings.clone())?;
    let mut router = health::routes(rx, telemetry.clone());
    if role == Role::Api {
        router = router.merge(api::routes(&pool, settings)?);
    }
    let router = router.layer(middleware::from_fn_with_state(
        telemetry.clone(),
        health::measure,
    ));
    let server = axum::serve(listener, router).with_graceful_shutdown(shutdown_signal()?);
    tracing::info!(service = role.name(), %address, "backend listening");
    let model = if role == Role::Worker {
        provider::Client::from_env()?
    } else {
        None
    };
    tokio::select! {
        result = server.into_future() => result.context("serve backend HTTP")?,
        () = health::probe(&dependencies, &pool, tx, &telemetry, model.as_ref().map(provider::Client::name)) => anyhow::bail!("dependency monitor stopped"),
        result = agents::run(&pool,mode,model.as_ref()), if role==Role::Worker => {
            result?;
            anyhow::bail!("agent queues stopped");
        },
        () = booking::attempts::run(&pool,mode), if role==Role::Worker => anyhow::bail!("wallet reconciliation stopped"),
        () = booking::index::run(&pool,mode), if role==Role::Worker => anyhow::bail!("booking reconciliation stopped"),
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
