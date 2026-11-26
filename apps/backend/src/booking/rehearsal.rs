//! A manual, local rehearsal consuming two approved proposal snapshots exported from the API.
use super::{storage, Check, ReceiptTarget};
use crate::booking::{funding, terms, wasm_fixture as market};
use concordium_rust_sdk::id::types::GlobalContext;
use concordium_smart_contract_testing::Duration;
use concordium_std::{Amount, PublicKeyEd25519};
use ed25519_dalek::SigningKey;
use market::{Fixture, AUDITOR, BUYER, FALLBACK, LIST, OTHER_BUYER, SPECIALIST};
use marketplace::{
    ContractError, DeliveryRef, Digest, Overtime, RequestStatus, SetOffer, SubmitDelivery,
    SubmitWorkRequest, WorkPhase, WorkPolicy, WorkRecord,
};
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use std::{env, fs, path::Path};

#[path = "../../../../services/web3id-verifier/tests/common/confirmation.rs"]
mod confirmation;
#[path = "rehearsal/dataset.rs"]
mod dataset;
#[path = "rehearsal/dispute.rs"]
mod dispute;
#[path = "rehearsal/normal.rs"]
mod normal;
#[path = "../../../../services/web3id-verifier/tests/common/proof_fixture.rs"]
mod proof_fixture;

const ZERO: Amount = Amount::zero();
const DEPLOYMENT: &str = "local-wasm-rehearsal";
const POLICY: &str = "Review the approved reporting criteria and the supplied row-level evidence.";

fn work(f: &Fixture, id: Digest) -> WorkRecord {
    f.view::<Option<WorkRecord>>("viewWork", &id)
        .unwrap()
        .unwrap()
}

async fn store_material(
    f: &Fixture,
    id: Digest,
    proposal_id: &str,
    deployment: &str,
    content: &[u8],
) -> Digest {
    let digest: Digest = Sha256::digest(content).into();
    let encoded = hex::encode(digest);
    let object = storage::object_key(
        deployment,
        proposal_id,
        &hex::encode(work(f, id).agreement),
        &encoded,
    );
    let store = storage::rehearsal_writer().await.unwrap();
    store
        .put(&object, content.to_vec().into(), &encoded)
        .await
        .unwrap();
    assert_eq!(store.get(&object, &encoded).await.unwrap(), content);
    digest
}

async fn deliver(
    f: &mut Fixture,
    id: Digest,
    key: &SigningKey,
    proposal_id: &str,
    deployment: &str,
    content: &[u8],
) -> DeliveryRef {
    let digest = store_material(f, id, proposal_id, deployment, content).await;
    let before = work(f, id);
    let reference = DeliveryRef {
        id,
        agreement: before.agreement,
        content: digest,
    };
    f.call(
        SPECIALIST,
        "submitDelivery",
        ZERO,
        &SubmitDelivery {
            id,
            expected_agreement: before.agreement,
            previous_delivery: before.latest_delivery.map(|d| d.content),
            content: digest,
        },
    )
    .unwrap();
    let state = work(f, id);
    assert_eq!(state.phase, WorkPhase::AwaitingAccess);
    let request = f.request(id);
    let target = ReceiptTarget {
        network: f.config.network,
        market: f.address,
        id,
        buyer: BUYER,
        specialist: SPECIALIST,
        verifier: f.config.verifier,
    };
    let item = Check {
        proposal_id: proposal_id.to_owned(),
        agreement: hex::encode(state.agreement),
        digest: hex::encode(digest),
        booking_terms: request.terms_digest.to_vec(),
        salt: Sha256::digest(proposal_id.as_bytes()).to_vec(),
        client_id: format!("wallet:testnet:{BUYER}"),
        specialist_id: format!("wallet:testnet:{SPECIALIST}"),
    };
    let receipt = target
        .attest(
            &item,
            deployment,
            key,
            &request,
            &state,
            f.chain.block_time(),
        )
        .await
        .unwrap()
        .unwrap();
    f.call(BUYER, "attestAccess", ZERO, &receipt).unwrap();
    let review = work(f, id);
    assert_eq!(review.phase, WorkPhase::Review);
    assert!(review.latest_delivery.unwrap().review_ends.is_some());
    reference
}

