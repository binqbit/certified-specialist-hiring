use anyhow::Result;
use chrono::{DateTime, NaiveDate};
use concordium_rust_sdk::{
    base::hashes::BlockHash,
    contract_client::{ContractClient, ViewError},
};
use concordium_std::AccountAddress;
use marketplace::{BookingCalendarQuery, BookingDay, DayCapacity, DayKey, SetOffer};
use marketplace_chain::{
    chain::{Chain, FinalizedMarket},
    discovery::RegistryEvidence,
};
use serde::Serialize;

pub(super) struct Finalized {
    market: ContractClient<()>,
    pub block: BlockHash,
    pub now: u64,
    pub today: NaiveDate,
    bulk_calendar: bool,
    legacy_reads: std::sync::Arc<tokio::sync::Semaphore>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::market) struct Programme {
    pub policy_id: String,
    pub issuer_key: String,
    pub registry: String,
    pub qualification_code: String,
    pub registry_evidence: RegistryEvidence,
}
impl Finalized {
    pub async fn load() -> Result<Self> {
        let (_, chain) = crate::chain::configured().await?;
        Self::at(&chain.finalized_market().await?)
    }
    pub fn at(head: &FinalizedMarket) -> Result<Self> {
        let today = DateTime::from_timestamp_millis(i64::try_from(head.time_ms)?)
            .ok_or_else(|| anyhow::anyhow!("invalid block time"))?
            .date_naive();
        Ok(Self {
            market: head.market.clone(),
            block: head.block,
            now: head.time_ms,
            today,
            bulk_calendar: head.bulk_calendar,
            legacy_reads: std::sync::Arc::new(tokio::sync::Semaphore::new(12)),
        })
    }
    pub async fn enabled(&self, specialist: AccountAddress) -> Result<bool> {
        Ok(self
            .market
            .clone()
            .view::<_, Option<SetOffer>, ViewError>("viewOffer", &specialist, self.block)
            .await?
            .is_some_and(|v| v.enabled))
    }
    pub async fn programme(&self, id: &str) -> Result<Option<Programme>> {
        let mut digest = [0u8; 32];
        hex::decode_to_slice(id, &mut digest)?;
        Ok(
            Chain::programme_at(&mut self.market.clone(), self.block, digest)
                .await?
                .map(|(policy, registry_evidence)| Programme {
                    policy_id: id.to_owned(),
                    issuer_key: hex::encode(policy.issuer_key.0),
                    registry: policy.registry.to_string(),
                    qualification_code: policy.qualification_code,
                    registry_evidence,
                }),
        )
    }
    pub async fn calendar(&self, specialist: AccountAddress, days: u32) -> Result<Vec<BookingDay>> {
        let first_day = u32::try_from(self.now / 86_400_000)?;
        anyhow::ensure!((1..=366).contains(&days), "invalid calendar window");
        let last_day = first_day
            .checked_add(days - 1)
            .ok_or_else(|| anyhow::anyhow!("invalid calendar window"))?;
        self.range(specialist, first_day, last_day).await
    }
    pub async fn range(
        &self,
        specialist: AccountAddress,
        first_day: u32,
        last_day: u32,
    ) -> Result<Vec<BookingDay>> {
        let span = last_day
            .checked_sub(first_day)
            .filter(|n| *n < 366)
            .ok_or_else(|| anyhow::anyhow!("invalid calendar window"))?;
        if !self.bulk_calendar {
            return self.legacy_calendar(specialist, first_day, last_day).await;
        }
        let q = BookingCalendarQuery {
            specialist,
            first_day,
            last_day,
        };
        let calendar = self
            .market
            .clone()
            .view::<_, Vec<BookingDay>, ViewError>("viewBookingCalendar", &q, self.block)
            .await?;
        anyhow::ensure!(
            calendar.len() == span as usize + 1,
            "invalid calendar length"
        );
        Ok(calendar)
    }
    async fn legacy_calendar(
        &self,
        specialist: AccountAddress,
        first: u32,
        last: u32,
    ) -> Result<Vec<BookingDay>> {
        use std::collections::BTreeMap;
        let mut published = BTreeMap::new();
        let mut queries = tokio::task::JoinSet::new();
        for day in first..=last.saturating_add(1) {
            let mut market = self.market.clone();
            let block = self.block;
            let slots = self.legacy_reads.clone();
            queries.spawn(async move {
                let _read = slots
                    .acquire()
                    .await
                    .expect("snapshot read budget stays open");
                let value = market
                    .view::<_, Option<DayCapacity>, ViewError>(
                        "viewDay",
                        &DayKey { specialist, day },
                        block,
                    )
                    .await?;
                Ok::<_, ViewError>((day, value))
            });
            if queries.len() >= 12 {
                let (key, value) = queries.join_next().await.expect("active query")??;
                if let Some(capacity) = value {
                    published.insert(key, capacity);
                }
            }
        }
        while let Some(result) = queries.join_next().await {
            let (key, value) = result??;
            if let Some(capacity) = value {
                published.insert(key, capacity);
            }
        }
        Ok((first..=last)
            .map(|day| {
                let next = day.checked_add(1).and_then(|next| published.get(&next));
                marketplace::utc_booking_day(day, published.get(&day).copied(), next)
            })
            .collect())
    }
}
