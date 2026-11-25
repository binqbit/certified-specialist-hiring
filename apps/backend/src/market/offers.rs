use super::evidence::{validate_evidence, Evidence};
use super::matching::policy::{validate_rates, DeadlineRate};
use super::mutation::Mutation;
use super::*;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use sqlx::types::Json as DbJson;
use url::Url;

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::market) struct Qualification {
    pub(in crate::market) title: String,
    pub(in crate::market) issuer: String,
    pub(in crate::market) url: String,
    #[serde(rename = "policyId", skip_serializing_if = "Option::is_none")]
    pub(in crate::market) policy_id: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct OfferInput {
    title: String,
    specialty: String,
    description: String,
    hourly_rate_micro_ccd: i64,
    qualifications: Vec<Qualification>,
    published: bool,
    expected_revision: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    deadline_rates: Option<Vec<DeadlineRate>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    evidence: Option<Vec<Evidence>>,
}

impl OfferInput {
    fn validate(&self) -> Result<()> {
        field(&self.title, 150, "Service title")?;
        field(&self.specialty, 80, "Specialty")?;
        field(&self.description, 4000, "Description")?;
        amount(self.hourly_rate_micro_ccd)?;
        if let Some(rates) = &self.deadline_rates {
            validate_rates(rates)?;
        }
        if let Some(items) = &self.evidence {
            validate_evidence(items)?;
        }
        if self.qualifications.len() > 16 {
            return Err(invalid("A service can list up to 16 qualifications."));
        }
        for q in &self.qualifications {
            field(&q.title, 160, "Qualification")?;
            field(&q.issuer, 160, "Issuer")?;
            field(&q.url, 2048, "Source URL")?;
            if q.policy_id.as_ref().is_some_and(|id| {
                id.len() != 64
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            }) {
                return Err(invalid(
                    "A Web3 ID policy ID must be 64 lowercase hexadecimal digits.",
                ));
            }
            let link = Url::parse(&q.url).map_err(|_| invalid("Provide an HTTPS source URL."))?;
            if link.scheme() != "https"
                || !link.has_host()
                || !link.username().is_empty()
                || link.password().is_some()
            {
                return Err(invalid(
                    "Provide an HTTPS source URL without embedded credentials.",
                ));
            }
        }
        Ok(())
    }
}

#[derive(sqlx::FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Offer {
    id: String,
    owner_id: String,
    owner_name: String,
    owner_avatar_url: Option<String>,
    title: String,
    specialty: String,
    description: String,
    hourly_rate_micro_ccd: i64,
    qualifications: DbJson<Vec<Qualification>>,
    deadline_rates: DbJson<Vec<DeadlineRate>>,
    evidence: DbJson<Vec<Evidence>>,
    published: bool,
    revision: i32,
}

macro_rules! select_offers {
    ($filter:literal) => {
        concat!(
            "SELECT o.*, a.avatar_url AS owner_avatar_url, coalesce(t.deadline_rates,'[]') AS deadline_rates, coalesce(t.evidence,'[]') AS evidence FROM public.market_offers o ",
            "LEFT JOIN public.market_offer_terms t ON (t.offer_id,t.revision)=(o.id,o.revision) ",
            "LEFT JOIN public.profile_avatar_urls a ON a.actor_id = o.owner_id ",
            $filter
        )
    };
}

pub(super) async fn published_by(
    connection: &mut sqlx::PgConnection,
    owner_id: &str,
) -> Result<Vec<Offer>> {
    Ok(sqlx::query_as::<_, Offer>(select_offers!(
        "WHERE o.published AND o.owner_id=$1 ORDER BY o.title, o.id"
    ))
    .bind(owner_id)
    .fetch_all(connection)
    .await?)
}

pub(super) async fn list(State(m): State<Market>) -> Reply {
    let items = sqlx::query_as::<_, Offer>(select_offers!(
        "WHERE o.published AND (o.owner_id LIKE 'local:%') = $1 ORDER BY o.title, o.id"
    ))
    .bind(m.mode == Mode::Local)
    .fetch_all(&m.pool)
    .await?;
    Ok(Json(json!(items)))
}

pub(super) async fn mine(State(m): State<Market>, headers: HeaderMap) -> Reply {
    let owner = actor(&m, &headers).await?;
    let items =
        sqlx::query_as::<_, Offer>(select_offers!("WHERE o.owner_id=$1 ORDER BY o.title, o.id"))
            .bind(owner.id)
            .fetch_all(&m.pool)
            .await?;
    Ok(Json(json!(items)))
}

