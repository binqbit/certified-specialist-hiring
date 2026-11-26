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
    Completed {
        report: Value,
        gate: Vec<u8>,
        snapshot: Vec<u8>,
    },
    Stale(&'static str),
    Failed(&'static str),
    Retry(&'static str),
    Unavailable,
}

async fn analyze(
    pool: &PgPool,
    owner: &Actor,
    job: &Job,
    client: &provider::Client,
) -> Result<Outcome> {
    // Read public chain data outside SQL locks. Recheck the complete private
    // input revision immediately before dispatch and again before persistence.
    let ctx = assessment::assessed_context(pool, owner, &job.proposal_id, None).await?;
    let Some(snapshot) = verified_material_hash(&ctx, &job.snapshot) else {
        return Ok(Outcome::Stale("inputsChanged"));
    };
    if !is_current(pool, owner, job, &snapshot).await? {
        return Ok(Outcome::Stale("inputsChanged"));
    }
    let research = report::Report::new(&ctx);
    let input = research.input();
    if input.to_string().len() > provider::MAX_INPUT_BYTES {
        return Ok(Outcome::Failed("inputTooLarge"));
    }
    let answer = match client
        .decide(
            report::INSTRUCTIONS,
            &input,
            "proposal_research",
            &research.schema(),
        )
        .await
    {
        Ok(v) => v,
        Err(provider::Error::Unavailable) => return Ok(Outcome::Retry("providerUnavailable")),
        Err(provider::Error::Rejected) => return Ok(Outcome::Failed("providerRejected")),
        Err(provider::Error::InvalidOutput) => return Ok(Outcome::Failed("invalidModelOutput")),
    };
    let report = match research.resolve(answer) {
        Ok(report) => report,
        Err("contextUnavailable") => return Ok(Outcome::Retry("contextUnavailable")),
        Err(reason) => return Ok(Outcome::Failed(reason)),
    };
    if !is_current(pool, owner, job, &snapshot).await? {
        return Ok(Outcome::Stale("inputsChanged"));
    }
    Ok(Outcome::Completed {
        report,
        gate: gate_hash(&ctx),
        snapshot,
    })
}

async fn is_current(pool: &PgPool, owner: &Actor, job: &Job, snapshot: &[u8]) -> Result<bool> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let current = version(&mut tx, owner, &job.proposal_id).await?;
    let leased:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM public.proposal_research WHERE id=$1::text::uuid AND lease=$2::text::uuid)")
        .bind(&job.id).bind(&job.lease).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(leased && current.hash == snapshot)
}

pub(in crate::market::agents) async fn next(
    pool: &PgPool,
    mode: Mode,
    client: Option<&provider::Client>,
) -> std::result::Result<bool, sqlx::Error> {
    let job:Option<Job>=sqlx::query_as("WITH pick AS (SELECT proposal_id,owner_id FROM public.proposal_research
        WHERE (owner_id LIKE 'local:%')=$1 AND status IN ('pending','running') AND available_at<=clock_timestamp()
        ORDER BY available_at,id FOR UPDATE SKIP LOCKED LIMIT 1)
        UPDATE public.proposal_research j SET status='running',reason=NULL,lease=gen_random_uuid(),attempts=attempts+1,
          available_at=clock_timestamp()+interval '100 seconds' FROM pick
        WHERE (j.proposal_id,j.owner_id)=(pick.proposal_id,pick.owner_id)
        RETURNING j.id::text,j.lease::text,j.proposal_id,j.owner_id,j.model,j.snapshot,j.attempts")
        .bind(mode==Mode::Local).fetch_optional(pool).await?;
    let Some(job) = job else {
        return Ok(false);
    };
    let outcome = match (crate::identity::stored_actor(mode, &job.owner_id), client) {
        _ if job.attempts > 3 => Outcome::Failed("workerInterrupted"),
        (None, _) => Outcome::Stale("inputsChanged"),
        (Some(owner), Some(client)) if client.name() == job.model => {
            match tokio::time::timeout(Duration::from_secs(85), analyze(pool, &owner, &job, client))
                .await
            {
                Ok(Ok(v)) => v,
                Ok(Err(e))
                    if matches!(e.0.status(), StatusCode::CONFLICT | StatusCode::NOT_FOUND) =>
                {
                    Outcome::Stale("inputsChanged")
                }
                _ => Outcome::Retry("contextUnavailable"),
            }
        }
        _ => Outcome::Unavailable,
    };
    let (status, reason, report, gate, snapshot) = match outcome {
        Outcome::Completed {
            report,
            gate,
            snapshot,
        } => ("completed", None, Some(report), Some(gate), Some(snapshot)),
        Outcome::Stale(reason) => ("stale", Some(reason), None, None, None),
        Outcome::Failed(reason) => ("failed", Some(reason), None, None, None),
        Outcome::Retry(reason) => (
            if job.attempts >= 3 {
                "failed"
            } else {
                "pending"
            },
            Some(reason),
            None,
            None,
            None,
        ),
        Outcome::Unavailable => ("unavailable", Some("modelUnavailable"), None, None, None),
    };
    sqlx::query("UPDATE public.proposal_research SET status=$3,lease=NULL,report=$4,gate_hash=$5,reason=$6,snapshot=coalesce($7,snapshot),
        checked_at=CASE WHEN $3='completed' THEN clock_timestamp() END,
        available_at=clock_timestamp()+make_interval(secs=>4*attempts) WHERE id=$1::text::uuid AND lease=$2::text::uuid AND snapshot=$8")
        .bind(job.id).bind(job.lease).bind(status).bind(report).bind(gate).bind(reason).bind(snapshot).bind(job.snapshot).execute(pool).await?;
    Ok(true)
}
