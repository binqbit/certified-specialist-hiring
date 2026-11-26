//! Live marketplace and audit reads pinned to one finalized block and deployment.
use super::{bad, chain, terms, unavailable, ApiResult};
use concordium_rust_sdk::{
    base::hashes::BlockHash,
    contract_client::{ContractClient, ViewError},
};
use marketplace::SetOffer;
use serde_json::Value;

pub(super) struct Snapshot {
    pub(super) market: ContractClient<()>,
    pub(super) block: BlockHash,
    pub(super) now: u64,
    pub(super) config: marketplace::Config,
    pub(super) key: String,
    pub(super) module: concordium_std::ModuleReference,
}
impl Snapshot {
    pub(super) async fn finalized() -> anyhow::Result<Self> {
        let (deployment, chain) = chain::configured().await?;
        let (market, block, now, config) = chain.finalized_market().await?;
        let key = deployment.key();
        Ok(Snapshot {
            market,
            block,
            now,
            config,
            key,
            module: deployment.module,
        })
    }
    pub(super) async fn supports_work(&mut self) -> anyhow::Result<bool> {
        let info = self
            .market
            .client
            .get_instance_info(self.market.address, self.block)
            .await?
            .response;
        Ok(info.entrypoints().iter().any(|entry| {
            entry.as_receive_name().get_chain_name() == "marketplace.submitWorkRequest"
        }))
    }
    pub(super) async fn confirmed_work(&mut self, id: [u8; 32]) -> anyhow::Result<bool> {
        if !self.supports_work().await? {
            return Ok(false);
        }
        let record = self
            .market
            .view::<_, Option<marketplace::WorkRecord>, ViewError>("viewWork", &id, self.block)
            .await?;
        Ok(record.is_some())
    }
    pub(super) async fn audit(&self) -> anyhow::Result<ContractClient<()>> {
        let mut client = self.market.client.clone();
        let info = client
            .get_instance_info(self.config.auditor_registry, self.block)
            .await?
            .response;
        if info.source_module() != self.config.auditor_registry_module
            || info.name().as_contract_name().contract_name() != "auditor_registry"
        {
            anyhow::bail!("unexpected audit module");
        }
        Ok(ContractClient::new(
            client,
            self.config.auditor_registry,
            info.name().clone(),
        ))
    }
    pub(super) async fn offer(&mut self, p: &Value) -> ApiResult<SetOffer> {
        let specialist = terms::account(p["specialistId"].as_str().unwrap_or_default())?;
        self.market.view::<_,Option<SetOffer>,ViewError>("viewOffer",&specialist,self.block).await.map_err(unavailable)?
            .filter(|o|o.enabled).ok_or_else(||bad("The specialist must enable their on-chain offer and trusted auditor list before booking."))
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
            key.consumer == self.market.address,
            "case consumer mismatch"
        );
        let mut audit = self.audit().await?;
        let case = audit
            .view::<_, Option<auditor_interface::AuditCase>, ViewError>("viewCase", key, self.block)
            .await?
            .context("missing governed audit case")?;
        let replacement = audit
            .view::<_, auditor_interface::ReplacementState, ViewError>(
                "viewReplacement",
                key,
                self.block,
            )
            .await?;
        Ok((case, replacement))
    }
}

pub(crate) async fn check_deployment() -> anyhow::Result<(bool, [u8; 32])> {
    let mut snapshot = Snapshot::finalized().await?;
    snapshot.audit().await?;
    Ok((snapshot.supports_work().await?, snapshot.config.verifier.0))
}
