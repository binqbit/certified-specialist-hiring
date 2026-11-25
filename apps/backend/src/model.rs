use std::{env, fmt, sync::LazyLock, time::Duration};

use anyhow::{ensure, Context, Result};
use reqwest::{
    header::{HeaderValue, AUTHORIZATION, CONTENT_TYPE},
    redirect::Policy,
};
use serde_json::{json, Value};
use sqlx::PgConnection;

const RESPONSES_URL: &str = "https://api.openai.com/v1/responses";
const DEFAULT_MODEL: &str = "gpt-6-luna";
const MAX_RESPONSE_BYTES: usize = 512 * 1024;
pub(crate) const MAX_INPUT_BYTES: usize = 256 * 1024;

// Preserve dates, amounts, technical terms and source indices. Contacts, wallet
// addresses and link targets aren't needed to compare a work sample with a task.
pub(crate) fn prompt_text(input: &str) -> String {
    static REFERENCES: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
            r#"(?i:https?://|www\.)[^\s<>"']+"#,
            r#"|(?i:\b(?:[a-z0-9-]+\.)+(?:com|org|net|edu|gov|mil|int|io|ai|co|me|dev|app|info|biz|uk|de|fr|eu|ua|ca|au|jp|br|in)\b)(?:[/\?#][^\s<>"']*)?"#,
            r"|\b[1-9A-HJ-NP-Za-km-z]{50}\b",
            r"|(?i:\b[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}\b)",
            r"|\+[1-9][0-9]{7,14}\b",
            r"|\+[1-9][0-9]{0,2}[ -]?(?:\([0-9]{2,4}\)|[0-9]{1,3})[ -][0-9]{3}[ -][0-9]{3,4}\b",
            r"|(?:\([0-9]{3}\)[ .\-]?|\b[0-9]{3}[ .\-])[0-9]{3}[ .\-][0-9]{4}\b",
        )).expect("constant model input pattern")
    });
    // Keep the Unicode email/handle matcher off the hot path for source prose.
    // Both forms require an at-sign. Scrub them before handling bare domains.
    static CONTACTS: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"[\w.%+\-]+@[\w.\-]+\.[\pL]{2,}|@[\w][\w.\-]*")
            .expect("constant contact pattern")
    });
    let text = if input.contains('@') {
        CONTACTS.replace_all(input, "[reference]")
    } else {
        std::borrow::Cow::Borrowed(input)
    };
    match REFERENCES.replace_all(&text, "[reference]") {
        std::borrow::Cow::Owned(clean) => clean,
        std::borrow::Cow::Borrowed(_) => text.into_owned(),
    }
}

#[derive(Clone)]
pub(crate) struct Client {
    http: reqwest::Client,
    authorization: HeaderValue,
    endpoint: String,
    model: String,
}

// Keep provider bodies, inputs and credentials out of receipts and service logs.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Unavailable,
    Rejected,
    InvalidOutput,
}

impl Error {
    pub(crate) fn retryable(&self) -> bool {
        matches!(self, Self::Unavailable)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unavailable => "Model service temporarily unavailable.",
            Self::Rejected => "Model request was declined.",
            Self::InvalidOutput => "Model returned an unusable decision.",
        })
    }
}
impl std::error::Error for Error {}

impl Client {
    pub(crate) fn from_env() -> Result<Option<Self>> {
        let key = match env::var("OPENAI_API_KEY") {
            Ok(value) if !value.trim().is_empty() => value,
            Ok(_) | Err(env::VarError::NotPresent) => return Ok(None),
            Err(_) => anyhow::bail!("invalid OPENAI_API_KEY encoding"),
        };
        let name = match env::var("OPENAI_MODEL") {
            Ok(value) if !value.trim().is_empty() => value,
            Ok(_) | Err(env::VarError::NotPresent) => DEFAULT_MODEL.to_owned(),
            Err(_) => anyhow::bail!("invalid OPENAI_MODEL encoding"),
        };
        Self::build(RESPONSES_URL.to_owned(), name, key.trim()).map(Some)
    }

