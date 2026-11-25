use super::*;
use std::time::Duration;

#[derive(sqlx::FromRow)]
struct Job {
    id: String,
    lease: String,
    proposal_id: String,
    owner_id: String,
    model: String,
    snapshot: Vec<u8>,
    attempts: i32,
}

enum Outcome {
    Completed { report: Value, gate: Vec<u8> },
    Status(&'static str),
}

async fn analyze(
    pool: &PgPool,
    owner: &Actor,
    job: &Job,
    client: &model::Client,
) -> Result<Outcome> {
    // Read public chain data outside SQL locks. Recheck the complete private
    // input revision immediately before dispatch and again before persistence.
    let ctx = assessment::assessed_context(pool, owner, &job.proposal_id, None).await?;
    if fingerprint(&ctx, &ctx["workHistory"]) != job.snapshot
        || !is_current(pool, owner, job).await?
    {
        return Ok(Outcome::Status("stale"));
    }
    let research = report::Report::new(&ctx);
    let answer = match client
        .decide(
            report::INSTRUCTIONS,
            &research.input(),
            "proposal_research",
            &report::schema(),
        )
        .await
    {
        Ok(v) => v,
        Err(e) if e.retryable() => return Ok(Outcome::Status("pending")),
        Err(_) => return Ok(Outcome::Status("failed")),
    };
    let Some(report) = research.resolve(answer) else {
        return Ok(Outcome::Status("failed"));
    };
    if !is_current(pool, owner, job).await? {
        return Ok(Outcome::Status("stale"));
    }
    Ok(Outcome::Completed {
        report,
        gate: gate_hash(&ctx),
    })
}

async fn is_current(pool: &PgPool, owner: &Actor, job: &Job) -> Result<bool> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let current = version(&mut tx, owner, &job.proposal_id).await?;
    let leased:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM public.proposal_research WHERE id=$1::text::uuid AND lease=$2::text::uuid)")
        .bind(&job.id).bind(&job.lease).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(leased && job.snapshot == current.hash)
}

pub(super) async fn next(
    pool: &PgPool,
    mode: Mode,
    client: Option<&model::Client>,
) -> std::result::Result<bool, sqlx::Error> {
    let job:Option<Job>=sqlx::query_as("WITH pick AS (SELECT proposal_id,owner_id FROM public.proposal_research
        WHERE (owner_id LIKE 'local:%')=$1 AND status IN ('pending','running') AND available_at<=clock_timestamp()
        ORDER BY available_at,id FOR UPDATE SKIP LOCKED LIMIT 1)
        UPDATE public.proposal_research j SET status='running',lease=gen_random_uuid(),attempts=attempts+1,
          available_at=clock_timestamp()+interval '100 seconds' FROM pick
        WHERE (j.proposal_id,j.owner_id)=(pick.proposal_id,pick.owner_id)
        RETURNING j.id::text,j.lease::text,j.proposal_id,j.owner_id,j.model,j.snapshot,j.attempts")
        .bind(mode==Mode::Local).fetch_optional(pool).await?;
    let Some(job) = job else {
        return Ok(false);
    };
    let outcome = match (crate::identity::stored_actor(mode, &job.owner_id), client) {
        _ if job.attempts > 3 => Outcome::Status("failed"),
        (None, _) => Outcome::Status("stale"),
        (Some(owner), Some(client)) if client.name() == job.model => {
            match tokio::time::timeout(Duration::from_secs(85), analyze(pool, &owner, &job, client))
                .await
            {
                Ok(Ok(v)) => v,
                Ok(Err(e)) if e.0.status().is_client_error() => Outcome::Status("stale"),
                _ => Outcome::Status("pending"),
            }
        }
        _ => Outcome::Status("unavailable"),
    };
    let (status, report, gate) = match outcome {
        Outcome::Completed { report, gate } => ("completed", Some(report), Some(gate)),
        Outcome::Status("pending") if job.attempts >= 3 => ("failed", None, None),
        Outcome::Status(status) => (status, None, None),
    };
    sqlx::query("UPDATE public.proposal_research SET status=$3,lease=NULL,report=$4,gate_hash=$5,
        checked_at=CASE WHEN $3='completed' THEN clock_timestamp() END,
        available_at=clock_timestamp()+make_interval(secs=>4*attempts) WHERE id=$1::text::uuid AND lease=$2::text::uuid")
        .bind(job.id).bind(job.lease).bind(status).bind(report).bind(gate).execute(pool).await?;
    Ok(true)
}

pub(crate) async fn run(pool: &PgPool, mode: Mode, client: Option<&model::Client>) {
    if mode == Mode::ReadOnly {
        std::future::pending::<()>().await;
    }
    loop {
        match next(pool, mode, client).await {
            Ok(true) => continue,
            Ok(false) => (),
            Err(e) => tracing::warn!(error=%e,"proposal research queue unavailable"),
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}
