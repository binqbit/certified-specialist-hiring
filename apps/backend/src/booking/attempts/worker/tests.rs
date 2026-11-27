use super::*;

#[test]
fn matches_the_original_signed_update_including_alias_amount_and_bytes() {
    use concordium_std::{OwnedParameter, OwnedReceiveName};
    let owner = AccountAddress([7; 32]);
    let method = "marketplace.submitAuditableRequest";
    assert!(
        target(method).is_err(),
        "new booking-only funding must be refused"
    );
    let parameter = vec![4; 32];
    let mut call = UpdateContractPayload {
        amount: Amount::from_micro_ccd(1200),
        address: ContractAddress::new(4, 2),
        receive_name: OwnedReceiveName::new(method.to_owned()).unwrap(),
        message: OwnedParameter::try_from(parameter.clone()).unwrap(),
    };
    let attempt = Pending {
        id: "id".into(),
        actor: format!("wallet:testnet:{}", owner.get_alias_unchecked(0)),
        target_index: "4".into(),
        target_subindex: "2".into(),
        target_module: "module".into(),
        method: method.into(),
        amount: "1200".into(),
        parameter_digest: Sha256::digest(parameter).to_vec(),
        after_height: 100,
        tx_hash: "hash".into(),
    };
    use concordium_rust_sdk::base::{
        common::types::{CredentialIndex, KeyIndex, KeyPair},
        transactions::send,
    };
    use std::collections::BTreeMap;
    let signer = BTreeMap::from([(
        CredentialIndex { index: 0 },
        BTreeMap::from([(KeyIndex(0), KeyPair::generate(&mut rand::thread_rng()))]),
    )]);
    let signed = send::update_contract(
        &signer,
        owner,
        1.into(),
        1000.into(),
        call.clone(),
        10000.into(),
    );
    let (sender, submitted) = signed_call(BlockItem::AccountTransaction(signed))
        .unwrap()
        .unwrap();
    assert!(attempt.matches(sender, &submitted));
    assert!(!attempt.matches(AccountAddress([8; 32]), &call));
    call.amount = Amount::from_micro_ccd(1201);
    assert!(!attempt.matches(owner, &call));
    call.amount = Amount::from_micro_ccd(1200);
    call.address = ContractAddress::new(4, 3);
    assert!(!attempt.matches(owner, &call));
    call.address = ContractAddress::new(4, 2);
    call.receive_name = OwnedReceiveName::new("marketplace.withdrawRequest".into()).unwrap();
    assert!(!attempt.matches(owner, &call));
    call.receive_name = OwnedReceiveName::new("marketplace.confirmRequest".into()).unwrap();
    call.message = OwnedParameter::try_from(vec![8; 32]).unwrap();
    assert!(!attempt.matches(owner, &call));
    let reject = RejectReason::RejectedReceive {
        reject_reason: -15,
        contract_address: call.address,
        receive_name: call.receive_name,
        parameter: call.message,
    };
    assert_eq!(rejection(&reject), "Contract rejection -15");
    assert_eq!(rejection(&RejectReason::OutOfEnergy), "OutOfEnergy");
}

