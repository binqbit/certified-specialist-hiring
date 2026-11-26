use super::*;
use concordium_rust_sdk::{constants::TESTNET_GENESIS_BLOCK_HASH, contract_client::ViewError};
use serde::Deserialize;

use auditor_interface::{AuditorList, ListKey, ListRef};
use axum::extract::Query;
use chrono::NaiveDate;
use concordium_std::{AccountAddress, Serial, Timestamp};
use marketplace::{DayAvailability, DayCapacity, DayKey, SetOffer};

pub(super) fn routes() -> Router<Workspace> {
    Router::new()
        .route("/api/specialist/setup", get(read))
        .route("/api/specialist/setup/offer", post(prepare_offer))
        .route("/api/specialist/setup/availability", post(prepare_day))
}

impl From<identity::SessionError> for Error {
    fn from(value: identity::SessionError) -> Self {
        Self(value.status, value.message.to_owned())
    }
}

async fn owner(w: &Workspace, h: &HeaderMap) -> ApiResult<AccountAddress> {
    let actor = identity::require_actor(&w.pool, h, w.mode).await?;
    terms::account(&actor.id)
}

#[derive(Deserialize)]
struct ReadQuery {
    day: String,
}

fn day_key(day: &str) -> ApiResult<u32> {
    let date =
        NaiveDate::parse_from_str(day, "%Y-%m-%d").map_err(|_| bad("Enter a calendar date."))?;
    let epoch = NaiveDate::from_ymd_opt(1970, 1, 1).unwrap();
    if date.to_string() != day {
        return Err(bad("Use YYYY-MM-DD for the calendar date."));
    }
    (date - epoch)
        .num_days()
        .try_into()
        .map_err(|_| bad("Choose a date after 1970-01-01."))
}

async fn offer_at(s: &mut Snapshot, specialist: AccountAddress) -> ApiResult<Option<SetOffer>> {
    s.head
        .market
        .view::<_, Option<SetOffer>, ViewError>("viewOffer", &specialist, s.head.block)
        .await
        .map_err(unavailable)
}

async fn day_at(
    s: &mut Snapshot,
    specialist: AccountAddress,
    day: u32,
) -> ApiResult<Option<DayCapacity>> {
    s.head
        .market
        .view::<_, Option<DayCapacity>, ViewError>(
            "viewDay",
            &DayKey { specialist, day },
            s.head.block,
        )
        .await
        .map_err(unavailable)
}

fn offer_view(offer: SetOffer) -> Value {
    json!({"revision":offer.revision.to_string(),"enabled":offer.enabled,"publisher":offer.trusted_list.key.publisher.to_string(),
        "listId":offer.trusted_list.key.id.to_string(),"listRevision":offer.trusted_list.revision.to_string()})
}

fn day_view(day: DayCapacity) -> Value {
    json!({"startsAt":day.starts_at.timestamp_millis(),"endsAt":day.ends_at.timestamp_millis(),
        "freeMinutes":day.free_minutes,"reservedMinutes":day.reserved_minutes.to_string()})
}

