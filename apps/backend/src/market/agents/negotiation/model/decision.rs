//! Project one owner's snapshot into a small provider envelope. Convert the provider's
//! nonbinding proposal into an existing Rust intent, filling identity and revisions locally.
use super::super::intents::Intent;
use crate::market::agents::context::assessment::quote_limit_issue;
use crate::market::agents::negotiation::dialogue::blocks_model_quote;
use crate::market::agents::provider::{Client, Error};
use crate::market::*;
use serde::Deserialize;

const INSTRUCTIONS: &str = include_str!("negotiation.txt");

#[derive(Debug)]
pub(in crate::market::agents) enum DecisionError {
    Unavailable,
    Transient,
    Provider,
    Invalid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    explanation: String,
    action: Value,
}

pub(super) fn fields(source: &Value, names: &[&str]) -> Value {
    Value::Object(
        names
            .iter()
            .filter_map(|k| source.get(*k).map(|v| (String::from(*k), v.clone())))
            .collect(),
    )
}
pub(super) fn records(list: &Value) -> impl DoubleEndedIterator<Item = &Value> {
    list.as_array().into_iter().flatten()
}
fn redact(value: &mut Value, owner_handles: &[&str]) {
    match value {
        Value::String(s) => {
            *s = crate::market::privacy::redact_references(s);
            for handle in owner_handles {
                *s = s.replace(handle, "[account]");
            }
        }
        Value::Array(rows) => rows.iter_mut().for_each(|v| redact(v, owner_handles)),
        Value::Object(map) => map.values_mut().for_each(|v| redact(v, owner_handles)),
        _ => (),
    }
}

struct Context<'a> {
    input: Value,
    questions: Vec<&'a Value>,
    latest: Option<&'a Value>,
    quote_issue: Option<String>,
    specialist: bool,
    can_quote: bool,
    can_clarify: bool,
}

impl<'a> Context<'a> {
    fn new(snapshot: &'a Value) -> Self {
        let shared = &snapshot["shared"];
        let brief = &shared["brief"];
        let offer = &shared["offer"];
        let private = &snapshot["private"];
        let settings = &snapshot["settings"];
        let specialist = snapshot["role"] == "specialist";
        let owner = if specialist {
            &offer["specialistId"]
        } else {
            &brief["clientId"]
        };
        let questions: Vec<_> = records(&shared["clarifications"])
            .filter(|q| q["proposalRevision"] == snapshot["revision"])
            .collect();
        let mapped = super::dialogue::annotated(snapshot, specialist, owner, &questions);
        let unresolved = questions.iter().any(|q| {
            blocks_model_quote(
                q["topic"].as_str().unwrap_or_default(),
                q["answer"].as_str(),
            )
        });
        let mut quotes: Vec<_> = records(&shared["quotes"])
            .rev()
            .take(6)
            .map(|q| {
                fields(
                    q,
                    &[
                        "revision",
                        "proposedBy",
                        "priceMicroCcd",
                        "minutes",
                        "deadline",
                        "clientApproved",
                        "specialistApproved",
                    ],
                )
            })
            .collect();
        quotes.reverse();
        // Historical quotes describe price movement. Only the latest shared
        // scope and criteria can be used to construct the next numeric quote.
        if let (Some(current), Some(terms)) =
            (quotes.last_mut(), records(&shared["quotes"]).next_back())
        {
            current["scope"] = terms["scope"].clone();
            current["criteria"] = terms["criteria"].clone();
        }
        let mut input = json!({
            "role":snapshot["role"],"nowUtc":Utc::now().to_rfc3339(),"proposalRevision":snapshot["revision"],
            "brief":fields(brief,&["title","description","criteria","deadline"]),
            "briefEvidence":super::dialogue::provider_evidence(&brief["evidence"]),
            "offer":fields(offer,&["title","description","specialty","hourlyRateMicroCcd","deadlineRates"]),
            "offerEvidence":super::dialogue::provider_evidence(&offer["evidence"]),
            "listedQualifications":records(&shared["qualifications"]["listed"]).map(|q|fields(q,&["issuer","title"])).collect::<Vec<_>>(),
            "requiredQualification":shared["qualifications"].get("required").filter(|q| q.is_object()).map(|q| fields(q,&["issuer","title"])),
            "holderProof":shared["qualifications"]["holderProof"], "eligibility":snapshot["eligibility"],
            "quotes":quotes,"questions":mapped,
            "ownerAssessment":fields(&snapshot["assessment"],&["recommendation","summary","findings"]),
            "ownerNegotiationLimits":fields(settings,&["minPriceMicroCcd","maxPriceMicroCcd","maxMinutes","latestDeadline","canProposeQuote","canClarify","expiresAt"]),
        });
        if !specialist {
            input["clientBudget"] = fields(
                private,
                &["targetBudgetMicroCcd", "remainingBudgetMicroCcd"],
            );
            input["clientRequirements"] = fields(
                &private["matching"],
                &["estimatedMinutes", "specialty", "latestDeadline"],
            );
        }
        let handles: Vec<_> = [&brief["clientId"], &offer["specialistId"]]
            .iter()
            .filter_map(|id| id.as_str())
            .filter(|s| !s.is_empty())
            .collect();
        let latest = records(&shared["quotes"]).next_back();
        let budget = if specialist {
            None
        } else {
            private["remainingBudgetMicroCcd"].as_i64()
        };
        let quote_issue = latest.and_then(|quote| quote_limit_issue(quote, settings, budget));
        input["currentQuoteLimitIssue"] = json!(quote_issue);
        redact(&mut input, &handles);
        Self {
            input,
            questions,
            latest,
            quote_issue,
            specialist,
            can_quote: settings["canProposeQuote"] == true && !unresolved,
            can_clarify: settings["canClarify"] == true,
        }
    }

