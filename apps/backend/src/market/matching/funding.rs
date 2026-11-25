//! Finalized contract checks immediately before a wallet booking.
use super::{live::Finalized, READ_BUDGET};
use concordium_std::AccountAddress;
use marketplace_chain::discovery::RegistryEvidence;

pub(crate) async fn calendar_at(
    market: concordium_rust_sdk::contract_client::ContractClient<()>,
    block: concordium_rust_sdk::base::hashes::BlockHash,
    now: u64,
    specialist: AccountAddress,
    first: u32,
    last: u32,
) -> anyhow::Result<Vec<marketplace::BookingDay>> {
    tokio::time::timeout(READ_BUDGET, async {
        Finalized::at(market, block, now)
            .await?
            .range(specialist, first, last)
            .await
    })
    .await?
}

/// Recheck both external eligibility inputs against the precise block used to
/// prepare the wallet call. An unreadable registry must remain distinct from a mismatch.
pub(crate) async fn funding_feasible(
    market: concordium_rust_sdk::contract_client::ContractClient<()>,
    block: concordium_rust_sdk::base::hashes::BlockHash,
    now: u64,
    terms: &marketplace::Terms,
) -> anyhow::Result<bool> {
    let checks = async {
        let mut registry = market.clone();
        let (programme, calendar) = tokio::try_join!(
            marketplace_chain::chain::Chain::programme_at(
                &mut registry,
                block,
                terms.qualification
            ),
            calendar_at(
                market,
                block,
                now,
                terms.specialist,
                terms.first_day,
                terms.last_day
            ),
        )?;
        let registry_matches = match programme.map(|(_, evidence)| evidence) {
            Some(RegistryEvidence::Unknown) => anyhow::bail!("registry evidence unavailable"),
            Some(RegistryEvidence::Matched { .. }) => true,
            _ => false,
        };
        let free: u64 = calendar
            .iter()
            .filter_map(|d| d.capacity)
            .filter(|c| c.ends_at.timestamp_millis() > now && c.starts_at < terms.deadline)
            .map(|c| u64::from(c.free_minutes))
            .sum();
        Ok(registry_matches
            && calendar.last().is_some_and(|d| d.utc_deadline_valid)
            && free >= u64::from(terms.minutes))
    };
    tokio::time::timeout(READ_BUDGET, checks).await?
}
