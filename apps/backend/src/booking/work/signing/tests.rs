use super::*;
use crate::booking::wasm_fixture::{
    audit::WINDOWS, Fixture, BUYER, FIRST_DAY, INITIAL_PAYMENT, SPECIALIST,
};
use marketplace::{
    ClaimKey, SubmitAuditableRequest, SubmitDelivery, SubmitWorkRequest, WorkPolicy,
};
use sha2::{Digest as _, Sha256};

/// Run with a disposable private S3 bucket and the compiled marketplace/audit Wasm modules.
#[tokio::test]
#[ignore = "requires configured S3-compatible storage and built Wasm modules"]
async fn downloadable_object_starts_review_and_enables_withdrawal() {
    let store = storage::configured().await.unwrap();
    store.check_access(true).await.unwrap();
    store.check_access(false).await.unwrap();
    store.check_access(true).await.unwrap(); // conditional creation against an existing marker
    let mut f = Fixture::new();
    let key = SigningKey::from_bytes(&[0xb7; 32]);
    let policy = WorkPolicy {
        delivery_key: concordium_std::PublicKeyEd25519(key.verifying_key().to_bytes()),
        review_ms: 60_000,
        max_corrections: 1,
    };
    let document = [0xbf; 32];
    let terms = marketplace::Terms {
        policy_hash: Sha256::digest(marketplace::work_policy_message(
            &document, &WINDOWS, &policy,
        ))
        .into(),
        ..f.terms(FIRST_DAY, 60)
    };
    let request = f.request_params(BUYER, 17, terms);
    let id = request.id;
    f.set_day(FIRST_DAY, 60);
    f.call(
        BUYER,
        "submitWorkRequest",
        INITIAL_PAYMENT,
        &SubmitWorkRequest {
            funding: SubmitAuditableRequest {
                request,
                policy_document: document,
                windows: WINDOWS,
            },
            work_policy: policy,
        },
    )
    .unwrap();
    f.confirm(&f.confirm_params(id, 3));
    let request = f.request(id);
    let content = b"private deliverable for buyer";
    let digest = Sha256::digest(content).into();
    let agreement = f
        .view::<Option<WorkRecord>>("viewWork", &id)
        .unwrap()
        .unwrap()
        .agreement;
    let delivery = DeliveryRef {
        id,
        agreement,
        content: digest,
    };
    f.call(
        SPECIALIST,
        "submitDelivery",
        Amount::zero(),
        &SubmitDelivery {
            id,
            expected_agreement: agreement,
            previous_delivery: None,
            content: digest,
        },
    )
    .unwrap();
    let work = f
        .view::<Option<WorkRecord>>("viewWork", &id)
        .unwrap()
        .unwrap();
    let mut target = ReceiptTarget {
        network: f.config.network,
        market: f.address,
        id,
        buyer: BUYER,
        specialist: SPECIALIST,
        verifier: f.config.verifier,
    };
    let mut item = Check {
        proposal_id: format!("s3-wasm-{}", rand::random::<u64>()),
        agreement: hex::encode(agreement),
        digest: hex::encode(digest),
        booking_terms: request.terms_digest.to_vec(),
        salt: vec![17; 32],
        client_id: BUYER.to_string(),
        specialist_id: SPECIALIST.to_string(),
    };
    let at = f.chain.block_time();
    let store = storage::configured().await.unwrap();
    let object = storage::object_key(
        "local-test",
        &item.proposal_id,
        &item.agreement,
        &item.digest,
    );
    assert!(target
        .attest(&item, "local-test", &key, &request, &work, at)
        .await
        .is_err());
    store
        .put(&object, content.as_slice().into(), &item.digest)
        .await
        .unwrap();
    store
        .put(&object, content.as_slice().into(), &item.digest)
        .await
        .unwrap();
    assert_eq!(store.get(&object, &item.digest).await.unwrap(), content);
    assert!(store.get(&object, &hex::encode([1; 32])).await.is_err());
    target.buyer = SPECIALIST;
    assert!(target
        .attest(&item, "local-test", &key, &request, &work, at)
        .await
        .is_err());
    target.buyer = BUYER;
    item.agreement = hex::encode([0xdd; 32]);
    assert!(target
        .attest(&item, "local-test", &key, &request, &work, at)
        .await
        .unwrap()
        .is_none());
    item.agreement = hex::encode(agreement);
    let receipt = target
        .attest(&item, "local-test", &key, &request, &work, at)
        .await
        .unwrap()
        .unwrap();
    f.call(BUYER, "attestAccess", Amount::zero(), &receipt)
        .unwrap();
    assert!(f
        .call(BUYER, "attestAccess", Amount::zero(), &receipt)
        .is_err());
    assert_eq!(
        f.view::<Option<WorkRecord>>("viewWork", &id)
            .unwrap()
            .unwrap()
            .phase,
        WorkPhase::Review
    );
    f.call(BUYER, "acceptDelivery", Amount::zero(), &delivery)
        .unwrap();
    let claim = ClaimKey {
        id,
        account: SPECIALIST,
    };
    let credited: marketplace::ClaimBalance = f.view("viewClaimBalance", &claim).unwrap();
    assert_eq!(
        credited.credited,
        terms
            .work_price
            .checked_add(terms.specialist_deposit)
            .unwrap()
    );
    assert_eq!(credited.withdrawn, Amount::zero());
    f.call(SPECIALIST, "withdraw", Amount::zero(), &id).unwrap();
    let paid: marketplace::ClaimBalance = f.view("viewClaimBalance", &claim).unwrap();
    assert_eq!(paid.credited, paid.withdrawn);
    assert!(f.call(SPECIALIST, "withdraw", Amount::zero(), &id).is_err());
}
