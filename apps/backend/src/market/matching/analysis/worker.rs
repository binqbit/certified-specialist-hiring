use super::*;

#[derive(sqlx::FromRow)]
struct Job {
    id: String,
    lease: String,
    brief_id: String,
    owner_id: String,
    model: String,
    attempts: i32,
    snapshot: Value,
}

struct Outcome {
    status: &'static str,
    checked_at: Option<chrono::DateTime<Utc>>,
    result: Option<Value>,
}
impl Outcome {
    fn status(status: &'static str) -> Self {
        Self {
            status,
            checked_at: None,
            result: None,
        }
    }
}

async fn analyze(
    pool: &PgPool,
    owner: &Actor,
    job: &Job,
    client: &model::Client,
) -> Result<Outcome> {
    let mut connection = pool.acquire().await?;
    if snapshot(&mut connection, &job.brief_id, &job.owner_id).await? != job.snapshot {
        return Ok(Outcome::status("stale"));
    }
    drop(connection);
    let selected: Vec<(String, i32)> = serde_json::from_value(job.snapshot["offers"].clone())
        .map_err(|_| invalid("Invalid saved shortlist."))?;
    let ids: Vec<_> = selected.iter().map(|(id, _)| id.clone()).collect();
    let (brief, _, items) = assessed_page(pool, owner, &job.brief_id, None, Some(&ids)).await?;
    if job.snapshot["briefRevision"] != brief.revision
        || job.snapshot["remaining"] != brief.remaining
        || !items
            .iter()
            .map(|(o, _)| (&o.id, o.revision))
            .eq(selected.iter().map(|(id, rev)| (id, *rev)))
    {
        return Ok(Outcome::status("stale"));
    }
    let checked_at = Utc::now();
    let result = if items.is_empty() {
        json!([])
    } else {
        let report = report::Report::new(&brief, items);
        let answer = match client
            .decide(
                report::INSTRUCTIONS,
                &report.input(),
                "candidate_analysis",
                &report::schema(),
            )
            .await
        {
            Ok(value) => value,
            Err(error) if error.retryable() => return Ok(Outcome::status("pending")),
            Err(_) => return Ok(Outcome::status("failed")),
        };
        let Some(ranked) = report.resolve(answer) else {
            return Ok(Outcome::status("failed"));
        };
        ranked
    };
    let mut connection = pool.acquire().await?;
    if snapshot(&mut connection, &job.brief_id, &job.owner_id).await? != job.snapshot {
        return Ok(Outcome::status("stale"));
    }
    Ok(Outcome {
        status: "completed",
        checked_at: Some(checked_at),
        result: Some(result),
    })
}

pub(super) async fn next(
    pool: &PgPool,
    mode: Mode,
    client: Option<&model::Client>,
) -> std::result::Result<bool, sqlx::Error> {
    let job:Option<Job> = sqlx::query_as("WITH picked AS (
        SELECT id FROM public.match_analyses WHERE status IN ('pending','running') AND available_at<=clock_timestamp()
        AND (owner_id LIKE 'local:%')=$1 ORDER BY available_at,id FOR UPDATE SKIP LOCKED LIMIT 1)
        UPDATE public.match_analyses j SET status='running',lease=gen_random_uuid(),
        attempts=attempts+1,available_at=clock_timestamp()+interval '3 minutes'
        FROM picked WHERE j.id=picked.id RETURNING j.id::text,j.lease::text,j.brief_id,j.owner_id,
        j.model,j.attempts,j.snapshot")
        .bind(mode==Mode::Local).fetch_optional(pool).await?;
    let Some(job) = job else { return Ok(false) };
    let owner = crate::identity::stored_actor(mode, &job.owner_id);
    let mut outcome = match (owner, client) {
        (Some(owner), Some(client)) if client.name() == job.model && job.attempts <= 3 => {
            match tokio::time::timeout(
                Duration::from_secs(140),
                analyze(pool, &owner, &job, client),
            )
            .await
            {
                Ok(Ok(result)) => result,
                Ok(Err(error)) if error.0.status().is_client_error() => Outcome::status("stale"),
                _ => Outcome::status("pending"),
            }
        }
        (None, _) => Outcome::status("stale"),
        _ if job.attempts > 3 => Outcome::status("failed"),
        _ => Outcome::status("unavailable"),
    };
    if outcome.status == "pending" && job.attempts >= 3 {
        outcome = Outcome::status("failed");
    }
    sqlx::query("UPDATE public.match_analyses SET status=$3,lease=NULL,result=$4,checked_at=$5,
        available_at=clock_timestamp()+make_interval(secs=>attempts*4) WHERE id=$1::text::uuid AND lease=$2::text::uuid")
        .bind(&job.id).bind(&job.lease).bind(outcome.status).bind(outcome.result).bind(outcome.checked_at)
        .execute(pool).await?;
    Ok(true)
}

pub(crate) async fn run(pool: &PgPool, mode: Mode, client: Option<&model::Client>) {
    if mode == Mode::ReadOnly {
        std::future::pending::<()>().await;
    }
    loop {
        match next(pool, mode, client).await {
            Ok(true) => continue,
            Err(error) => tracing::warn!(%error,"candidate analysis queue unavailable"),
            Ok(false) => (),
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}
