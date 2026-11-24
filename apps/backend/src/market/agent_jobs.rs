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

const MAX_INFERENCE_ATTEMPTS: i32 = 3;

#[derive(sqlx::FromRow)]
struct Job {
    id: String,
    lease: String,
    owner_id: String,
    proposal_id: String,
    incoming_revision: Option<i32>,
    action: Option<Value>,
    model_generation: Option<String>,
    model_revision: Option<i32>,
    attempts: i32,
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
                   'createdAt',j.created_at,'finishedAt',j.finished_at,'receipt',r.response,
                   'source',CASE WHEN model_generation IS NULL THEN 'structured' ELSE 'model' END,
                   'explanation',j.explanation,'failure',j.failure) AS item
            FROM public.agent_jobs j LEFT JOIN public.market_mutations r
              ON r.actor_id=j.owner_id AND r.request_key='turn:'||j.id::text
            WHERE j.proposal_id=p.id AND j.owner_id=$2 ORDER BY j.created_at DESC,j.id LIMIT 50) x),'[]'::jsonb)
      FROM public.market_proposals p WHERE id=$1 AND $2 IN (client_id,specialist_id)")
        .bind(id).bind(&owner.id).fetch_optional(&m.pool).await?.ok_or_else(missing)?;
    Ok(Json(json!({"items":rows})))
}

enum JobError {
    Market(MarketError),
    Model(agent_model::DecisionError),
}

impl From<MarketError> for JobError {
    fn from(e: MarketError) -> Self {
        Self::Market(e)
    }
}

async fn decide_action(
    pool: &PgPool,
    owner: &Actor,
    job: &Job,
    model: Option<&crate::model::Client>,
) -> std::result::Result<(Value, Option<String>), JobError> {
    if let Some(generation) = job.model_generation.as_deref() {
        // A crashed process may have sent its request before it lost its lease.
        // Count those attempts too. Frozen decisions bypass inference entirely.
        if job.attempts > MAX_INFERENCE_ATTEMPTS {
            return Err(JobError::Model(agent_model::DecisionError::Provider));
        }
        let client = model.ok_or(JobError::Model(agent_model::DecisionError::Unavailable))?;
        // Network reads run outside the private snapshot. Read the current owner
        // authorization after these potentially slow calls, immediately before inference.
        let eligibility = if owner.id.starts_with("local:") {
            json!({"mode":"synthetic","status":"notChecked"})
        } else {
            let fit = json!(matching::eligibility(pool, owner, &job.proposal_id).await?);
            json!({"mode":"testnet","status":fit["status"],"blockers":fit["blockers"],
                   "unknowns":fit["unknowns"],"checkedAt":fit["checkedAt"]})
        };
        let mut ctx = agent_context::read(
            pool,
            owner,
            &job.proposal_id,
            Some((generation, Some(client.name()))),
        )
        .await?;
        if ctx["revision"] != job.model_revision.ok_or_else(conflict)? {
            return Err(conflict().into());
        }
        ctx["eligibility"] = eligibility;
        let (intent, summary) = agent_model::decide(model, &ctx)
            .await
            .map_err(JobError::Model)?;
        return Ok((json!(intent), Some(summary)));
    }
    let ctx = agent_context::read(pool, owner, &job.proposal_id, None).await?;
    let revision = job.incoming_revision.ok_or_else(conflict)?;
    if ctx["revision"] != revision {
        return Err(conflict().into());
    }
    let quote = ctx["shared"]["quotes"]
        .as_array()
        .and_then(|q| q.last())
        .filter(|q| q["revision"] == revision)
        .ok_or_else(conflict)?;
    Ok((
        json!({"kind":"requestOwnerReview","reason":"reviewTerms",
            "expectedProposalRevision":revision,"expectedPolicyRevision":ctx["settings"]["policyRevision"],
            "expectedMandateRevision":ctx["settings"]["mandateRevision"],
            "terms":{"priceMicroCcd":quote["priceMicroCcd"],"minutes":quote["minutes"],"deadline":quote["deadline"]}}),
        None,
    ))
}

