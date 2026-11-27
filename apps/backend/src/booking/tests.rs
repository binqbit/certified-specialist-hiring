use super::funding::{encode_funding, prepare_work_response};
use super::*;
use crate::booking::wasm_fixture::{Fixture, AUDITOR, BUYER, FALLBACK, FIRST_DAY, SPECIALIST};
use auditor_interface::{AuditorQuote, PanelQuote};
use concordium_rust_sdk::constants::TESTNET_GENESIS_BLOCK_HASH;
use marketplace::{RequestStatus, SetOffer, SubmitAuditableRequest};

#[test]
#[ignore = "requires built marketplace and audit Wasm modules"]
fn agreed_workspace_quote_funds_the_real_contract_once() {
    let mut fixture = Fixture::new();
    let offer = SetOffer {
        revision: 1,
        enabled: true,
        trusted_list: wasm_fixture::LIST,
    };
    let now = fixture.chain.block_time().timestamp_millis();
    let deadline = chrono::DateTime::from_timestamp_millis(now as i64)
        .unwrap()
        .date_naive()
        .to_string();
    let proposal = json!({"id":"workspace-proposal","clientId":format!("wallet:testnet:{BUYER}"),
        "specialistId":format!("wallet:testnet:{SPECIALIST}"),"briefId":"brief","briefRevision":1,"offerId":"offer","offerRevision":3,
        "requiredQualification":{"policyId":hex::encode(fixture.qualification),"title":"Data QA","issuer":"Local issuer","url":"https://example.test/data"},
        "versions":[{"revision":2,"scope":"Inspect the CSV.","criteria":"Report duplicated rows.","priceMicroCcd":320_000,"minutes":60,"deadline":deadline}]});
    let selection = terms::Selection {
        delivery: None,
        members: vec![AUDITOR.to_string()],
        threshold: 1,
        fallback: FALLBACK.to_string(),
        policy: "A reviewer checks the duplicated rows.".into(),
        windows_hours: [1, 2, 3, 4],
        buyer_compensation: "10000".into(),
        specialist_compensation: "750".into(),
    };
    let panel = selection.panel(offer).unwrap();
    let pricing = terms::Pricing {
        offer,
        panel: panel.clone(),
        quote: fixture.quote(&panel),
        config: fixture.config,
        now,
    };
    let input = terms::build(&proposal, &selection, &pricing, [27; 32]).unwrap();
    let (digest, prepared) = encode_funding(BUYER, &pricing, &selection, &input, &input);
    let input: SubmitAuditableRequest =
        concordium_std::from_bytes(&hex::decode(prepared["parameter"].as_str().unwrap()).unwrap())
            .unwrap();
    assert_eq!(prepared["review"]["termsDigest"], hex::encode(digest));
    let id = input.request.id;
    assert_eq!(id, terms::request_id(BUYER, [27; 32]));
    let mut changed = proposal.clone();
    changed["versions"][0]["criteria"] = json!("Count missing IDs.");
    assert_ne!(
        terms::agreement_digest(&proposal).unwrap(),
        terms::agreement_digest(&changed).unwrap()
    );
    assert!(terms::account("local:client").is_err());
    fixture.set_day(FIRST_DAY, 120);
    let terms = input.request.terms;
    let payment = terms.work_price.checked_add(terms.buyer_deposit).unwrap();
    fixture
        .call(BUYER, "submitAuditableRequest", payment, &input)
        .unwrap();
    let pending = fixture.request(id);
    assert_eq!(pending.status, RequestStatus::Pending);
    assert_eq!(
        pending.terms_digest,
        terms::hash(b"CSH:terms:v3", &(BUYER, &terms))
    );
    assert_eq!(
        pending.terms.agreement_hash,
        terms::agreement_digest(&proposal).unwrap()
    );
    assert_eq!(pending.reserves.buyer, Amount::from_micro_ccd(12300));
    assert_eq!(terms.specialist_deposit, Amount::from_micro_ccd(3050));
    assert!(fixture
        .call(BUYER, "submitAuditableRequest", payment, &input)
        .is_err());
    assert_eq!(fixture.balance(), payment);
    let confirmation = fixture.confirm_params(id, 4);
    fixture
        .call(
            SPECIALIST,
            "confirmRequest",
            terms.specialist_deposit,
            &confirmation,
        )
        .unwrap();
    assert_eq!(fixture.request(id).status, RequestStatus::Confirmed);
    assert_eq!(fixture.day(FIRST_DAY).reserved_minutes, 60);
    let input = terms::build(&proposal, &selection, &pricing, [29; 32]).unwrap();
    let policy = marketplace::WorkPolicy {
        delivery_key: concordium_std::PublicKeyEd25519([57; 32]),
        review_ms: 72 * 3_600_000,
        max_corrections: 1,
    };
    let (_, prepared) = prepare_work_response(BUYER, &pricing, &selection, input, policy);
    let work: marketplace::SubmitWorkRequest =
        concordium_std::from_bytes(&hex::decode(prepared["parameter"].as_str().unwrap()).unwrap())
            .unwrap();
    let id = work.funding.request.id;
    fixture
        .call(BUYER, "submitWorkRequest", payment, &work)
        .unwrap();
    let record = fixture
        .view::<Option<marketplace::WorkRecord>>("viewWork", &id)
        .unwrap()
        .unwrap();
    assert_eq!(record.policy, policy);
    assert_eq!(record.phase, marketplace::WorkPhase::AwaitingConfirmation);
    let confirmation = fixture.confirm_params(id, 6);
    fixture
        .call(
            SPECIALIST,
            "confirmRequest",
            terms.specialist_deposit,
            &confirmation,
        )
        .unwrap();
    assert_eq!(
        fixture
            .view::<Option<marketplace::WorkRecord>>("viewWork", &id)
            .unwrap()
            .unwrap()
            .phase,
        marketplace::WorkPhase::Working
    );
}

