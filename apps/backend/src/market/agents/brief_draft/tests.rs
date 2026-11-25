use super::*;
use crate::market::http_test::{api, serve, session};
use axum::{routing::post, Router};
use reqwest::StatusCode as HttpStatus;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

async fn mock_draft(State(calls): State<Arc<AtomicUsize>>, Json(body): Json<Value>) -> Json<Value> {
    calls.fetch_add(1, Ordering::SeqCst);
    assert_eq!(body["store"], false);
    assert_eq!(body["text"]["format"]["name"], "brief_draft");
    let input: Value = serde_json::from_str(body["input"][0]["content"].as_str().unwrap()).unwrap();
    assert_eq!(
        input["description"],
        "Review the sample before 2099-12-20. Maximum 32.50 CCD. File [reference]"
    );
    let suggested = json!({
        "title":"Review the sample", "description":"Inspect the supplied sample.", "criteria":"List errors.",
        "estimatedMinutes":60, "minimumMinutes":45,"maximumMinutes":90,"programmeIds":[],"budgetQuote":"32.50 CCD", "deadline":"2099-12-20",
        "questions":["Which columns are required?"]
    });
    Json(
        json!({"status":"completed","output":[{"type":"message","role":"assistant","status":"completed",
        "content":[{"type":"output_text","text":suggested.to_string()}]}]}),
    )
}

#[tokio::test]
#[ignore = "requires migrated disposable PostgreSQL in CSH_TEST_DATABASE_URL"]
async fn private_draft_stays_a_suggestion_in_postgres() {
    let pool = PgPool::connect(&std::env::var("CSH_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let owner = session(&pool, "local:platform").await;
    let other = session(&pool, "local:observer").await;
    let origin = serve(crate::market::router(pool.clone(), Mode::Local)).await;
    let path = format!("{origin}/api/agent/brief-draft");
    let briefs = format!("{origin}/api/briefs");
    let existing = api(&briefs, &owner, None).await;
    assert_eq!(existing.0, HttpStatus::OK);
    let calls = Arc::new(AtomicUsize::new(0));
    let service = serve(
        Router::new()
            .route("/responses", post(mock_draft))
            .with_state(calls.clone()),
    )
    .await;
    let client = provider::Client::for_test(format!("{service}/responses"));
    sqlx::query("UPDATE public.worker_heartbeat SET openai_model=$1,last_seen_at=clock_timestamp() WHERE id=1")
        .bind(client.name()).execute(&pool).await.unwrap();

    let request = json!({"expectedModel": client.name(), "description": "Review the sample before 2099-12-20. Maximum 32.50 CCD. File https://private.invalid/sample"});
    let key = format!("draft-{:016x}", rand::random::<u64>());
    assert_eq!(api(&path, "", None).await.0, HttpStatus::UNAUTHORIZED);
    assert_eq!(
        api(&path, "", Some((&key, &request))).await.0,
        HttpStatus::UNAUTHORIZED
    );

    let mut stale = request.clone();
    stale["expectedModel"] = json!("previous-model");
    assert_eq!(
        api(&path, &owner, Some((&key, &stale))).await.0,
        HttpStatus::CONFLICT
    );
    let started = api(&path, &owner, Some((&key, &request))).await;
    assert_eq!(started.0, HttpStatus::OK);
    let job_id = started.1["jobId"].as_str().unwrap();
    assert_eq!(api(&path, &owner, Some((&key, &request))).await, started);
    let queued = api(&path, &owner, None).await.1;
    assert_eq!(queued["jobId"], job_id);
    assert_eq!(queued["status"], "pending");
    assert!(queued["draft"].is_null());
    let (code, unseen) = api(&path, &other, None).await;
    assert_eq!(code, HttpStatus::OK);
    assert_ne!(unseen["jobId"], job_id);
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    assert!(next(&pool, Mode::Local, Some(&client)).await.unwrap());
    let (code, result) = api(&path, &owner, None).await;
    assert_eq!(code, HttpStatus::OK);
    assert_eq!(result["status"], "completed");
    assert_eq!(result["jobId"], job_id);
    assert_eq!(
        result["draft"],
        json!({
            "title":"Review the sample", "description":"Inspect the supplied sample.", "criteria":"List errors.",
            "estimatedMinutes":60,"effortRange":{"min":45,"max":90},"suggestedProgrammes":[], "budgetMicroCcd":32500000, "deadline":"2099-12-20",
            "questions":["Which columns are required?"]
        })
    );
    assert_eq!(api(&path, &other, None).await.1, unseen);
    assert_eq!(api(&path, &owner, Some((&key, &request))).await, started);
    assert!(!next(&pool, Mode::Local, Some(&client)).await.unwrap());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let cleared: bool = sqlx::query_scalar(
        "SELECT description IS NULL AND lease IS NULL FROM public.agent_brief_drafts WHERE id=$1::text::uuid",
    ).bind(job_id).fetch_one(&pool).await.unwrap();
    assert!(cleared);
    assert_eq!(api(&briefs, &owner, None).await, existing);
}

#[test]
fn budget_requires_the_complete_quoted_amount() {
    assert_eq!(
        quoted_amount("My limit is 135.000001 CCD.", "135.000001 CCD"),
        Some(135000001)
    );
    for (input, quote) in [
        ("135 CCD", "35 CCD"),
        ("2.5 CCD", "5 CCD"),
        ("10 USD", "10 CCD"),
        ("-10 CCD", "10 CCD"),
        ("12. CCD", "12. CCD"),
        ("10 CCDollars", "10 CCD"),
        ("999999999999999999999 CCD", "999999999999999999999 CCD"),
    ] {
        assert_eq!(quoted_amount(input, quote), None);
    }
}

#[test]
fn draft_only_suggests_an_explicit_deadline() {
    let due = (chrono::Utc::now().date_naive() + chrono::Days::new(10)).to_string();
    let suggestion = json!({
        "title":"Inspect CSV", "description":"Inspect rows", "criteria":"Flag duplicates",
        "estimatedMinutes":null,"minimumMinutes":null,"maximumMinutes":null,"programmeIds":[], "budgetQuote":null, "deadline":due, "questions":[]
    });
    for input in [
        "No date set".to_owned(),
        format!("Stored identifier {due}1"),
    ] {
        assert!(checked_draft(suggestion.clone(), &input).unwrap()["deadline"].is_null());
    }
    assert_eq!(
        checked_draft(suggestion, &format!("Due {due}.")).unwrap()["deadline"],
        due
    );
}

#[test]
fn advisory_programmes_must_exist_and_effort_must_fit_the_range() {
    let draft = json!({"title":"Administer a cluster","description":"Inspect deployment","criteria":"Document deployment issues",
        "estimatedMinutes":60,"minimumMinutes":45,"maximumMinutes":75,"programmeIds":["CKA"],"budgetQuote":null,"deadline":null,"questions":[]});
    let grounded = checked_draft(draft.clone(), "Kubernetes operations").unwrap();
    assert_eq!(
        grounded["suggestedProgrammes"][0]["title"],
        "Certified Kubernetes Administrator"
    );
    for (key, value) in [
        ("programmeIds", json!(["invented"])),
        ("programmeIds", json!(["CKA", "CKA"])),
        ("minimumMinutes", json!(100)),
    ] {
        let mut invalid = draft.clone();
        invalid[key] = value;
        assert!(checked_draft(invalid, "test").is_err());
    }
}
