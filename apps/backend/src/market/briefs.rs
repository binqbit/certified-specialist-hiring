use super::matching::policy::Requirements;
use super::mutation::Mutation;
use super::*;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use sqlx::types::Json as DbJson;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct BriefInput {
    title: String,
    description: String,
    criteria: String,
    budget_micro_ccd: i64,
    deadline: String,
    expected_revision: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    requirements: Option<Requirements>,
    #[serde(
        default,
        deserialize_with = "target_update",
        skip_serializing_if = "Option::is_none"
    )]
    target_budget_micro_ccd: Option<Option<i64>>,
}

// On updates an omitted target preserves the previous preference; null clears it.
fn target_update<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<Option<i64>>, D::Error> {
    Option::<i64>::deserialize(input).map(Some)
}

#[derive(sqlx::FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Brief {
    id: String,
    owner_id: String,
    title: String,
    description: String,
    criteria: String,
    budget_micro_ccd: i64,
    target_budget_micro_ccd: Option<i64>,
    remaining_budget_micro_ccd: i64,
    requirements: DbJson<Requirements>,
    deadline: String,
    revision: i32,
}

const SELECT: &str = "
    SELECT b.id, b.owner_id, b.title, b.description, b.criteria, b.budget_micro_ccd,
           b.target_budget_micro_ccd,
           greatest(b.budget_micro_ccd - coalesce(spent.cost, 0), 0)::bigint AS remaining_budget_micro_ccd,
           to_char(b.deadline,'YYYY-MM-DD') AS deadline, b.revision, coalesce(r.requirements, '{}'::jsonb) AS requirements
    FROM public.market_briefs b LEFT JOIN public.market_agreed_costs spent ON spent.brief_id = b.id
    LEFT JOIN public.market_brief_requirements r ON (r.brief_id,r.revision)=(b.id,b.revision)
    WHERE b.owner_id=$1 AND ($2::text IS NULL OR b.id=$2) ORDER BY b.created_at DESC, b.id";

pub(super) async fn list(State(m): State<Market>, headers: HeaderMap) -> Reply {
    let owner = actor(&m, &headers).await?;
    let briefs = sqlx::query_as::<_, Brief>(SELECT)
        .bind(owner.id)
        .bind(None::<&str>)
        .fetch_all(&m.pool)
        .await?;
    Ok(Json(json!(briefs)))
}

pub(super) async fn get(
    State(m): State<Market>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Reply {
    let owner = actor(&m, &headers).await?;
    let brief = sqlx::query_as::<_, Brief>(SELECT)
        .bind(owner.id)
        .bind(id)
        .fetch_optional(&m.pool)
        .await?
        .ok_or_else(missing)?;
    Ok(Json(json!(brief)))
}

pub(super) async fn create(
    State(m): State<Market>,
    headers: HeaderMap,
    Payload(input): Payload<BriefInput>,
) -> Reply {
    write(m, headers, None, input).await
}

pub(super) async fn edit(
    State(m): State<Market>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Payload(input): Payload<BriefInput>,
) -> Reply {
    write(m, headers, Some(id), input).await
}

async fn write(m: Market, headers: HeaderMap, id: Option<String>, input: BriefInput) -> Reply {
    let owner = actor(&m, &headers).await?;
    let mut change = Mutation::begin(
        &m,
        &owner,
        &headers,
        &format!("brief:{}", id.as_deref().unwrap_or("")),
        &input,
    )
    .await?;
    if let Some(v) = change.previous {
        return Ok(Json(v));
    }
    field(&input.title, 150, "Brief title")?;
    field(&input.description, 4000, "Description")?;
    field(&input.criteria, 4000, "Acceptance criteria")?;
    amount(input.budget_micro_ccd)?;
    current_deadline(&input.deadline)?;
    let previous_target = if let Some(id) = &id {
        let (revision, target): (i32, Option<i64>) = sqlx::query_as(
            "SELECT revision, target_budget_micro_ccd FROM public.market_briefs
             WHERE id=$1 AND owner_id=$2 FOR UPDATE",
        )
        .bind(id)
        .bind(&owner.id)
        .fetch_optional(&mut *change.tx)
        .await?
        .ok_or_else(missing)?;
        if Some(revision) != input.expected_revision {
            return Err(conflict());
        }
        // Same lock as agreement, and a fresh statement snapshot after any competing acceptance.
        let below_committed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM public.market_agreed_costs WHERE brief_id=$1 AND cost > $2::bigint)",
        )
        .bind(id)
        .bind(input.budget_micro_ccd)
        .fetch_one(&mut *change.tx)
        .await?;
        if below_committed {
            return Err(invalid(
                "The private ceiling cannot be lower than the already agreed work prices.",
            ));
        }
        target
    } else {
        if input.expected_revision.is_some() {
            return Err(invalid("New briefs do not have a revision."));
        }
        None
    };
    let target = input.target_budget_micro_ccd.unwrap_or(previous_target);
    if target.is_some_and(|v| v < 1 || v > input.budget_micro_ccd) {
        return Err(invalid(
            "The optional target must be positive and within your private ceiling.",
        ));
    }
    // Older clients omit the new fields on edit. Carry the previous revision forward.
    let mut requirements = match (input.requirements, &id) {
        (Some(r), _) => r,
        (None, Some(id)) => sqlx::query_scalar::<_, DbJson<Requirements>>(
            "SELECT requirements FROM public.market_brief_requirements WHERE brief_id=$1 AND revision=$2")
            .bind(id).bind(input.expected_revision).fetch_optional(&mut *change.tx).await?.unwrap_or_default().0,
        (None, None) => Requirements::default(),
    };
    requirements.validate(&input.deadline)?;
    super::evidence::pin(&mut change.tx, &owner.id, &mut requirements.shared_evidence).await?;
    let statement = if id.is_some() {
        "UPDATE public.market_briefs SET title=$1, description=$2, criteria=$3, budget_micro_ccd=$4,
                deadline=$5::text::date, target_budget_micro_ccd=$6, revision=revision+1 WHERE id=$7 RETURNING id"
    } else {
        "INSERT INTO public.market_briefs(title,description,criteria,budget_micro_ccd,deadline,target_budget_micro_ccd,owner_id)
         VALUES ($1,$2,$3,$4,$5::text::date,$6,$7) RETURNING id"
    };
    let id = sqlx::query_scalar::<_, String>(statement)
        .bind(input.title)
        .bind(input.description)
        .bind(input.criteria)
        .bind(input.budget_micro_ccd)
        .bind(input.deadline)
        .bind(target)
        .bind(id.as_deref().unwrap_or(&owner.id))
        .fetch_one(&mut *change.tx)
        .await?;
    sqlx::query(
        "INSERT INTO public.market_brief_requirements(brief_id,revision,requirements)
        SELECT id,revision,$2 FROM public.market_briefs WHERE id=$1",
    )
    .bind(&id)
    .bind(DbJson(requirements))
    .execute(&mut *change.tx)
    .await?;
    let brief = sqlx::query_as::<_, Brief>(SELECT)
        .bind(owner.id)
        .bind(id)
        .fetch_one(&mut *change.tx)
        .await?;
    change.finish(json!(brief)).await
}
