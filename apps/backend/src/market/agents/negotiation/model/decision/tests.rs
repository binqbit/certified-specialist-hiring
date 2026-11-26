use super::*;
fn snapshot(role: &str) -> Value {
    let due = (Utc::now().date_naive() + chrono::Days::new(10)).to_string();
    json!({"role":role,"revision":4,
       "shared":{"brief":{"title":"CSV review","clientId":"local:buyer","evidence":[{"title":"Brief source","url":"https://secret.invalid/brief"}]},
                 "offer":{"specialistId":"local:seller","title":"QA","evidence":[{"title":"Allowed evidence","url":"https://secret.invalid/source"}]},
                 "quotes":[{"revision":4,"priceMicroCcd":70,"minutes":10,"deadline":due,"scope":"Fixed work","criteria":"Review"}],
                 "clarifications":[{"id":"private-question-id","proposalRevision":4,"askedBy":"local:buyer","topic":"scope","answer":null}],
                 "qualifications":{"listed":[{"issuer":"Test issuer","title":"Audit","url":"https://secret.invalid/credential"}],"holderProof":"notEvaluated"}},
       "settings":{"policyRevision":3,"mandateRevision":2,"canProposeQuote":true,"canClarify":true,
                   "minPriceMicroCcd":1,"maxPriceMicroCcd":100000000,"maxMinutes":60,"latestDeadline":due},
       "private":{"remainingBudgetMicroCcd":6192,"matching":{"estimatedMinutes":15,"sharedEvidence":[{"url":"https://secret.invalid/private"}]}},
       "finalizedBooking":{"privateField":"never export"}})
}

#[test]
fn review_cannot_describe_an_over_budget_quote_as_affordable() {
    let mut snapshot = snapshot("client");
    snapshot["shared"]["quotes"][0]["priceMicroCcd"] = json!(72_000_000);
    snapshot["private"]["remainingBudgetMicroCcd"] = json!(65_000_000);
    let ctx = Context::new(&snapshot);
    let false_review = json!({"action":{"kind":"requestOwnerReview","reason":"reviewTerms"},
                                 "explanation":"The quoted terms fit your budget."});
    let (intent, summary) = ctx.parse(false_review, &snapshot).unwrap();
    assert_eq!(json!(intent)["reason"], "ownerDecision");
    assert!(summary.contains("72 CCD exceeds your remaining budget of 65 CCD"));
    assert_eq!(
        ctx.input["currentQuoteLimitIssue"],
        "The quoted price of 72 CCD exceeds your remaining budget of 65 CCD."
    );
    snapshot["role"] = json!("specialist");
    assert!(Context::new(&snapshot).input["currentQuoteLimitIssue"].is_null());
}

#[test]
fn genuine_missing_evidence_and_testnet_booking_blocks_survive_owner_review() {
    let mut state = snapshot("client");
    state["shared"]["clarifications"] = json!([]);
    state["private"]["remainingBudgetMicroCcd"] = json!(1);
    let explanation =
        "An unresolved source is needed to assess the requested acceptance criterion.";
    let ctx = Context::new(&state);
    let (intent, summary) = ctx.parse(json!({"action":{"kind":"requestOwnerReview","reason":"missingEvidence"},"explanation":explanation}), &state).unwrap();
    assert_eq!(json!(intent)["reason"], "missingEvidence");
    assert_eq!(summary, explanation);

    state["private"]["remainingBudgetMicroCcd"] = json!(100);
    let terms = state["shared"]["quotes"][0].clone();
    for (blockers, unknowns) in [
        (json!(["insufficientCapacity"]), json!([])),
        (json!([]), json!(["capacityUnknown"])),
    ] {
        state["eligibility"] = json!({"mode":"testnet","blockers":blockers,"unknowns":unknowns});
        let ctx = Context::new(&state);
        let (intent, summary) = ctx.parse(json!({"action":{"kind":"proposeCounteroffer","priceMicroCcd":terms["priceMicroCcd"],"minutes":terms["minutes"],"deadline":terms["deadline"]},"explanation":"Everything is verified."}), &state).unwrap();
        assert_eq!(json!(intent)["reason"], "missingEvidence");
        assert!(summary.contains("Resolve the outstanding Testnet booking eligibility checks"));
    }
}

