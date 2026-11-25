use crate::market::privacy::{excerpt as prompt_excerpt, shorten};

// Preserve complete tokens so redacting a URL never leaves its tail as a
// separate point. Separate acceptance criteria even when they share one line.
pub(super) fn append_brief_points(points: &mut Vec<String>, text: &str) {
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((offset, ch)) = chars.next() {
        let end = offset + ch.len_utf8();
        let word_ends = chars.peek().is_none_or(|(_, next)| next.is_whitespace());
        let sentence_ends = ch == '\n' || (word_ends && matches!(ch, '.' | '!' | '?' | ';'));
        if sentence_ends || chars.peek().is_none() || (word_ends && end - start >= 360) {
            let point = text[start..end].trim();
            if !point.is_empty() {
                points.push(point.to_owned());
            }
            start = end;
        }
    }
}

// A title can describe what changed. The repository path and author account
// are unnecessary to the model, and cannot establish a participant's role.
pub(super) fn github_input(gh: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "kind": gh["kind"], "language": gh["language"], "state": gh["state"],
        "checkedAt": gh["checkedAt"], "mergedAt": gh["mergedAt"],
        "title": gh["title"].as_str().map(|v| prompt_excerpt(v, 320)),
    })
}

pub(super) fn webpage_input(page: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "observedAt":page["observedAt"],
        "title":page["title"].as_str().map(|v|prompt_excerpt(v,320)),
        "excerpt":page["excerpt"].as_str().map(|v|prompt_excerpt(v,640)),
    })
}

// JSON escaping can expand research text. Trim redacted passages fairly while
// retaining every selectable index, check code and provenance field. Redaction
// runs once per passage regardless of the number of size adjustments.
pub(super) fn bounded_input(mut input: serde_json::Value) -> serde_json::Value {
    let mut limit = 512;
    while input.to_string().len() > crate::market::agents::provider::MAX_INPUT_BYTES {
        shrink_passages(&mut input, false, limit);
        if limit == 0 {
            break;
        }
        limit /= 2;
    }
    input
}

fn shrink_passages(value: &mut serde_json::Value, passage: bool, limit: usize) {
    use serde_json::Value;
    match value {
        Value::String(text) if passage => shorten(text, limit),
        Value::Array(items) => {
            for item in items {
                shrink_passages(item, passage, limit);
            }
        }
        Value::Object(fields) => {
            for (name, item) in fields {
                let passage = matches!(
                    name.as_str(),
                    "points"
                        | "briefPoints"
                        | "title"
                        | "scope"
                        | "label"
                        | "declaredRole"
                        | "declaredContribution"
                        | "suppliedExcerpt"
                        | "excerpt"
                        | "role"
                        | "contribution"
                        | "issuer"
                );
                shrink_passages(item, passage, limit);
            }
        }
        _ => (),
    }
}