pub(super) async fn get(
    State(m): State<Market>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Reply {
    let item = sqlx::query_as::<_, Offer>(select_offers!(
        "WHERE o.id=$1 AND (o.owner_id LIKE 'local:%') = $2"
    ))
    .bind(id)
    .bind(m.mode == Mode::Local)
    .fetch_optional(&m.pool)
    .await?
    .ok_or_else(missing)?;
    if !item.published
        && actor(&m, &headers)
            .await
            .ok()
            .is_none_or(|a| a.id != item.owner_id)
    {
        return Err(missing());
    }
    Ok(Json(json!(item)))
}

pub(super) async fn create(
    State(m): State<Market>,
    headers: HeaderMap,
    Payload(input): Payload<OfferInput>,
) -> Reply {
    write(m, headers, None, input).await
}

pub(super) async fn edit(
    State(m): State<Market>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Payload(input): Payload<OfferInput>,
) -> Reply {
    write(m, headers, Some(id), input).await
}

async fn write(m: Market, headers: HeaderMap, id: Option<String>, mut input: OfferInput) -> Reply {
    let owner = actor(&m, &headers).await?;
    let mut change = Mutation::begin(
        &m,
        &owner,
        &headers,
        &format!("offer:{}", id.as_deref().unwrap_or("")),
        &input,
    )
    .await?;
    if let Some(v) = change.previous {
        return Ok(Json(v));
    }
    input.validate()?;
    if let Some(items) = &mut input.evidence {
        super::evidence::pin(&mut change.tx, &owner.id, items).await?;
    }
    let base = if let Some(id) = &id {
        let revision = sqlx::query_scalar::<_, i32>(
            "SELECT revision FROM public.market_offers WHERE id=$1 AND owner_id=$2 FOR UPDATE",
        )
        .bind(id)
        .bind(&owner.id)
        .fetch_optional(&mut *change.tx)
        .await?
        .ok_or_else(missing)?;
        if input.expected_revision != Some(revision) {
            return Err(conflict());
        }
        "UPDATE public.market_offers SET title=$1,specialty=$2,description=$3,hourly_rate_micro_ccd=$4,qualifications=$5,published=$6,revision=revision+1 WHERE id=$7 RETURNING id"
    } else {
        if input.expected_revision.is_some() {
            return Err(invalid("New offers do not have a revision."));
        }
        "INSERT INTO public.market_offers(title,specialty,description,hourly_rate_micro_ccd,qualifications,published,owner_id,owner_name) VALUES($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id"
    };
    let q = sqlx::query_scalar::<_, String>(base)
        .bind(input.title)
        .bind(input.specialty)
        .bind(input.description)
        .bind(input.hourly_rate_micro_ccd)
        .bind(DbJson(input.qualifications))
        .bind(input.published);
    let q = match id {
        Some(id) => q.bind(id),
        None => q.bind(&owner.id).bind(&owner.name),
    };
    let saved_id = q.fetch_one(&mut *change.tx).await?;
    sqlx::query("INSERT INTO public.market_offer_terms(offer_id,revision,specialty,hourly_rate_micro_ccd,deadline_rates,evidence)
        SELECT o.id,o.revision,o.specialty,o.hourly_rate_micro_ccd,coalesce($2,t.deadline_rates,'[]'::jsonb),coalesce($3,t.evidence,'[]'::jsonb)
        FROM public.market_offers o LEFT JOIN public.market_offer_terms t ON t.offer_id=o.id AND t.revision=o.revision-1
        WHERE o.id=$1")
        .bind(&saved_id).bind(input.deadline_rates.map(DbJson)).bind(input.evidence.map(DbJson)).execute(&mut *change.tx).await?;
    let offer = sqlx::query_as::<_, Offer>(select_offers!("WHERE o.id=$1"))
        .bind(saved_id)
        .fetch_one(&mut *change.tx)
        .await?;
    change.finish(json!(offer)).await
}

pub async fn seed_local(pool: &PgPool) -> anyhow::Result<()> {
    // All three actors are synthetic local identities. Repeated startup preserves edits/unpublishing.
    sqlx::query("INSERT INTO public.market_offers(id,owner_id,owner_name,title,specialty,description,hourly_rate_micro_ccd,qualifications,published)
        SELECT x.id,x.owner_id,x.owner_name,x.title,x.specialty,x.description,x.rate,x.qualifications,true
        FROM jsonb_to_recordset($1) AS x(id text,owner_id text,owner_name text,title text,specialty text,description text,rate bigint,qualifications jsonb)
        ON CONFLICT(id) DO NOTHING")
        .bind(serde_json::from_str::<Value>(include_str!("sample-offers.json"))?)
        .execute(pool).await?;
    Ok(())
}
