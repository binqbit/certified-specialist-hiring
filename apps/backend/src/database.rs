use std::{env, fs, time::Duration};

use anyhow::{ensure, Context, Result};
use sqlx::{
    migrate::Migrator,
    postgres::{PgConnectOptions, PgPoolOptions},
    Connection, PgConnection, PgPool,
};

use crate::Role;

pub const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
static MIGRATIONS: Migrator = sqlx::migrate!();

fn required(name: &str) -> Result<String> {
    let value = env::var(name).with_context(|| format!("{name} is required"))?;
    ensure!(!value.is_empty(), "{name} must be nonempty");
    Ok(value)
}

fn connect_options(application: &str) -> Result<PgConnectOptions> {
    let port = match env::var("POSTGRES_PORT") {
        Ok(value) => value.parse::<u16>().context("invalid POSTGRES_PORT")?,
        Err(env::VarError::NotPresent) => 5432,
        Err(error) => return Err(error).context("invalid POSTGRES_PORT"),
    };
    let secret = fs::read_to_string(required("POSTGRES_PASSWORD_FILE")?)
        .context("could not read POSTGRES_PASSWORD_FILE")?;
    let password = secret.strip_suffix('\n').unwrap_or(&secret);
    let password = password.strip_suffix('\r').unwrap_or(password);
    ensure!(
        !password.is_empty() && !password.contains(['\r', '\n', '\0']),
        "POSTGRES_PASSWORD_FILE must contain a single nonempty line"
    );
    Ok(PgConnectOptions::new_without_pgpass()
        .host(&required("POSTGRES_HOST")?)
        .port(port)
        .database(&required("POSTGRES_DB")?)
        .username(&required("POSTGRES_USER")?)
        .password(password)
        .application_name(application))
}

pub fn pool(role: Role) -> Result<PgPool> {
    let options = connect_options(role.name())?.options([("statement_timeout", "1500ms")]);
    Ok(PgPoolOptions::new()
        .max_connections(4)
        .acquire_timeout(PROBE_TIMEOUT)
        .connect_lazy_with(options))
}

pub async fn migrate() -> Result<()> {
    let options = connect_options("migrator")?
        .options([("lock_timeout", "60s"), ("statement_timeout", "5min")]);
    let mut connection = tokio::time::timeout(
        Duration::from_secs(10),
        PgConnection::connect_with(&options),
    )
    .await
    .context("migration database connection timed out")??;
    // SQLx holds a PostgreSQL advisory lock and records checksums with each migration.
    MIGRATIONS
        .run(&mut connection)
        .await
        .context("migrate PostgreSQL")?;
    connection.close().await?;
    tracing::info!("database migrations are current");
    Ok(())
}

fn schema_matches(ledger: &[(i64, bool, Vec<u8>)]) -> bool {
    MIGRATIONS
        .iter()
        .filter(|m| m.migration_type.is_up_migration())
        .map(|m| (m.version, true, m.checksum.as_ref()))
        .eq(ledger.iter().map(|(v, ok, sum)| (*v, *ok, sum.as_slice())))
}

pub async fn check(pool: &PgPool, role: Role, model: Option<&str>) -> Result<()> {
    let mut connection = pool
        .acquire()
        .await
        .context("acquire PostgreSQL connection")?;
    let ledger = sqlx::query_as::<_, (i64, bool, Vec<u8>)>(
        "SELECT version, success, checksum FROM public._sqlx_migrations ORDER BY version",
    )
    .fetch_all(&mut *connection)
    .await
    .context("read migration history")?;
    ensure!(
        schema_matches(&ledger),
        "database migration history differs from this build"
    );
    if role == Role::Worker {
        let result = sqlx::query(
            "UPDATE public.worker_heartbeat SET last_seen_at = clock_timestamp(), openai_model = $1 WHERE id = 1",
        )
        .bind(model)
        .execute(&mut *connection)
        .await
        .context("update worker heartbeat")?;
        ensure!(
            result.rows_affected() == 1,
            "worker heartbeat row is missing"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readiness_requires_exact_applied_history() {
        let ledger: Vec<_> = MIGRATIONS
            .iter()
            .filter(|m| m.migration_type.is_up_migration())
            .map(|m| (m.version, true, m.checksum.to_vec()))
            .collect();
        assert!(!ledger.is_empty());
        assert!(schema_matches(&ledger));
        assert!(!schema_matches(&ledger[1..]));

        let mut future = ledger.clone();
        future.push((i64::MAX, true, vec![]));
        assert!(!schema_matches(&future));

        let mut dirty = ledger.clone();
        dirty[0].1 = false;
        assert!(!schema_matches(&dirty));

        let mut changed = ledger;
        changed[0].2[0] ^= 1;
        assert!(!schema_matches(&changed));
    }
}
