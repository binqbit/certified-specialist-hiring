use super::*;
use crate::market::agents::provider::Client;
use axum::routing::post;
use reqwest::Method;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::{net::TcpListener, sync::Notify};

async fn serve(app: Router) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    (
        origin,
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        }),
    )
}

struct Participant {
    http: reqwest::Client,
    cookie: String,
    origin: String,
    id: &'static str,
}

impl Participant {
    async fn new(pool: &PgPool, origin: &str, id: &'static str) -> Self {
        let token = rand::random::<[u8; 32]>();
        sqlx::query(
            "INSERT INTO public.web_sessions(token_hash,actor_id,expires_at)
          VALUES(sha256($1),$2,clock_timestamp()+interval '1 hour')",
        )
        .bind(token.as_ref())
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
        Self {
            http: reqwest::Client::new(),
            cookie: format!("csh_session={}", hex::encode(token)),
            origin: origin.to_owned(),
            id,
        }
    }

    async fn call(&self, method: Method, path: &str, input: Option<Value>) -> Value {
        let mut request = self
            .http
            .request(method, format!("{}/api{path}", self.origin))
            .header("origin", &self.origin)
            .header("cookie", &self.cookie)
            .header("x-csh-actor", self.id)
            .header("x-csh-request", "1")
            .header("idempotency-key", format!("test-{}", rand::random::<u64>()));
        if let Some(input) = input {
            request = request
                .header("Content-Type", "application/json")
                .body(input.to_string());
        }
        let res = request.send().await.unwrap();
        let status = res.status();
        let value: Value = serde_json::from_slice(&res.bytes().await.unwrap()).unwrap();
        assert!(status.is_success(), "{path}: {value}");
        value
    }

    async fn opt(&self, agent: &str, revision: i32, enabled: bool) -> Value {
        let observed = self
            .call(Method::GET, &format!("{agent}/context"), None)
            .await;
        let model = &observed["modelNegotiation"]["availableModel"];
        let input = json!({
            "enabled": enabled, "expectedModel": model, "expectedProposalRevision": revision,
            "expectedPolicyRevision": 1, "expectedMandateRevision": 1
        });
        self.call(Method::POST, &format!("{agent}/model"), Some(input))
            .await
    }
}

#[derive(Default)]
struct MockProvider {
    calls: AtomicUsize,
    started: Notify,
    resume: Notify,
}

async fn model_response(
    State(mock): State<Arc<MockProvider>>,
    Json(body): Json<Value>,
) -> Json<Value> {
    assert_eq!(body["text"]["format"]["name"], "negotiation_turn");
    let input: Value = serde_json::from_str(body["input"][0]["content"].as_str().unwrap()).unwrap();
    assert_eq!(input["eligibility"]["mode"], "synthetic");
    assert!(input["offer"]["hourlyRateMicroCcd"].as_i64().unwrap() > 0);
    assert!(!input.to_string().contains("local:"));
    let terms = |kind: &str, price: i64| {
        json!({
            "kind": kind, "priceMicroCcd": price, "minutes": 45, "deadline": input["brief"]["deadline"]
        })
    };
    let action = match mock.calls.fetch_add(1, Ordering::SeqCst) {
        0 => {
            assert_eq!(input["role"], "specialist");
            assert!(!input.to_string().contains("15000000"));
            terms("proposeQuote", 10_000_000)
        }
        1 => {
            assert_eq!(input["clientBudget"]["remainingBudgetMicroCcd"], 15_000_000);
            terms("proposeCounteroffer", 9_000_000)
        }
        3 => {
            mock.started.notify_one();
            mock.resume.notified().await;
            terms("proposeQuote", 8_000_000)
        }
        4 => json!({"kind":"quoteAtPublishedRate","minutes":60}),
        _ => json!({"kind": "requestOwnerReview", "reason": "reviewTerms"}),
    };
    let decision = json!({"explanation": "Private analysis of these terms.", "action": action});
    Json(json!({"status": "completed", "output": [{
        "type": "message", "role": "assistant", "status": "completed",
        "content": [{"type": "output_text", "text": decision.to_string()}]
    }]}))
}