/// The deployment and dates are synthetic and stable across contract builds. The quote uses two
/// reviewers, a distinct fallback, wide u64 identifiers and asymmetric microCCD fees.
#[test]
fn wallet_funding_vector_matches_the_preparation_endpoint() {
    use auditor_interface::{FeeSchedule, ListKey, ListRef};
    use concordium_std::{AccountAddress, ContractAddress, PublicKeyEd25519};
    let canonical = |byte| AccountAddress([byte; 32]).get_alias_unchecked(0);
    let audit_member = |byte: u8| AuditorQuote {
        account: canonical(byte),
        revision: 9_007_199_254_741_003 + u64::from(byte),
        fees: FeeSchedule {
            first_round: Amount::from_micro_ccd(u64::from(byte) * 100 + 1),
            repeat_round: Amount::from_micro_ccd(u64::from(byte) * 100 + 2),
            fallback: Amount::from_micro_ccd(u64::from(byte) * 100 + 3),
        },
        terms_hash: [byte; 32],
    };
    let offer = SetOffer {
        revision: 13,
        enabled: true,
        trusted_list: ListRef {
            key: ListKey {
                publisher: canonical(6),
                id: 9_007_199_254_740_999,
            },
            revision: 3,
        },
    };
    let members = vec![audit_member(7), audit_member(8)];
    let fallback = audit_member(9);
    let selection = terms::Selection {
        delivery: None,
        members: members.iter().map(|a| a.account.to_string()).collect(),
        threshold: 2,
        fallback: fallback.account.to_string(),
        policy: "Review the agreed CSV — report any missing IDs.\nReturn signed findings."
            .to_string(),
        windows_hours: [5, 24, 48, 72],
        buyer_compensation: "45000".into(),
        specialist_compensation: "9275".into(),
    };
    let pricing = terms::Pricing {
        offer,
        panel: selection.panel(offer).unwrap(),
        quote: PanelQuote {
            list: offer.trusted_list,
            members,
            threshold: 2,
            fallback,
            first_round_fee: Amount::from_micro_ccd(1502),
            repeat_round_fee: Amount::from_micro_ccd(1504),
            arbitration_budget: Amount::from_micro_ccd(3909),
        },
        config: marketplace::Config {
            network: TESTNET_GENESIS_BLOCK_HASH,
            verifier: PublicKeyEd25519([42; 32]),
            auditor_registry: ContractAddress::new(9_007_199_254_740_999, 53),
            auditor_registry_module: [17; 32].into(),
        },
        now: 1_808_956_800_000, // 2027-04-29T00:00Z
    };
    let proposal = json!({
        "id":"funding-vector", "clientId":format!("wallet:testnet:{BUYER}"),
        "specialistId":format!("wallet:testnet:{SPECIALIST}"),
        "briefId":"april-brief","briefRevision":2,"offerId":"import-review","offerRevision":8,
        "requiredQualification":{"title":"Data QA","issuer":"Test issuer","url":"https://example.invalid/qa","policyId":hex::encode([91;32])},
        "versions":[{"revision":4,"scope":"Read the dataset.","criteria":"Find missing IDs.","priceMicroCcd":9_007_199_254_735_100u64,
            "minutes":195,"deadline":"2027-05-10"}],
    });
    // Existing wire records remain readable, but neither a legacy module nor
    // a missing work agreement is sufficient to start a paid booking.
    assert!(selection.work_policy(false, &pricing.config).is_err());
    assert!(selection.work_policy(true, &pricing.config).is_err());
    let input = terms::build(&proposal, &selection, &pricing, [88; 32]).unwrap();
    let (_, prepared) = encode_funding(BUYER, &pricing, &selection, &input, &input);
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/wallet/funding-review.json"
    ))
    .unwrap();
    assert_eq!(
        prepared, fixture,
        "Rust endpoint and wallet funding vector diverged"
    );
    let policy = marketplace::WorkPolicy {
        delivery_key: PublicKeyEd25519([0x39; 32]),
        review_ms: 72 * 3_600_000,
        max_corrections: 2,
    };
    let (_, work_prepared) = prepare_work_response(BUYER, &pricing, &selection, input, policy);
    let expected: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/wallet/work-funding-review.json"
    ))
    .unwrap();
    assert_eq!(
        work_prepared, expected,
        "work funding ABI and independent wallet vector diverged"
    );
}
