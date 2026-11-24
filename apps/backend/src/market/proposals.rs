use super::mutation::Mutation;
use super::offers::Qualification;
use super::*;
use axum::extract::{Path, State};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{types::Json as DbJson, PgConnection};

#[derive(sqlx::FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Proposal {
    id: String,
    client_id: String,
    specialist_id: String,
    offer_id: String,
    offer_revision: i32,
    offer_title: String,
    specialist_name: String,
    brief_id: String,
    brief_revision: i32,
    title: String,
    description: String,
    criteria: String,
    deadline: String,
    status: String,
    revision: i32,
    versions: DbJson<Value>,
    qualifications: DbJson<Vec<Qualification>>,
    required_qualification: Option<DbJson<Qualification>>,
}
// Fetch proposals and every immutable quote at one database snapshot.
const SELECT: &str = include_str!("proposal_snapshot.sql");

async fn find(db: &mut PgConnection, id: &str, actor: &str) -> Result<Proposal> {
    sqlx::query_as(SELECT)
        .bind(actor)
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or_else(missing)
}

pub(crate) async fn agreed(pool: &PgPool, id: &str, actor: &Actor) -> Result<Value> {
    let mut db = pool.acquire().await?;
    let item = find(&mut db, id, &actor.id).await?;
    if item.status != "agreed" {
        return Err(error(
            StatusCode::CONFLICT,
            "Agree to a quote before booking.",
        ));
    }
    Ok(json!(item))
}

pub(super) async fn list(State(m): State<Market>, headers: HeaderMap) -> Reply {
    let participant = actor(&m, &headers).await?;
    let list = sqlx::query_as::<_, Proposal>(SELECT)
        .bind(participant.id)
        .bind(None::<&str>)
        .fetch_all(&m.pool)
        .await?;
    Ok(Json(json!(list)))
}

