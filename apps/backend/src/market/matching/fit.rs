use super::policy::{estimated_price, DeadlineRate};
use chrono::{Days, NaiveDate};
use marketplace::BookingDay;
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::market) struct OptionAtDate {
    pub deadline: NaiveDate,
    pub price_micro_ccd: Option<i64>,
    pub multiplier_bps: Option<u32>,
    pub needs_deadline_change: bool,
}

pub(super) struct Demand<'a> {
    pub due: NaiveDate,
    pub latest: NaiveDate,
    pub minutes: Option<i32>,
    pub budget: Option<i64>,
    pub quoted_price: Option<i64>,
    pub hourly_rate: Option<i64>,
    pub rates: &'a [DeadlineRate],
}
#[derive(Default, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::market) struct Fit {
    pub blockers: Vec<&'static str>,
    pub unknowns: Vec<&'static str>,
    pub option: Option<OptionAtDate>,
    pub alternative: Option<OptionAtDate>,
}
impl Fit {
    pub fn status(&self) -> &'static str {
        if self.unknowns.is_empty()
            && self
                .alternative
                .as_ref()
                .is_some_and(|option| !option.needs_deadline_change)
            && self.blockers.iter().all(|r| {
                matches!(
                    *r,
                    "aboveBudget"
                        | "calendarBoundary"
                        | "insufficientCapacity"
                        | "unsupportedPrice"
                )
            })
        {
            "alternative"
        } else if !self.blockers.is_empty() {
            "infeasible"
        } else if self.unknowns.is_empty() {
            "feasible"
        } else {
            "unknown"
        }
    }
}

fn price_at(
    d: &Demand,
    minutes: i32,
    days: u16,
) -> Result<(Option<i64>, Option<u32>), &'static str> {
    let result = if let Some(quoted) = d.quoted_price {
        (Some(quoted), None)
    } else if let Some(rate) = d.hourly_rate {
        let (price, bps) =
            estimated_price(rate, minutes, days, d.rates).ok_or("unsupportedPrice")?;
        (Some(price), Some(bps))
    } else {
        (None, None)
    };
    if result
        .0
        .zip(d.budget)
        .is_some_and(|(price, ceiling)| price > ceiling)
    {
        Err("aboveBudget")
    } else {
        Ok(result)
    }
}

pub(super) fn evaluate(
    demand: &Demand,
    today: NaiveDate,
    now_ms: u64,
    calendar: Option<&[BookingDay]>,
) -> Fit {
    let mut result = Fit::default();
    let offset = (demand.due - today).num_days();
    if !(0..366).contains(&offset) {
        result.blockers.push("outsideBookingWindow");
        return result;
    }
    if demand.due > demand.latest {
        result.blockers.push("outsideDeadline");
    }
    let Some(minutes) = demand.minutes else {
        result.unknowns.push("effortNeeded");
        return result;
    };
    let Some(calendar) = calendar else {
        if let Err(reason) = price_at(demand, minutes, offset as u16) {
            // Pricing can be checked without an on-chain calendar. A more
            // affordable day inside the owner's flexibility is still possible,
            // but cannot be presented as available until its capacity is read.
            let last = (demand.latest - today).num_days().min(365);
            if (offset + 1..=last).any(|day| price_at(demand, minutes, day as u16).is_ok()) {
                result.unknowns.push("alternativeCapacityUnknown");
            } else {
                result.blockers.push(reason);
            }
        }
        result.unknowns.push("capacityUnknown");
        return result;
    };
    let mut available = 0u64;
    for (index, day) in calendar.iter().enumerate() {
        if let Some(capacity) = day
            .capacity
            .filter(|v| v.ends_at.timestamp_millis() > now_ms)
        {
            available += u64::from(capacity.free_minutes);
        }
        if index < offset as usize {
            continue;
        }
        let target = index == offset as usize;
        let price = price_at(demand, minutes, index as u16);
        if let Err(reason) = price {
            if target {
                result.blockers.push(reason);
            }
        }
        if !day.utc_deadline_valid || available < minutes as u64 {
            if target {
                result.blockers.push(if !day.utc_deadline_valid {
                    "calendarBoundary"
                } else {
                    "insufficientCapacity"
                });
            }
            continue;
        }
        let Some(date) = today.checked_add_days(Days::new(index as u64)) else {
            break;
        };
        let Ok((price, bps)) = price else { continue };
        let option = OptionAtDate {
            deadline: date,
            price_micro_ccd: price,
            multiplier_bps: bps,
            needs_deadline_change: date > demand.latest,
        };
        if target {
            result.option = Some(option);
        } else {
            result.alternative = Some(option);
        }
        break;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone, Utc};
    use concordium_std::Timestamp;
    use marketplace::DayCapacity;
    #[test]
    fn sparse_calendar_deadline_prices_budget_and_owner_flexibility() {
        let start = Utc.with_ymd_and_hms(2026, 11, 24, 0, 0, 0).unwrap();
        let date = start.date_naive();
        let day = |i: i64, minutes| {
            let t = start + Duration::days(i);
            BookingDay {
                capacity: Some(DayCapacity {
                    starts_at: Timestamp::from_timestamp_millis(t.timestamp_millis() as u64),
                    ends_at: Timestamp::from_timestamp_millis(
                        (t + Duration::days(1)).timestamp_millis() as u64,
                    ),
                    free_minutes: minutes,
                    reserved_minutes: 0,
                }),
                utc_deadline_valid: true,
            }
        };
        let days = vec![
            day(0, 60),
            BookingDay {
                capacity: None,
                utc_deadline_valid: true,
            },
            day(2, 60),
        ];
        let rates = [DeadlineRate {
            within_days: 1,
            multiplier_bps: 20000,
        }];
        let demand = Demand {
            due: date,
            latest: date + Duration::days(2),
            minutes: Some(100),
            budget: Some(100),
            quoted_price: None,
            hourly_rate: Some(60),
            rates: &rates,
        };
        let result = evaluate(&demand, date, start.timestamp_millis() as u64, Some(&days));
        assert_eq!(result.status(), "alternative");
        let option = result.alternative.unwrap();
        assert_eq!(option.price_micro_ccd, Some(100));
        assert_eq!(option.deadline, demand.latest);
        assert!(result.option.is_none());
        let unchecked = evaluate(&demand, date, start.timestamp_millis() as u64, None);
        assert_eq!(unchecked.status(), "unknown");
        assert!(unchecked.unknowns.contains(&"alternativeCapacityUnknown"));
        assert!(unchecked.alternative.is_none());
        let strict = Demand {
            latest: date,
            ..demand
        };
        let result = evaluate(&strict, date, start.timestamp_millis() as u64, Some(&days));
        assert_eq!(result.status(), "infeasible");
        assert!(result.alternative.unwrap().needs_deadline_change);
        assert_eq!(
            evaluate(&strict, date, start.timestamp_millis() as u64, None).status(),
            "infeasible"
        );
        assert!(evaluate(&strict, date, 0, None)
            .blockers
            .contains(&"aboveBudget"));
    }
}
