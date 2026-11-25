use super::decision::{fields, records};
use serde_json::{json, Value};

pub(super) const TOPICS: [&str; 7] = [
    "scope",
    "acceptanceCriteria",
    "deadline",
    "effort",
    "qualification",
    "portfolioContribution",
    "projectMaterials",
];

/// A shared answer is an assertion on behalf of this owner. The presence of
/// a question, an issuer name or a model's confidence is no supporting fact.
pub(super) fn supported_answer(
    snapshot: &Value,
    specialist: bool,
    topic: &str,
) -> Option<&'static str> {
    let shared = &snapshot["shared"];
    let latest = records(&shared["quotes"])
        .next_back()
        .filter(|q| q["revision"] == snapshot["revision"]);
    let approved = latest.is_some_and(|q| {
        q[if specialist {
            "specialistApproved"
        } else {
            "clientApproved"
        }] == true
    });
    let supplied = match topic {
        "portfolioContribution" if specialist => {
            Some(records(&shared["offer"]["evidence"]).any(|r| {
                r["contribution"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty())
            }))
        }
        "projectMaterials" if !specialist => {
            Some(records(&shared["brief"]["evidence"]).next().is_some())
        }
        "scope" | "acceptanceCriteria" | "deadline" | "effort" if approved => Some(true),
        // A registry match establishes the issuer record. Suitability for this
        // brief is an owner decision, established by an explicit choice or approval.
        "qualification"
            if shared["qualifications"]["required"].is_object()
                && (approved
                    || (!specialist
                        && records(&snapshot["private"]["matching"]["acceptedPolicyIds"])
                            .any(|id| {
                                id.is_string()
                                    && id == &shared["qualifications"]["required"]["policyId"]
                            }))) =>
        {
            Some(true)
        }
        _ => None,
    };
    supplied.map(|yes| if yes { "confirmed" } else { "needsRevision" })
}

// Remove complete references before taking a bounded excerpt. A truncation in
// the middle of a URL must not leave part of its path in the model envelope.
fn excerpt(text: &str, max_chars: usize) -> String {
    let clean = crate::market::privacy::redact_references(text);
    let mut chars = clean.chars();
    let mut value: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        value.push('…');
    }
    value
}

pub(super) fn provider_evidence(list: &Value) -> Vec<Value> {
    records(list)
        .map(|e| {
            let mut entry = fields(
                e,
                &["title", "observedOn", "role", "contribution", "excerpt"],
            );
            for field in ["contribution", "excerpt"] {
                if let Some(text) = e[field].as_str() {
                    entry[field] = json!(excerpt(text, 360));
                }
            }
            if let Some(github) = e.get("github").filter(|v| v.is_object()) {
                entry["github"] = fields(
                    github,
                    &["kind", "checkedAt", "language", "state", "mergedAt"],
                );
                if let Some(title) = github["title"].as_str() {
                    entry["github"]["title"] = json!(excerpt(title, 160));
                }
            }
            if let Some(page) = e.get("webpage").filter(|v| v.is_object()) {
                entry["webpage"] = json!({
                    "observedAt":page["observedAt"],
                    "title":page["title"].as_str().map(|s| excerpt(s, 160)),
                    "excerpt":page["excerpt"].as_str().map(|s| excerpt(s, 360)),
                });
            }
            entry
        })
        .collect()
}

pub(super) fn annotated(
    snapshot: &Value,
    specialist: bool,
    owner: &Value,
    rows: &[&Value],
) -> Vec<Value> {
    rows.iter()
        .enumerate()
        .map(|(i, q)| {
            let mut out = json!({"ref":format!("Q{}",i+1),"fromOwner":q["askedBy"]==*owner,
            "topic":q["topic"],"answer":q["answer"]});
            if let Some(text) = q["questionText"].as_str() {
                out["questionText"] = json!(excerpt(text, 600));
            }
            if q["humanReply"] == true {
                out["participantNote"] = json!(q["note"].as_str().map(|text| excerpt(text, 600)));
                out["answeredAt"] = q["answeredAt"].clone();
            }
            if q["askedBy"] != *owner && q["answer"].is_null() && q["questionText"].is_null() {
                out["supportedAnswer"] = json!(supported_answer(
                    snapshot,
                    specialist,
                    q["topic"].as_str().unwrap_or_default()
                ));
            }
            out
        })
        .collect()
}
