//! Project one owner's snapshot into a small provider envelope. Convert the provider's
//! nonbinding proposal into an existing Rust intent, filling identity and revisions locally.
use super::super::intents::Intent;
use crate::market::agents::context::assessment::quote_limit_issue;
use crate::market::agents::negotiation::dialogue::blocks_model_quote;
use crate::market::agents::provider::{Client, Error};
use crate::market::*;
use serde::Deserialize;

mod pricing;
use pricing::{PublishedRate, QuoteBounds};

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
    bounds: Option<QuoteBounds>,
    published_rate: Option<PublishedRate>,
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
        // The human assessment also covers eventual booking. Numeric intents for local
        // personas are synthetic; registry and calendar checks only gate Testnet quotes.
        let eligibility = &snapshot["eligibility"];
        let quote_checks = if eligibility["mode"] == "synthetic" {
            fields(eligibility, &["mode"])
        } else {
            eligibility.clone()
        };
        let owner_findings: Vec<_> = records(&snapshot["assessment"]["findings"])
            .filter(|finding| {
                !matches!(
                    finding["topic"].as_str(),
                    Some("booking" | "calendar" | "holderProof" | "qualification")
                )
            })
            .collect();
        let mut input = json!({
            "role":snapshot["role"],"nowUtc":Utc::now().to_rfc3339(),"proposalRevision":snapshot["revision"],
            "brief":fields(brief,&["title","description","criteria","deadline"]),
            "briefEvidence":super::dialogue::provider_evidence(&brief["evidence"]),
            "offer":fields(offer,&["title","description","specialty","hourlyRateMicroCcd","deadlineRates"]),
            "offerEvidence":super::dialogue::provider_evidence(&offer["evidence"]),
            "listedQualifications":records(&shared["qualifications"]["listed"]).map(|q|fields(q,&["issuer","title"])).collect::<Vec<_>>(),
            "requiredQualification":shared["qualifications"].get("required").filter(|q| q.is_object()).map(|q| fields(q,&["issuer","title"])),
            "eligibility":quote_checks,
            "quotes":quotes,"questions":mapped,
            "ownerFindings":owner_findings,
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
        let client_deadline = private["matching"]["latestDeadline"]
            .as_str()
            .or(private["deadline"].as_str());
        let bounds = if settings["canProposeQuote"] == true
            && !unresolved
            && (specialist || latest.is_some())
        {
            QuoteBounds::from_settings(settings, budget, client_deadline)
        } else {
            None
        };
        let published_rate = if specialist && latest.is_none() {
            bounds
                .as_ref()
                .and_then(|b| PublishedRate::at_brief_date(brief, offer, b))
        } else {
            None
        };
        input["counterofferOption"] = json!(bounds
            .as_ref()
            .zip(latest)
            .filter(|_| !specialist)
            .and_then(|(b, quote)| b.counteroffer(quote)));
        input["currentQuoteLimitIssue"] = json!(quote_issue);
        redact(&mut input, &handles);
        Self {
            input,
            questions,
            latest,
            quote_issue,
            specialist,
            bounds,
            published_rate,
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
    fn review_reasons(&self) -> Vec<&'static str> {
        let mut reasons = vec![
            "missingEvidence",
            "clarifyScope",
            "clarifyDeadline",
            "ownerDecision",
        ];
        if self.latest.is_some() {
            reasons.push("reviewTerms");
        }
        reasons
    }

    fn instructions(&self, allowed: &[&str]) -> String {
        let stage = match (self.specialist, self.latest.is_some()) {
            (true, false) => "You represent the specialist receiving a new invitation. There are no existing terms to approve. If the shared work supports an estimate and proposeQuote is authorized, publish the opening fixed quote using the listed rate, estimated effort and your limits.",
            (false, true) => "You represent the client reviewing shared terms. If the price is above your budget and the same work is feasible at a permitted lower price, propose a counteroffer for the same scope, minutes and deadline. Only the specialist can decide whether to accept that price.",
            (true, true) => "You represent the specialist reviewing the latest shared terms. If they fit the scope and your mandate, request owner review of the current revision. Otherwise consider an achievable revision within your limits.",
            (false, false) => "You represent the client before the specialist has quoted. You may clarify an actual missing fact within your authority.",
        };
        let authority = self.bounds.as_ref().map_or_else(String::new, |b| format!(
            "\nThe owner has already authorized publishing fixed prices from {} to {} microCCD inclusive, for 1 through {} minutes inclusive, due on or before {}. Prices, minutes and dates exactly at a limit are authorized. No further pricing permission is required within these bounds.",
            b.min_price, b.max_price, b.max_minutes, b.latest_deadline
        ));
        let counter = &self.input["counterofferOption"];
        let illustration = if let Some(rate) = &self.published_rate {
            let unit = rate.price(60).map_or_else(String::new, |price| {
                format!(
                    " At the published rate on {}, one full billable hour costs {price} microCCD.",
                    rate.date
                )
            });
            format!("\nUse quoteAtPublishedRate to price the number of minutes supported by the shared work. A fixed-length session requested in the brief establishes its duration. Supply those minutes yourself. The server calculates the fixed price at the published rate for the requested date.{unit}")
        } else if counter.is_object() {
            format!("\nThis authorized opening bid preserves the same scope, minutes and date as the incoming quote: {counter}. Choose useCounterofferOption to propose these exact terms if they suit the brief. You can also enter your own counteroffer.")
        } else {
            String::new()
        };
        format!("{INSTRUCTIONS}\n\n{stage}{authority}{illustration}\nThe server authorizes exactly these actions on this turn: {}.", allowed.join(", "))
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
        if let Some(bounds) = &self.bounds {
            let kind = if self.specialist {
                "proposeQuote"
            } else {
                "proposeCounteroffer"
            };
            if self.published_rate.is_some() {
                allow(
                    "quoteAtPublishedRate",
                    json!({"minutes":{"type":"integer","minimum":1,"maximum":bounds.max_minutes}}),
                );
            }
            if self.input["counterofferOption"].is_object() {
                allow("useCounterofferOption", json!({}));
            }
            allow(
                kind,
                json!({
                    "deadline":{"type":"string"}, "minutes":{"type":"integer","minimum":1,"maximum":bounds.max_minutes},
                    "priceMicroCcd":{"type":"integer","minimum":bounds.min_price,"maximum":bounds.max_price}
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
            json!({"reason":choice(&self.review_reasons())}),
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
        let mut rate_conflict = None;
        if action["kind"] == "quoteAtPublishedRate" {
            let rate = self.published_rate.as_ref().ok_or(DecisionError::Invalid)?;
            let minutes: i32 = action["minutes"]
                .as_i64()
                .and_then(|m| m.try_into().ok())
                .ok_or(DecisionError::Invalid)?;
            let bounds = self.bounds.as_ref().ok_or(DecisionError::Invalid)?;
            if !(1..=bounds.max_minutes).contains(&i64::from(minutes))
                || action.as_object().is_none_or(|obj| obj.len() != 2)
            {
                return Err(DecisionError::Invalid);
            }
            let price = rate.price(minutes).ok_or(DecisionError::Invalid)?;
            if !bounds.permits(i64::from(minutes), price) {
                // The intent gate records these exact terms as an outsidePolicy private
                // draft and opens owner review. A sound estimate is a valid model result.
                rate_conflict = Some(format!("The published rate for {minutes} minutes on {} gives {price} microCCD, outside your authorized price range. Review the estimate or your pricing policy.", rate.date));
            }
            action = json!({"kind":"proposeQuote","minutes":minutes,"priceMicroCcd":price,"deadline":rate.date});
        } else if action["kind"] == "useCounterofferOption" {
            let option = &self.input["counterofferOption"];
            if !option.is_object() || action.as_object().is_none_or(|obj| obj.len() != 1) {
                return Err(DecisionError::Invalid);
            }
            action = option.clone();
            action["kind"] = json!("proposeCounteroffer");
        }
        match action["kind"].as_str() {
            Some("proposeQuote") if self.specialist && self.bounds.is_some() => (),
            Some("proposeCounteroffer")
                if !self.specialist && self.bounds.is_some() && self.latest.is_some() => {}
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
                if action.get("terms").is_none()
                    && action["reason"]
                        .as_str()
                        .is_some_and(|reason| self.review_reasons().contains(&reason)) =>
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
        let reviewing = duplicate
            || (action["kind"] == "requestOwnerReview" && action["reason"] == "reviewTerms");
        let mut intent = bind(action)?;
        if let Some(latest) = self.latest.filter(|_| duplicate) {
            intent = bind(json!({"kind":"requestOwnerReview","reason":"reviewTerms",
                               "terms":fields(latest,&["priceMicroCcd","minutes","deadline"])}))?;
        }
        if reviewing {
            let eligibility = &self.input["eligibility"];
            if eligibility["mode"] == "testnet"
                && ["blockers", "unknowns"]
                    .iter()
                    .any(|key| records(&eligibility[key]).next().is_some())
            {
                if let Some(quote) = self.latest {
                    intent = bind(
                        json!({"kind":"requestOwnerReview","reason":"missingEvidence","terms":fields(quote,&["priceMicroCcd","minutes","deadline"])}),
                    )?;
                    return Ok((intent, "Resolve the outstanding Testnet booking eligibility checks for this quote before deciding whether to approve it.".into()));
                }
            }
            if let (Some(quote), Some(issue)) = (self.latest, &self.quote_issue) {
                intent = bind(json!({"kind":"requestOwnerReview","reason":"ownerDecision",
                             "terms":fields(quote,&["priceMicroCcd","minutes","deadline"])}))?;
                return Ok((
                    intent,
                    format!("{issue} Review these terms before continuing."),
                ));
            }
        }
        if duplicate {
            return Ok((
                intent,
                "The proposed terms match the current quote. Review that revision for approval."
                    .into(),
            ));
        }
        Ok((
            intent,
            rate_conflict.unwrap_or_else(|| explanation.to_owned()),
        ))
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
        .decide(
            &ctx.instructions(&allowed_actions),
            &ctx.input,
            "negotiation_turn",
            &schema,
        )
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
mod tests;