async fn execute(
    pool: &PgPool,
    owner: &Actor,
    job: &Job,
    model: Option<&crate::model::Client>,
) -> std::result::Result<(), JobError> {
    let payload = if let Some(payload) = &job.action {
        payload.clone()
    } else {
        let (payload, explanation) = decide_action(pool, owner, job, model).await?;
        // Persist the exact decision while holding the lease. A recovered job replays
        // its receipt, even if this person's authorization has since changed.
        let result=sqlx::query("UPDATE public.agent_jobs SET action=$3,explanation=$4 WHERE id=$1::text::uuid AND lease=$2::text::uuid")
            .bind(&job.id).bind(&job.lease).bind(&payload).bind(explanation).execute(pool).await.map_err(MarketError::from)?;
        if result.rows_affected() == 0 {
            return Err(conflict().into());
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
        job.model_generation
            .as_deref()
            .map(|g| (g, model.map(crate::model::Client::name))),
    )
    .await?;
    Ok(())
}

async fn next(
    pool: &PgPool,
    mode: Mode,
    model: Option<&crate::model::Client>,
) -> std::result::Result<bool, sqlx::Error> {
    let job: Option<Job> = sqlx::query_as("WITH candidate AS (
        SELECT id FROM public.agent_jobs WHERE status IN ('pending','running') AND available_at<=clock_timestamp()
          AND (owner_id LIKE 'local:%')=$1 ORDER BY available_at,id FOR UPDATE SKIP LOCKED LIMIT 1)
        UPDATE public.agent_jobs j SET status='running',lease=gen_random_uuid(),attempts=attempts+1,
          available_at=clock_timestamp()+interval '90 seconds' FROM candidate c WHERE j.id=c.id
        RETURNING j.id::text,j.lease::text,j.proposal_id,j.owner_id,j.action,j.incoming_revision,
             j.model_generation::text,j.model_revision,j.attempts")
        .bind(mode==Mode::Local).fetch_optional(pool).await?;
    let Some(job) = job else { return Ok(false) };
    use agent_model::DecisionError;
    let (status, failure) = if let Some(owner) = crate::identity::stored_actor(mode, &job.owner_id)
    {
        match tokio::time::timeout(Duration::from_secs(60), execute(pool, &owner, &job, model))
            .await
        {
            Ok(Ok(())) => ("completed", None),
            Ok(Err(JobError::Market(e))) if e.0.status() == StatusCode::CONFLICT => ("stale", None),
            Ok(Err(JobError::Market(e))) if e.0.status().is_client_error() => (
                "refused",
                job.model_generation.as_ref().map(|_| "modelInvalid"),
            ),
            Ok(Err(JobError::Model(DecisionError::Unavailable))) => {
                ("refused", Some("modelUnavailable"))
            }
            Ok(Err(JobError::Model(DecisionError::Provider))) => ("refused", Some("modelFailed")),
            Ok(Err(JobError::Model(DecisionError::Invalid))) => ("refused", Some("modelInvalid")),
            Ok(Err(JobError::Model(DecisionError::Transient)))
                if job.model_generation.is_some()
                    && job.action.is_none()
                    && job.attempts >= MAX_INFERENCE_ATTEMPTS =>
            {
                ("refused", Some("modelFailed"))
            }
            _ => ("pending", None),
        }
    } else {
        ("refused", None)
    };
    let mut tx = pool.begin().await?;
    let recorded = sqlx::query(
        "UPDATE public.agent_jobs SET status=$3,lease=NULL,failure=$4,
        finished_at=CASE WHEN $3='pending' THEN NULL ELSE clock_timestamp() END,
        available_at=clock_timestamp()+make_interval(secs=>least(attempts,30)*2)
        WHERE id=$1::text::uuid AND lease=$2::text::uuid",
    )
    .bind(&job.id)
    .bind(&job.lease)
    .bind(status)
    .bind(failure)
    .execute(&mut *tx)
    .await?;
    if recorded.rows_affected() == 1 && failure.is_some() {
        sqlx::query(
            "UPDATE public.agent_model_sessions SET enabled=false,remaining=0
           WHERE proposal_id=$1 AND owner_id=$2 AND generation=$3::text::uuid",
        )
        .bind(&job.proposal_id)
        .bind(&job.owner_id)
        .bind(&job.model_generation)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}

pub(crate) async fn run(pool: &PgPool, mode: Mode, model: Option<&crate::model::Client>) {
    if mode == Mode::ReadOnly {
        std::future::pending::<()>().await;
    }
    loop {
        match next(pool, mode, model).await {
            Ok(true) => continue,
            Ok(false) => (),
            Err(e) => tracing::warn!(error=%e,"agent turn queue unavailable"),
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

#[cfg(test)]
mod tests;
