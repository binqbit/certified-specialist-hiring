use super::{brief_draft, candidate_analysis, negotiation, proposal_research, provider};
use crate::identity::Mode;
use sqlx::{PgConnection, PgPool};

// A stale heartbeat also disables new opt-ins when the worker has gone offline.
pub(super) async fn available_model(db: &mut PgConnection) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT openai_model FROM public.worker_heartbeat WHERE id=1 AND last_seen_at BETWEEN greatest(pg_postmaster_start_time(), clock_timestamp()-interval '15 seconds') AND clock_timestamp()")
        .fetch_optional(db).await.map(Option::flatten)
}

/// Each queue drains ready jobs immediately, without delaying the other queues.
/// Database claims, leases and retry policy stay with the owning workflow.
pub(crate) async fn run(
    pool: &PgPool,
    mode: Mode,
    client: Option<&provider::Client>,
) -> anyhow::Result<()> {
    if mode == Mode::ReadOnly {
        std::future::pending::<()>().await;
    }
    let second = std::time::Duration::from_secs(1);
    tokio::select! {
        () = poll("agent turn", 2 * second, || negotiation::jobs::next(pool, mode, client)) => anyhow::bail!("agent queue stopped"),
        () = poll("candidate analysis", 2 * second, || candidate_analysis::next(pool, mode, client)) => anyhow::bail!("candidate analysis queue stopped"),
        () = poll("proposal research", 2 * second, || proposal_research::next(pool, mode, client)) => anyhow::bail!("proposal research queue stopped"),
        () = poll("brief draft", second, || brief_draft::next(pool, mode, client)) => anyhow::bail!("brief draft queue stopped"),
    }
}

async fn poll<F>(queue: &'static str, idle_delay: std::time::Duration, mut next: impl FnMut() -> F)
where
    F: std::future::Future<Output = Result<bool, sqlx::Error>>,
{
    loop {
        match next().await {
            Ok(true) => continue,
            Ok(false) => (),
            Err(error) => tracing::warn!(%error, queue, "agent queue unavailable"),
        }
        tokio::time::sleep(idle_delay).await;
    }
}
