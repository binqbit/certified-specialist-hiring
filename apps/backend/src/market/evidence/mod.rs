mod github;
mod source;
pub(super) use source::{validate_evidence, Evidence};
pub(in crate::market) mod webpage;

use super::*;
use axum::extract::State;
use chrono::{DateTime, Utc};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sqlx::{types::Json as DbJson, PgConnection};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::market) struct Metadata {
    pub repository: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merged_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::market) struct GithubObservation {
    pub id: String,
    pub checked_at: DateTime<Utc>,
    #[serde(flatten)]
    pub metadata: Metadata,
}

impl std::ops::Deref for GithubObservation {
    type Target = Metadata;
    fn deref(&self) -> &Metadata {
        &self.metadata
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SourceRequest {
    url: String,
}

type Stored<T> = (String, DateTime<Utc>, DbJson<T>);

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::market) struct WebpageObservation {
    pub id: String,
    pub url: String,
    pub observed_at: DateTime<Utc>,
    #[serde(flatten)]
    pub metadata: webpage::WebpageMetadata,
}

impl From<Stored<Metadata>> for GithubObservation {
    fn from((id, checked_at, metadata): Stored<Metadata>) -> Self {
        Self {
            id,
            checked_at,
            metadata: metadata.0,
        }
    }
}

impl WebpageObservation {
    fn from_row(url: String, (id, observed_at, data): Stored<webpage::WebpageMetadata>) -> Self {
        Self {
            id,
            url,
            observed_at,
            metadata: data.0,
        }
    }
}

const GITHUB: &str = "github";
const WEBPAGE: &str = "webpage";
static REQUESTS: Semaphore = Semaphore::const_new(3);

fn check_slot() -> Result<tokio::sync::SemaphorePermit<'static>> {
    REQUESTS.try_acquire().map_err(|_| {
        error(
            StatusCode::TOO_MANY_REQUESTS,
            "Source checks are busy. Try again shortly.",
        )
    })
}

async fn recent<T: DeserializeOwned + Send + Unpin + 'static>(
    pool: &PgPool,
    provider: &str,
    owner: &str,
    url: &str,
) -> Result<Option<Stored<T>>> {
    Ok(sqlx::query_as("SELECT id::text, checked_at, metadata FROM public.market_source_checks
        WHERE provider=$1 AND owner_id=$2 AND url=$3 AND checked_at > clock_timestamp()-interval '15 minutes'
        ORDER BY checked_at DESC LIMIT 1")
        .bind(provider).bind(owner).bind(url).fetch_optional(pool).await?)
}

async fn save<T: Serialize + DeserializeOwned + Send + Sync + Unpin + 'static>(
    pool: &PgPool,
    provider: &str,
    owner: &str,
    url: &str,
    data: T,
) -> Result<Stored<T>> {
    Ok(sqlx::query_as(
        "INSERT INTO public.market_source_checks(provider,owner_id,url,metadata)
        VALUES ($1,$2,$3,$4) RETURNING id::text,checked_at,metadata",
    )
    .bind(provider)
    .bind(owner)
    .bind(url)
    .bind(DbJson(data))
    .fetch_one(pool)
    .await?)
}

pub(super) async fn check(
    State(market): State<Market>,
    headers: HeaderMap,
    Payload(input): Payload<SourceRequest>,
) -> Reply {
    let owner = actor(&market, &headers).await?;
    let target = github::Target::parse(&input.url)
        .ok_or_else(|| invalid("Enter a public github.com repository or pull request URL."))?;
    let url = target.url();
    let row = match recent(&market.pool, GITHUB, &owner.id, &url).await? {
        Some(row) => row,
        None => {
            let _slot = check_slot()?;
            save(&market.pool, GITHUB, &owner.id, &url, target.fetch().await?).await?
        }
    };
    Ok(Json(json!(GithubObservation::from(row))))
}

pub(super) async fn check_webpage(
    State(market): State<Market>,
    headers: HeaderMap,
    Payload(input): Payload<SourceRequest>,
) -> Reply {
    let owner = actor(&market, &headers).await?;
    let url =
        webpage::normalize(&input.url).ok_or_else(|| invalid("Enter a public HTTPS page URL."))?;
    let row = match recent(&market.pool, WEBPAGE, &owner.id, url.as_str()).await? {
        Some(row) => row,
        None => {
            let _slot = check_slot()?;
            let metadata = webpage::fetch(&url).await.map_err(|e| match e {
                webpage::PageError::InvalidUrl => invalid("Only public HTTPS pages can be checked."),
                webpage::PageError::UnsupportedContent => invalid("The source must return a supported text page."),
                webpage::PageError::NoReadableText => invalid("No readable page text was found. You can attach the source as supplied."),
                webpage::PageError::Unavailable => error(StatusCode::BAD_GATEWAY,"The public page could not be read. You can retry or attach the source as supplied."),
            })?;
            save(&market.pool, WEBPAGE, &owner.id, url.as_str(), metadata).await?
        }
    };
    Ok(Json(json!(WebpageObservation::from_row(
        url.to_string(),
        row
    ))))
}

async fn pinned<T: DeserializeOwned + Send + Unpin + 'static>(
    db: &mut PgConnection,
    provider: &str,
    owner: &str,
    url: &str,
    id: &str,
) -> Result<Stored<T>> {
    sqlx::query_as(
        "SELECT id::text,checked_at,metadata FROM public.market_source_checks
        WHERE provider=$1 AND owner_id=$2 AND url=$3 AND id::text=$4",
    )
    .bind(provider)
    .bind(owner)
    .bind(url)
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| invalid("Check this source from your own account before attaching it."))
}

// Rehydrate only the immutable observation for this account, provider and source.
pub(super) async fn pin(
    db: &mut PgConnection,
    owner: &str,
    evidence: &mut [Evidence],
) -> Result<()> {
    for item in evidence {
        if let Some(claim) = &item.github {
            let target = github::Target::parse(&item.url)
                .ok_or_else(|| invalid("The checked GitHub source has a different URL."))?;
            item.github = Some(
                pinned(db, GITHUB, owner, &target.url(), &claim.id)
                    .await?
                    .into(),
            );
        }
        if let Some(claim) = &item.webpage {
            let url = webpage::normalize(&item.url)
                .ok_or_else(|| invalid("The checked page has a different URL."))?;
            let row = pinned(db, WEBPAGE, owner, url.as_str(), &claim.id).await?;
            item.webpage = Some(WebpageObservation::from_row(url.to_string(), row));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
