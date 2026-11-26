use super::*;
use crate::market::http_test::{api, serve, session};
use crate::market::matching::{Fit, Programme};
use axum::{routing::post, Router};
use marketplace_chain::discovery::RegistryEvidence;
use reqwest::StatusCode as HttpStatus;
use sqlx::types::Json as DbJson;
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
        let call=received.fetch_add(1,Ordering::SeqCst);
        assert_eq!(body["store"],false);
        assert_eq!(body["text"]["format"]["name"],"candidate_analysis");
        let prompt=body["input"][0]["content"].as_str().unwrap();
        for private in ["https://","private.invalid","local:specialist","987654321"] {assert!(!prompt.contains(private));}
        let data:Value=serde_json::from_str(prompt).unwrap();
        if call == 2 {
            assert!(prompt.contains("The DNS incident involved resolver failures."));
            assert!(!prompt.contains("private-webpage-observation") && !prompt.contains("research.invalid"));
        }
        let ranking:Vec<_>=data["candidates"].as_array().unwrap().iter().map(|item| {
            let reference = item["references"].as_array().unwrap().iter()
                .find(|r| r.get("declaredContribution").is_some()).map_or(0, |r| r["index"].as_u64().unwrap());
            json!({"candidate":item["candidate"],"alignments":[{"briefPoint":0,"reference":reference}],"unansweredPoints":[1]})
        }).collect();
        Json(json!({"status":"completed","output":[{"type":"message","role":"assistant","status":"completed","content":[
            {"type":"output_text","text":json!({"ranking":ranking}).to_string()}]}]}))
    }))).await;
    let model = provider::Client::for_test(format!("{fake}/responses"));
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
    assert_eq!(item["recommendation"], "verifyBeforeInviting");
    assert_eq!(item["holderProof"], "presentationRequiredAtBooking");
    assert_eq!(item["alignments"][0]["briefExcerpt"], "Review a CSV");
    assert_eq!(
        item["alignments"][0]["reference"]["provenance"],
        "offerDeclaration"
    );
    assert_eq!(item["unansweredBriefPoints"].as_array().unwrap().len(), 1);
    assert!(item["unknowns"]
        .as_array()
        .unwrap()
        .contains(&json!("experienceNotSupplied")));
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
    let empty = api(&path, &me, None).await.1;
    assert_eq!(empty["items"], json!([]));
    assert_eq!(empty["emptyReason"], "noSpecialtyMatch");
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    // Highly relevant but certainly unaffordable offers and cheap unrelated
    // offers and affordable offers missing a mandatory Web3 ID programme sort
    // before the portfolio-only match by id. The matching
    // terms occur only in the server-observed webpage excerpt, with a lower price
    // on a later date within the client's flexibility.
    let portfolio = format!("{tag}-last");
    let field = format!("Networking {tag}");
    let due = Utc::now().date_naive() + chrono::Days::new(10);
    let latest = due + chrono::Days::new(2);
    let undated = "Independent consulting";
    sqlx::query("UPDATE public.market_briefs SET revision=4,title='DNS incident response',
        description='Investigate DNS failures',criteria='Explain resolver incidents',budget_micro_ccd=10000000,
        deadline=$2 WHERE id=$1").bind(&brief).bind(due).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO public.market_brief_requirements VALUES($1,4,$2)")
        .bind(&brief)
        .bind(json!({"specialty":field,"estimatedMinutes":60,"latestDeadline":latest}))
        .execute(&pool)
        .await
        .unwrap();
    let qualification = json!([{"title":"Profile","url":"https://issuer.invalid/q","issuer":"Institute","policyId":policy}]);
    sqlx::query("INSERT INTO public.market_offers(id,owner_id,owner_name,title,specialty,description,hourly_rate_micro_ccd,qualifications,published)
        SELECT $1||n::text,'local:specialist','Specialist','DNS incident response',$2,'Explain DNS resolver incidents',30000000,$3::jsonb,true
        FROM generate_series(1,9) n UNION ALL
        SELECT $1||'cheaper'||n,'local:specialist','Specialist','Packaging',$2,'Package goods',5000000,$3::jsonb,true
        FROM generate_series(1,9) n UNION ALL
        SELECT $1||'no-policy'||n,'local:specialist','Specialist','DNS incident response',$2,'Explain DNS resolver incidents',5000000,'[]'::jsonb,true
        FROM generate_series(1,9) n").bind(format!("{tag}-comp")).bind(&field).bind(&qualification).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO public.market_offers(id,owner_id,owner_name,title,specialty,description,hourly_rate_micro_ccd,qualifications,published)
        VALUES($1,'local:specialist','Specialist',$2,$3,'General service',20000000,$4,true)")
        .bind(&portfolio).bind(undated).bind(&field).bind(&qualification).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO public.market_offer_terms(offer_id,revision,specialty,hourly_rate_micro_ccd,deadline_rates,evidence)
        VALUES($1,1,$2,20000000,$3,$4)").bind(&portfolio).bind(&field)
        .bind(json!([{"withinDays":10,"multiplierBps":20000},{"withinDays":15,"multiplierBps":4000}]))
        .bind(json!([{"title":"Migration notes","url":"https://research.invalid/notes","observedOn":due-chrono::Days::new(11),
                "role":"Technical lead","contribution":"Reviewed records.",
                "webpage":{"id":"private-webpage-observation","url":"https://research.invalid/notes",
                "finalUrl":"https://research.invalid/final","observedAt":"2025-10-11T12:00:00Z","title":"Field notes",
                "excerpt":"The DNS incident involved resolver failures."}}]))
        .execute(&pool).await.unwrap();
    let request = json!({"expectedBriefRevision":4,"expectedModel":"gpt-6-luna"});
    assert_eq!(
        api(&path, &me, Some((&format!("{first}e"), &request)))
            .await
            .0,
        HttpStatus::OK
    );
    assert!(worker::next(&pool, Mode::Local, Some(&model))
        .await
        .unwrap());
    let results = api(&path, &me, None).await.1;
    assert_eq!(results["candidateCount"], 28);
    assert_eq!(results["assessedCount"], 8);
    let rows = results["items"].as_array().unwrap();
    assert_eq!(rows[0]["offerId"], portfolio);
    for n in 1..=9 {
        let unaffordable = format!("{tag}-comp{n}");
        assert!(rows.iter().all(|r| r["offerId"] != unaffordable));
    }
    let fit = rows.iter().find(|r| r["offerId"] == portfolio).unwrap();
    assert_eq!(fit["estimate"]["priceMicroCcd"], 40_000_000);
    assert_eq!(fit["status"], "unknown");
    assert!(fit["unknowns"]
        .as_array()
        .unwrap()
        .contains(&json!("alternativeCapacityUnknown")));
    assert!(!fit["unknowns"]
        .as_array()
        .unwrap()
        .contains(&json!("experienceNotSupplied")));
    let source = &fit["alignments"][0]["reference"];
    assert_eq!(source["role"], "Technical lead");
    assert_eq!(
        source["webpage"]["finalUrl"],
        "https://research.invalid/final"
    );
    assert_eq!(
        source["webpage"]["excerpt"],
        "The DNS incident involved resolver failures."
    );
    assert_eq!(source["url"], "https://research.invalid/notes");
    assert_eq!(source["provenance"], "specialistSource");
    assert_eq!(fit["experienceEvidence"][0], *source);
    assert_eq!(calls.load(Ordering::SeqCst), 3);

    // The local catalogue cannot certify a wallet's capacity. It can distinguish
    // these blocked offers from the later candidate whose live checks are unknown.
    // Force equal text relevance so the latter sorts after a whole 64-ID window.
    let field = format!("Controls {tag}");
    let late = format!("{tag}-z-qualified");
    sqlx::query("UPDATE public.market_briefs SET revision=5,title='Quasar',description='Obsidian',criteria='Amethyst',deadline=$2 WHERE id=$1")
        .bind(&brief).bind(due).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO public.market_brief_requirements VALUES($1,5,$2)")
        .bind(&brief)
        .bind(json!({"specialty":field,"estimatedMinutes":60}))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO public.market_offers(id,owner_id,owner_name,title,specialty,description,hourly_rate_micro_ccd,qualifications,published)
        SELECT $1||n,'local:specialist','Specialist','Calibration',$2,'Mechanical setup',1000000,'[]'::jsonb,true
        FROM generate_series(1,64) n UNION ALL
        SELECT $3,'local:specialist','Specialist','Calibration',$2,'Mechanical setup',1000000,$4::jsonb,true")
        .bind(format!("{tag}-blocked")).bind(&field).bind(&late).bind(&qualification).execute(&pool).await.unwrap();
    let request = json!({"expectedBriefRevision":5,"expectedModel":"gpt-6-luna"});
    assert_eq!(
        api(&path, &me, Some((&format!("{first}f"), &request)))
            .await
            .0,
        HttpStatus::OK
    );
    assert!(worker::next(&pool, Mode::Local, Some(&model))
        .await
        .unwrap());
    let report = api(&path, &me, None).await.1;
    assert_eq!(report["candidateCount"], 65);
    assert_eq!(report["examinedCount"], 65);
    assert_eq!(report["items"].as_array().unwrap().len(), 8);
    assert_eq!(report["items"][0]["offerId"], late);
    assert_eq!(report["items"][0]["status"], "unknown");
    assert!(report["items"].as_array().unwrap()[1..]
        .iter()
        .all(|row| row["status"] == "infeasible"));
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    // The 65th catalogue revision participates in invalidation even when the
    // brief, result count and first 64 IDs have not changed.
    sqlx::query("UPDATE public.market_offers SET revision=revision+1 WHERE id=$1")
        .bind(&late)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(api(&path, &me, None).await.1["status"], "stale");
}

