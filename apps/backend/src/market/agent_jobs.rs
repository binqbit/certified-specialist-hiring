//! Durable first-party turns. The same idempotency key is replayed if the
//! worker stops between committing the business action and completing the job.
use super::{
    agent_context,
    agent_intents::{self, Intent},
    *,
};
use axum::extract::{Path, State};
use sqlx::PgConnection;
use std::time::Duration;

#[derive(sqlx::FromRow)]
struct Job {
    id: String,
    lease: String,
    owner_id: String,
    proposal_id: String,
    incoming_revision: Option<i32>,
    action: Option<Value>,
}

pub(super) async fn enqueue_in(
    db: &mut PgConnection,
    proposal: &str,
    owner: &str,
    intent: &Intent,
) -> Result<String> {
    let id = sqlx::query_scalar(
        "INSERT INTO public.agent_jobs(proposal_id,owner_id,action)
        SELECT id,$2,$3 FROM public.market_proposals WHERE id=$1 AND $2 IN (client_id,specialist_id)
        RETURNING id::text",
    )
    .bind(proposal)
    .bind(owner)
    .bind(json!(intent))
    .fetch_optional(db)
    .await?
    .ok_or_else(missing)?;
    Ok(id)
}

pub(super) async fn enqueue(
    State(m): State<Market>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Payload(intent): Payload<Intent>,
) -> Reply {
    let owner = actor(&m, &headers).await?;
    let mut change =
        mutation::Mutation::begin(&m, &owner, &headers, &format!("agent-job:{id}"), &intent)
            .await?;
    if let Some(v) = change.previous {
        return Ok(Json(v));
    }
    let job = enqueue_in(&mut change.tx, &id, &owner.id, &intent).await?;
    change.finish(json!({"jobId":job})).await
}

pub(super) async fn history(
    State(m): State<Market>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Reply {
    let owner = actor(&m, &headers).await?;
    let rows:Value=sqlx::query_scalar("SELECT coalesce((SELECT jsonb_agg(x.item ORDER BY x.created_at DESC,x.id)
      FROM (SELECT j.id,j.created_at,jsonb_build_object('jobId',j.id,'status',j.status,
                   'createdAt',j.created_at,'finishedAt',j.finished_at,'receipt',r.response) AS item
            FROM public.agent_jobs j LEFT JOIN public.market_mutations r
              ON r.actor_id=j.owner_id AND r.request_key='turn:'||j.id::text
            WHERE j.proposal_id=p.id AND j.owner_id=$2 ORDER BY j.created_at DESC,j.id LIMIT 50) x),'[]'::jsonb)
      FROM public.market_proposals p WHERE id=$1 AND $2 IN (client_id,specialist_id)")
        .bind(id).bind(&owner.id).fetch_optional(&m.pool).await?.ok_or_else(missing)?;
    Ok(Json(json!({"items":rows})))
}

async fn execute(pool: &PgPool, owner: &Actor, job: &Job) -> Result<()> {
    let payload = if let Some(payload) = &job.action {
        payload.clone()
    } else {
        let ctx = agent_context::read(pool, owner, &job.proposal_id).await?;
        let revision = job.incoming_revision.ok_or_else(conflict)?;
        if ctx["revision"] != revision {
            return Err(conflict());
        }
        let quote = ctx["shared"]["quotes"]
            .as_array()
            .and_then(|quotes| quotes.last())
            .filter(|quote| quote["revision"] == revision)
            .ok_or_else(conflict)?;
        let payload = json!({"kind":"requestOwnerReview","reason":"reviewTerms",
            "expectedProposalRevision":revision,"expectedPolicyRevision":ctx["settings"]["policyRevision"],
            "expectedMandateRevision":ctx["settings"]["mandateRevision"],
            "terms":{"priceMicroCcd":quote["priceMicroCcd"],"minutes":quote["minutes"],"deadline":quote["deadline"]}});
        // Freeze the exact intended action so retries can retrieve its original
        // receipt even after the owner has changed the proposal or their policy.
        let result=sqlx::query("UPDATE public.agent_jobs SET action=$3 WHERE id=$1::text::uuid AND lease=$2::text::uuid")
            .bind(&job.id).bind(&job.lease).bind(&payload).execute(pool).await?;
        if result.rows_affected() == 0 {
            return Err(conflict());
        }
        payload
    };
    let intent = serde_json::from_value(payload).map_err(|_| invalid("Invalid stored turn."))?;
    agent_intents::evaluate(
        pool,
        owner,
        &job.proposal_id,
        &format!("turn:{}", job.id),
        intent,
    )
    .await?;
    Ok(())
}

async fn next(pool: &PgPool, mode: Mode) -> std::result::Result<bool, sqlx::Error> {
    let job: Option<Job> = sqlx::query_as("WITH candidate AS (
        SELECT id FROM public.agent_jobs WHERE status IN ('pending','running') AND available_at<=clock_timestamp()
          AND (owner_id LIKE 'local:%')=$1 ORDER BY available_at,id FOR UPDATE SKIP LOCKED LIMIT 1)
        UPDATE public.agent_jobs j SET status='running',lease=gen_random_uuid(),attempts=attempts+1,
          available_at=clock_timestamp()+interval '90 seconds' FROM candidate c WHERE j.id=c.id
        RETURNING j.id::text,j.lease::text,j.proposal_id,j.owner_id,j.action,j.incoming_revision")
        .bind(mode==Mode::Local).fetch_optional(pool).await?;
    let Some(job) = job else { return Ok(false) };
    let status = if let Some(owner) = crate::identity::stored_actor(mode, &job.owner_id) {
        match tokio::time::timeout(Duration::from_secs(60), execute(pool, &owner, &job)).await {
            Ok(Ok(())) => "completed",
            Ok(Err(e)) if e.0.status() == StatusCode::CONFLICT => "stale",
            Ok(Err(e)) if e.0.status().is_client_error() => "refused",
            _ => "pending",
        }
    } else {
        "refused"
    };
    sqlx::query(
        "UPDATE public.agent_jobs SET status=$3,lease=NULL,
        finished_at=CASE WHEN $3='pending' THEN NULL ELSE clock_timestamp() END,
        available_at=clock_timestamp()+make_interval(secs=>least(attempts,30)*2)
        WHERE id=$1::text::uuid AND lease=$2::text::uuid",
    )
    .bind(&job.id)
    .bind(&job.lease)
    .bind(status)
    .execute(pool)
    .await?;
    Ok(true)
}

pub(crate) async fn run(pool: &PgPool, mode: Mode) {
    if mode == Mode::ReadOnly {
        std::future::pending::<()>().await;
    }
    loop {
        match next(pool, mode).await {
            Ok(true) => continue,
            Ok(false) => (),
            Err(e) => tracing::warn!(error=%e,"agent turn queue unavailable"),
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}
