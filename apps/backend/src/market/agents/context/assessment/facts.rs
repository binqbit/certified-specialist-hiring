use super::*;

fn rows(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn evidence(shared: &Value, revision: &Value) -> Vec<Value> {
    let mut sources = Vec::new();
    for (kind, list) in [
        ("brief", &shared["brief"]["evidence"]),
        ("portfolio", &shared["offer"]["evidence"]),
        ("qualification", &shared["qualifications"]["listed"]),
    ] {
        for item in rows(list) {
            let Some(link) = item["url"].as_str() else {
                continue;
            };
            if !url::Url::parse(link).is_ok_and(|u| {
                u.scheme() == "https"
                    && u.has_host()
                    && u.username().is_empty()
                    && u.password().is_none()
            }) {
                continue;
            }
            let mut source = json!({"kind":kind,"title":item["title"],"url":link});
            for key in [
                "observedOn",
                "role",
                "contribution",
                "excerpt",
                "issuer",
                "github",
                "webpage",
            ] {
                if let Some(value) = item.get(key).filter(|v| !v.is_null()) {
                    source[key] = value.clone();
                }
            }
            sources.push(source);
        }
    }
    for q in rows(&shared["clarifications"]).filter(|q| {
        q["proposalRevision"] == *revision && q["humanReply"] == true && q["answeredAt"].is_string()
    }) {
        if let (Some(link), Some(note), Some(at)) = (
            q["sourceUrl"].as_str(),
            q["note"].as_str(),
            q["answeredAt"].as_str(),
        ) {
            sources.push(json!({"kind":"clarification","title":note,"url":link,"observedOn":at.get(..10),"suppliedBy":
                if q["answeredBy"]==shared["brief"]["clientId"] {"client"}else{"specialist"}}));
        }
    }
    sources
}

const BOOKING_CHECKS: &[(&str, &str)] = &[
    (
        "outsideBookingWindow",
        "The requested date falls outside the supported booking window.",
    ),
    (
        "outsideDeadline",
        "The requested date exceeds the permitted deadline.",
    ),
    (
        "offerDisabled",
        "The specialist’s on-chain offer is disabled.",
    ),
    (
        "web3IdPolicyRequired",
        "The invitation has no selected Web3 ID programme for booking.",
    ),
    (
        "noAcceptedPolicy",
        "The selected qualification does not meet the accepted programme requirement.",
    ),
    (
        "registryMismatchOrMissing",
        "The selected programme or issuer did not match the registry check.",
    ),
    (
        "calendarBoundary",
        "The requested deadline falls outside the specialist’s booking calendar.",
    ),
    (
        "insufficientCapacity",
        "The published calendar has too few minutes before the deadline.",
    ),
    (
        "effortNeeded",
        "A fixed effort estimate is needed to check the booking window.",
    ),
    (
        "capacityUnknown",
        "Available minutes for these terms could not be established.",
    ),
    (
        "offerNotChecked",
        "The specialist’s on-chain booking settings could not be established.",
    ),
    (
        "registryUnavailable",
        "The issuer registry could not be verified.",
    ),
    (
        "verifierUnconfigured",
        "The booking credential verifier is unavailable.",
    ),
];

fn finding(state: &'static str, topic: &'static str, detail: impl Into<String>) -> Finding {
    Finding {
        state,
        topic,
        detail: detail.into(),
    }
}

fn client_requirement_issue(ctx: &Value, due: Option<&str>) -> Option<&'static str> {
    if ctx["role"] != "client" {
        return None;
    }
    let shared = &ctx["shared"];
    let requirements = &ctx["private"]["matching"];
    if let Some(specialty) = requirements["specialty"].as_str() {
        if shared["offer"]["specialty"]
            .as_str()
            .is_some_and(|s| !s.eq_ignore_ascii_case(specialty))
        {
            return Some(
                "The invited service falls outside the specialty currently required by your brief.",
            );
        }
    }
    let accepted = &requirements["acceptedPolicyIds"];
    let policy = &shared["qualifications"]["required"]["policyId"];
    if rows(accepted).next().is_some() && !rows(accepted).any(|id| id == policy) {
        return Some("The selected qualification does not meet the programme requirement in your current brief.");
    }
    let limit = requirements["latestDeadline"]
        .as_str()
        .or_else(|| ctx["private"]["deadline"].as_str());
    if due.zip(limit).is_some_and(|(d, l)| d > l) {
        return Some(
            "The quoted deadline is later than the latest date allowed by your current brief.",
        );
    }
    None
}

