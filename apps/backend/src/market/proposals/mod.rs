//! Revisioned invitations and participant-scoped views of their terms.
mod decisions;
mod quotes;

use super::mutation::Mutation;
use super::offers::Qualification;
use super::*;
use axum::extract::{Path, State};
pub(super) use decisions::decide;
pub(super) use quotes::{quote, Author, Quote};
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
const SELECT: &str = include_str!("snapshot.sql");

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
    if !matches!(item.status.as_str(), "agreed" | "legacyReview") {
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
    matching::check_invitation(
        &mut change.tx,
        &input.brief_id,
        input.brief_revision,
        input.required_qualification.as_ref(),
    )
    .await?;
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
             client_id, specialist_id, offer_id, offer_revision, offer_title, specialist_name, offer_description,
             qualifications, required_qualification, brief_id, brief_revision, title, description, criteria, deadline)
         SELECT b.owner_id, o.owner_id, o.id, o.revision, o.title, o.owner_name, o.description, o.qualifications,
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

#[derive(sqlx::FromRow)]
pub(super) struct Current {
    brief_id: String,
    client_id: String,
    pub(super) specialist_id: String,
    status: String,
    pub(super) revision: i32,
}

impl Current {
    pub(super) fn is_open(&self) -> bool {
        matches!(self.status.as_str(), "invited" | "quoted")
    }
    pub(super) fn is_quoted(&self) -> bool {
        self.status == "quoted"
    }
}

pub(super) async fn lock_version(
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
    if item.revision != expected {
        return Err(conflict());
    }
    Ok(item)
}

pub(super) async fn lock(
    db: &mut PgConnection,
    id: &str,
    participant: &Actor,
    expected: i32,
) -> Result<Current> {
    let item = lock_version(db, id, participant, expected).await?;
    if !item.is_open() {
        return Err(conflict());
    }
    Ok(item)
}
