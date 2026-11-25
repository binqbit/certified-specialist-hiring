use crate::market::{field, invalid, Result};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::market) struct Evidence {
    pub(in crate::market) title: String,
    pub(in crate::market) url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::market) role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::market) contribution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::market) excerpt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::market) github: Option<super::GithubObservation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::market) webpage: Option<super::WebpageObservation>,
    pub(in crate::market) observed_on: NaiveDate,
}

pub(in crate::market) fn validate_evidence(items: &[Evidence]) -> Result<()> {
    if items.len() > 16 {
        return Err(invalid("Use at most 16 evidence sources."));
    }
    for item in items {
        field(&item.title, 160, "Evidence title")?;
        if let Some(role) = &item.role {
            field(role, 120, "Role in the project")?;
        }
        if let Some(description) = &item.contribution {
            field(description, 800, "Work contributed")?;
        }
        if let Some(excerpt) = &item.excerpt {
            field(excerpt, 1200, "Source excerpt")?;
        }
        let url = Url::parse(&item.url).map_err(|_| invalid("Use an HTTPS evidence URL."))?;
        if item.url.len() > 2048
            || url.scheme() != "https"
            || !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
            || item.observed_on > chrono::Utc::now().date_naive()
        {
            return Err(invalid(
                "Provide a dated HTTPS evidence source without embedded credentials.",
            ));
        }
    }
    Ok(())
}