#[tokio::test]
#[ignore = "requires migrated disposable PostgreSQL in CSH_TEST_DATABASE_URL"]
async fn interrupted_wallet_attempts_are_owned_idempotent_and_reconciled_in_postgres() {
    let pool = PgPool::connect(&std::env::var("CSH_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let proposal:String = sqlx::query_scalar("WITH offer AS (
        INSERT INTO public.market_offers(owner_id,owner_name,title,specialty,description,hourly_rate_micro_ccd,qualifications,published)
        VALUES('seller','Seller','Review','Data','Review',1,'[]',true) RETURNING id
    ), brief AS (
        INSERT INTO public.market_briefs(owner_id,title,description,criteria,budget_micro_ccd,deadline)
        VALUES('buyer','Data','Validate','Complete',10,current_date) RETURNING id
    ) INSERT INTO public.market_proposals(client_id,specialist_id,offer_id,offer_revision,offer_title,specialist_name,
        qualifications,brief_id,brief_revision,title,description,criteria,deadline)
        SELECT 'buyer','seller',offer.id,1,'Review','Seller','[]',brief.id,1,'Data','Validate','Complete',current_date
        FROM offer,brief RETURNING id").fetch_one(&pool).await.unwrap();
    let deployment = "wallet-attempt-test";
    sqlx::query("INSERT INTO public.booking_keys(proposal_id,deployment,salt) VALUES($1,$2,$3)")
        .bind(&proposal)
        .bind(deployment)
        .bind([3u8; 32].as_slice())
        .execute(&pool)
        .await
        .unwrap();
    let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&pool)
        .await
        .unwrap();
    let other_id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&pool)
        .await
        .unwrap();
    let prepare = |id: String| Prepare {
        id,
        receive_name: "marketplace.withdrawRequest".into(),
        amount: "0".into(),
        target_module: "a".repeat(64),
        target_index: "12".into(),
        target_subindex: "0".into(),
        parameter: vec![13; 32],
    };
    let (one, two) = (prepare(id), prepare(other_id));
    let (first, second) = tokio::join!(
        reserve(&pool, &proposal, deployment, "buyer", &one, None, 64),
        reserve(&pool, &proposal, deployment, "buyer", &two, None, 64)
    );
    let active = if first.is_ok() {
        assert!(second.is_err());
        &one
    } else {
        assert!(second.is_ok());
        &two
    };
    let replay = reserve(&pool, &proposal, deployment, "buyer", active, None, 64)
        .await
        .ok()
        .unwrap();
    assert_eq!(replay["created"], false);
    let mut different = prepare(active.id.clone());
    different.parameter[0] ^= 1;
    assert!(
        reserve(&pool, &proposal, deployment, "buyer", &different, None, 64)
            .await
            .is_err()
    );
    let id = &active.id;
    assert!(history(&pool, &proposal, deployment, "other")
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .is_empty());
    assert!(
        change_record(&pool, &proposal, deployment, "other", id, Change::Cancel)
            .await
            .is_err()
    );
    let attach = |byte: &str| Change::Attach {
        hash: byte.repeat(32),
    };
    assert!(
        change_record(&pool, &proposal, deployment, "buyer", id, attach("ab"))
            .await
            .is_ok()
    );
    assert!(
        change_record(&pool, &proposal, deployment, "buyer", id, attach("ab"))
            .await
            .is_ok()
    );
    assert!(
        change_record(&pool, &proposal, deployment, "buyer", id, attach("cd"))
            .await
            .is_err()
    );
    assert!(
        change_record(&pool, &proposal, deployment, "buyer", id, Change::Cancel)
            .await
            .is_err()
    );
    save(&pool, id, &"ab".repeat(32), Observation::Different)
        .await
        .unwrap();
    assert!(
        change_record(&pool, &proposal, deployment, "buyer", id, attach("cd"))
            .await
            .is_ok()
    );
    // An earlier worker's late response cannot clear the replacement hash.
    save(&pool, id, &"ab".repeat(32), Observation::Different)
        .await
        .unwrap();
    let finalized = || Observation::Final {
        block: "de".repeat(32),
        index: 3,
        reason: Some("Contract rejection -15".into()),
    };
    save(&pool, id, &"cd".repeat(32), finalized())
        .await
        .unwrap();
    save(&pool, id, &"cd".repeat(32), finalized())
        .await
        .unwrap();
    let rows = history(&pool, &proposal, deployment, "buyer")
        .await
        .unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["status"], "rejected");
    assert_eq!(rows[0]["transactionIndex"], 3);
    assert_eq!(rows[0]["reason"], "Contract rejection -15");
    assert!(rows[0].get("parameter").is_none());
    let next = if active.id == one.id { &two } else { &one };
    assert!(
        reserve(&pool, &proposal, deployment, "buyer", next, None, 65)
            .await
            .is_ok()
    );
    assert!(change_record(
        &pool,
        &proposal,
        deployment,
        "buyer",
        &next.id,
        Change::Cancel
    )
    .await
    .is_ok());
    assert!(change_record(
        &pool,
        &proposal,
        deployment,
        "buyer",
        &next.id,
        Change::Cancel
    )
    .await
    .is_ok());
    // Another device starts a new intent while the first wallet prompt is
    // still open. A late callback belongs to the original operation.
    let fresh_id = || async {
        sqlx::query_scalar::<_, String>("SELECT gen_random_uuid()::text")
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    let third = prepare(fresh_id().await);
    assert!(
        reserve(&pool, &proposal, deployment, "buyer", &third, None, 66)
            .await
            .is_ok()
    );
    assert!(change_record(
        &pool,
        &proposal,
        deployment,
        "buyer",
        &next.id,
        attach("ee")
    )
    .await
    .is_ok());
    let rows = history(&pool, &proposal, deployment, "buyer")
        .await
        .unwrap();
    let state = |id: &str| {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .unwrap()["status"]
            .as_str()
            .unwrap()
    };
    assert_eq!(state(&third.id), "awaiting");
    assert_eq!(state(&next.id), "late");
    // Even a candidate hash that passed independent recovery validation must
    // not replace the original if its finalization has not been resolved.
    assert!(change_record(
        &pool,
        &proposal,
        deployment,
        "buyer",
        &next.id,
        Change::Recover {
            hash: "ff".repeat(32)
        }
    )
    .await
    .is_err());
    assert!(change_record(
        &pool,
        &proposal,
        deployment,
        "buyer",
        &third.id,
        Change::Cancel
    )
    .await
    .is_ok());
    let fourth = prepare(fresh_id().await);
    assert!(
        reserve(&pool, &proposal, deployment, "buyer", &fourth, None, 66)
            .await
            .is_err()
    );
    save(
        &pool,
        &next.id,
        &"ee".repeat(32),
        Observation::Final {
            block: "fa".repeat(32),
            index: 4,
            reason: None,
        },
    )
    .await
    .unwrap();
    let rows = history(&pool, &proposal, deployment, "buyer")
        .await
        .unwrap();
    let late = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == next.id)
        .unwrap();
    assert_eq!(late["status"], "succeeded");
    assert_eq!(late["hash"], "ee".repeat(32));
    assert!(
        reserve(&pool, &proposal, deployment, "buyer", &fourth, None, 67)
            .await
            .is_ok()
    );
}