#[tokio::test]
#[ignore = "requires migrated disposable PostgreSQL in CSH_TEST_DATABASE_URL"]
async fn model_negotiates_with_two_owners_and_stops_after_revocation() {
    let pool = PgPool::connect(&std::env::var("CSH_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let (base, api_server) = serve(crate::market::router(pool.clone(), Mode::Local)).await;
    crate::market::seed_local(&pool).await.unwrap();
    let client = Participant::new(&pool, &base, "local:client").await;
    let seller = Participant::new(&pool, &base, "local:specialist").await;
    let due = (Utc::now().date_naive() + chrono::Days::new(10)).to_string();
    let brief = client
        .call(
            Method::POST,
            "/briefs",
            Some(json!({"title":"CSV review","description":"Review the file",
        "criteria":"Report duplicates","budgetMicroCcd":15000000,"deadline":due})),
        )
        .await;
    let proposal = client
        .call(
            Method::POST,
            "/proposals",
            Some(json!({"briefId":brief["id"],"briefRevision":1,
        "offerId":"sample-data-quality","offerRevision":1})),
        )
        .await;
    let path = format!("/proposals/{}", proposal["id"].as_str().unwrap());
    let agent = format!("{path}/agent");
    let mock = Arc::new(MockProvider::default());
    let fixture = Router::new()
        .route("/v1/responses", post(model_response))
        .with_state(mock.clone());
    let (provider, server) = serve(fixture).await;
    let model = Client::for_test(format!("{provider}/v1/responses"));
    sqlx::query("UPDATE public.worker_heartbeat SET last_seen_at=clock_timestamp(),openai_model=$1 WHERE id=1")
        .bind(model.name()).execute(&pool).await.unwrap();
    for who in [&client, &seller] {
        who.call(
            Method::PUT,
            &format!("{agent}/policy"),
            Some(
                json!({"expectedProposalRevision":1,"expectedPolicyRevision":0,
            "minPriceMicroCcd":1,"maxPriceMicroCcd":14000000,"maxMinutes":60,"latestDeadline":due}),
            ),
        )
        .await;
        let mandate = json!({
            "expectedProposalRevision": 1, "expectedPolicyRevision": 1, "expectedMandateRevision": 0,
            "allowProposeQuote": true, "expiresAt": Utc::now() + chrono::Duration::hours(1)
        });
        who.call(Method::PUT, &format!("{agent}/mandate"), Some(mandate))
            .await;
    }
    assert_eq!(client.opt(&agent, 1, true).await["remainingTurns"], 3);
    assert_eq!(seller.opt(&agent, 1, true).await["remainingTurns"], 2);
    for _ in 0..3 {
        assert!(next(&pool, Mode::Local, Some(&model)).await.unwrap());
    }
    let p = client.call(Method::GET, &path, None).await;
    assert_eq!(p["revision"], 3);
    assert_eq!(p["versions"][1]["proposedBy"], "clientAgent");
    for quote in p["versions"].as_array().unwrap() {
        assert_eq!(quote["clientApproved"], false);
        assert_eq!(quote["specialistApproved"], false);
    }
    let own = seller
        .call(Method::GET, &format!("{agent}/context"), None)
        .await;
    assert_eq!(own["ownerReviews"][0]["terms"]["priceMicroCcd"], 9000000);
    assert_eq!(own["modelNegotiation"]["enabled"], false);
    assert!(client
        .call(Method::GET, &format!("{agent}/context"), None)
        .await["ownerReviews"]
        .as_array()
        .unwrap()
        .is_empty());
    // Lose the acknowledgement after the first worker committed the business effect.
    let jobs = seller
        .call(Method::GET, &format!("{agent}/jobs"), None)
        .await;
    let first = jobs["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["receipt"]["kind"] == "proposeQuote")
        .unwrap();
    sqlx::query(
        "UPDATE public.agent_jobs SET status='running',lease=gen_random_uuid(),finished_at=NULL,attempts=3,
       available_at=clock_timestamp() WHERE id=$1::text::uuid",
    )
    .bind(first["jobId"].as_str())
    .execute(&pool)
    .await
    .unwrap();
    assert!(next(&pool, Mode::Local, Some(&model)).await.unwrap());
    assert_eq!(mock.calls.load(Ordering::SeqCst), 3);

    seller.opt(&agent, 3, true).await;
    let running = tokio::spawn({
        let pool = pool.clone();
        let model = model.clone();
        async move { next(&pool, Mode::Local, Some(&model)).await }
    });
    tokio::time::timeout(Duration::from_secs(8), mock.started.notified())
        .await
        .unwrap();
    seller.opt(&agent, 3, false).await;
    seller.opt(&agent, 3, true).await; // a new generation, even at the same proposal/mandate revisions
    mock.resume.notify_one();
    assert!(running.await.unwrap().unwrap());
    assert_eq!(seller.call(Method::GET, &path, None).await["revision"], 3);
    let jobs = seller
        .call(Method::GET, &format!("{agent}/jobs"), None)
        .await;
    assert!(jobs["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|j| j["status"] == "stale"));
    // Reconfiguration requires fresh opt-in and never calls the previously authorized provider.
    sqlx::query("UPDATE public.worker_heartbeat SET openai_model='different-model',last_seen_at=clock_timestamp() WHERE id=1")
        .execute(&pool).await.unwrap();
    let ctx = seller
        .call(Method::GET, &format!("{agent}/context"), None)
        .await;
    assert_eq!(ctx["modelNegotiation"]["enabled"], false);
    assert_eq!(ctx["modelNegotiation"]["authorizedModel"], model.name());
    seller.opt(&agent, 3, true).await;
    while next(&pool, Mode::Local, Some(&model)).await.unwrap() {}
    assert_eq!(mock.calls.load(Ordering::SeqCst), 4);
    assert_eq!(seller.call(Method::GET, &path, None).await["revision"], 3);
    sqlx::query("UPDATE public.worker_heartbeat SET last_seen_at=clock_timestamp(),openai_model=$1 WHERE id=1")
        .bind(model.name()).execute(&pool).await.unwrap();
    seller.opt(&agent, 3, true).await;
    // Reclaim a turn whose third worker died after dispatch and before freezing.
    let reclaimed = sqlx::query("UPDATE public.agent_jobs SET status='running',lease=gen_random_uuid(),
            attempts=3,available_at=clock_timestamp() WHERE proposal_id=$1 AND owner_id=$2 AND status='pending' AND action IS NULL")
        .bind(proposal["id"].as_str()).bind(seller.id).execute(&pool).await.unwrap();
    assert_eq!(reclaimed.rows_affected(), 1);
    assert!(next(&pool, Mode::Local, Some(&model)).await.unwrap());
    assert_eq!(mock.calls.load(Ordering::SeqCst), 4);
    let jobs = seller
        .call(Method::GET, &format!("{agent}/jobs"), None)
        .await;
    assert_eq!(jobs["items"][0]["failure"], "modelFailed");
    // A supported effort at the published rate can exceed this owner's price mandate.
    // Reuse the same transaction gate as a custom numeric draft, with no shared quote.
    let brief = client.call(Method::POST, "/briefs", Some(json!({"title":"One-hour CSV review",
        "description":"One fixed 60-minute review at the published rate.","criteria":"Report duplicate rows.",
        "budgetMicroCcd":100000000,"deadline":due}))).await;
    let invitation = client
        .call(
            Method::POST,
            "/proposals",
            Some(json!({"briefId":brief["id"],
        "briefRevision":1,"offerId":"sample-data-quality","offerRevision":1})),
        )
        .await;
    let path = format!("/proposals/{}", invitation["id"].as_str().unwrap());
    let agent = format!("{path}/agent");
    seller.call(Method::PUT, &format!("{agent}/policy"), Some(json!({"expectedProposalRevision":1,
        "expectedPolicyRevision":0,"minPriceMicroCcd":1,"maxPriceMicroCcd":1000000,"maxMinutes":60,"latestDeadline":due}))).await;
    seller
        .call(
            Method::PUT,
            &format!("{agent}/mandate"),
            Some(json!({"expectedProposalRevision":1,
        "expectedPolicyRevision":1,"expectedMandateRevision":0,"allowProposeQuote":true,
        "expiresAt":Utc::now()+chrono::Duration::hours(1)})),
        )
        .await;
    seller.opt(&agent, 1, true).await;
    assert!(next(&pool, Mode::Local, Some(&model)).await.unwrap());
    let jobs = seller
        .call(Method::GET, &format!("{agent}/jobs"), None)
        .await;
    let job = &jobs["items"][0];
    assert_eq!(job["status"], "completed");
    assert_eq!(job["receipt"]["outcome"], "draft");
    assert_eq!(job["receipt"]["reason"], "outsidePolicy");
    assert_eq!(job["receipt"]["terms"]["minutes"], 60);
    assert!(job["receipt"]["terms"]["priceMicroCcd"].as_i64().unwrap() > 1000000);
    let private = seller
        .call(Method::GET, &format!("{agent}/context"), None)
        .await;
    assert_eq!(private["ownerReviews"][0]["terms"], job["receipt"]["terms"]);
    assert_eq!(private["modelNegotiation"]["enabled"], false);
    let shared = client.call(Method::GET, &path, None).await;
    assert_eq!(shared["revision"], 1);
    assert_eq!(shared["versions"], json!([]));
    assert_eq!(mock.calls.load(Ordering::SeqCst), 5);
    server.abort();
    api_server.abort();
}