#[test]
fn numeric_turn_uses_the_eligibility_checks_for_its_mode() {
    let mut s = snapshot("specialist");
    s["assessment"] = json!({"findings":[
        {"topic":"qualification","state":"unknown","detail":"Booking requires a programme"},
        {"topic":"requirement","state":"blocker","detail":"Scope does not fit"}]});
    s["eligibility"] = json!({"mode":"synthetic","blockers":["qualificationRequired"],
                            "unknowns":["effortNeeded"]});
    let ctx = Context::new(&s);
    assert_eq!(ctx.input["eligibility"], json!({"mode":"synthetic"}));
    assert_eq!(
        ctx.input["ownerFindings"],
        json!([s["assessment"]["findings"][1]])
    );
    s["eligibility"]["mode"] = json!("testnet");
    assert_eq!(Context::new(&s).input["eligibility"], s["eligibility"]);
}

#[test]
fn opening_quote_and_review_permissions_match_the_proposal_stage() {
    let mut invitation = snapshot("specialist");
    invitation["shared"]["quotes"] = json!([]);
    invitation["shared"]["clarifications"] = json!([]);
    invitation["settings"]["canClarify"] = json!(false);
    let quote_due = (Utc::now().date_naive() + chrono::Days::new(10)).to_string();
    let quote = json!({"action":{"kind":"proposeQuote","minutes":60,"priceMicroCcd":60000000,
                        "deadline":quote_due},"explanation":"The scoped review takes one hour."});
    let mut review = json!({"action":{"kind":"requestOwnerReview","reason":"reviewTerms"},
                            "explanation":"Review the quote."});
    let ctx = Context::new(&invitation);
    let (schema, actions) = ctx.schema_and_actions();
    assert_eq!(actions, ["proposeQuote", "requestOwnerReview"]);
    assert!(ctx
        .instructions(&actions)
        .ends_with("proposeQuote, requestOwnerReview."));
    assert!(!schema.to_string().contains("reviewTerms"));
    assert!(ctx.parse(quote.clone(), &invitation).is_ok());
    assert!(ctx.parse(review.clone(), &invitation).is_err());
    review["action"]["reason"] = json!("missingEvidence");
    assert!(ctx.parse(review, &invitation).is_ok());

    invitation["settings"]["canProposeQuote"] = json!(false);
    let ctx = Context::new(&invitation);
    let (_, actions) = ctx.schema_and_actions();
    assert_eq!(actions, ["requestOwnerReview"]);
    assert!(ctx.parse(quote, &invitation).is_err());
}

#[test]
fn rate_action_requires_explicit_effort_and_prices_it_at_the_published_date() {
    let mut state = snapshot("specialist");
    state["shared"]["quotes"] = json!([]);
    state["shared"]["clarifications"] = json!([]);
    state["shared"]["brief"]["deadline"] = state["settings"]["latestDeadline"].clone();
    state["shared"]["offer"]["hourlyRateMicroCcd"] = json!(75_000_000);
    state["shared"]["offer"]["deadlineRates"] = json!([{"withinDays":30,"multiplierBps":12000}]);
    let choose = |minutes: i32| json!({"action":{"kind":"quoteAtPublishedRate","minutes":minutes},"explanation":"Estimate from the described work."});
    let ctx = Context::new(&state);
    assert!(ctx.schema_and_actions().1.contains(&"quoteAtPublishedRate"));
    for (minutes, price) in [(15, 22_500_000), (60, 90_000_000)] {
        let (intent, _) = ctx.parse(choose(minutes), &state).unwrap();
        assert_eq!(json!(intent)["kind"], "proposeQuote");
        assert_eq!(json!(intent)["minutes"], minutes);
        assert_eq!(json!(intent)["priceMicroCcd"], price);
    }
    let mut injected = choose(60);
    injected["action"]["priceMicroCcd"] = json!(80_000_000);
    assert!(ctx.parse(injected, &state).is_err());

    state["settings"]["maxMinutes"] = json!(47);
    let ctx = Context::new(&state);
    assert!(ctx.input["counterofferOption"].is_null());
    let mut missing_effort = choose(15);
    missing_effort["action"]
        .as_object_mut()
        .unwrap()
        .remove("minutes");
    assert!(ctx.parse(missing_effort, &state).is_err());
    assert!(ctx.parse(choose(48), &state).is_err());
    state["settings"]["maxPriceMicroCcd"] = json!(22_499_999);
    let (draft, summary) = Context::new(&state).parse(choose(15), &state).unwrap();
    assert_eq!(json!(draft)["priceMicroCcd"], 22_500_000);
    assert!(summary.contains("outside your authorized price range"));
}

