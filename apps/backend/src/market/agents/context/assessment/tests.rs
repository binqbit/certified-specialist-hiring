use super::*;
use crate::market::http_test::{api, serve, session};
use reqwest::StatusCode;

#[tokio::test]
#[ignore = "requires migrated disposable PostgreSQL in CSH_TEST_DATABASE_URL"]
async fn private_assessments_and_participant_replies_in_postgres() {
    let pool = PgPool::connect(&std::env::var("CSH_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let root = serve(crate::market::router(pool.clone(), Mode::Local)).await;
    let buyer = session(&pool, "local:client").await;
    let seller = session(&pool, "local:specialist").await;
    let outsider = session(&pool, "local:observer").await;
    let due = (Utc::now().date_naive() + chrono::Days::new(10)).to_string();
    let tag = format!("assessment-{:016x}", rand::random::<u64>());
    let create = |p: &str| format!("{root}/api/{p}");
    let offer=api(&create("offers"),&seller,Some((&tag,&json!({"title":"Migration review","description":"Inspect and test a migration","specialty":"Database","hourlyRateMicroCcd":72000000,"qualifications":[],"published":true,
        "evidence":[{"title":"Archive migration","url":"https://samples.invalid/public","observedOn":"2025-01-01","role":"Engineer","contribution":"Tested the migration"}]})))).await;
    assert_eq!(offer.0, StatusCode::OK, "{:?}", offer.1);
    let brief=api(&create("briefs"),&buyer,Some((&tag,&json!({"title":"SQL audit","description":"Check migrations","criteria":"Report failures","budgetMicroCcd":65000000,"deadline":due,
        "requirements":{"sharedEvidence":[{"title":"Project","url":"https://samples.invalid/brief","observedOn":"2025-01-03"}]}})))).await.1;
    let invite=api(&create("proposals"),&buyer,Some((&format!("{tag}-invite"),&json!({"offerId":offer.1["id"],"briefId":brief["id"],"briefRevision":1,"offerRevision":1})))).await;
    assert_eq!(invite.0, StatusCode::OK, "{:?}", invite.1);
    let proposal = invite.1["id"].as_str().unwrap();
    check_previous_outcomes(&pool, proposal).await;
    let path = create(&format!("proposals/{proposal}"));
    let assess = format!("{path}/agent/assessment");
    let context = format!("{path}/agent/context");
    assert_eq!(api(&assess, &outsider, None).await.0, StatusCode::NOT_FOUND);
    let result = api(&assess, &buyer, None).await;
    assert_eq!(result.0, StatusCode::OK, "{:?}", result.1);
    assert_eq!(result.1["proposalRevision"], 1);
    assert_eq!(result.1["role"], "client");
    let portfolio = result.1["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["kind"] == "portfolio")
        .unwrap();
    assert_eq!(portfolio["contribution"], "Tested the migration");
    assert!(!result.1.to_string().contains("workload"));
    let private = api(&assess, &seller, None).await.1;
    assert_eq!(private["role"], "specialist");
    assert!(private.to_string().contains("workload"));
    assert!(!private.to_string().contains("65000000"));
    let ask = format!("{path}/agent/clarifications");
    let ask_key = format!("{tag}-question");
    let prompt = json!({"expectedProposalRevision":1,"topic":"portfolioContribution"});
    assert_eq!(
        api(&ask, &seller, Some((&ask_key, &prompt))).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        api(&ask, &outsider, Some((&ask_key, &prompt))).await.0,
        StatusCode::NOT_FOUND
    );
    let sent = api(&ask, &buyer, Some((&ask_key, &prompt))).await;
    assert_eq!(sent.0, StatusCode::OK, "{:?}", sent.1);
    assert_eq!(api(&ask, &buyer, Some((&ask_key, &prompt))).await, sent);
    assert_eq!(
        api(
            &ask,
            &buyer,
            Some((&format!("{ask_key}-duplicate"), &prompt))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let q = sent.1["clarificationId"].as_str().unwrap();
    assert!(
        crate::market::agents::negotiation::dialogue::check_model_quote(
            &mut pool.acquire().await.unwrap(),
            proposal,
            1
        )
        .await
        .is_err()
    );
    let target = format!("{path}/agent/clarifications/{q}/answer");
    let answer = json!({"expectedProposalRevision":1,"answer":"confirmed","note":"I prepared and executed the data checks.","sourceUrl":"https://portfolio.invalid/checks"});
    let key = format!("{tag}-answer");
    assert_eq!(
        api(&target, &outsider, Some((&key, &answer))).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        api(&target, &buyer, Some((&key, &answer))).await.0,
        StatusCode::CONFLICT
    );
    let mut stale = answer.clone();
    stale["expectedProposalRevision"] = json!(2);
    assert_eq!(
        api(&target, &seller, Some((&key, &stale))).await.0,
        StatusCode::CONFLICT
    );
    let mut invalid = answer.clone();
    invalid["sourceUrl"] = json!("http://user:password@source.invalid");
    assert_eq!(
        api(&target, &seller, Some((&key, &invalid))).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let replied = api(&target, &seller, Some((&key, &answer))).await;
    assert_eq!(replied.0, StatusCode::OK, "{:?}", replied.1);
    crate::market::agents::negotiation::dialogue::check_model_quote(
        &mut pool.acquire().await.unwrap(),
        proposal,
        1,
    )
    .await
    .unwrap();
    assert_eq!(api(&target, &seller, Some((&key, &answer))).await, replied);
    let shared = api(&context, &buyer, None).await.1;
    assert_eq!(shared["shared"]["clarifications"][0]["humanReply"], true);
    assert_eq!(shared["shared"]["clarifications"][0]["humanQuestion"], true);
    assert_eq!(
        shared["shared"]["clarifications"][0]["note"],
        answer["note"]
    );
    assert_eq!(
        shared["shared"]["clarifications"][0]["answeredBy"],
        "local:specialist"
    );
    let after = api(&assess, &buyer, None).await.1;
    assert!(after["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["kind"] == "clarification" && s["suppliedBy"] == "specialist"));
    let quote = json!({"expectedRevision":1,"scope":"Check migrations","criteria":"Report failures","minutes":60,"priceMicroCcd":72000000,"deadline":due});
    assert_eq!(
        api(
            &format!("{path}/quote"),
            &seller,
            Some((&format!("{tag}-quote"), &quote))
        )
        .await
        .0,
        StatusCode::OK
    );
    let buyer_check = api(&assess, &buyer, None).await.1;
    assert_eq!(buyer_check["recommendation"], "renegotiate");
    assert!(buyer_check
        .to_string()
        .contains("72 CCD exceeds your remaining budget of 65 CCD"));
    assert!(!buyer_check["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["kind"] == "clarification"));
    assert!(!api(&assess, &seller, None)
        .await
        .1
        .to_string()
        .contains("65 CCD"));
}

async fn check_previous_outcomes(pool: &PgPool, proposal: &str) {
    // An outcome in a different deployment, a financial verdict or a merely
    // closed record is not evidence of acceptance by this pair.
    let mut tx = pool.begin().await.unwrap();
    let deployment = "assessment-outcomes";
    let before = working_history(&mut tx, proposal, Some(deployment))
        .await
        .unwrap();
    let other:String=sqlx::query_scalar("WITH b AS (INSERT INTO public.market_briefs(owner_id,title,description,criteria,budget_micro_ccd,deadline)
        SELECT client_id,'Previous work','One task','Accepted',1000,current_date FROM public.market_proposals WHERE id=$1 RETURNING id)
        INSERT INTO public.market_proposals(client_id,specialist_id,offer_id,offer_revision,offer_title,specialist_name,qualifications,brief_id,brief_revision,title,description,criteria,deadline,status)
        SELECT p.client_id,p.specialist_id,p.offer_id,p.offer_revision,p.offer_title,p.specialist_name,p.qualifications,b.id,1,'Previous','One task','Accepted',current_date,'agreed'
        FROM b,public.market_proposals p WHERE p.id=$1 RETURNING id")
        .bind(proposal).fetch_one(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO public.booking_keys(proposal_id,deployment,salt) VALUES($1,$2,decode(repeat('00',32),'hex'))")
        .bind(&other).bind(deployment).execute(&mut *tx).await.unwrap();
    for (phase, outcome, accepted) in [
        ("Closed", Some("Settlement"), 0),
        ("Closed", Some("VerdictYes"), 0),
        ("Closed", None, 0),
        ("Working", Some("Accepted"), 0),
        ("Closed", Some("Accepted"), 1),
        ("Closed", Some("LateAcceptance"), 1),
    ] {
        sqlx::query("UPDATE public.booking_sync SET snapshot=$1,block_height=5,block_hash='fixture',checked_at=now() WHERE proposal_id=$2 AND deployment=$3")
            .bind(json!({"request":{"status":"Confirmed"},"work":{"phase":phase,"outcome":outcome}}))
            .bind(&other).bind(deployment).execute(&mut *tx).await.unwrap();
        assert_eq!(
            working_history(&mut tx, proposal, Some(deployment))
                .await
                .unwrap(),
            (before.0 + 1, before.1 + accepted)
        );
    }
    assert_eq!(
        working_history(&mut tx, proposal, Some("another-deployment"))
            .await
            .unwrap()
            .1,
        0
    );
    tx.rollback().await.unwrap();
}
