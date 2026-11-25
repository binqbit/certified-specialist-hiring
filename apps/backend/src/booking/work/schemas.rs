//! Parameters for the wallet operations exposed in the private work and audit workspace.
use base64::{engine::general_purpose::STANDARD, Engine};
use concordium_std::{schema::SchemaType, to_bytes};
use serde_json::{json, Value};
fn schema<T: SchemaType>() -> String {
    STANDARD.encode(to_bytes(&T::get_type()))
}
pub(crate) fn parameters() -> Value {
    use auditor_interface::*;
    use marketplace::*;
    json!({
        "submitDelivery": schema::<SubmitDelivery>(),
        "attestAccess": schema::<AccessReceipt>(),
        "acceptDelivery": schema::<DeliveryRef>(),
        "requestCorrection": schema::<RequestCorrection>(),
        "proposeChange": schema::<ChangeInvoice>(),
        "approveChange": schema::<InvoiceRef>(),
        "withdrawChange": schema::<InvoiceRef>(),
        "openWorkDispute": schema::<OpenWorkDispute>(),
        "applyVerdict": schema::<[u8;32]>(),
        "agreeWorkSettlement": schema::<WorkSettlement>(),
        "applySettlement": schema::<WorkSettlement>(),
        "withdraw": schema::<[u8;32]>(),
        "proposeDirectSettlement": schema::<DirectSettlement>(),
        "withdrawDirectSettlement": schema::<SettlementRef>(),
        "acceptDirectSettlement": schema::<SettlementRef>(),
        "respondCase": schema::<CaseCommitment>(),
        "submitReview": schema::<SubmitReview>(),
        "submitFallback": schema::<SubmitFallback>(),
        "withdrawSettlement": schema::<CaseKey>(),
        "agreeReplacement": schema::<ReplacementConsent>(),
        "withdrawReplacement": schema::<ReplacementRef>()
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn wallet_work_actions_pin_the_contract_parameter_schemas() {
        let pinned: serde_json::Value =
            serde_json::from_str(include_str!("../../../../web/src/work/schemas.json")).unwrap();
        assert_eq!(pinned, super::parameters());
    }

    #[test]
    fn wallet_work_commitments_match_rust_contract_serialization() {
        use auditor_interface::CaseKey;
        use concordium_std::{to_bytes, AccountAddress, Amount, ContractAddress, Timestamp};
        use marketplace::{
            financial_question_message, invoice_message, settlement_message, ChangeInvoice,
            DirectSettlement, DisputeGround, OpenWorkDispute, Overtime, WorkSettlement,
        };
        use sha2::{Digest, Sha256};

        let pinned: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../tests/fixtures/wallet/work-commitments.json"
        ))
        .unwrap();
        let market = ContractAddress::new(123, 0);
        let network = [0xab; 32];
        let id = [0x11; 32];
        let agreement = [0x22; 32];
        let claimant = AccountAddress([2; 32]).get_alias(0).unwrap();
        let units = Amount::from_micro_ccd;
        let settlement = WorkSettlement {
            id,
            agreement,
            case: CaseKey {
                consumer: market,
                id: [0x33; 32],
            },
            specialist_work: units(2500000),
            buyer_compensation_paid: units(250000),
            specialist_compensation_paid: units(0),
        };
        let question = OpenWorkDispute {
            id,
            agreement,
            delivery: None,
            ground: DisputeGround::Performance,
            clause: [0x44; 32],
            evidence: [0x45; 32],
            compensation: units(2000000),
        };
        let invoice = ChangeInvoice {
            id,
            agreement,
            expected_sequence: 0,
            document: [0x66; 32],
            remaining_minutes: 45,
            added_minutes: 15,
            surcharge: units(9007199254740993),
            first_day: 21915,
            last_day: 21916,
            deadline: Timestamp::from_timestamp_millis(1893628799999),
            overtime: vec![Overtime {
                day: 21916,
                minutes: 15,
            }],
        };
        let direct = DirectSettlement {
            id,
            agreement,
            expected_sequence: 0,
            specialist_work: settlement.specialist_work,
            buyer_compensation_paid: settlement.buyer_compensation_paid,
            specialist_compensation_paid: units(0),
        };
        let mut direct_message = b"CSH:direct-settlement:v1".to_vec();
        direct_message.extend(to_bytes(&(network, market, claimant, direct)));
        for (key, message) in [
            (
                "settlement",
                settlement_message(&network, market, &settlement),
            ),
            (
                "question",
                financial_question_message(&network, market, claimant, &question),
            ),
            ("invoice", invoice_message(&network, market, &invoice)),
            ("direct", direct_message),
        ] {
            assert_eq!(pinned[key], hex::encode(Sha256::digest(message)), "{key}");
        }
    }
}