#[test]
fn counteroffer_option_preserves_work_and_keeps_the_spending_ceiling_private() {
    let choose = json!({"action":{"kind":"useCounterofferOption"},"explanation":"An opening bid for the same work."});
    let mut state = snapshot("client");
    state["shared"]["clarifications"] = json!([]);
    state["shared"]["quotes"][0]["priceMicroCcd"] = json!(80_000_000);
    state["settings"]["minPriceMicroCcd"] = json!(60_000_000);
    state["settings"]["maxPriceMicroCcd"] = json!(70_000_000);
    state["private"]["remainingBudgetMicroCcd"] = json!(65_000_000);
    let ctx = Context::new(&state);
    let (intent, _) = ctx.parse(choose.clone(), &state).unwrap();
    assert_eq!(json!(intent)["kind"], "proposeCounteroffer");
    assert_eq!(json!(intent)["priceMicroCcd"], 60_000_000);
    assert_eq!(json!(intent)["minutes"], 10);
    let reference = ctx.input["counterofferOption"].clone();
    state["private"]["remainingBudgetMicroCcd"] = json!(64_000_000);
    state["settings"]["maxPriceMicroCcd"] = json!(75_000_000);
    assert_eq!(Context::new(&state).input["counterofferOption"], reference);
    state["private"]["remainingBudgetMicroCcd"] = json!(59_999_999);
    assert!(Context::new(&state).input["counterofferOption"].is_null());
    state["private"]["remainingBudgetMicroCcd"] = json!(65_000_000);
    state["settings"]["maxMinutes"] = json!(9);
    assert!(Context::new(&state).parse(choose, &state).is_err());
}

#[test]
fn counteroffer_schema_respects_the_remaining_budget_and_expired_date() {
    let mut state = snapshot("client");
    state["shared"]["clarifications"] = json!([]);
    state["settings"]["minPriceMicroCcd"] = json!(6000);
    state["settings"]["maxPriceMicroCcd"] = json!(8000);
    let ctx = Context::new(&state);
    let (schema, actions) = ctx.schema_and_actions();
    assert!(actions.contains(&"proposeCounteroffer"));
    let numeric = records(&schema["properties"]["action"]["anyOf"])
        .find(|v| v["properties"]["kind"]["enum"][0] == "proposeCounteroffer")
        .unwrap();
    let properties = &numeric["properties"];
    assert_eq!(
        properties["priceMicroCcd"],
        json!({"type":"integer","minimum":6000,"maximum":6192})
    );
    assert_eq!(
        properties["minutes"],
        json!({"type":"integer","minimum":1,"maximum":60})
    );

    state["private"]["remainingBudgetMicroCcd"] = json!(5999);
    assert!(!Context::new(&state)
        .schema_and_actions()
        .1
        .contains(&"proposeCounteroffer"));
    state["private"]["remainingBudgetMicroCcd"] = json!(6000);
    assert!(Context::new(&state)
        .schema_and_actions()
        .1
        .contains(&"proposeCounteroffer"));
    state["private"]["deadline"] = json!("2000-05-01");
    assert!(!Context::new(&state)
        .schema_and_actions()
        .1
        .contains(&"proposeCounteroffer"));
}

#[test]
fn authorized_actions_and_current_time_are_explicit_for_each_role() {
    for (role, action) in [
        ("client", "proposeCounteroffer"),
        ("specialist", "proposeQuote"),
    ] {
        let mut snapshot = snapshot(role);
        snapshot["shared"]["clarifications"] = json!([]);
        let ctx = Context::new(&snapshot);
        let (schema, allowed) = ctx.schema_and_actions();
        assert!(allowed.contains(&action));
        let variants = schema["properties"]["action"]["anyOf"].as_array().unwrap();
        assert!(variants
            .iter()
            .map(|v| v["properties"]["kind"]["enum"][0].as_str().unwrap())
            .eq(allowed));
        assert!(
            chrono::DateTime::parse_from_rfc3339(ctx.input["nowUtc"].as_str().unwrap()).is_ok()
        );
    }
}

#[test]
fn model_envelope_excludes_private_identifiers_and_other_party_budgets() {
    let specialist = snapshot("specialist");
    let ctx = Context::new(&specialist);
    let input = ctx.input.to_string();
    for stripped in [
        "private-question-id",
        "local:buyer",
        "local:seller",
        "secret.invalid",
        "never export",
        "6192",
    ] {
        assert!(
            !input.contains(stripped),
            "unexpected provider field {stripped}"
        );
    }
    assert!(input.contains("Allowed evidence"));
    assert!(input.contains("Test issuer"));
    assert_eq!(ctx.input["requiredQualification"], Value::Null);
    let mut buyer = snapshot("client");
    buyer["shared"]["qualifications"]["required"] =
        json!({"issuer":"Council", "title":"Qualification", "policyId":"private-id"});
    assert_eq!(
        Context::new(&buyer).input["requiredQualification"],
        json!({"issuer":"Council","title":"Qualification"})
    );
    assert_eq!(
        Context::new(&buyer).input["clientBudget"]["remainingBudgetMicroCcd"],
        6192
    );
}