fn describe_experience(
    findings: &mut Vec<Finding>,
    sources: &[Value],
    specialist: bool,
    history: &WorkHistory,
    due: &str,
) {
    let portfolio = sources.iter().filter(|s| s["kind"] == "portfolio");
    let described = portfolio
        .clone()
        .filter(|s| s["contribution"].is_string())
        .count();
    if described > 0 {
        findings.push(finding("known","portfolio",format!("The specialist describes their own contribution in {described} linked work sample(s). The source records below identify those claims.")));
    } else {
        findings.push(finding("unknown","portfolio",if portfolio.count()>0 {"The linked portfolio materials do not describe the specialist’s contribution to that work."} else {"No portfolio work sample was shared with this offer revision."}));
    }
    if sources.iter().any(|s| s["github"].is_object()) {
        findings.push(finding("known","sourceCheck","The inspected GitHub records below identify public repository or pull-request activity. Ownership of the contributor account by a marketplace participant is unverified."));
    }
    if sources.iter().any(|s| s["webpage"].is_object()) {
        findings.push(finding("known", "sourceCheck", "A public page was read for this revision. Its dated excerpt records the published text. Assess the participant’s own role separately."));
    }
    if specialist {
        if sources.iter().any(|s| s["kind"] == "brief") {
            findings.push(finding("known","project","The client shared dated project references with this invitation. Check their stated scope against the deliverable."));
        } else {
            findings.push(finding("unknown","project","The client supplied the written brief without additional project sources. Material availability and project history remain unconfirmed."));
        }
        if let Some((count, minutes)) = history.workload {
            findings.push(finding("known","workload",format!("Your other jointly agreed quotes due from today through {due} cover {minutes} minutes across {count} agreement(s). These are original agreed durations. Remaining capacity comes from your calendar.")));
        }
    }
    let (history, accepted) = (history.engagements, history.accepted);
    if accepted > 0 {
        findings.push(finding("known","acceptedWork",format!("In your previous work together, finalized booking records show client acceptance on {accepted} other agreement(s).")));
    }
    if history > 0 {
        findings.push(finding("known","workingHistory",format!("You and this participant have jointly agreed to {history} other proposal(s) in this workspace.")));
    }
}

fn describe_booking(findings: &mut Vec<Finding>, ctx: &Value, fit: &Value, local: bool) {
    let selected = &ctx["shared"]["qualifications"]["required"];
    if let (Some(title), Some(issuer)) = (selected["title"].as_str(), selected["issuer"].as_str()) {
        findings.push(finding(
            "known",
            "qualification",
            format!("The invitation selects “{title}”, listed with issuer {issuer}."),
        ));
    }
    let booking_confirmed = ctx["finalizedBooking"]["state"]["request"]["status"] == "Confirmed";
    if booking_confirmed {
        findings.push(finding(
            "known",
            "holderProof",
            "The recorded finalized booking reached confirmation with its credential check.",
        ));
    } else if selected.is_object() {
        findings.push(finding("unknown","holderProof","The selected credential still requires the specialist’s booking-specific wallet presentation."));
    }
    if local {
        if selected["policyId"].is_null() {
            findings.push(finding("unknown","qualification","A bookable agreement needs a selected Web3 ID programme. This local invitation has no programme pinned for booking."));
        }
        findings.push(finding("unknown","calendar","The local workspace has no finalized evidence of live calendar capacity or registry status."));
    } else {
        for (state, list) in [("blocker", &fit["blockers"]), ("unknown", &fit["unknowns"])] {
            for code in rows(list) {
                if let Some((_, message)) = BOOKING_CHECKS
                    .iter()
                    .find(|(key, _)| Some(*key) == code.as_str())
                {
                    findings.push(finding(state, "booking", *message));
                }
            }
        }
        if fit["status"] == "feasible" {
            findings.push(finding("known","booking","The selected registry and available calendar minutes support the quoted booking terms at the displayed finalized block."));
        }
    }
}

fn describe_dialogue(findings: &mut Vec<Finding>, ctx: &Value) -> (bool, bool) {
    let mut waiting = false;
    let mut revision_needed = false;
    for q in
        rows(&ctx["shared"]["clarifications"]).filter(|q| q["proposalRevision"] == ctx["revision"])
    {
        let topic = match q["topic"].as_str() {
            Some("acceptanceCriteria") => "acceptance criteria",
            Some("qualification") => "qualification",
            Some("deadline") => "deadline",
            Some("effort") => "effort",
            Some("portfolioContribution") => "the specialist’s portfolio contribution",
            Some("projectMaterials") => "the client’s project references",
            _ => "scope",
        };
        if q["answer"].is_null() {
            findings.push(finding(
                "unknown",
                "dialogue",
                format!("The question about {topic} is awaiting a reply on this revision."),
            ));
            waiting = true;
        } else if q["answer"] == "notKnown" {
            findings.push(finding(
                "unknown",
                "dialogue",
                format!("The participant could not confirm {topic}."),
            ));
            waiting = true;
        } else if q["answer"] == "needsRevision" {
            findings.push(finding(
                "blocker",
                "dialogue",
                format!("A participant requested revised {topic} on this proposal revision."),
            ));
            revision_needed = true;
        }
    }
    (waiting, revision_needed)
}

