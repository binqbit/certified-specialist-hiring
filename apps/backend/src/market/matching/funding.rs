//! Finalized contract checks immediately before a wallet booking.
use super::{live::Finalized, READ_BUDGET};
use concordium_std::AccountAddress;
use marketplace_chain::{
    chain::{Chain, FinalizedMarket},
    discovery::RegistryEvidence,
};

pub(crate) async fn calendar_at(
    head: &FinalizedMarket,
    specialist: AccountAddress,
    first: u32,
    last: u32,
) -> anyhow::Result<Vec<marketplace::BookingDay>> {
    tokio::time::timeout(
        READ_BUDGET,
        Finalized::at(head)?.range(specialist, first, last),
    )
    .await?
}

/// Recheck both external eligibility inputs against the precise block used to
/// prepare the wallet call. An unreadable registry must remain distinct from a mismatch.
pub(crate) async fn funding_feasible(
    head: &FinalizedMarket,
    terms: &marketplace::Terms,
) -> anyhow::Result<bool> {
    let checks = async {
        let mut registry = head.market.clone();
        let calendar = Finalized::at(head)?;
        let (programme, calendar) = tokio::try_join!(
            Chain::programme_at(&mut registry, head.block, terms.qualification),
            calendar.range(terms.specialist, terms.first_day, terms.last_day)
        )?;
        let registry_matches = match programme.map(|(_, evidence)| evidence) {
            Some(RegistryEvidence::Unknown) => anyhow::bail!("registry evidence unavailable"),
            Some(RegistryEvidence::Matched { .. }) => true,
            _ => false,
        };
        let free: u64 = calendar
            .iter()
            .filter_map(|d| d.capacity)
            .filter(|c| c.ends_at.timestamp_millis() > head.time_ms && c.starts_at < terms.deadline)
            .map(|c| u64::from(c.free_minutes))
            .sum();
        Ok(registry_matches
            && calendar.last().is_some_and(|d| d.utc_deadline_valid)
            && free >= u64::from(terms.minutes))
    };
    tokio::time::timeout(READ_BUDGET, checks).await?
}
