use anyhow::Result;
use chrono::{DateTime, NaiveDate};
use concordium_rust_sdk::{
    base::hashes::BlockHash,
    contract_client::{ContractClient, ViewError},
};
use concordium_std::{AccountAddress, Timestamp};
use marketplace::{BookingCalendarQuery, BookingDay, DayCapacity, DayKey, SetOffer};
use marketplace_chain::{chain::Chain, discovery::RegistryEvidence};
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
        let (market, block, now, _) = chain.finalized_market().await?;
        Self::at(market, block, now).await
    }
    pub async fn at(mut market: ContractClient<()>, block: BlockHash, now: u64) -> Result<Self> {
        let instance = market
            .client
            .get_instance_info(market.address, block)
            .await?
            .response;
        let bulk_calendar = instance.entrypoints().iter().any(|name| {
            name.as_receive_name().get_chain_name() == "marketplace.viewBookingCalendar"
        });
        let today = DateTime::from_timestamp_millis(i64::try_from(now)?)
            .ok_or_else(|| anyhow::anyhow!("invalid block time"))?
            .date_naive();
        Ok(Self {
            market,
            block,
            now,
            today,
            bulk_calendar,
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
        for day in first.saturating_sub(2)..=last.saturating_add(2) {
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
                let previous =
                    (1..=2).find_map(|n| published.get(&day.checked_sub(n)?).map(|c| c.ends_at));
                let next =
                    (1..=2).find_map(|n| published.get(&day.checked_add(n)?).map(|c| c.starts_at));
                let deadline =
                    Timestamp::from_timestamp_millis((u64::from(day) + 1) * 86_400_000 - 1);
                let capacity = published.get(&day).copied();
                BookingDay {
                    capacity,
                    utc_deadline_valid: marketplace::deadline_in_calendar(
                        day,
                        deadline,
                        capacity.as_ref(),
                        previous,
                        next,
                    ),
                }
            })
            .collect())
    }
}
