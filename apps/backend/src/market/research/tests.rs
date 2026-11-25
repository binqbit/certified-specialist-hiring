use super::*;
use crate::market::http_test::{api, serve, session};

#[test]
fn public_github_targets_and_metadata_are_bound_to_the_requested_resource() {
    for url in [
        "http://github.com/acme/data",
        "https://github.com:444/acme/data",
        "https://user@github.com/acme/data",
        "https://git.example/acme/data",
        "https://github.com/acme/data?token=private",
        "https://github.com/acme/data#private",
        "https://github.com/acme/data/issues/1",
        "https://github.com/acme/%2fdata",
        "https://github.com/acme/data/pull/0",
    ] {
        assert!(github::Target::parse(url).is_none());
    }
    let target = github::Target::parse("https://github.com/ACME/Data/pull/37/").unwrap();
    assert_eq!(target.url(), "https://github.com/acme/data/pull/37");
    let mut pr = json!({"base":{"repo":{"full_name":"acme/Data","private":false,"language":"Rust"}},"number":37,"title":"Validate rows","user":{"login":"contributor"},"state":"closed","merged_at":"2026-01-02T15:00:00Z","body":"long untrusted details"});
    let metadata = target.metadata(&pr).unwrap();
    assert_eq!(metadata.author.as_deref(), Some("contributor"));
    assert_eq!(metadata.pull_request, Some(37));
    assert!(metadata.merged_at.is_some());
    assert!(!json!(metadata).to_string().contains("untrusted"));
    pr["number"] = json!(38);
    assert!(target.metadata(&pr).is_none());
    pr["number"] = json!(37);
    pr["base"]["repo"]["private"] = json!(true);
    assert!(target.metadata(&pr).is_none());
    pr["base"]["repo"] = json!({"full_name":"other/repo","private":false});
    assert!(target.metadata(&pr).is_none());
}

#[tokio::test]
#[ignore = "requires migrated disposable PostgreSQL in CSH_TEST_DATABASE_URL"]
async fn checked_sources_cannot_be_forged_or_borrowed() {
    let pool = PgPool::connect(&std::env::var("CSH_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let origin = serve(crate::market::router(pool.clone(), Mode::Local)).await;
    let owner = session(&pool, "local:specialist").await;
    let other = session(&pool, "local:client").await;
    let public = "https://github.com/acme/data";
    let record = json!({"repository":"acme/data","kind":"repository","language":"Rust"});
    let id:String=sqlx::query_scalar("INSERT INTO public.market_source_checks(provider,owner_id,url,metadata) VALUES('github','local:specialist',$1,$2) RETURNING id::text")
        .bind(public).bind(&record).fetch_one(&pool).await.unwrap();
    let url = format!("{origin}/api/evidence/github");
    assert_eq!(
        api(&url, "", Some(("check", &json!({"url":public}))))
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let (status, observation) = api(&url, &owner, Some(("check", &json!({"url":public})))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(observation["id"], id);
    let offers = format!("{origin}/api/offers");
    let mut offer = json!({"title":"Test CSV audit","specialty":"Data","description":"Verify rows","hourlyRateMicroCcd":1000000,"published":true,"qualifications":[],"evidence":[{"title":"Sample audit","url":public,"observedOn":"2026-01-02","role":"Maintainer","contribution":"Designed validation","github":observation}]});
    offer["evidence"][0]["github"]["language"] = json!("Forged");
    let (status, saved) = api(&offers, &owner, Some(("save-checked", &offer))).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["evidence"][0]["github"], observation);
    assert_eq!(
        api(&offers, &other, Some(("borrow", &offer))).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    offer["evidence"][0]["url"] = json!("https://github.com/acme/different");
    assert_eq!(
        api(&offers, &owner, Some(("rebind", &offer))).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let brief = json!({"title":"CSV review","description":"Check data","criteria":"List errors","budgetMicroCcd":1000000,
        "deadline":(Utc::now().date_naive()+chrono::Days::new(2)).to_string(),
        "requirements":{"sharedEvidence":saved["evidence"]}});
    let briefs = format!("{origin}/api/briefs");
    assert_eq!(
        api(&briefs, &other, Some(("borrow-project", &brief)))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (status, saved) = api(&briefs, &owner, Some(("project", &brief))).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        saved["requirements"]["sharedEvidence"][0]["github"],
        observation
    );
    // Both providers can inspect the same URL. A check can never become an
    // observation by the other provider or a different account.
    let page_data = json!({"finalUrl":public,"title":"Public project case","excerpt":"We published the sample table."});
    sqlx::query("INSERT INTO public.market_source_checks(provider,owner_id,url,metadata) VALUES('webpage','local:specialist',$1,$2)")
        .bind(public).bind(page_data).execute(&pool).await.unwrap();
    let webpage = format!("{origin}/api/evidence/webpage");
    assert_eq!(
        api(&webpage, "", Some(("page", &json!({"url":public}))))
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let (status, page) = api(&webpage, &owner, Some(("page", &json!({"url":public})))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["url"], public);
    assert_eq!(page["finalUrl"], public);
    assert!(page["observedAt"].is_string());
    offer["evidence"][0]["url"] = json!(public);
    offer["evidence"][0]["webpage"] = page.clone();
    offer["evidence"][0]["webpage"]["excerpt"] = json!("Forged summary");
    let (status, saved) = api(&offers, &owner, Some(("both-checks", &offer))).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["evidence"][0]["webpage"], page);
    offer["evidence"][0]
        .as_object_mut()
        .unwrap()
        .remove("github");
    assert_eq!(
        api(&offers, &other, Some(("borrow-page", &offer))).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    offer["evidence"][0]["webpage"]["id"] = observation["id"].clone();
    assert_eq!(
        api(&offers, &owner, Some(("wrong-provider", &offer)))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    offer["evidence"][0]["webpage"] = page;
    offer["evidence"][0]["url"] = json!("https://example.org/another-page");
    assert_eq!(
        api(&offers, &owner, Some(("rebind-page", &offer))).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}
