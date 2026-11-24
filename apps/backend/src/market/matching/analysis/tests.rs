use super::*;
use crate::market::http_test::{api, serve, session};
use axum::{routing::post, Router};
use reqwest::StatusCode as HttpStatus;
use std::sync::atomic::{AtomicUsize, Ordering};

#[tokio::test]
#[ignore = "requires migrated disposable PostgreSQL in CSH_TEST_DATABASE_URL"]
async fn private_match_analysis_uses_checked_offers_in_postgres() {
    let pool = PgPool::connect(&std::env::var("CSH_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let tag = format!("zz-{:016x}", rand::random::<u64>());
    let me = session(&pool, "local:client").await;
    let other = session(&pool, "local:specialist").await;
    let brief:String=sqlx::query_scalar("INSERT INTO public.market_briefs(owner_id,title,description,criteria,budget_micro_ccd,deadline)
        VALUES('local:client','Review a CSV','Reference https://private.invalid/hidden','List errors',987654321,current_date+10) RETURNING id")
        .fetch_one(&pool).await.unwrap();
    let offer = format!("{tag}-z");
    let policy = hex::encode(rand::random::<[u8; 32]>());
    sqlx::query("INSERT INTO public.market_offers(id,owner_id,owner_name,title,specialty,description,hourly_rate_micro_ccd,qualifications,published)
        VALUES($1,'local:specialist','Specialist','Quality review','Data','Review a CSV',1000000,$2,true)")
        .bind(&offer).bind(json!([{"title":"Data QA","url":"https://issuer.invalid/q","issuer":"Institute","policyId":policy}]))
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO public.market_brief_requirements(brief_id,revision,requirements) VALUES($1,1,$2)")
        .bind(&brief).bind(json!({"specialty":"Data","acceptedPolicyIds":[policy]})).execute(&pool).await.unwrap();
    // Nine matching but irrelevant offers sort before the useful offer by ID.
    sqlx::query("INSERT INTO public.market_offers(id,owner_id,owner_name,title,specialty,description,hourly_rate_micro_ccd,qualifications,published)
        SELECT $1||n::text,'local:specialist','Specialist','Thermal tuning','Data','Tune the oven',1000000,$2,true FROM generate_series(1,9) n")
        .bind(format!("{tag}-a")).bind(json!([{"title":"Data QA","url":"https://issuer.invalid/q","issuer":"Institute","policyId":policy}]))
        .execute(&pool).await.unwrap();
    // A highly relevant offer outside the required specialty is excluded before ranking.
    sqlx::query("INSERT INTO public.market_offers(id,owner_id,owner_name,title,specialty,description,hourly_rate_micro_ccd,qualifications,published)
        VALUES($1,'local:specialist','Specialist','CSV CSV CSV','Unrelated','Check CSV errors',1000000,'[]',true)")
        .bind(format!("{tag}-wrong")).execute(&pool).await.unwrap();
    let api_url = serve(crate::market::router(pool.clone(), Mode::Local)).await;
    let manual = api(
        &format!("{api_url}/api/briefs/{brief}/matches?after={tag}"),
        &me,
        None,
    )
    .await;
    assert_eq!(manual.0, HttpStatus::OK);
    assert_eq!(manual.1["items"].as_array().unwrap().len(), 8);
    assert!(manual.1["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|row| row["offerId"] != offer));
    let path = format!("{api_url}/api/briefs/{brief}/matches/analysis");
    let request = json!({"expectedBriefRevision":1,"expectedModel":"gpt-6-luna"});
    let first = format!("req-{tag}");
    assert_eq!(api(&path, &other, None).await.0, HttpStatus::NOT_FOUND);
    assert_eq!(
        api(&path, &other, Some((&first, &request))).await.0,
        HttpStatus::NOT_FOUND
    );
    sqlx::query("UPDATE public.worker_heartbeat SET openai_model=NULL WHERE id=1")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        api(&path, &me, Some((&first, &request))).await.0,
        HttpStatus::SERVICE_UNAVAILABLE
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let received = calls.clone();
    let fake=serve(Router::new().route("/responses",post(move |Json(body):Json<Value>|async move{
        received.fetch_add(1,Ordering::SeqCst);
        assert_eq!(body["store"],false);
        assert_eq!(body["text"]["format"]["name"],"candidate_analysis");
        let prompt=body["input"][0]["content"].as_str().unwrap();
        for private in ["https://","private.invalid","local:specialist","987654321"] {assert!(!prompt.contains(private));}
        let data:Value=serde_json::from_str(prompt).unwrap();
        let ranking:Vec<_>=data["candidates"].as_array().unwrap().iter().map(|item|
            json!({"candidate":item["candidate"],"briefPoint":0,"references":[0]})).collect();
        Json(json!({"status":"completed","output":[{"type":"message","role":"assistant","status":"completed","content":[
            {"type":"output_text","text":json!({"ranking":ranking}).to_string()}]}]}))
    }))).await;
    let model = model::Client::for_test(format!("{fake}/responses"));
    sqlx::query("UPDATE public.worker_heartbeat SET openai_model=$1,last_seen_at=clock_timestamp() WHERE id=1")
        .bind(model.name()).execute(&pool).await.unwrap();
    assert_eq!(api(&path, &me, None).await.1["status"], "idle");
    let changed_model = json!({"expectedBriefRevision":1,"expectedModel":"another-model"});
    assert_eq!(
        api(
            &path,
            &me,
            Some((&format!("{first}-old-model"), &changed_model))
        )
        .await
        .0,
        HttpStatus::CONFLICT
    );
    let (code, started) = api(&path, &me, Some((&first, &request))).await;
    assert_eq!(code, HttpStatus::OK);
    assert_eq!(api(&path, &me, Some((&first, &request))).await.1, started);
    assert_eq!(
        api(&path, &me, Some((&format!("{first}b"), &request)))
            .await
            .1,
        started
    );
    assert!(worker::next(&pool, Mode::Local, Some(&model))
        .await
        .unwrap());
    let report = api(&path, &me, None).await.1;
    assert_eq!(report["status"], "completed");
    assert_eq!(report["candidateCount"], 10);
    assert_eq!(report["assessedCount"], 8);
    assert_eq!(report["items"].as_array().unwrap().len(), 8);
    let item = report["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["offerId"] == offer)
        .unwrap();
    assert_eq!(item["status"], "unknown");
    assert_eq!(item["briefExcerpt"], "Review a CSV");
    assert_eq!(item["references"][0]["label"], "Listed specialty: Data");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(api(&path, &other, None).await.0, HttpStatus::NOT_FOUND);
    sqlx::query("UPDATE public.market_offers SET published=false,revision=revision+1 WHERE id=$1")
        .bind(&offer)
        .execute(&pool)
        .await
        .unwrap();
    let stale = api(&path, &me, None).await.1;
    assert_eq!(stale["status"], "stale");
    assert!(stale.get("items").is_none());
    // Optional programmes may break relevance ties, but cannot suppress a
    // clearly relevant specialist whose qualification is unique or external.
    let independent = format!("{tag}-unique");
    sqlx::query("INSERT INTO public.market_offers(id,owner_id,owner_name,title,specialty,description,hourly_rate_micro_ccd,qualifications,published)
        VALUES($1,'local:specialist','Specialist','CSV review and error checks','Data','CSV errors','1000000','[]',true)")
        .bind(&independent).execute(&pool).await.unwrap();
    // Exercise a maximum-length brief and tsquery syntax inside untrusted text.
    let strange = "Reader's ''CSV'' | !<&> \\:* <->";
    let mut description = (0..700).map(|n| format!("keyword{n} ")).collect::<String>();
    description.truncate(4000 - strange.len());
    description.push_str(strange);
    sqlx::query(
        "UPDATE public.market_briefs SET revision=2,description=$2,criteria=$3 WHERE id=$1",
    )
    .bind(&brief)
    .bind(description)
    .bind("CSV * ] | ".repeat(400))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO public.market_brief_requirements(brief_id,revision,requirements) VALUES($1,2,$2)")
        .bind(&brief).bind(json!({"specialty":"Data","preferredPolicyIds":[policy]})).execute(&pool).await.unwrap();
    let search = json!({"expectedBriefRevision":2,"expectedModel":"gpt-6-luna"});
    assert_eq!(
        api(&path, &me, Some((&format!("{first}c"), &search)))
            .await
            .0,
        HttpStatus::OK
    );
    assert!(worker::next(&pool, Mode::Local, Some(&model))
        .await
        .unwrap());
    let report = api(&path, &me, None).await.1;
    let row = report["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["offerId"] == independent)
        .unwrap();
    assert_eq!(row["status"], "infeasible");
    assert!(row["reasonCodes"]
        .as_array()
        .unwrap()
        .contains(&json!("web3IdPolicyRequired")));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    // Read-only deployments cannot opt other accounts into an external analysis.
    let read_only = serve(crate::market::router(pool.clone(), Mode::ReadOnly)).await;
    let private = format!("{read_only}/api/briefs/{brief}/matches/analysis");
    assert_eq!(api(&private, &me, None).await.0, HttpStatus::UNAUTHORIZED);
    assert_eq!(
        api(&private, &me, Some((&first, &search))).await.0,
        HttpStatus::UNAUTHORIZED
    );
    // An empty directory search completes without billing another inference.
    sqlx::query("UPDATE public.market_briefs SET revision=3 WHERE id=$1")
        .bind(&brief)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO public.market_brief_requirements(brief_id,revision,requirements) VALUES($1,3,$2)")
      .bind(&brief).bind(json!({"specialty":"No such specialty"})).execute(&pool).await.unwrap();
    let last = json!({"expectedBriefRevision":3,"expectedModel":"gpt-6-luna"});
    assert_eq!(
        api(&path, &me, Some((&format!("{first}d"), &last))).await.0,
        HttpStatus::OK
    );
    assert!(worker::next(&pool, Mode::Local, Some(&model))
        .await
        .unwrap());
    assert_eq!(api(&path, &me, None).await.1["items"], json!([]));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}