    fn build(endpoint: String, model: String, key: &str) -> Result<Self> {
        ensure!(
            model.len() <= 160
                && !model.is_empty()
                && model
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b".-_:".contains(&c)),
            "invalid OPENAI_MODEL identifier"
        );
        let mut authorization = HeaderValue::from_str(&format!("Bearer {key}"))
            .map_err(|_| anyhow::anyhow!("invalid OPENAI_API_KEY encoding"))?;
        authorization.set_sensitive(true);
        Ok(Self {
            http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(45))
                .redirect(Policy::none())
                .build()
                .context("create OpenAI client")?,
            authorization,
            endpoint,
            model,
        })
    }

    pub(crate) fn name(&self) -> &str {
        &self.model
    }

    #[cfg(test)]
    pub(crate) fn for_test(endpoint: String) -> Self {
        Self::build(endpoint, DEFAULT_MODEL.to_owned(), "fixture-only").unwrap()
    }

    pub(crate) async fn decide(
        &self,
        instructions: &str,
        input: &Value,
        name: &str,
        schema: &Value,
    ) -> Result<Value, Error> {
        let data = input.to_string();
        if data.len() > MAX_INPUT_BYTES {
            return Err(Error::Rejected);
        }
        let body = json!({
            "model": self.model, "store": false,
            "instructions": instructions,
            "input": [{"role":"user","content":data}],
            "max_output_tokens": 4096,
            "text": {"format": {"type":"json_schema","name":name,"schema":schema,"strict":true}}
        });
        let mut response = self
            .http
            .post(&self.endpoint)
            .header(AUTHORIZATION, self.authorization.clone())
            .header(CONTENT_TYPE, "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|_| Error::Unavailable)?;
        let status = response.status();
        if !status.is_success() {
            return Err(
                if status.is_server_error() || matches!(status.as_u16(), 408 | 429) {
                    Error::Unavailable
                } else {
                    Error::Rejected
                },
            );
        }
        let mut payload = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Error::Unavailable)? {
            if chunk.len() > MAX_RESPONSE_BYTES - payload.len() {
                return Err(Error::InvalidOutput);
            }
            payload.extend_from_slice(&chunk);
        }
        parse_decision(&serde_json::from_slice(&payload).map_err(|_| Error::InvalidOutput)?)
    }
}

fn parse_decision(response: &Value) -> Result<Value, Error> {
    if response["status"] != "completed" || !response["error"].is_null() {
        return Err(Error::InvalidOutput);
    }
    let mut decision = None;
    for item in response["output"].as_array().ok_or(Error::InvalidOutput)? {
        if item["type"] == "reasoning" {
            continue;
        }
        if item["type"] != "message" || item["role"] != "assistant" || item["status"] != "completed"
        {
            return Err(Error::InvalidOutput);
        }
        for part in item["content"].as_array().ok_or(Error::InvalidOutput)? {
            if part["type"] != "output_text" || decision.is_some() {
                return Err(Error::InvalidOutput);
            }
            let text = part["text"].as_str().ok_or(Error::InvalidOutput)?;
            let value: Value = serde_json::from_str(text).map_err(|_| Error::InvalidOutput)?;
            if !value.is_object() {
                return Err(Error::InvalidOutput);
            }
            decision = Some(value);
        }
    }
    decision.ok_or(Error::InvalidOutput)
}

// A stale heartbeat also disables new opt-ins when the worker has gone offline.
pub(crate) async fn available(db: &mut PgConnection) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT openai_model FROM public.worker_heartbeat WHERE id=1 AND last_seen_at > clock_timestamp()-interval '15 seconds'")
        .fetch_optional(db).await.map(Option::flatten)
}

#[cfg(test)]
mod tests;