pub(super) fn assess(
    ctx: &Value,
    fit: &Value,
    local: bool,
    history: &WorkHistory,
) -> Recommendation {
    let specialist = ctx["role"] == "specialist";
    let shared = &ctx["shared"];
    let brief = &shared["brief"];
    let offer = &shared["offer"];
    let quotes = &shared["quotes"];
    let latest = quotes.as_array().and_then(|v| v.last());
    let sources = evidence(shared, &ctx["revision"]);
    let mut findings = Vec::new();
    let due = latest
        .and_then(|q| q["deadline"].as_str())
        .or_else(|| brief["deadline"].as_str())
        .unwrap_or_default();
    let title = brief["title"].as_str().unwrap_or("this project");
    findings.push(finding("known","scope",format!("The shared brief for “{title}” records the requested scope and acceptance criteria. The current requested date is {due}.")));
    if let Some(name) = offer["specialty"].as_str() {
        findings.push(finding(
            "known",
            "service",
            format!("The selected offer lists {name} as its specialty."),
        ));
    }
    if let Some(q) = latest {
        let price = q["priceMicroCcd"].as_i64().unwrap_or_default();
        let minutes = q["minutes"].as_i64().unwrap_or_default();
        findings.push(finding(
            "known",
            "quote",
            format!(
                "Quote revision {} specifies {} for {minutes} minutes.",
                q["revision"],
                super::limits::ccd(price)
            ),
        ));
    }
    describe_experience(&mut findings, &sources, specialist, history, due);
    describe_booking(&mut findings, ctx, fit, local);
    let budget = (!specialist)
        .then(|| ctx["private"]["remainingBudgetMicroCcd"].as_i64())
        .flatten();
    let limit_issue = latest.and_then(|q| quote_limit_issue(q, &ctx["settings"], budget));
    let requirement = client_requirement_issue(ctx, latest.and_then(|q| q["deadline"].as_str()));
    if let Some(detail) = &limit_issue {
        findings.push(finding("blocker", "terms", detail.clone()));
    }
    if let Some(detail) = requirement {
        findings.push(finding("blocker", "requirement", detail));
    }
    let (waiting, revision_needed) = describe_dialogue(&mut findings, ctx);
    let (recommendation, summary) = if !matches!(
        ctx["status"].as_str(),
        Some("invited" | "quoted" | "legacyReview")
    ) {
        (
            "closed",
            if ctx["status"] == "agreed" {
                "Both parties approved the terms. Use the booking record to check funding and confirmation."
            } else {
                "This proposal is closed."
            },
        )
    } else if limit_issue.is_some() || revision_needed {
        (
            "renegotiate",
            "Revise the conflicting terms with the other party before approving this proposal.",
        )
    } else if requirement.is_some() || (!local && fit["status"] == "infeasible") {
        (
            "resolveBlockers",
            if specialist {
                "These terms cannot currently be booked. Resolve the indicated requirement or calendar issue with the client before taking the work."
            } else {
                "The current offer cannot be booked on these terms. Resolve the stated requirement or consider another specialist."
            },
        )
    } else if waiting {
        (
            "requestClarification",
            "Resolve the open question on the current proposal before deciding.",
        )
    } else if latest.is_none() {
        (
            "discussTerms",
            if specialist {
                "Estimate the work from the shared scope and your experience, then propose a fixed price, effort and date."
            } else {
                "Ask for a fixed quote and review how the specialist’s evidence relates to your acceptance criteria."
            },
        )
    } else if fit["status"] == "feasible" && !local {
        (
            "reviewQuote",
            if specialist {
                "The booking checks support these terms. Review the exact scope and your workload before approving."
            } else {
                "The booking checks support these terms. Review the evidence and the exact quote before approving the hire."
            },
        )
    } else {
        (
            "requestClarification",
            if specialist {
                "Review the quoted work against your calendar and confirm the outstanding booking facts before committing."
            } else {
                "Review the outstanding booking evidence before deciding whether to hire on these terms."
            },
        )
    };
    Recommendation {
        role: ctx["role"].as_str().unwrap_or_default().to_owned(),
        proposal_revision: ctx["revision"].as_i64().unwrap_or_default() as i32,
        checked_at: Utc::now(),
        finalized_block: fit["finalizedBlock"].clone(),
        recommendation,
        summary: summary.to_owned(),
        findings,
        sources,
    }
}