    fn unasked_topics(&self) -> Vec<&'static str> {
        if self.questions.iter().any(|q| q["answer"].is_null()) {
            return vec![];
        }
        super::dialogue::TOPICS
            .into_iter()
            .filter(|topic| {
                !self.questions.iter().any(|q| q["topic"] == *topic)
                    && match *topic {
                        "portfolioContribution" => !self.specialist,
                        "projectMaterials" => self.specialist,
                        _ => true,
                    }
            })
            .collect()
    }
    fn schema_and_actions(&self) -> (Value, Vec<&'static str>) {
        let choice = |values: &[&str]| json!({"type":"string","enum":values});
        let object = |properties: Value| {
            let required: Vec<_> = properties.as_object().unwrap().keys().collect();
            json!({"type":"object","additionalProperties":false,"properties":properties,"required":required})
        };
        let mut variants = Vec::new();
        let mut allowed = Vec::new();
        let mut allow = |kind: &'static str, mut properties: Value| {
            properties["kind"] = choice(&[kind]);
            variants.push(object(properties));
            if !allowed.contains(&kind) {
                allowed.push(kind);
            }
        };
        if self.can_quote && (self.specialist || self.latest.is_some()) {
            let kind = if self.specialist {
                "proposeQuote"
            } else {
                "proposeCounteroffer"
            };
            allow(
                kind,
                json!({
                    "deadline":{"type":"string"}, "minutes":{"type":"integer"}, "priceMicroCcd":{"type":"integer"}
                }),
            );
        }
        if self.can_clarify {
            let topics = self.unasked_topics();
            if !topics.is_empty() {
                allow("askClarification", json!({"topic":choice(&topics)}));
            }
            // Correlate the answer with the reference. Two independent enums could
            // let evidence for one topic authorize an answer on a different question.
            for answer in ["confirmed", "needsRevision"] {
                let refs: Vec<_> = records(&self.input["questions"])
                    .filter(|q| q["supportedAnswer"] == answer)
                    .map(|q| &q["ref"])
                    .collect();
                if !refs.is_empty() {
                    allow(
                        "answerClarification",
                        json!({"clarificationId":{"type":"string","enum":refs},
                    "answer":choice(&[answer])}),
                    );
                }
            }
        }
        allow(
            "requestOwnerReview",
            json!({"reason":choice(&["reviewTerms","missingEvidence","clarifyScope","clarifyDeadline","ownerDecision"])}),
        );
        (
            object(json!({"action":{"anyOf":variants},"explanation":{"type":"string"}})),
            allowed,
        )
    }

    fn parse(
        &self,
        value: Value,
        snapshot: &Value,
    ) -> std::result::Result<(Intent, String), DecisionError> {
        let Choice {
            explanation,
            mut action,
        } = serde_json::from_value(value).map_err(|_| DecisionError::Invalid)?;
        let explanation = explanation.trim();
        if explanation.is_empty()
            || explanation.chars().count() > 1200
            || explanation
                .chars()
                .any(|c| c.is_control() && !c.is_whitespace())
        {
            return Err(DecisionError::Invalid);
        }
        // Only model action fields are accepted, even if a malformed provider response
        // tries to provide the revisions which the server normally injects.
        if action
            .as_object()
            .is_none_or(|map| map.keys().any(|k| k.starts_with("expected")))
        {
            return Err(DecisionError::Invalid);
        }
        match action["kind"].as_str() {
            Some("proposeQuote") if self.specialist && self.can_quote => (),
            Some("proposeCounteroffer")
                if !self.specialist && self.can_quote && self.latest.is_some() => {}
            Some("askClarification")
                if self.can_clarify
                    && action["topic"]
                        .as_str()
                        .is_some_and(|topic| self.unasked_topics().contains(&topic)) => {}
            Some("answerClarification") if self.can_clarify => {
                let key = action["clarificationId"]
                    .as_str()
                    .ok_or(DecisionError::Invalid)?;
                let idx = records(&self.input["questions"])
                    .position(|q| {
                        q["ref"] == key
                            && q["fromOwner"] == false
                            && q["answer"].is_null()
                            && q["supportedAnswer"].is_string()
                            && q["supportedAnswer"] == action["answer"]
                    })
                    .ok_or(DecisionError::Invalid)?;
                action["clarificationId"] = self.questions[idx]["id"].clone();
            }
            Some("requestOwnerReview")
                if action.get("terms").is_none() && action["reason"].is_string() =>
            {
                if let Some(quote) = self.latest {
                    action["terms"] = fields(quote, &["priceMicroCcd", "minutes", "deadline"]);
                }
            }
            _ => return Err(DecisionError::Invalid),
        }
        if matches!(
            action["kind"].as_str(),
            Some("proposeQuote" | "proposeCounteroffer")
        ) {
            amount(
                action["priceMicroCcd"]
                    .as_i64()
                    .ok_or(DecisionError::Invalid)?,
            )
            .map_err(|_| DecisionError::Invalid)?;
            current_deadline(action["deadline"].as_str().ok_or(DecisionError::Invalid)?)
                .map_err(|_| DecisionError::Invalid)?;
            if action["minutes"]
                .as_i64()
                .is_none_or(|m| !(1..=i64::from(i32::MAX)).contains(&m))
            {
                return Err(DecisionError::Invalid);
            }
        }
        let duplicate = matches!(
            action["kind"].as_str(),
            Some("proposeQuote" | "proposeCounteroffer")
        ) && self.latest.is_some_and(|latest| {
            ["priceMicroCcd", "minutes", "deadline"]
                .iter()
                .all(|field| action[field] == latest[field])
        });
        let bind = |mut action: Value| {
            action["expectedProposalRevision"] = snapshot["revision"].clone();
            action["expectedPolicyRevision"] = snapshot["settings"]["policyRevision"].clone();
            action["expectedMandateRevision"] = snapshot["settings"]["mandateRevision"].clone();
            serde_json::from_value::<Intent>(action).map_err(|_| DecisionError::Invalid)
        };
        let reviewing = duplicate || action["kind"] == "requestOwnerReview";
        let mut intent = bind(action)?;
        if let Some(latest) = self.latest.filter(|_| duplicate) {
            intent = bind(json!({"kind":"requestOwnerReview","reason":"reviewTerms",
                               "terms":fields(latest,&["priceMicroCcd","minutes","deadline"])}))?;
        }
        if reviewing {
            if let (Some(quote), Some(issue)) = (self.latest, &self.quote_issue) {
                intent = bind(json!({"kind":"requestOwnerReview","reason":"ownerDecision",
                             "terms":fields(quote,&["priceMicroCcd","minutes","deadline"])}))?;
                return Ok((
                    intent,
                    format!("{issue} Review these terms before continuing."),
                ));
            }
        }
        Ok((intent, explanation.to_owned()))
    }
}

