use super::{payload, Fixture, BUYER, FIRST_DAY};
use auditor_interface::{AuditWindows, CaseKey};
use concordium_smart_contract_testing::{
    AccountAddress, Address, Amount, ContractInvokeError, Energy,
};
use concordium_std::{Deserial, Serial};
use marketplace::{audit_policy_message, Digest, OpenBookingAudit, Terms};
use sha2::{Digest as _, Sha256};

pub const POLICY_DOCUMENT: Digest = [0x14; 32];
pub const WINDOWS: AuditWindows = AuditWindows {
    response_ms: 86_400_000,
    first_ms: 172_800_000,
    repeat_ms: 259_200_000,
    fallback_ms: 345_600_000,
};

pub fn agreed_terms(f: &Fixture) -> Terms {
    // Encode independently so changing field order or a duration's unit breaks the test.
    let mut hash = Sha256::new()
        .chain_update(b"CSH:audit-policy:v1")
        .chain_update(POLICY_DOCUMENT);
    for ms in [
        WINDOWS.response_ms,
        WINDOWS.first_ms,
        WINDOWS.repeat_ms,
        WINDOWS.fallback_ms,
    ] {
        hash.update(ms.to_le_bytes());
    }
    let policy_hash: Digest = hash.finalize().into();
    assert_eq!(
        Sha256::digest(audit_policy_message(&POLICY_DOCUMENT, &WINDOWS)).as_slice(),
        policy_hash
    );
    Terms {
        policy_hash,
        ..f.terms(FIRST_DAY, 60)
    }
}

pub fn opening(id: Digest) -> OpenBookingAudit {
    OpenBookingAudit {
        id,
        question: [0x42; 32],
        evidence: [0x43; 32],
        policy_document: POLICY_DOCUMENT,
        windows: WINDOWS,
    }
}

pub fn open_case(
    f: &mut Fixture,
    actor: AccountAddress,
    input: &OpenBookingAudit,
) -> Result<CaseKey, ContractInvokeError> {
    f.call(actor, "openAuditCase", Amount::zero(), input)
        .map(|receipt| {
            receipt
                .parse_return_value()
                .expect("decode the audit case key")
        })
}

pub fn audit_view<T: Deserial>(f: &Fixture, name: &str, key: &impl Serial) -> T {
    f.chain
        .contract_invoke(
            BUYER,
            Address::Account(BUYER),
            Energy::from(500_000),
            payload(
                f.config.auditor_registry,
                &format!("auditor_registry.{name}"),
                Amount::zero(),
                key,
            ),
        )
        .unwrap()
        .parse_return_value()
        .unwrap()
}
