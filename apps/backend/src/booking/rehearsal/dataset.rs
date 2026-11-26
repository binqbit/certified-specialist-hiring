//! Shared synthetic input. Physical file line numbers include the header.
//! Rows 3 and 4 fail the agreed ID check. Row 5 only fails the added email check.
use std::collections::HashSet;

pub(super) fn source() -> String {
    let mut csv = "id,email\n".to_string();
    for n in 1..=100 {
        let id = match n {
            1 | 3 => "A".to_owned(),
            2 => String::new(),
            _ => n.to_string(),
        };
        let email = if n == 4 {
            "invalid-email".to_string()
        } else {
            format!("record{n}@example.invalid")
        };
        csv.push_str(&format!("{id},{email}\n"));
    }
    csv
}
pub(super) fn expected_ids(input: &str) -> Vec<(usize, &'static str)> {
    let mut seen = HashSet::new();
    input
        .lines()
        .enumerate()
        .skip(1)
        .filter_map(|(index, row)| {
            let (id, _) = row.split_once(',').unwrap();
            let issue = if id.is_empty() {
                "empty_id"
            } else if !seen.insert(id) {
                "duplicate_id"
            } else {
                return None;
            };
            Some((index + 1, issue))
        })
        .collect()
}