#[test]
fn candidate_wallet_freshness_tracks_material_checks_across_blocks() {
    let offer = Candidate {
        id: "first".into(),
        revision: 1,
        title: "Project review".into(),
        description: String::new(),
        specialist_id: String::new(),
        specialty: String::new(),
        hourly_rate_micro_ccd: 100,
        deadline_rates: DbJson(Vec::new()),
        evidence: DbJson(Vec::new()),
        qualifications: DbJson(Vec::new()),
    };
    let mut items = vec![(
        offer,
        Eligibility {
            status: "feasible",
            result: Fit::default(),
            finalized_block: Some("one".into()),
            checked_at: None,
            programmes: vec![],
            holder_proof: "presentationRequiredAtBooking",
            preferred_policies: vec![],
        },
    )];
    let previous = gate_hash(&items);
    items[0].1.finalized_block = Some("two".into());
    items[0].1.checked_at = Some(Utc::now());
    assert_eq!(gate_hash(&items), previous);
    items[0].1.result.blockers.push("insufficientCapacity");
    assert_ne!(gate_hash(&items), previous);
    items[0].1.result.blockers.clear();
    items[0].1.programmes.push(Programme {
        policy_id: "policy".into(),
        issuer_key: "issuer".into(),
        registry: "registry".into(),
        qualification_code: "qualification".into(),
        registry_evidence: RegistryEvidence::Mismatch,
    });
    assert_ne!(gate_hash(&items), previous);
}
