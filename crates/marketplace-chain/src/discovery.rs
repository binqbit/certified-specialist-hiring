use std::sync::LazyLock;

use concordium_std::{AccountAddress, ContractAddress, ModuleReference};
use marketplace::{Digest, QualificationPolicy};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const RECOMMENDATIONS: &str = include_str!("../catalog/recommendations.json");

#[derive(Deserialize)]
struct Catalogue {
    specialties: Vec<Specialty>,
}

#[derive(Deserialize)]
struct Specialty {
    id: String,
    recommendations: Vec<Programme>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Programme {
    pub programme_id: String,
    pub title: String,
    pub issuer: String,
    pub source_url: String,
    pub rationale: String,
    #[serde(skip_serializing)]
    policy_pins: Vec<PolicyPin>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PolicyPin {
    genesis_hash: String,
    policy_id: String,
}

impl Catalogue {
    fn recommended_for(&self, genesis: &str, id: &str) -> Vec<&str> {
        self.specialties
            .iter()
            .filter(|specialty| {
                specialty
                    .recommendations
                    .iter()
                    .flat_map(|program| &program.policy_pins)
                    .any(|pin| pin.genesis_hash == genesis && pin.policy_id == id)
            })
            .map(|specialty| specialty.id.as_str())
            .collect()
    }
}

static CATALOGUE: LazyLock<Catalogue> = LazyLock::new(|| {
    serde_json::from_str(RECOMMENDATIONS).expect("invalid bundled recommendations")
});

pub fn programmes() -> impl Iterator<Item = &'static Programme> {
    CATALOGUE
        .specialties
        .iter()
        .flat_map(|specialty| specialty.recommendations.iter())
}

pub enum Listing {
    Web3Id {
        id: Digest,
        policy: Box<QualificationPolicy>,
        registry_evidence: RegistryEvidence,
    },
    External {
        title: String,
        issuer: String,
        verification_url: String,
    },
}

/// Program-level evidence at the portfolio's finalized block. Holder proof is separate.
#[derive(Debug, Serialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RegistryEvidence {
    Matched {
        issuer_metadata_url: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        issuer_metadata_hash: Option<String>,
        schema_url: String,
        schema_hash: String,
    },
    Mismatch,
    Unknown,
}

pub struct Portfolio {
    pub marketplace: ContractAddress,
    pub marketplace_module: ModuleReference,
    pub block: Digest,
    pub genesis: Digest,
    pub revision: Option<u64>,
    pub claims: Vec<Listing>,
}

impl Portfolio {
    pub fn evidence(&self, owner: AccountAddress) -> Value {
        let genesis = hex::encode(self.genesis);
        let claims:Vec<_> = self.claims.iter().map(|claim| match claim {
            Listing::Web3Id { id, policy, registry_evidence } => {
                let id = hex::encode(id);
                let recommended_for = if matches!(registry_evidence, RegistryEvidence::Matched { .. }) {
                    CATALOGUE.recommended_for(&genesis, &id)
                } else {
                    Vec::new()
                };
                json!({
                    "kind":"web3Id", "holderEvidence":"presentationRequired", "policyId":id,
                    "credentialType":policy.credential_type, "qualificationCode":policy.qualification_code,
                    "registry":{"index":policy.registry.index.to_string(),"subindex":policy.registry.subindex.to_string()},
                    "registryModule":policy.registry_module.to_string(), "issuerKey":hex::encode(policy.issuer_key.0),
                    "schemaHash":hex::encode(policy.schema_hash), "registryEvidence":registry_evidence,
                    "recommendedFor":recommended_for,
                })
            }
            Listing::External { title, issuer, verification_url } => json!({
                "kind":"external", "holderEvidence":"independentIssuerCheckRequired", "declaredTitle":title,
                "declaredIssuer":issuer, "verificationUrl":verification_url, "recommendedFor":[],
            })
        }).collect();
        json!({"account":owner.to_string(),"claimSource":"specialistAccount","genesisHash":genesis,
            "marketplace":{"index":self.marketplace.index.to_string(),"subindex":self.marketplace.subindex.to_string()},
            "marketplaceModule":self.marketplace_module.to_string(), "finalizedBlock":hex::encode(self.block),"profileRevision":self.revision.map(|r|r.to_string()),"claims":claims})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_or_unavailable_registry_checks_return_no_metadata_links() {
        assert_eq!(
            serde_json::to_value(RegistryEvidence::Mismatch).unwrap(),
            json!({"state":"mismatch"})
        );
        assert_eq!(
            serde_json::to_value(RegistryEvidence::Unknown).unwrap(),
            json!({"state":"unknown"})
        );
    }

    #[test]
    fn advisory_matches_the_exact_network_and_policy() {
        let catalogue: Catalogue = serde_json::from_value(json!({"specialties":[{"id":"cloud",
            "recommendations":[{"programmeId":"DEMO","title":"Demo","issuer":"Example","sourceUrl":"https://example.org","rationale":"Introductory","policyPins":[{"genesisHash":"chain","policyId":"award"}]}]}]}))
        .unwrap();
        assert_eq!(catalogue.recommended_for("chain", "award"), ["cloud"]);
        assert!(catalogue.recommended_for("other", "award").is_empty());
        assert!(catalogue.recommended_for("chain", "similar").is_empty());
        assert!(!CATALOGUE.specialties.is_empty());
    }
}
