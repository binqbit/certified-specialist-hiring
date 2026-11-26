use super::*;
use crate::market::http_test::{api, serve, session};
use axum::routing::post;
use reqwest::StatusCode as HttpStatus;
use std::sync::atomic::{AtomicUsize, Ordering};

fn answer() -> Value {
    json!({"advice":"seekClarification","alignments":[{"point":0,"source":0}],"unansweredPoints":[1]})
}

#[test]
fn only_server_facts_survive_a_research_recommendation() {
    let source = json!({"kind":"portfolio","title":"TIFF samples","url":"https://private.invalid/project",
        "role":"Designer","contribution":"Prepared print proofs","excerpt":"Three test prints were archived",
        "observedOn":"2026-11-01","webpage":{"id":"private-page-id","url":"https://begin.invalid","finalUrl":"https://end.invalid","title":"Print case","excerpt":"Four trims were corrected.","observedAt":"2026-11-02T12:00:00Z"},"github":{"repository":"private-handle/name","author":"sensitive-user","kind":"pullRequest","state":"closed"}});
    let mut ctx = json!({"role":"specialist","revision":1,"shared":{"brief":{
        "title":"Inspect proofs","description":"Deliver a TIFF. Confirm the paper stock.","criteria":"Check the trim."}},
        "assessment":{"role":"specialist","recommendation":"renegotiate","summary":"The rate exceeds your policy.",
        "findings":[{"state":"blocker","topic":"terms","detail":"The private limit is 987654321."}],"sources":[source]}});
    let report = report::Report::new(&ctx);
    let schema = report.schema();
    let pair = &schema["properties"]["alignments"]["items"]["properties"];
    assert_eq!(pair["source"]["maximum"], 0);
    assert_eq!(pair["point"]["maximum"], 3);
    let prompt = report.input().to_string();
    assert!(prompt.contains("Prepared print proofs") && prompt.contains("Three test prints"));
    assert!(prompt.contains("Four trims were corrected."));
    for private in [
        "private-page-id",
        "begin.invalid",
        "end.invalid",
        "private.invalid",
        "private-handle",
        "sensitive-user",
        "987654321",
    ] {
        assert!(!prompt.contains(private));
    }
    assert_eq!(
        report.resolve(answer()).unwrap()["recommendation"],
        "renegotiate"
    );
    ctx["assessment"]["recommendation"] = json!("reviewQuote");
    let report = report::Report::new(&ctx);
    assert_eq!(
        report.resolve(answer()).unwrap()["recommendation"],
        "requestClarification"
    );
    for (field, invalid) in [
        ("advice", json!("approve")),
        ("unansweredPoints", json!([0])),
        ("unansweredPoints", json!([999])),
        ("alignments", json!([{"point":0,"source":123}])),
        (
            "alignments",
            json!([{"point":0,"source":0},{"point":0,"source":0}]),
        ),
    ] {
        let mut v = answer();
        v[field] = invalid;
        assert!(report.resolve(v).is_err());
    }
}

