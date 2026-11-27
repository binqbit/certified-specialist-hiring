//! Live marketplace and audit reads pinned to one finalized block and deployment.
use super::{bad, chain, unavailable, ApiResult};
use concordium_rust_sdk::contract_client::{ContractClient, ViewError};
use concordium_std::AccountAddress;
use marketplace::SetOffer;
use marketplace_chain::chain::FinalizedMarket;

pub(super) struct Snapshot {
    pub(super) head: FinalizedMarket,
    pub(super) key: String,
    pub(super) module: concordium_std::ModuleReference,
}
impl Snapshot {
    pub(super) async fn finalized() -> anyhow::Result<Self> {
        let (deployment, chain) = chain::configured().await?;
        Ok(Self {
            head: chain.finalized_market().await?,
            key: deployment.key(),
            module: deployment.module,
        })
    }
    pub(super) async fn has_work_record(&mut self, id: [u8; 32]) -> anyhow::Result<bool> {
        if !self.head.supports_work {
            return Ok(false);
        }
        let record = self
            .head
            .market
            .view::<_, Option<marketplace::WorkRecord>, ViewError>("viewWork", &id, self.head.block)
            .await?;
        Ok(record.is_some())
    }
    pub(super) async fn audit(&self) -> anyhow::Result<ContractClient<()>> {
        let mut client = self.head.market.client.clone();
        let info = client
            .get_instance_info(self.head.config.auditor_registry, self.head.block)
            .await?
            .response;
        if info.source_module() != self.head.config.auditor_registry_module
            || info.name().as_contract_name().contract_name() != "auditor_registry"
        {
            anyhow::bail!("unexpected audit module");
        }
        Ok(ContractClient::new(
            client,
            self.head.config.auditor_registry,
            info.name().clone(),
        ))
    }
    pub(super) async fn enabled_offer(
        &mut self,
        specialist: AccountAddress,
    ) -> ApiResult<SetOffer> {
        self.head.market
            .view::<_, Option<SetOffer>, ViewError>("viewOffer", &specialist, self.head.block)
            .await
            .map_err(unavailable)?
            .filter(|offer| offer.enabled)
            .ok_or_else(|| bad("The specialist must enable their on-chain offer and trusted auditor list before booking."))
    }
    pub(super) async fn audit_case(
        &self,
        key: &auditor_interface::CaseKey,
    ) -> anyhow::Result<(
        auditor_interface::AuditCase,
        auditor_interface::ReplacementState,
    )> {
        use anyhow::Context;
        anyhow::ensure!(
            key.consumer == self.head.market.address,
            "case consumer mismatch"
        );
        let mut audit = self.audit().await?;
        let case = audit
            .view::<_, Option<auditor_interface::AuditCase>, ViewError>(
                "viewCase",
                key,
                self.head.block,
            )
            .await?
            .context("missing governed audit case")?;
        let replacement = audit
            .view::<_, auditor_interface::ReplacementState, ViewError>(
                "viewReplacement",
                key,
                self.head.block,
            )
            .await?;
        Ok((case, replacement))
    }
}

pub(crate) async fn check_deployment() -> anyhow::Result<(bool, [u8; 32])> {
    let snapshot = Snapshot::finalized().await?;
    snapshot.audit().await?;
    Ok((snapshot.head.supports_work, snapshot.head.config.verifier.0))
}