pub(in crate::market::agents) async fn decide(
    model: Option<&Client>,
    snapshot: &Value,
) -> std::result::Result<(Intent, String), DecisionError> {
    let model = model.ok_or(DecisionError::Unavailable)?;
    let mut ctx = Context::new(snapshot);
    let (schema, allowed_actions) = ctx.schema_and_actions();
    ctx.input["allowedActions"] = json!(allowed_actions);
    // When the only available response needs the owner's judgment, hand off
    // directly. A model cannot supply facts that this participant never shared.
    let incoming =
        records(&ctx.input["questions"]).any(|q| q["fromOwner"] == false && q["answer"].is_null());
    if incoming && allowed_actions == ["requestOwnerReview"] {
        return ctx.parse(json!({"action":{"kind":"requestOwnerReview","reason":"missingEvidence"},
            "explanation":"A participant asked for a clarification. The shared evidence does not establish an authorized answer. Review the question and reply directly."}), snapshot);
    }
    let choice = model
        .decide(INSTRUCTIONS, &ctx.input, "negotiation_turn", &schema)
        .await
        .map_err(|e| {
            if e.retryable() {
                DecisionError::Transient
            } else if matches!(e, Error::InvalidOutput) {
                DecisionError::Invalid
            } else {
                DecisionError::Provider
            }
        })?;
    ctx.parse(choice, snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn snapshot(role: &str) -> Value {
        let due = (Utc::now().date_naive() + chrono::Days::new(10)).to_string();
        json!({"role":role,"revision":4,
           "shared":{"brief":{"title":"CSV review","clientId":"local:buyer","evidence":[{"title":"Brief source","url":"https://secret.invalid/brief"}]},
                     "offer":{"specialistId":"local:seller","title":"QA","evidence":[{"title":"Allowed evidence","url":"https://secret.invalid/source"}]},
                     "quotes":[{"revision":4,"priceMicroCcd":70,"minutes":10,"deadline":due,"scope":"Fixed work","criteria":"Review"}],
                     "clarifications":[{"id":"private-question-id","proposalRevision":4,"askedBy":"local:buyer","topic":"scope","answer":null}],
                     "qualifications":{"listed":[{"issuer":"Test issuer","title":"Audit","url":"https://secret.invalid/credential"}],"holderProof":"notEvaluated"}},
           "settings":{"policyRevision":3,"mandateRevision":2,"canProposeQuote":true,"canClarify":true},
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
        let answer = choose(
            json!({"kind":"answerClarification","clarificationId":"Q1","answer":"confirmed"}),
        )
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
        assert_eq!(run(&ctx,json!({"kind":"answerClarification","clarificationId":"Q1","answer":"needsRevision"})).unwrap()["kind"],"answerClarification");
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
}