#[tokio::test]
#[ignore = "requires migrated disposable PostgreSQL in CSH_TEST_DATABASE_URL"]
async fn private_proposal_research_does_not_authorize_negotiation() {
    let pool = PgPool::connect(&std::env::var("CSH_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    crate::market::seed_local(&pool).await.unwrap();
    let origin = serve(crate::market::router(pool.clone(), Mode::Local)).await;
    let buyer = session(&pool, "local:client").await;
    let seller = session(&pool, "local:specialist").await;
    let outsider = session(&pool, "local:observer").await;
    let tag = format!("evidence-{:x}", rand::random::<u64>());
    let due = (Utc::now().date_naive() + chrono::Days::new(10)).to_string();
    let brief=api(&format!("{origin}/api/briefs"),&buyer,Some((&format!("{tag}-brief"),&json!({
        "title":"Resolve duplicates","description":"Review our CSV. Summarize data quality.","criteria":"Deliver a list of duplicate IDs.",
        "budgetMicroCcd":15743210,"deadline":due,"requirements":{"sharedEvidence":[{"title":"Field inventory",
            "observedOn":"2024-01-01","url":"https://private.invalid/file","excerpt":"Rows include a unique ID."}]}
    })))).await;
    assert_eq!(brief.0, HttpStatus::OK, "{}", brief.1);
    let created=api(&format!("{origin}/api/proposals"),&buyer,Some((&format!("{tag}-share"),&json!({
        "briefId":brief.1["id"],"briefRevision":1,"offerId":"sample-data-quality","offerRevision":1
    })))).await;
    assert_eq!(created.0, HttpStatus::OK, "{}", created.1);
    let id = created.1["id"].as_str().unwrap();
    let resource = format!("{origin}/api/proposals/{id}");
    let path = format!("{resource}/agent/research");
    let before = api(&resource, &buyer, None).await.1;
    let input = json!({"expectedProposalRevision":1,"expectedModel":"gpt-6-luna"});
    assert_eq!(api(&path, &outsider, None).await.0, HttpStatus::NOT_FOUND);
    assert_eq!(
        api(&path, &outsider, Some((&tag, &input))).await.0,
        HttpStatus::NOT_FOUND
    );
    sqlx::query("UPDATE public.worker_heartbeat SET openai_model=NULL WHERE id=1")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        api(&path, &buyer, Some((&tag, &input))).await.0,
        HttpStatus::SERVICE_UNAVAILABLE
    );

    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let reading = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let observed = reading.clone();
    let resume = release.clone();
    let endpoint=serve(Router::new().route("/responses",post(move |Json(body):Json<Value>|async move{
        let n=seen.fetch_add(1,Ordering::SeqCst);
        assert_eq!(body["store"],false);
        assert_eq!(body["text"]["format"]["name"],"proposal_research");
        let prompt=body["input"][0]["content"].as_str().unwrap();
        let fields:Value=serde_json::from_str(prompt).unwrap();
        assert_eq!(fields["role"],if n==1 {"specialist"} else {"client"});
        assert!(prompt.contains("Field inventory"));
        assert!(prompt.contains("Rows include a unique ID."));
        for private in ["15743210","local:specialist","local:client","https://","private.invalid"]{assert!(!prompt.contains(private));}
        if n == 2 {
            observed.notify_one();
            resume.notified().await;
        }
        Json(json!({"status":"completed","output":[{"type":"message","role":"assistant","status":"completed",
            "content":[{"type":"output_text","text":answer().to_string()}]}]}))
    }))).await;
    let client = provider::Client::for_test(format!("{endpoint}/responses"));
    sqlx::query("UPDATE public.worker_heartbeat SET openai_model=$1,last_seen_at=clock_timestamp() WHERE id=1")
        .bind(client.name()).execute(&pool).await.unwrap();
    let mut wrong = input.clone();
    wrong["expectedModel"] = json!("other");
    assert_eq!(
        api(&path, &buyer, Some((&tag, &wrong))).await.0,
        HttpStatus::CONFLICT
    );
    let started = api(&path, &buyer, Some((&tag, &input))).await;
    assert_eq!(started.0, HttpStatus::OK);
    assert_eq!(api(&path, &buyer, Some((&tag, &input))).await, started);
    assert_eq!(
        api(&path, &buyer, Some((&format!("{tag}-also"), &input))).await,
        started
    );
    assert_eq!(api(&path, &seller, None).await.1["status"], "idle");
    // Reclaim a lease lost before inference.
    sqlx::query("UPDATE public.proposal_research SET status='running',lease=gen_random_uuid(),available_at=clock_timestamp(),attempts=1
        WHERE proposal_id=$1 AND owner_id='local:client'").bind(id).execute(&pool).await.unwrap();
    assert!(worker::next(&pool, Mode::Local, Some(&client))
        .await
        .unwrap());
    // An existing completed comparison is upgraded on its first matching read.
    let owner = crate::identity::stored_actor(Mode::Local, "local:client").unwrap();
    let current = version(&mut pool.acquire().await.unwrap(), &owner, id)
        .await
        .unwrap();
    sqlx::query("UPDATE public.proposal_research SET snapshot=$2 WHERE id=$1::text::uuid")
        .bind(started.1["jobId"].as_str().unwrap())
        .bind(&current.legacy_hash)
        .execute(&pool)
        .await
        .unwrap();
    let client_report = api(&path, &buyer, None).await.1;
    let upgraded: Vec<u8> =
        sqlx::query_scalar("SELECT snapshot FROM public.proposal_research WHERE id=$1::text::uuid")
            .bind(started.1["jobId"].as_str().unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(upgraded, current.hash);
    assert_eq!(client_report["status"], "completed", "{client_report}");
    assert_eq!(
        client_report["report"]["alignments"][0]["source"]["url"],
        "https://private.invalid/file"
    );
    assert_eq!(
        client_report["report"]["recommendation"],
        "requestClarification"
    );
    assert_eq!(api(&path, &seller, None).await.1["status"], "idle");
    let seller_request = api(&path, &seller, Some((&tag, &input))).await;
    assert_eq!(seller_request.0, HttpStatus::OK);
    let specialist = crate::identity::stored_actor(Mode::Local, "local:specialist").unwrap();
    let prior = version(&mut pool.acquire().await.unwrap(), &specialist, id)
        .await
        .unwrap();
    let seller_job = seller_request.1["jobId"].as_str().unwrap();
    sqlx::query("UPDATE public.proposal_research SET snapshot=$2 WHERE id=$1::text::uuid")
        .bind(seller_job)
        .bind(prior.legacy_hash)
        .execute(&pool)
        .await
        .unwrap();
    assert!(worker::next(&pool, Mode::Local, Some(&client))
        .await
        .unwrap());
    // Successful completion of a pre-upgrade job writes the current hash before any GET.
    let completed_hash: Vec<u8> =
        sqlx::query_scalar("SELECT snapshot FROM public.proposal_research WHERE id=$1::text::uuid")
            .bind(seller_job)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(completed_hash, prior.hash);
    let seller_report = api(&path, &seller, None).await.1;
    assert_eq!(seller_report["report"]["role"], "specialist");
    assert_ne!(client_report["jobId"], seller_report["jobId"]);
    assert_eq!(api(&resource, &buyer, None).await.1, before);
    // A changed private budget invalidates only the client's report. Research
    // never creates an intent, negotiation job, quote or model-turn authorization.
    sqlx::query("UPDATE public.market_briefs SET budget_micro_ccd=budget_micro_ccd-1 WHERE id=$1")
        .bind(brief.1["id"].as_str().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let stale = api(&path, &buyer, None).await.1;
    assert_eq!(stale["status"], "stale");
    assert_eq!(stale["reason"], "inputsChanged");
    assert!(stale.get("report").is_none());
    assert_eq!(api(&path, &seller, None).await.1["status"], "completed");
    let mutations:i64=sqlx::query_scalar("SELECT (SELECT count(*) FROM public.agent_jobs WHERE proposal_id=$1)+
        (SELECT count(*) FROM public.agent_model_sessions WHERE proposal_id=$1)+(SELECT count(*) FROM public.market_quotes WHERE proposal_id=$1)")
        .bind(id).fetch_one(&pool).await.unwrap();
    assert_eq!(mutations, 0);
    // A new shared clarification may arrive during inference without increasing
    // the proposal revision. Never publish the now-outdated interpretation.
    assert_eq!(
        api(&path, &buyer, Some((&format!("{tag}-refresh"), &input)))
            .await
            .0,
        HttpStatus::OK
    );
    let changed = async {
        tokio::time::timeout(std::time::Duration::from_secs(10), reading.notified())
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO public.agent_clarifications(proposal_id,proposal_revision,asked_by,topic)
            VALUES($1,1,'local:specialist','scope')",
        )
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
        release.notify_one();
    };
    let (processed, ()) = tokio::join!(worker::next(&pool, Mode::Local, Some(&client)), changed);
    assert!(processed.unwrap());
    let concurrent = api(&path, &buyer, None).await.1;
    assert_eq!(concurrent["status"], "stale", "{concurrent}");
    assert!(concurrent["report"].is_null());
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert_eq!(concurrent["reason"], "inputsChanged");

    let responses = serve(Router::new()
        .route("/declined", post(|| async { HttpStatus::FORBIDDEN }))
        .route("/busy", post(|| async { HttpStatus::SERVICE_UNAVAILABLE }))
        .route("/malformed", post(|| async { Json(json!({"status":"completed","output":[]})) }))
        .route("/unfounded", post(|| async {
            let mut invalid = answer();
            invalid["alignments"] = json!([{"point":0,"source":9999}]);
            Json(json!({"status":"completed","output":[{"type":"message","role":"assistant","status":"completed",
                "content":[{"type":"output_text","text":invalid.to_string()}]}]}))
        }))).await;
    for (route, reason, attempts) in [
        ("declined", "providerRejected", 1),
        ("malformed", "invalidModelOutput", 1),
        ("busy", "providerUnavailable", 3),
        ("unfounded", "invalidEvidence", 1),
    ] {
        let started = api(&path, &buyer, Some((&format!("{tag}-{route}"), &input))).await;
        assert_eq!(started.0, HttpStatus::OK, "{}", started.1);
        let controlled = provider::Client::for_test(format!("{responses}/{route}"));
        for n in 1..=attempts {
            assert!(worker::next(&pool, Mode::Local, Some(&controlled))
                .await
                .unwrap());
            let outcome = api(&path, &buyer, None).await.1;
            assert_eq!(outcome["jobId"], started.1["jobId"]);
            assert_eq!(
                outcome["status"],
                if n == attempts { "failed" } else { "pending" }
            );
            assert_eq!(outcome["reason"], reason);
            assert!(outcome["report"].is_null());
            if n < attempts {
                sqlx::query("UPDATE public.proposal_research SET available_at=clock_timestamp() WHERE id=$1::text::uuid")
                    .bind(started.1["jobId"].as_str().unwrap()).execute(&pool).await.unwrap();
            }
        }
    }
    // Later edits do not erase the reason that a comparison was refused.
    sqlx::query("UPDATE public.market_briefs SET budget_micro_ccd=budget_micro_ccd-1 WHERE id=$1")
        .bind(brief.1["id"].as_str().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let preserved = api(&path, &buyer, None).await.1;
    assert_eq!(preserved["status"], "failed");
    assert_eq!(preserved["reason"], "invalidEvidence");
    assert_eq!(preserved["inputsChanged"], true);
    assert!(!worker::next(&pool, Mode::Local, Some(&client))
        .await
        .unwrap());
    // Recreate a report reviewed while its unchanged deadline was still in
    // the booking window, then read it after that date. Both gates come from
    // the real local matcher; the proposal, role, budget and workload match.
    let in_window = assessment::assessed_context(&pool, &specialist, id, None)
        .await
        .unwrap();
    // Give the same service a separate open invitation that just crossed its deadline.
    let expired_id: String = sqlx::query_scalar("WITH prior AS (
        INSERT INTO public.market_briefs(owner_id,title,description,criteria,budget_micro_ccd,deadline)
        SELECT owner_id,title,description,criteria,budget_micro_ccd,(now() AT TIME ZONE 'UTC')::date-1
        FROM public.market_briefs WHERE id=$2 RETURNING id,deadline)
        INSERT INTO public.market_proposals
        (client_id,specialist_id,offer_id,offer_revision,offer_title,specialist_name,qualifications,
         required_qualification,brief_id,brief_revision,title,description,criteria,deadline,status)
        SELECT client_id,specialist_id,offer_id,offer_revision,offer_title,specialist_name,qualifications,
            required_qualification,prior.id,brief_revision,title,description,criteria,
            prior.deadline,'invited' FROM public.market_proposals p CROSS JOIN prior WHERE p.id=$1 RETURNING id")
        .bind(id).bind(brief.1["id"].as_str().unwrap()).fetch_one(&pool).await.unwrap();
    let expired_path = format!("{origin}/api/proposals/{expired_id}/agent/research");
    let mut expired = assessment::assessed_context(&pool, &specialist, &expired_id, None)
        .await
        .unwrap();
    assert!(expired["eligibility"]["blockers"]
        .as_array()
        .unwrap()
        .contains(&json!("outsideBookingWindow")));
    let snapshot = fingerprint(&expired, &expired["workHistory"]);
    expired["eligibility"] = in_window["eligibility"].clone();
    sqlx::query("INSERT INTO public.proposal_research(proposal_id,owner_id,model,snapshot,status,gate_hash,report,checked_at)
        VALUES($1,$2,$3,$4,'completed',$5,$6,now()-interval '2 days')")
        .bind(&expired_id).bind(&specialist.id).bind(client.name()).bind(snapshot).bind(gate_hash(&expired))
        .bind(&expired["assessment"]).execute(&pool).await.unwrap();
    let before_read = calls.load(Ordering::SeqCst);
    for _ in 0..2 {
        let outcome = api(&expired_path, &seller, None).await.1;
        assert_eq!(outcome["status"], "stale");
        assert_eq!(outcome["reason"], "eligibilityChanged");
        assert!(outcome["report"].is_null());
    }
    assert!(!worker::next(&pool, Mode::Local, Some(&client))
        .await
        .unwrap());
    assert_eq!(calls.load(Ordering::SeqCst), before_read);
}

#[test]
fn live_gate_ignores_new_blocks_but_invalidates_changed_capacity_or_qualification() {
    let known = json!({"eligibility":{"status":"feasible","blockers":[],"unknowns":[],"checkedAt":"yesterday"},
        "assessment":{"recommendation":"reviewQuote","findings":[{"state":"known","topic":"booking","detail":"Capacity available"}],
        "finalizedBlock":"abc","checkedAt":"yesterday"}});
    let digest = gate_hash(&known);
    let mut later = known.clone();
    later["assessment"]["finalizedBlock"] = json!("def");
    later["eligibility"]["checkedAt"] = json!("today");
    assert_eq!(gate_hash(&later), digest);
    for (status, blockers, unknowns) in [
        ("infeasible", json!(["insufficientCapacity"]), json!([])),
        ("unknown", json!([]), json!(["registryUnavailable"])),
    ] {
        later["eligibility"] = json!({"status":status,"blockers":blockers,"unknowns":unknowns});
        assert_ne!(gate_hash(&later), digest);
    }
}

#[test]
fn read_only_snapshot_uses_material_inputs_independently_of_mandates() {
    let mut ctx = json!({"revision":1,"role":"specialist","shared":{"offer":{"id":"sample"}},
        "settings":{"maxMinutes":120,"canClarify":false,"expiresAt":null},
        "workHistory":{"workload":[2,120]}});
    let saved = fingerprint(&ctx, &ctx["workHistory"]);
    let legacy = legacy_fingerprint(&ctx, &ctx["workHistory"]);
    assert_eq!(verified_material_hash(&ctx, &legacy), Some(saved.clone()));
    ctx["settings"]["canClarify"] = json!(true);
    ctx["settings"]["expiresAt"] = json!("2026-12-26T12:00:00Z");
    ctx["settings"]["mandateRevision"] = json!(4);
    ctx["finalizedBooking"] = json!({"state":{"request":{"status":"Pending"},"observedAt":99}});
    assert_eq!(verified_material_hash(&ctx, &saved), Some(saved.clone()));
    for (field, next) in [
        ("workHistory", json!({"workload":[3,240]})),
        ("settings", json!({"maxMinutes":121})),
        ("private", json!({"remainingBudgetMicroCcd":1})),
        (
            "finalizedBooking",
            json!({"state":{"request":{"status":"Confirmed"}}}),
        ),
    ] {
        let mut changed = ctx.clone();
        changed[field] = next;
        assert!(
            verified_material_hash(&changed, &saved).is_none(),
            "{field}"
        );
    }
}

#[test]
fn a_partial_chain_read_can_be_rechecked_without_discarding_a_report() {
    for codes in [
        json!(["registryUnavailable"]),
        json!(["offerNotChecked"]),
        json!(["capacityUnknown"]),
    ] {
        let ctx = json!({"assessment":{"finalizedBlock":"block"},"eligibility":{"unknowns":codes}});
        assert!(eligibility_read_incomplete(&ctx));
    }
    assert!(eligibility_read_incomplete(
        &json!({"assessment":{"finalizedBlock":null}})
    ));
    assert!(!eligibility_read_incomplete(
        &json!({"assessment":{"finalizedBlock":"block"},
        "eligibility":{"blockers":["insufficientCapacity"],"unknowns":["effortNeeded"]}})
    ));
}
