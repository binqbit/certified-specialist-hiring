//! Probe the dependencies used by the configured process without acting as a participant.
use crate::{booking, chain, database, identity, Role};
use anyhow::{ensure, Context, Result};
use sqlx::PgPool;
use std::{collections::BTreeMap, env, future::Future, sync::OnceLock, time::Duration};
use tokio::time::timeout;

pub(super) struct Dependencies {
    role: Role,
    identity: identity::Settings,
    deployment: Option<chain::Deployment>,
    storage: bool,
    delivery_key: Option<String>,
    work_verifier: OnceLock<[u8; 32]>,
}

impl Dependencies {
    pub(super) fn new(role: Role, identity: identity::Settings) -> Result<Self> {
        Ok(Self {
            role,
            identity,
            deployment: chain::deployment()?,
            storage: [
                "CSH_S3_ENDPOINT",
                "CSH_S3_BUCKET",
                "CSH_S3_ACCESS_KEY_FILE",
                "CSH_S3_SECRET_KEY_FILE",
            ]
            .iter()
            .any(|name| env::var_os(name).is_some()),
            work_verifier: OnceLock::new(),
            delivery_key: env::var("CSH_DELIVERY_PUBLIC_KEY")
                .ok()
                .filter(|key| !key.is_empty()),
        })
    }

    pub(super) async fn check(
        &self,
        pool: &PgPool,
        model: Option<&str>,
    ) -> BTreeMap<&'static str, Option<String>> {
        let wallet = self.identity.mode() == identity::Mode::Wallet;
        let deployed = wallet && self.deployment.is_some();
        let api = self.role == Role::Api;
        let (db, node, contracts, verifier, storage, signer) = tokio::join!(
            timeout(
                database::PROBE_TIMEOUT,
                database::check(pool, self.role, model)
            ),
            probe(wallet && !deployed, self.identity.check_wallet_node()),
            probe(deployed, booking::check_deployment()),
            probe(deployed && api, chain::verifier::check_readiness()),
            probe(self.storage && api, booking::check_storage()),
            probe(
                deployed && api && self.delivery_key.is_some(),
                self.signer(pool)
            ),
        );
        let db = db.context("database check timed out").and_then(|r| r);
        let mut checks = BTreeMap::from([("database", problem(&db))]);
        for (name, result) in [
            ("walletNode", node),
            ("verifier", verifier),
            ("storage", storage),
        ] {
            if let Some(result) = result {
                checks.insert(name, problem(&result));
            }
        }
        if let Some(result) = contracts {
            checks.insert("contracts", problem(&result));
            if let Ok((true, key)) = result {
                // The deployment and its config are immutable for the lifetime of this process.
                self.work_verifier.get_or_init(|| key);
            }
        }
        if api {
            let mut signer_issue = signer.as_ref().map(problem);
            if let Some(key) = self.work_verifier.get() {
                checks
                    .entry("storage")
                    .or_insert_with(|| Some("storage not configured for work".into()));
                let separate_key = self
                    .delivery_key
                    .as_ref()
                    .and_then(|key| hex::decode(key).ok())
                    .is_some_and(|delivery| delivery.as_slice() != key);
                if !separate_key {
                    signer_issue = Some(Some("a separate delivery key is required".into()));
                }
            }
            if let Some(issue) = signer_issue {
                checks.insert("deliverySigner", issue);
            }
        }
        checks
    }

    async fn signer(&self, pool: &PgPool) -> Result<()> {
        let deployment = self.deployment.context("missing delivery deployment")?;
        let mut key = [0u8; 32];
        hex::decode_to_slice(
            self.delivery_key
                .as_deref()
                .context("missing delivery key")?,
            &mut key,
        )?;
        ensure!(key != [0; 32], "invalid delivery key");
        let available: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM public.delivery_signer_health WHERE deployment=$1 AND public_key=$2
             AND last_seen_at BETWEEN greatest(pg_postmaster_start_time(), clock_timestamp() - interval '75 seconds') AND clock_timestamp())",
        ).bind(deployment.key()).bind(key.as_slice()).fetch_one(pool).await?;
        ensure!(available, "delivery signer heartbeat missing or stale");
        Ok(())
    }
}

async fn probe<T>(enabled: bool, check: impl Future<Output = Result<T>>) -> Option<Result<T>> {
    if !enabled {
        return None;
    }
    Some(
        timeout(Duration::from_secs(6), check)
            .await
            .context("dependency check timed out")
            .and_then(|r| r),
    )
}

fn problem<T>(check: &Result<T>) -> Option<String> {
    check.as_ref().err().map(ToString::to_string)
}
