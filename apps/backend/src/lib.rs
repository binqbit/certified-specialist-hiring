mod booking;
mod chain;
mod database;
mod identity;
mod market;
mod metrics;
mod model;
mod service;
mod web;
mod work_schemas;

use std::{env, process::ExitCode};

use anyhow::{bail, Context, Result};
use tracing_subscriber::EnvFilter;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Api,
    Worker,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Self::Api => "api",
            Self::Worker => "worker",
        }
    }
}

pub async fn run(role: Role) -> ExitCode {
    let filter = match EnvFilter::builder()
        .with_default_directive(tracing::Level::INFO.into())
        .from_env()
    {
        Ok(filter) => filter,
        Err(_) => {
            eprintln!("invalid RUST_LOG filter");
            return ExitCode::FAILURE;
        }
    };
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .json()
        .init();
    match entrypoint(role).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(service = role.name(), error = %format!("{error:#}"), "backend stopped");
            ExitCode::FAILURE
        }
    }
}

async fn entrypoint(role: Role) -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if !args.is_empty() {
        if role == Role::Worker && args.len() == 1 && args[0] == "delivery" {
            let pool = database::pool(role)?;
            return booking::run_delivery_signer(&pool).await;
        }
        if role == Role::Api && args.len() == 1 && args[0] == "migrate" {
            let mode = identity::Settings::load()?.mode();
            database::migrate().await?;
            if mode == identity::Mode::Local {
                let pool = database::pool(Role::Api)?;
                market::seed_local(&pool).await?;
                pool.close().await;
            }
            return Ok(());
        }
        bail!("usage: api [migrate] or worker [delivery]");
    }

    let address = match env::var("CSH_LISTEN") {
        Ok(value) => value.parse().context("invalid CSH_LISTEN socket address")?,
        Err(env::VarError::NotPresent) => ([0, 0, 0, 0], 8080).into(),
        Err(error) => return Err(error).context("invalid CSH_LISTEN"),
    };
    service::serve(role, address, database::pool(role)?).await
}
