use serde_json::Value;

// Only compare terms with the authenticated owner's private limits. A review is
// nonbinding, but its explanation must still describe the actual quoted terms.
pub(in crate::market::agents) fn quote_limit_issue(
    quote: &Value,
    settings: &Value,
    budget: Option<i64>,
) -> Option<String> {
    let price = quote["priceMicroCcd"].as_i64()?;
    if let Some(limit) = budget.filter(|limit| price > *limit) {
        return Some(format!(
            "The quoted price of {} exceeds your remaining budget of {}.",
            ccd(price),
            ccd(limit)
        ));
    }
    if let Some(limit) = settings["maxPriceMicroCcd"]
        .as_i64()
        .filter(|limit| price > *limit)
    {
        return Some(format!(
            "The quoted price of {} exceeds your maximum of {}.",
            ccd(price),
            ccd(limit)
        ));
    }
    if let Some(limit) = settings["minPriceMicroCcd"]
        .as_i64()
        .filter(|limit| price < *limit)
    {
        return Some(format!(
            "The quoted price of {} is below your minimum of {}.",
            ccd(price),
            ccd(limit)
        ));
    }
    if let (Some(minutes), Some(limit)) =
        (quote["minutes"].as_i64(), settings["maxMinutes"].as_i64())
    {
        if minutes > limit {
            return Some(format!(
                "The quoted {minutes} minutes exceed your limit of {limit} minutes."
            ));
        }
    }
    if let (Some(date), Some(limit)) = (
        quote["deadline"].as_str(),
        settings["latestDeadline"].as_str(),
    ) {
        if date > limit {
            return Some(format!(
                "The quoted deadline of {date} falls after your latest allowed date of {limit}."
            ));
        }
    }
    None
}

pub(super) fn ccd(micro: i64) -> String {
    let decimal = format!("{}.{:06}", micro / 1_000_000, micro % 1_000_000);
    format!(
        "{} CCD",
        decimal.trim_end_matches('0').trim_end_matches('.')
    )
}