fn fund(
    f: &mut Fixture,
    proposal: &Value,
    disputed: bool,
    now: u64,
    key: &SigningKey,
) -> (Digest, Value) {
    assert_eq!(proposal["status"], "agreed");
    let latest = proposal["versions"].as_array().unwrap().last().unwrap();
    assert_eq!(latest["clientApproved"], true);
    assert_eq!(latest["specialistApproved"], true);
    assert_eq!(proposal["clientId"], "local:client");
    assert_eq!(proposal["specialistId"], "local:specialist");
    assert_eq!(terms::qualification(proposal).unwrap(), f.qualification);
    let original = terms::agreement_digest(proposal).unwrap();
    // Local-persona sessions have no wallet keys. Keep both commitments in the receipt.
    let mut mapped = proposal.clone();
    mapped["clientId"] = json!(format!("wallet:testnet:{BUYER}"));
    mapped["specialistId"] = json!(format!("wallet:testnet:{SPECIALIST}"));
    f.chain
        .tick_block_time(Duration::from_millis(
            now.checked_sub(f.chain.block_time().timestamp_millis())
                .unwrap(),
        ))
        .unwrap();
    let mut offer = SetOffer {
        revision: 1,
        enabled: true,
        trusted_list: LIST,
    };
    let mut members = vec![AUDITOR];
    if disputed {
        f.set_auditor(OTHER_BUYER, 1, [850, 500, 1_300]);
        offer.trusted_list.revision = 2;
        offer.revision = 2;
        f.publish_list(offer.trusted_list, vec![OTHER_BUYER, AUDITOR, FALLBACK]);
        f.call(SPECIALIST, "setOffer", ZERO, &offer).unwrap();
        members.insert(0, OTHER_BUYER);
    }
    let selection = terms::Selection {
        threshold: u8::try_from(members.len()).unwrap(),
        members: members.iter().map(ToString::to_string).collect(),
        fallback: FALLBACK.to_string(),
        policy: POLICY.into(),
        windows_hours: [1, 1, 1, 1],
        buyer_compensation: "1000000".into(),
        specialist_compensation: "1000000".into(),
        delivery: None,
    };
    let panel = selection.panel(offer).unwrap();
    let pricing = terms::Pricing {
        offer,
        quote: f.quote(&panel),
        panel,
        config: f.config,
        now,
    };
    let salt: Digest = Sha256::digest(proposal["id"].as_str().unwrap().as_bytes()).into();
    let input = terms::build(&mapped, &selection, &pricing, salt).unwrap();
    let work_policy = WorkPolicy {
        delivery_key: PublicKeyEd25519(key.verifying_key().to_bytes()),
        review_ms: 3_600_000,
        max_corrections: 1,
    };
    let (digest, prepared) =
        funding::prepare_work_response(BUYER, &pricing, &selection, input, work_policy);
    let payload: SubmitWorkRequest =
        concordium_std::from_bytes(&hex::decode(prepared["parameter"].as_str().unwrap()).unwrap())
            .unwrap();
    let t = payload.funding.request.terms;
    let id = payload.funding.request.id;
    assert_eq!(latest["minutes"], t.minutes);
    assert_eq!(latest["priceMicroCcd"], t.work_price.micro_ccd());
    assert_eq!(t.agreement_hash, terms::agreement_digest(&mapped).unwrap());
    assert_ne!(t.agreement_hash, original);
    f.set_day(t.first_day, t.minutes);
    let buyer_before = f.account_balance(BUYER);
    let funded = f
        .call(
            BUYER,
            "submitWorkRequest",
            t.work_price + t.buyer_deposit,
            &payload,
        )
        .unwrap();
    assert_eq!(
        f.account_balance(BUYER),
        buyer_before - t.work_price - t.buyer_deposit - funded.transaction_fee
    );
    assert_eq!(f.request(id).terms_digest, digest);
    // Capacity changed after funding. Normal path explicitly supplies the resulting shortfall.
    let extra = if disputed { 0 } else { 15 };
    if extra > 0 {
        f.set_day(t.first_day, t.minutes.checked_sub(extra).unwrap());
    }
    let params = GlobalContext::generate_size("local hiring rehearsal".into(), 1);
    let mut proof = confirmation::verified_confirmation(f, &params, id, 23);
    if extra > 0 {
        let pending = f.request(id);
        market::assert_rejected(
            f.call(SPECIALIST, "confirmRequest", t.specialist_deposit, &proof)
                .unwrap_err(),
            ContractError::InsufficientCapacity,
        );
        assert_eq!(f.request(id), pending);
        proof.overtime = vec![Overtime {
            day: t.first_day,
            minutes: extra,
        }];
    }
    let specialist_before = f.account_balance(SPECIALIST);
    let signed = f
        .call(SPECIALIST, "confirmRequest", t.specialist_deposit, &proof)
        .unwrap();
    assert_eq!(
        f.account_balance(SPECIALIST),
        specialist_before - t.specialist_deposit - signed.transaction_fee
    );
    let confirmed = f.request(id);
    assert_eq!(confirmed.status, RequestStatus::Confirmed);
    assert_eq!(confirmed.allocations.len(), 1);
    assert_eq!(confirmed.allocations[0].ordinary_minutes, t.minutes - extra);
    assert_eq!(confirmed.allocations[0].overtime_minutes, extra);
    assert_eq!(confirmed.reserves.work, t.work_price);
    assert_eq!(confirmed.reserves.buyer, t.buyer_deposit);
    assert_eq!(confirmed.reserves.specialist, t.specialist_deposit);
    let evidence = json!({"sourceProposal":proposal["id"],"quoteRevision":latest["revision"],
        "sourceDigest":hex::encode(original),"fundedDigest":hex::encode(t.agreement_hash),
        "actors":{"local:client":BUYER.to_string(),"local:specialist":SPECIALIST.to_string()},
        "requestId":hex::encode(id),"qualificationPolicy":hex::encode(f.qualification),
        "verifiedSyntheticWeb3IdHolder":hex::encode(f.holder.0),"priceMicroCcd":t.work_price.micro_ccd(),
        "deadline":latest["deadline"],"minutes":t.minutes,"ordinaryMinutes":t.minutes-extra,"overtimeMinutes":extra,
        "buyerDepositMicroCcd":t.buyer_deposit.micro_ccd(),"specialistDepositMicroCcd":t.specialist_deposit.micro_ccd(),
        "fundingFeeMicroCcd":funded.transaction_fee.micro_ccd(),"confirmationFeeMicroCcd":signed.transaction_fee.micro_ccd(),
        "fundedTermsDigest":hex::encode(digest)});
    (id, evidence)
}

