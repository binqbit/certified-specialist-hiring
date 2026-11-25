use super::super::{current_deadline, field, invalid, Result};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::market) struct Evidence {
    pub(super) title: String,
    pub(in crate::market) url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::market) role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::market) contribution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::market) excerpt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::market) github: Option<crate::market::research::GithubObservation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::market) webpage: Option<crate::market::research::WebpageObservation>,
    pub(super) observed_on: NaiveDate,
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

#[derive(Clone, Default, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::market) struct Requirements {
    pub estimated_minutes: Option<i32>,
    pub latest_deadline: Option<NaiveDate>,
    pub specialty: Option<String>,
    pub accepted_policy_ids: Vec<String>,
    pub preferred_policy_ids: Vec<String>,
    pub shared_evidence: Vec<Evidence>,
}
impl Requirements {
    pub(in crate::market) fn validate(&self, due: &str) -> Result<()> {
        if self.estimated_minutes.is_some_and(|v| v < 1)
            || self
                .latest_deadline
                .is_some_and(|v| v.to_string().as_str() < due)
        {
            return Err(invalid("Estimated minutes must be positive and the latest acceptable date must cover the requested deadline."));
        }
        if let Some(last) = self.latest_deadline {
            current_deadline(&last.to_string())?;
        }
        if let Some(specialty) = &self.specialty {
            field(specialty, 80, "Required specialty")?;
        }
        for ids in [&self.accepted_policy_ids, &self.preferred_policy_ids] {
            if ids.len() > 16
                || ids.iter().enumerate().any(|(i, id)| {
                    id.len() != 64
                        || !id
                            .bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                        || ids[..i].contains(id)
                })
            {
                return Err(invalid(
                    "Use up to 16 distinct lowercase Web3 ID policy IDs per requirement.",
                ));
            }
        }
        validate_evidence(&self.shared_evidence)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::market) struct DeadlineRate {
    pub within_days: u16,
    pub multiplier_bps: u32,
}

pub(in crate::market) fn validate_rates(rates: &[DeadlineRate]) -> Result<()> {
    if rates.len() > 366
        || rates
            .iter()
            .any(|r| r.within_days >= 366 || r.multiplier_bps == 0)
        || rates
            .windows(2)
            .any(|p| p[0].within_days >= p[1].within_days)
    {
        return Err(invalid("Use increasing deadline thresholds from 0 to 365 days and positive multipliers in basis points."));
    }
    Ok(())
}

// One round-half-up calculation in microCCD. Default is the listed hourly rate.
pub(super) fn estimated_price(
    rate: i64,
    minutes: i32,
    days: u16,
    tiers: &[DeadlineRate],
) -> Option<(i64, u32)> {
    let bps = tiers
        .iter()
        .find(|tier| days <= tier.within_days)
        .map_or(10_000, |t| t.multiplier_bps);
    let total = (i128::from(rate) * i128::from(minutes) * i128::from(bps) + 300_000) / 600_000;
    (1..=9_007_199_254_740_991)
        .contains(&total)
        .then_some((total as i64, bps))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rounds_once_and_limits_exact_json_money() {
        let tiers = [DeadlineRate {
            within_days: 0,
            multiplier_bps: 15_000,
        }];
        assert_eq!(estimated_price(60, 1, 0, &tiers), Some((2, 15_000)));
        assert_eq!(estimated_price(60, 1, 1, &tiers), Some((1, 10_000)));
        assert!(estimated_price(9_007_199_254_740_991, i32::MAX, 0, &tiers).is_none());
    }
}
