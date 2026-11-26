//! Owner-specific numeric limits and nonbinding rate illustrations for a negotiation turn.
use crate::market::{current_deadline, matching};
use chrono::{NaiveDate, Utc};
use serde_json::{json, Value};

pub(super) struct QuoteBounds {
    pub(super) min_price: i64,
    pub(super) max_price: i64,
    pub(super) max_minutes: i64,
    pub(super) latest_deadline: NaiveDate,
}

impl QuoteBounds {
    pub(super) fn from_settings(
        settings: &Value,
        budget: Option<i64>,
        client_deadline: Option<&str>,
    ) -> Option<Self> {
        let min_price = settings["minPriceMicroCcd"].as_i64()?;
        let maximum = settings["maxPriceMicroCcd"].as_i64()?;
        let max_price = budget.map_or(maximum, |remaining| maximum.min(remaining));
        let max_minutes = settings["maxMinutes"].as_i64()?;
        let limit = settings["latestDeadline"].as_str()?;
        let latest_deadline =
            current_deadline(client_deadline.map_or(limit, |date| date.min(limit))).ok()?;
        (min_price <= max_price).then_some(Self {
            min_price,
            max_price,
            max_minutes,
            latest_deadline,
        })
    }

    pub(super) fn permits(&self, minutes: i64, price: i64) -> bool {
        (self.min_price..=self.max_price).contains(&price)
            && (1..=self.max_minutes).contains(&minutes)
    }

    pub(super) fn counteroffer(&self, quote: &Value) -> Option<Value> {
        let incoming = quote["priceMicroCcd"].as_i64()?;
        let minutes = quote["minutes"].as_i64()?;
        let date = current_deadline(quote["deadline"].as_str()?).ok()?;
        // An opening bid should not track the client's spending ceiling or available funds.
        (incoming > self.max_price
            && self.permits(minutes, self.min_price)
            && date <= self.latest_deadline)
            .then(|| json!({"minutes":minutes, "priceMicroCcd":self.min_price, "deadline":date}))
    }
}

/// The price schedule for the requested date. Estimating the work is a separate model decision.
pub(super) struct PublishedRate {
    hourly_price: i64,
    days: u16,
    rates: Vec<matching::policy::DeadlineRate>,
    pub(super) date: NaiveDate,
}

impl PublishedRate {
    pub(super) fn at_brief_date(
        brief: &Value,
        offer: &Value,
        bounds: &QuoteBounds,
    ) -> Option<Self> {
        let date = current_deadline(brief["deadline"].as_str()?).ok()?;
        if date > bounds.latest_deadline {
            return None;
        }
        Some(Self {
            hourly_price: offer["hourlyRateMicroCcd"].as_i64()?,
            days: (date - Utc::now().date_naive())
                .num_days()
                .try_into()
                .ok()?,
            rates: serde_json::from_value(offer["deadlineRates"].clone()).ok()?,
            date,
        })
    }

    pub(super) fn price(&self, minutes: i32) -> Option<i64> {
        matching::policy::estimated_price(self.hourly_price, minutes, self.days, &self.rates)
            .map(|(price, _)| price)
    }
}