async fn read(
    State(w): State<Workspace>,
    headers: HeaderMap,
    Query(input): Query<ReadQuery>,
) -> ApiResult<Json<Value>> {
    let actor = identity::require_actor(&w.pool, &headers, w.mode).await?;
    if w.mode == Mode::Local {
        return Ok(Json(json!({"mode":"local"})));
    }
    let owner = terms::account(&actor.id)?;
    let day = day_key(&input.day)?;
    let mut s = Snapshot::finalized().await.map_err(unavailable)?;
    let offer = offer_at(&mut s, owner).await?;
    let capacity = day_at(&mut s, owner, day).await?;
    Ok(Json(
        json!({"mode":"testnet","block":s.head.block.to_string(),"genesisHash":hex::encode(TESTNET_GENESIS_BLOCK_HASH),
        "marketplace":{"index":s.head.market.address.index.to_string(),"subindex":s.head.market.address.subindex.to_string()},
        "marketplaceModule":s.module.to_string(),"offer":offer.map(offer_view),"day":input.day,"capacity":capacity.map(day_view)}),
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChooseList {
    expected_revision: String,
    publisher: String,
    list_id: String,
    list_revision: Option<String>,
    enabled: bool,
}

fn unsigned(value: &str) -> ApiResult<u64> {
    value
        .parse()
        .map_err(|_| bad("List identifiers and revisions must be unsigned integers."))
}

fn prepared<T: SchemaType + Serial>(call: &T, review: Value) -> Json<Value> {
    Json(json!({"schema":schema::<T>(),"parameter":hex::encode(to_bytes(call)),"review":review}))
}

async fn prepare_offer(
    State(w): State<Workspace>,
    headers: HeaderMap,
    Json(input): Json<ChooseList>,
) -> ApiResult<Json<Value>> {
    let owner = owner(&w, &headers).await?;
    let key = ListKey {
        publisher: input
            .publisher
            .parse::<AccountAddress>()
            .map_err(|_| bad("Enter the publisher’s Concordium address."))?
            .get_alias_unchecked(0),
        id: unsigned(&input.list_id)?,
    };
    let expected = unsigned(&input.expected_revision)?;
    let mut s = Snapshot::finalized().await.map_err(unavailable)?;
    let current = offer_at(&mut s, owner).await?;
    if current.map_or(0, |o| o.revision) != expected {
        return Err(Error(
            StatusCode::CONFLICT,
            "The on-chain offer changed. Refresh and review its new revision.".into(),
        ));
    }
    let mut audit = s.audit().await.map_err(unavailable)?;
    let revision = match input.list_revision {
        Some(v) => unsigned(&v)?,
        None => audit
            .view::<_, Option<u64>, ViewError>("viewListRevision", &key, s.head.block)
            .await
            .map_err(unavailable)?
            .ok_or_else(|| bad("No list exists for this publisher and list ID."))?,
    };
    let reference = ListRef { key, revision };
    let list = audit
        .view::<_, Option<AuditorList>, ViewError>("viewList", &reference, s.head.block)
        .await
        .map_err(unavailable)?
        .ok_or_else(|| bad("This list revision has not been published."))?;
    let revision = expected
        .checked_add(1)
        .ok_or_else(|| bad("This offer has reached its final revision."))?;
    let change = SetOffer {
        revision,
        enabled: input.enabled,
        trusted_list: reference,
    };
    Ok(prepared(
        &change,
        json!({"offer":offer_view(change),"listName":list.name,"members":list.members.iter().map(ToString::to_string).collect::<Vec<_>>() }),
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChooseDay {
    day: String,
    starts_at: u64,
    ends_at: u64,
    free_minutes: u32,
    expected_free_minutes: Option<u32>,
    expected_reserved_minutes: Option<String>,
}

fn availability(
    input: &ChooseDay,
    day: u32,
    current: Option<DayCapacity>,
    now: u64,
) -> ApiResult<DayAvailability> {
    if current.map(|v| v.free_minutes) != input.expected_free_minutes
        || current.map(|v| v.reserved_minutes.to_string()) != input.expected_reserved_minutes
    {
        return Err(Error(
            StatusCode::CONFLICT,
            "The published availability changed. Refresh and review the remaining minutes.".into(),
        ));
    }
    let start = u64::from(day) * 86_400_000;
    if input.starts_at.abs_diff(start) > 14 * 3_600_000
        || input.ends_at.abs_diff(start + 86_400_000) > 14 * 3_600_000
        || input.starts_at >= input.ends_at
        || input.ends_at <= now
    {
        return Err(bad(
            "Choose a civil day that has not ended and its actual UTC boundaries.",
        ));
    }
    if current.is_some_and(|v| {
        v.starts_at.timestamp_millis() != input.starts_at
            || v.ends_at.timestamp_millis() != input.ends_at
    }) {
        return Err(bad(
            "A published civil day retains its original UTC boundaries.",
        ));
    }
    Ok(DayAvailability {
        day,
        starts_at: Timestamp::from_timestamp_millis(input.starts_at),
        ends_at: Timestamp::from_timestamp_millis(input.ends_at),
        free_minutes: input.free_minutes,
    })
}

async fn prepare_day(
    State(w): State<Workspace>,
    headers: HeaderMap,
    Json(input): Json<ChooseDay>,
) -> ApiResult<Json<Value>> {
    let owner = owner(&w, &headers).await?;
    let day = day_key(&input.day)?;
    let mut s = Snapshot::finalized().await.map_err(unavailable)?;
    let current = day_at(&mut s, owner, day).await?;
    let change = availability(&input, day, current, s.head.time_ms)?;
    Ok(prepared(
        &change,
        json!({"day":input.day,"startsAt":input.starts_at,"endsAt":input.ends_at,
        "freeMinutes":input.free_minutes,"reservedMinutes":current.map_or(0,|v|v.reserved_minutes).to_string()}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_day_keeps_its_interval_and_compares_free_and_reserved_minutes() {
        // Europe/Kyiv's clock advances during this civil date (23 hours).
        let day = day_key("2027-03-28").unwrap_or_else(|_| panic!("valid date"));
        let midnight = u64::from(day) * 86_400_000;
        let mut choice = ChooseDay {
            day: "2027-03-28".into(),
            starts_at: midnight - 2 * 3_600_000,
            ends_at: midnight + 86_400_000 - 3 * 3_600_000,
            free_minutes: 90,
            expected_free_minutes: None,
            expected_reserved_minutes: None,
        };
        let now = midnight - 5 * 86_400_000;
        let first =
            availability(&choice, day, None, now).unwrap_or_else(|_| panic!("valid civil day"));
        assert_eq!(
            first.ends_at.timestamp_millis() - first.starts_at.timestamp_millis(),
            23 * 3_600_000
        );
        let current = DayCapacity {
            starts_at: first.starts_at,
            ends_at: first.ends_at,
            free_minutes: 130,
            reserved_minutes: 40,
        };
        assert!(availability(&choice, day, Some(current), now).is_err());
        choice.expected_free_minutes = Some(130);
        choice.expected_reserved_minutes = Some("40".into());
        assert_eq!(
            availability(&choice, day, Some(current), now)
                .unwrap_or_else(|_| panic!("valid edit"))
                .free_minutes,
            90
        );
        choice.starts_at += 3_600_000;
        assert!(availability(&choice, day, Some(current), now).is_err());
        assert!(availability(&choice, day, None, choice.ends_at).is_err());
        assert!(day_key("2027-02-30").is_err());
    }
}