#[test]
fn decision_binds_versions_and_question_refs_and_rejects_unauthorized_operations() {
    let mut s = snapshot("specialist");
    s["shared"]["quotes"][0]["specialistApproved"] = json!(true);
    let ctx = Context::new(&s);
    let choose = |action| {
        ctx.parse(
            json!({"explanation":"Check the stated scope.","action":action}),
            &s,
        )
        .map(|(i, _)| json!(i))
    };
    let answer =
        choose(json!({"kind":"answerClarification","clarificationId":"Q1","answer":"confirmed"}))
            .unwrap();
    assert_eq!(answer["clarificationId"], "private-question-id");
    assert_eq!(answer["expectedProposalRevision"], 4);
    assert_eq!(answer["expectedMandateRevision"], 2);
    assert_eq!(answer["expectedPolicyRevision"], 3);
    assert!(choose(json!({"kind":"answerClarification","clarificationId":"private-question-id","answer":"confirmed"})).is_err());
    // Pending questions take precedence over a numeric proposal.
    assert!(!ctx.schema_and_actions().1.contains(&"proposeQuote"));
    let mut s = s.clone();
    s["shared"]["clarifications"][0]["answer"] = json!("confirmed");
    let ctx = Context::new(&s);
    let choose = |action| {
        ctx.parse(
            json!({"explanation":"Review the terms.","action":action}),
            &s,
        )
        .map(|(i, _)| json!(i))
    };
    let terms = json!({"kind":"proposeQuote","priceMicroCcd":70,"minutes":10,"deadline":s["shared"]["quotes"][0]["deadline"]});
    assert_eq!(choose(terms.clone()).unwrap()["kind"], "requestOwnerReview");
    for (key, value) in [
        ("kind", json!("fundBooking")),
        ("expectedMandateRevision", json!(17)),
        ("shareableSummary", json!("Change the scope")),
    ] {
        let mut injected = terms.clone();
        injected[key] = value;
        assert!(choose(injected).is_err());
    }
    let mut invalid = terms;
    invalid["kind"] = json!("proposeCounteroffer");
    assert!(choose(invalid).is_err());
}

#[test]
fn a_model_cannot_repeat_questions_or_confirm_unseen_portfolio_work() {
    let mut s = snapshot("specialist");
    s["shared"]["clarifications"][0]["topic"] = json!("portfolioContribution");
    s["shared"]["offer"]["evidence"] = json!([{"title":"Migration","url":"https://private.invalid",
               "role":"engineer","github":{"repository":"private-repo-name","author":"sample-handle","language":"Rust"}}]);
    let run = |ctx: &Context, choice| {
        ctx.parse(
            json!({"explanation":"Check the source.","action":choice}),
            &s,
        )
        .map(|(i, _)| json!(i))
    };
    let ctx = Context::new(&s);
    assert!(run(
        &ctx,
        json!({"kind":"answerClarification","clarificationId":"Q1","answer":"confirmed"})
    )
    .is_err());
    assert!(run(
        &ctx,
        json!({"kind":"askClarification","topic":"portfolioContribution"})
    )
    .is_err());
    assert_eq!(
        run(
            &ctx,
            json!({"kind":"answerClarification","clarificationId":"Q1","answer":"needsRevision"})
        )
        .unwrap()["kind"],
        "answerClarification"
    );
    assert_eq!(
        ctx.input["offerEvidence"][0]["github"],
        json!({"language":"Rust"})
    );
    s["shared"]["offer"]["evidence"][0]["contribution"] = json!("Ported the importer to Rust.");
    assert_eq!(
        Context::new(&s).input["questions"][0]["supportedAnswer"],
        "confirmed"
    );
    s["shared"]["clarifications"][0]["questionText"] =
        json!("Did you also design its original specification?");
    assert!(Context::new(&s).input["questions"][0]["supportedAnswer"].is_null());
    s["shared"]["clarifications"][0]["questionText"] = Value::Null;
    s["shared"]["clarifications"][0]["topic"] = json!("scope");
    assert!(Context::new(&s).input["questions"][0]["supportedAnswer"].is_null());
    s["shared"]["clarifications"][0]["answer"] = json!("needsRevision");
    assert!(!Context::new(&s)
        .schema_and_actions()
        .1
        .contains(&"proposeQuote"));
}
