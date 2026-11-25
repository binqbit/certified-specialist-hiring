//! Resolve an explicitly supplied public GitHub repository or pull request against
//! GitHub's API. Never dereference a user-selected host or follow redirects.
use super::*;
use reqwest::{header::ACCEPT, redirect::Policy};
use std::{sync::LazyLock, time::Duration};
use url::Url;

pub(super) struct Target {
    pub repository: String,
    pub pull: Option<u32>,
}

impl Target {
    pub fn parse(input: &str) -> Option<Self> {
        if input.len() > 2048 {
            return None;
        }
        let url = Url::parse(input).ok()?;
        if url.scheme() != "https"
            || url.host_str()? != "github.com"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
            || url.fragment().is_some()
            || url.query().is_some()
        {
            return None;
        }
        let parts: Vec<_> = url
            .path()
            .trim_end_matches('/')
            .strip_prefix('/')?
            .split('/')
            .collect();
        let (owner, repo, pull) = match parts.as_slice() {
            [owner, repo] => (*owner, *repo, None),
            [owner, repo, "pull", number] if number.bytes().all(|b| b.is_ascii_digit()) => (
                *owner,
                *repo,
                Some(number.parse::<u32>().ok().filter(|n| *n > 0)?),
            ),
            _ => return None,
        };
        if [owner, repo].iter().any(|s| {
            s.is_empty()
                || s.len() > 100
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        }) {
            return None;
        }
        Some(Self {
            repository: format!("{owner}/{repo}").to_ascii_lowercase(),
            pull,
        })
    }

    pub fn url(&self) -> String {
        let mut url = format!("https://github.com/{}", self.repository);
        if let Some(number) = self.pull {
            url.push_str(&format!("/pull/{number}"));
        }
        url
    }

    pub async fn fetch(&self) -> Result<Metadata> {
        static HTTP: LazyLock<std::result::Result<reqwest::Client, reqwest::Error>> =
            LazyLock::new(|| {
                reqwest::Client::builder()
                    .redirect(Policy::none())
                    .user_agent("Certified-Specialist-Hiring/1.0")
                    .timeout(Duration::from_secs(8))
                    .build()
            });
        let mut endpoint = format!("https://api.github.com/repos/{}", self.repository);
        if let Some(number) = self.pull {
            endpoint.push_str(&format!("/pulls/{number}"));
        }
        let mut response = HTTP
            .as_ref()
            .map_err(|_| unavailable())?
            .get(endpoint)
            .header(ACCEPT, "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
            .map_err(|_| unavailable())?;
        if response.status() == StatusCode::NOT_FOUND {
            return Err(invalid(
                "GitHub could not find this public repository or pull request.",
            ));
        }
        if !response.status().is_success() {
            return Err(unavailable());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
            if chunk.len() > 512 * 1024 - bytes.len() {
                return Err(unavailable());
            }
            bytes.extend_from_slice(&chunk);
        }
        self.metadata(&serde_json::from_slice(&bytes).map_err(|_| unavailable())?)
            .ok_or_else(unavailable)
    }

    pub(super) fn metadata(&self, data: &Value) -> Option<Metadata> {
        let repo = if self.pull.is_some() {
            &data["base"]["repo"]
        } else {
            data
        };
        let name = repo["full_name"].as_str()?;
        if repo["private"] != false || !name.eq_ignore_ascii_case(&self.repository) {
            return None;
        }
        let mut metadata = Metadata {
            repository: name.into(),
            kind: "repository".into(),
            language: clean(&repo["language"], 80),
            pull_request: None,
            title: None,
            author: None,
            state: None,
            merged_at: None,
        };
        if let Some(number) = self.pull {
            if data["number"].as_u64()? != u64::from(number) {
                return None;
            }
            let state = data["state"].as_str()?;
            if !matches!(state, "open" | "closed") {
                return None;
            }
            metadata.kind = "pullRequest".into();
            metadata.pull_request = Some(number);
            metadata.title = Some(clean(&data["title"], 512)?);
            metadata.author = clean(&data["user"]["login"], 100);
            metadata.state = Some(state.into());
            if !data["merged_at"].is_null() {
                metadata.merged_at = Some(data["merged_at"].as_str()?.parse().ok()?);
            }
        }
        Some(metadata)
    }
}

fn clean(value: &Value, max: usize) -> Option<String> {
    let s = value.as_str()?.trim();
    (!s.is_empty()).then(|| s.chars().filter(|c| !c.is_control()).take(max).collect())
}

fn unavailable() -> MarketError {
    error(
        StatusCode::BAD_GATEWAY,
        "GitHub could not complete this check. You can retry or keep the source as supplied.",
    )
}
