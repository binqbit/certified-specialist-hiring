//! Minimizes identifying references before sharing page excerpts or sending model input.
use std::sync::LazyLock;

// Preserve dates, amounts, technical terms and source indices. Contacts, wallet
// addresses and link targets aren't needed to compare a work sample with a task.
pub(super) fn redact_references(input: &str) -> String {
    static REFERENCES: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
            r#"(?i:https?://|www\.)[^\s<>"']+"#,
            r#"|(?i:\b(?:[a-z0-9-]+\.)+(?:com|org|net|edu|gov|mil|int|io|ai|co|me|dev|app|info|biz|uk|de|fr|eu|ua|ca|au|jp|br|in)\b)(?:[/\?#][^\s<>"']*)?"#,
            r"|\b[1-9A-HJ-NP-Za-km-z]{50}\b",
            r"|(?i:\b[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}\b)",
            r"|\+[1-9][0-9]{7,14}\b",
            r"|\+[1-9][0-9]{0,2}[ -]?(?:\([0-9]{2,4}\)|[0-9]{1,3})[ -][0-9]{3}[ -][0-9]{3,4}\b",
            r"|(?:\([0-9]{3}\)[ .\-]?|\b[0-9]{3}[ .\-])[0-9]{3}[ .\-][0-9]{4}\b",
        )).expect("constant model input pattern")
    });
    // Keep the Unicode email/handle matcher off the hot path for source prose.
    // Both forms require an at-sign. Scrub them before handling bare domains.
    static CONTACTS: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"[\w.%+\-]+@[\w.\-]+\.[\pL]{2,}|@[\w][\w.\-]*")
            .expect("constant contact pattern")
    });
    let text = if input.contains('@') {
        CONTACTS.replace_all(input, "[reference]")
    } else {
        std::borrow::Cow::Borrowed(input)
    };
    match REFERENCES.replace_all(&text, "[reference]") {
        std::borrow::Cow::Owned(clean) => clean,
        std::borrow::Cow::Borrowed(_) => text.into_owned(),
    }
}

// Redact complete references before trimming the excerpt at a UTF-8 boundary.
pub(super) fn excerpt(text: &str, max_bytes: usize) -> String {
    let mut cleaned = redact_references(text).replace(char::is_control, " ");
    shorten(&mut cleaned, max_bytes);
    cleaned
}

pub(super) fn shorten(text: &mut String, max_bytes: usize) {
    if text.len() > max_bytes {
        let mut end = max_bytes;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push('…');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_redacts_contacts_without_losing_dates_prices_or_tools() {
        let source = "Review v1.2.3 Node.js and data.csv by 2099-12-20. Use C++17 2099-12-21. Budget 32.50 CCD. Contact somebody@case.study or @engineer. See case.work.org/v1/test.";
        let minimized = redact_references(source);
        assert!(minimized.contains(
            "v1.2.3 Node.js and data.csv by 2099-12-20. Use C++17 2099-12-21. Budget 32.50 CCD."
        ));
        for reference in ["somebody", "case.study", "engineer", "work.org", "v1/test"] {
            assert!(!minimized.contains(reference), "{minimized}");
        }
    }

    #[test]
    fn redacts_identifying_references_without_joining_lines() {
        assert_eq!(redact_references("Read https://example.invalid/file\n2xdTv8awN1BjgYEw8W1BVXVtiEwG2b29U8KoZQqJr9VH76ZLbo supplies CSV."),
               "Read [reference]\n[reference] supplies CSV.");
    }
}