#[tokio::test]
#[ignore = "explicit local rehearsal with two API proposal snapshots, private storage and built Wasm"]
async fn replay_agreed_proposals_to_withdrawal() {
    let dir =
        env::var_os("CSH_REHEARSAL_DIR").expect("set CSH_REHEARSAL_DIR for the evidence directory");
    let dir = Path::new(&dir);
    let now = env::var("CSH_REHEARSAL_DAY")
        .unwrap()
        .parse::<chrono::NaiveDate>()
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp_millis() as u64;
    let key = SigningKey::from_bytes(&[0xb7; 32]);
    assert!(
        storage::configured()
            .await
            .unwrap()
            .check_access(true)
            .await
            .is_err(),
        "signer must lack private object write access"
    );
    storage::rehearsal_writer()
        .await
        .unwrap()
        .check_access(true)
        .await
        .unwrap();
    storage::configured()
        .await
        .unwrap()
        .check_access(false)
        .await
        .unwrap();
    for branch in ["normal", "dispute"] {
        let original: Value = serde_json::from_slice(
            &fs::read(dir.join("agents").join(format!("{branch}-proposal.json"))).unwrap(),
        )
        .unwrap();
        let proposal = original["id"].as_str().unwrap();
        let criteria = original["versions"].as_array().unwrap().last().unwrap()["criteria"]
            .as_str()
            .unwrap();
        let mut f = Fixture::new();
        let (id, booking) = fund(&mut f, &original, branch == "dispute", now, &key);
        let dst = dir.join(branch);
        fs::create_dir_all(&dst).unwrap();
        let outcome = if branch == "normal" {
            normal::run(&mut f, id, &key, proposal, &dst).await
        } else {
            dispute::run(&mut f, id, criteria, &key, proposal).await
        };
        let receipt = json!({"scenario":branch,"environment":"local-wasm-native-storage","booking":booking,"outcome":outcome});
        fs::write(
            dst.join("chain-receipt.json"),
            serde_json::to_vec_pretty(&receipt).unwrap(),
        )
        .unwrap();
    }
}