pub(super) async fn get(
    State(m): State<Market>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Reply {
    let participant = actor(&m, &headers).await?;
    let mut db = m.pool.acquire().await?;
    Ok(Json(json!(find(&mut db, &id, &participant.id).await?)))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Invite {
    brief_id: String,
    offer_id: String,
    brief_revision: i32,
    offer_revision: i32,
    required_qualification: Option<Qualification>,
}

pub(super) async fn invite(
    State(m): State<Market>,
    headers: HeaderMap,
    Payload(input): Payload<Invite>,
) -> Reply {
    let participant = actor(&m, &headers).await?;
    let mut change = Mutation::begin(&m, &participant, &headers, "invite", &input).await?;
    if let Some(v) = change.previous {
        return Ok(Json(v));
    }
    // Freeze both rows before copying; edits racing with the invitation must pass the same versions.
    let (brief_revision, due): (i32, String) = sqlx::query_as(
        "SELECT revision, to_char(deadline, 'YYYY-MM-DD') FROM public.market_briefs
         WHERE id=$1 AND owner_id=$2 FOR SHARE",
    )
    .bind(&input.brief_id)
    .bind(&participant.id)
    .fetch_optional(&mut *change.tx)
    .await?
    .ok_or_else(missing)?;
    let (offer_revision, specialist, claims): (i32, String, DbJson<Vec<Qualification>>) = sqlx::query_as(
        "SELECT revision, owner_id, qualifications FROM public.market_offers WHERE id=$1 AND published FOR SHARE",
    )
    .bind(&input.offer_id)
    .fetch_optional(&mut *change.tx)
    .await?
    .ok_or_else(missing)?;
    if participant.id.split_once(':').map(|pair| pair.0)
        != specialist.split_once(':').map(|pair| pair.0)
    {
        return Err(missing());
    }
    if brief_revision != input.brief_revision || offer_revision != input.offer_revision {
        return Err(conflict());
    }
    if specialist == participant.id {
        return Err(invalid("Choose a service offered by another specialist."));
    }
    current_deadline(&due)?;
    if input
        .required_qualification
        .as_ref()
        .is_some_and(|q| !claims.0.contains(q))
    {
        return Err(invalid(
            "Choose a qualification listed on the selected service.",
        ));
    }
    let id = sqlx::query_scalar::<_, String>(
        "INSERT INTO public.market_proposals (
             client_id, specialist_id, offer_id, offer_revision, offer_title, specialist_name,
             qualifications, required_qualification, brief_id, brief_revision, title, description, criteria, deadline)
         SELECT b.owner_id, o.owner_id, o.id, o.revision, o.title, o.owner_name, o.qualifications,
                $3, b.id, b.revision, b.title, b.description, b.criteria, b.deadline
         FROM public.market_briefs b CROSS JOIN public.market_offers o WHERE b.id=$1 AND o.id=$2
         ON CONFLICT (brief_id,offer_id) WHERE status <> 'declined' DO NOTHING RETURNING id",
    )
    .bind(input.brief_id)
    .bind(input.offer_id)
    .bind(input.required_qualification.map(DbJson))
    .fetch_optional(&mut *change.tx)
    .await?
    .ok_or_else(|| error(StatusCode::CONFLICT, "There is already a proposal for this brief and service."))?;
    let proposal = find(&mut change.tx, &id, &participant.id).await?;
    change.finish(json!(proposal)).await
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Quote {
    expected_revision: i32,
    scope: String,
    criteria: String,
    price_micro_ccd: i64,
    minutes: i32,
    deadline: String,
}

impl Quote {
    // Called after locking this proposal. A delegated numeric quote can change
    // the price, effort and date, but must preserve the exact shared work.
    pub(super) async fn from_shared_scope(
        db: &mut PgConnection,
        id: &str,
        expected_revision: i32,
        price_micro_ccd: i64,
        minutes: i32,
        deadline: String,
    ) -> Result<Self> {
        let (scope, criteria) = sqlx::query_as(
            "SELECT coalesce(q.scope,p.description),coalesce(q.criteria,p.criteria)
             FROM public.market_proposals p LEFT JOIN public.market_quotes q
               ON q.proposal_id=p.id AND q.revision=p.revision
             WHERE p.id=$1 AND p.revision=$2",
        )
        .bind(id)
        .bind(expected_revision)
        .fetch_one(db)
        .await?;
        Ok(Self {
            expected_revision,
            scope,
            criteria,
            price_micro_ccd,
            minutes,
            deadline,
        })
    }

    pub(super) fn validate(&self) -> Result<NaiveDate> {
        field(&self.scope, 4000, "Scope")?;
        field(&self.criteria, 4000, "Acceptance criteria")?;
        amount(self.price_micro_ccd)?;
        if self.minutes <= 0 {
            return Err(invalid("Estimated effort must be at least one minute."));
        }
        current_deadline(&self.deadline)
    }

    // Both human and delegated quotes enter the same immutable revision history.
    pub(super) async fn publish(
        self,
        db: &mut PgConnection,
        id: &str,
        expires_at: Option<DateTime<Utc>>,
    ) -> Result<Option<i32>> {
        let next = sqlx::query_scalar::<_, i32>(
            "UPDATE public.market_proposals SET status='quoted', revision=revision+1
             WHERE id=$1 AND ($2::timestamptz IS NULL OR clock_timestamp() < $2)
             RETURNING revision",
        )
        .bind(id)
        .bind(expires_at)
        .fetch_optional(&mut *db)
        .await?;
        let Some(next) = next else { return Ok(None) };
        sqlx::query(
            "INSERT INTO public.market_quotes(proposal_id,revision,scope,criteria,price_micro_ccd,minutes,deadline)
             VALUES($1,$2,$3,$4,$5,$6,$7::text::date)",
        )
        .bind(id)
        .bind(next)
        .bind(self.scope)
        .bind(self.criteria)
        .bind(self.price_micro_ccd)
        .bind(self.minutes)
        .bind(self.deadline)
        .execute(db)
        .await?;
        Ok(Some(next))
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum DecisionKind {
    Agree,
    Decline,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Decision {
    expected_revision: i32,
    decision: DecisionKind,
}

#[derive(sqlx::FromRow)]
pub(super) struct Current {
    brief_id: String,
    client_id: String,
    pub(super) specialist_id: String,
    status: String,
    revision: i32,
}

pub(super) async fn lock(
    db: &mut PgConnection,
    id: &str,
    participant: &Actor,
    expected: i32,
) -> Result<Current> {
    let item = sqlx::query_as::<_, Current>(
        "SELECT brief_id,client_id,specialist_id,status,revision FROM public.market_proposals
        WHERE id=$1 AND ($2=client_id OR $2=specialist_id) FOR UPDATE",
    )
    .bind(id)
    .bind(&participant.id)
    .fetch_optional(db)
    .await?
    .ok_or_else(missing)?;
    if item.revision != expected || !matches!(item.status.as_str(), "invited" | "quoted") {
        return Err(conflict());
    }
    Ok(item)
}

pub(super) async fn quote(
    State(m): State<Market>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Payload(input): Payload<Quote>,
) -> Reply {
    let participant = actor(&m, &headers).await?;
    let mut change =
        Mutation::begin(&m, &participant, &headers, &format!("quote:{id}"), &input).await?;
    if let Some(v) = change.previous {
        return Ok(Json(v));
    }
    let current = lock(&mut change.tx, &id, &participant, input.expected_revision).await?;
    if participant.id != current.specialist_id {
        return Err(forbidden());
    }
    input.validate()?;
    input
        .publish(&mut change.tx, &id, None)
        .await?
        .ok_or_else(conflict)?;
    let item = find(&mut change.tx, &id, &participant.id).await?;
    change.finish(json!(item)).await
}

pub(super) async fn decide(
    State(m): State<Market>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Payload(input): Payload<Decision>,
) -> Reply {
    let participant = actor(&m, &headers).await?;
    let mut change = Mutation::begin(
        &m,
        &participant,
        &headers,
        &format!("decision:{id}"),
        &input,
    )
    .await?;
    if let Some(v) = change.previous {
        return Ok(Json(v));
    }
    let current = lock(&mut change.tx, &id, &participant, input.expected_revision).await?;
    let next = match input.decision {
        DecisionKind::Agree => {
            if participant.id != current.client_id {
                return Err(forbidden());
            }
            if current.status != "quoted" {
                return Err(conflict());
            }
            // Serialize all agreements and private-ceiling edits for one brief, including
            // agreements with different specialists. Read the accumulated cost after taking the lock.
            let ceiling: i64 = sqlx::query_scalar(
                "SELECT budget_micro_ccd FROM public.market_briefs WHERE id=$1 AND owner_id=$2 FOR UPDATE",
            )
            .bind(&current.brief_id)
            .bind(&participant.id)
            .fetch_one(&mut *change.tx)
            .await?;
            let (due, affordable): (String, bool) = sqlx::query_as(
                "SELECT to_char(q.deadline,'YYYY-MM-DD'),
                        q.price_micro_ccd + coalesce(spent.cost, 0) <= $3::bigint
                 FROM public.market_quotes q LEFT JOIN public.market_agreed_costs spent ON spent.brief_id=$4
                 WHERE q.proposal_id=$1 AND q.revision=$2",
            )
            .bind(&id)
            .bind(current.revision)
            .bind(ceiling)
            .bind(&current.brief_id)
            .fetch_one(&mut *change.tx)
            .await?;
            current_deadline(&due)?;
            if !affordable {
                return Err(invalid("This quote exceeds the remaining private budget. Review your brief before agreeing."));
            }
            "agreed"
        }
        DecisionKind::Decline => "declined",
    };
    sqlx::query("UPDATE public.market_proposals SET status=$2,revision=revision+1 WHERE id=$1")
        .bind(&id)
        .bind(next)
        .execute(&mut *change.tx)
        .await?;
    let item = find(&mut change.tx, &id, &participant.id).await?;
    change.finish(json!(item)).await
}
