use super::{bad, unavailable, ApiResult};
use auditor_interface::{AuditWindows, PanelQuote};
use chrono::{DateTime, NaiveDate};
use concordium_std::{to_bytes, AccountAddress, Amount, Serial, Timestamp};
use marketplace::{
    audit_policy_message, PanelSelection, SetOffer, SubmitAuditableRequest, SubmitRequest, Terms,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Selection {
    pub members: Vec<String>,
    pub threshold: u8,
    pub fallback: String,
    pub policy: String,
    pub windows_hours: [u32; 4],
    pub buyer_compensation: String,
    pub specialist_compensation: String,
    pub delivery: Option<DeliverySelection>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DeliverySelection {
    pub delivery_key: String,
    pub review_hours: u32,
    pub max_corrections: u16,
}

pub(super) fn delivery_key(
    config: &marketplace::Config,
) -> ApiResult<Option<concordium_std::PublicKeyEd25519>> {
    let raw = match std::env::var("CSH_DELIVERY_PUBLIC_KEY") {
        Ok(v) => v,
        Err(std::env::VarError::NotPresent) => return Ok(None),
        Err(e) => return Err(unavailable(e)),
    };
    let mut key = [0u8; 32];
    hex::decode_to_slice(raw, &mut key).map_err(unavailable)?;
    let key = concordium_std::PublicKeyEd25519(key);
    if key.0 == [0; 32] || key == config.verifier {
        return Err(unavailable("delivery signer must have its own nonzero key"));
    }
    Ok(Some(key))
}

impl Selection {
    pub fn work_policy(
        &self,
        supported: bool,
        config: &marketplace::Config,
    ) -> ApiResult<Option<marketplace::WorkPolicy>> {
        let Some(selected) = &self.delivery else {
            return if supported {
                Err(bad(
                    "Review the delivery key, review period and correction limit before funding.",
                ))
            } else {
                Ok(None)
            };
        };
        if !supported {
            return Err(bad(
                "This marketplace module does not support delivery policies.",
            ));
        }
        let key = delivery_key(config)?
            .ok_or_else(|| unavailable("delivery public key is not configured"))?;
        if hex::encode(key.0) != selected.delivery_key || selected.review_hours == 0 {
            return Err(bad(
                "Refresh the delivery policy and choose a positive review period.",
            ));
        }
        Ok(Some(marketplace::WorkPolicy {
            delivery_key: key,
            review_ms: u64::from(selected.review_hours) * 3_600_000,
            max_corrections: selected.max_corrections,
        }))
    }
}

pub(super) fn account(actor: &str) -> ApiResult<AccountAddress> {
    actor
        .strip_prefix("wallet:testnet:")
        .and_then(|v| v.parse::<AccountAddress>().ok())
        .map(|a| a.get_alias_unchecked(0))
        .ok_or_else(|| bad("Both parties must use verified testnet accounts to book."))
}

impl Selection {
    pub fn panel(&self, offer: SetOffer) -> ApiResult<PanelSelection> {
        if self.members.is_empty() || self.members.len() > auditor_interface::MAX_PANEL_MEMBERS {
            return Err(bad("Choose between one and 32 panel members."));
        }
        let address = |s: &str| {
            s.parse::<AccountAddress>()
                .map(|a| a.get_alias_unchecked(0))
                .map_err(|_| bad("Invalid auditor address."))
        };
        Ok(PanelSelection {
            list: offer.trusted_list,
            members: self
                .members
                .iter()
                .map(|s| address(s))
                .collect::<ApiResult<_>>()?,
            threshold: self.threshold,
            fallback: address(&self.fallback)?,
        })
    }
}

pub(super) fn hash(prefix: &[u8], value: &impl Serial) -> [u8; 32] {
    Sha256::new()
        .chain_update(prefix)
        .chain_update(to_bytes(value))
        .finalize()
        .into()
}

pub(super) fn agreement_digest(p: &Value) -> ApiResult<[u8; 32]> {
    // An ordered tuple is stable across JSON object order and excludes private client data.
    let q = p["versions"]
        .as_array()
        .and_then(|v| v.last())
        .ok_or_else(|| bad("Missing agreed quote."))?;
    let qualification = &p["requiredQualification"];
    let canonical = json!([
        p["id"],
        p["clientId"],
        p["specialistId"],
        p["briefId"],
        p["briefRevision"],
        p["offerId"],
        p["offerRevision"],
        q["revision"],
        q["scope"],
        q["criteria"],
        q["priceMicroCcd"],
        q["minutes"],
        q["deadline"],
        qualification["title"],
        qualification["issuer"],
        qualification["url"],
        qualification["policyId"]
    ]);
    Ok(Sha256::new()
        .chain_update(b"CSH:workspace-agreement:v1")
        .chain_update(canonical.to_string())
        .finalize()
        .into())
}

pub(super) fn request_id(buyer: AccountAddress, salt: [u8; 32]) -> [u8; 32] {
    hash(b"CSH:request:v1", &(buyer, salt))
}

pub(super) fn qualification(p: &Value) -> ApiResult<[u8; 32]> {
    let mut id = [0; 32];
    p["requiredQualification"]["policyId"].as_str().and_then(|s| hex::decode_to_slice(s, &mut id).ok())
        .ok_or_else(|| bad("Booking requires an agreed Web3 ID policy. Share a brief for an offer with a published policy and select it."))?;
    Ok(id)
}

pub(super) struct Pricing {
    pub offer: SetOffer,
    pub panel: PanelSelection,
    pub quote: PanelQuote,
    pub config: marketplace::Config,
    pub now: u64,
}

pub(super) fn build(
    p: &Value,
    selection: &Selection,
    pricing: &Pricing,
    salt: [u8; 32],
) -> ApiResult<SubmitAuditableRequest> {
    let q = p["versions"]
        .as_array()
        .and_then(|v| v.last())
        .ok_or_else(|| bad("The proposal has no agreed quote."))?;
    let buyer = account(p["clientId"].as_str().unwrap_or_default())?;
    let specialist = account(p["specialistId"].as_str().unwrap_or_default())?;
    let date: NaiveDate = q["deadline"]
        .as_str()
        .unwrap_or_default()
        .parse()
        .map_err(|_| bad("Invalid delivery deadline."))?;
    let due = date
        .and_hms_milli_opt(23, 59, 59, 999)
        .unwrap()
        .and_utc()
        .timestamp_millis();
    let deadline = u64::try_from(due)
        .ok()
        .filter(|d| *d > pricing.now)
        .ok_or_else(|| bad("The agreed deadline has passed."))?;
    let last_day = u32::try_from(deadline / 86_400_000).map_err(|_| bad("Invalid day."))?;
    let first_day = u32::try_from(pricing.now / 86_400_000).map_err(|_| bad("Invalid day."))?;
    if last_day - first_day >= 366 {
        return Err(bad("The booking window may cover at most 366 days."));
    }
    if selection.policy.trim().is_empty()
        || selection.policy.len() > 16000
        || selection.windows_hours.contains(&0)
    {
        return Err(bad(
            "Enter the dispute policy and all four positive review windows.",
        ));
    }
    let [response_ms, first_ms, repeat_ms, fallback_ms] =
        selection.windows_hours.map(|h| u64::from(h) * 3_600_000);
    let windows = AuditWindows {
        response_ms,
        first_ms,
        repeat_ms,
        fallback_ms,
    };
    let document = Sha256::digest(selection.policy.as_bytes()).into();
    let deadline = Timestamp::from_timestamp_millis(deadline);
    windows
        .deadline_from(deadline)
        .ok_or_else(|| bad("The review windows are too long."))?;
    let deposit = |v: &str| {
        let extra = v
            .parse::<u64>()
            .map_err(|_| bad("Compensation must be a nonnegative amount in microCCD."))?;
        pricing
            .quote
            .arbitration_budget
            .checked_add(Amount::from_micro_ccd(extra))
            .ok_or_else(|| bad("Deposit too large."))
    };
    let terms = Terms {
        specialist,
        offer_revision: pricing.offer.revision,
        agreement_hash: agreement_digest(p)?,
        policy_hash: Sha256::digest(audit_policy_message(&document, &windows)).into(),
        first_day,
        last_day,
        deadline,
        expires_at: Timestamp::from_timestamp_millis(
            pricing
                .now
                .saturating_add(48 * 3_600_000)
                .min(deadline.timestamp_millis()),
        ),
        minutes: q["minutes"]
            .as_u64()
            .and_then(|v| v.try_into().ok())
            .ok_or_else(|| bad("Invalid agreed minutes."))?,
        work_price: Amount::from_micro_ccd(
            q["priceMicroCcd"]
                .as_u64()
                .ok_or_else(|| bad("Invalid agreed price."))?,
        ),
        buyer_deposit: deposit(&selection.buyer_compensation)?,
        specialist_deposit: deposit(&selection.specialist_compensation)?,
        panel_digest: hash(
            b"CSH:panel:v1",
            &(
                pricing.config.auditor_registry,
                pricing.config.auditor_registry_module,
                &pricing.quote,
            ),
        ),
        qualification: qualification(p)?,
    };
    terms
        .work_price
        .checked_add(terms.buyer_deposit)
        .ok_or_else(|| bad("The funding amount exceeds the CCD limit."))?;
    Ok(SubmitAuditableRequest {
        request: SubmitRequest {
            id: request_id(buyer, salt),
            salt,
            terms,
            panel: pricing.panel.clone(),
        },
        policy_document: document,
        windows,
    })
}

pub(super) fn timestamp(t: Timestamp) -> String {
    DateTime::from_timestamp_millis(t.timestamp_millis() as i64)
        .map(|d| d.to_rfc3339())
        .unwrap_or_default()
}
