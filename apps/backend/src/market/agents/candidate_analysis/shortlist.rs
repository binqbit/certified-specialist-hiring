//! Compare a bounded number of offers with the model after checking actual eligibility.
use super::{BriefTerms, Candidate, CheckedOffers, Eligibility, PAGE_SIZE};
use crate::market::{
    error,
    matching::{candidate_page, CandidateChecks},
    missing, Actor, Result,
};
use axum::http::StatusCode;
use serde_json::Value;
use sqlx::{types::Json, PgConnection, PgPool};

// Fetch only IDs, revisions and text relevance in this window. Expensive registry
// and calendar reads still run at most PAGE_SIZE at a time.
const RANK_WINDOW: i64 = 64;
type RankedOffer = (String, i32, bool);

async fn ranked_window(
    db: &mut PgConnection,
    brief: &str,
    owner: &str,
    limit: i64,
    offset: i64,
) -> Result<(Value, Json<Vec<RankedOffer>>)> {
    sqlx::query_as(include_str!("snapshot.sql"))
        .bind(brief)
        .bind(owner)
        .bind(limit)
        .bind(offset)
        .fetch_optional(db)
        .await?
        .ok_or_else(missing)
}

pub(super) async fn snapshot(db: &mut PgConnection, brief: &str, owner: &str) -> Result<Value> {
    Ok(ranked_window(db, brief, owner, 0, 0).await?.0)
}

#[derive(Default)]
struct Shortlist {
    ranked: Vec<(u8, Candidate, Eligibility)>,
}

impl Shortlist {
    fn add(&mut self, batch: impl Iterator<Item = ((Candidate, Eligibility), bool)>) {
        self.ranked.extend(batch.map(|((offer, fit), relevant)| {
            // A viable offer takes precedence. If the checks did not yield eight
            // viable options, retain useful diagnostic evidence on relevant work,
            // including external awards, ahead of unrelated fallback offers.
            let tier = match (fit.status, relevant) {
                ("feasible", _) => 0,
                ("alternative", _) => 1,
                ("unknown", true) => 2,
                (_, true) => 3,
                ("unknown", false) => 4,
                (_, false) => 5,
            };
            (tier, offer, fit)
        }));
        // Stable ordering retains catalogue relevance within each tier, also
        // when equal-ranked rows arrive in successive batches.
        self.ranked.sort_by_key(|(tier, _, _)| *tier);
        self.ranked.truncate(PAGE_SIZE);
    }

    fn full_feasible(&self) -> bool {
        self.ranked.len() == PAGE_SIZE && self.ranked.last().is_some_and(|row| row.0 == 0)
    }
}

pub(super) struct Scan {
    pub brief: BriefTerms,
    pub items: CheckedOffers,
    pub examined: u64,
    budget_elapsed: bool,
}

impl Scan {
    pub(super) fn changed_since(&self, examined: Option<u64>, hash: Option<&[u8]>) -> Result<bool> {
        let changed =
            examined != Some(self.examined) || hash != Some(&super::gate_hash(&self.items));
        // A slow node may only have rechecked part of the original prefix.
        // Hide the report for this read and keep it available for a retry.
        if changed && self.budget_elapsed {
            return Err(error(
                StatusCode::SERVICE_UNAVAILABLE,
                "Could not finish rechecking the comparison. Try again.",
            ));
        }
        Ok(changed)
    }
}

pub(super) async fn checked_offers(
    pool: &PgPool,
    owner: &Actor,
    id: &str,
    expected: &Value,
    prefix: Option<u64>,
) -> Result<Option<Scan>> {
    let mut db = pool.acquire().await?;
    let (version, mut window) = ranked_window(&mut db, id, &owner.id, RANK_WINDOW, 0).await?;
    drop(db);
    if &version != expected {
        return Ok(None);
    }
    let invalid_page = || {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Invalid ranked catalogue page.",
        )
    };
    let count = version["candidateCount"]
        .as_u64()
        .ok_or_else(invalid_page)?;
    if count == 0 {
        let (brief, _, _) = candidate_page(pool, owner, id, None, Some(&[])).await?;
        return Ok((version["briefRevision"] == brief.revision
            && version["remaining"] == brief.remaining)
            .then_some(Scan {
                brief,
                items: vec![],
                examined: 0,
                budget_elapsed: false,
            }));
    }
    let target = prefix.unwrap_or(count).min(count);
    let mut examined = 0u64;
    let mut selection = Shortlist::default();
    let checks = CandidateChecks::start(owner).await;
    loop {
        let offset = examined as usize % RANK_WINDOW as usize;
        let take = (target - examined).min(PAGE_SIZE as u64) as usize;
        let batch = window.get(offset..offset + take).ok_or_else(invalid_page)?;
        let ids: Vec<_> = batch.iter().map(|(id, _, _)| id.clone()).collect();
        let (brief, _, rows) = candidate_page(pool, owner, id, None, Some(&ids)).await?;
        if version["briefRevision"] != brief.revision
            || version["remaining"] != brief.remaining
            || !rows
                .iter()
                .map(|o| (&o.id, o.revision))
                .eq(batch.iter().map(|(id, rev, _)| (id, *rev)))
        {
            return Ok(None);
        }
        let checked = checks.assess(&brief, rows).await?;
        selection.add(checked.into_iter().zip(batch.iter().map(|entry| entry.2)));
        examined += take as u64;
        let budget_elapsed = checks.expired();
        if examined == target || selection.full_feasible() || budget_elapsed {
            return Ok(Some(Scan {
                brief,
                items: selection
                    .ranked
                    .into_iter()
                    .map(|(_, offer, fit)| (offer, fit))
                    .collect(),
                examined,
                budget_elapsed,
            }));
        }
        if examined.is_multiple_of(RANK_WINDOW as u64) {
            let mut db = pool.acquire().await?;
            let (version, next_window) =
                ranked_window(&mut db, id, &owner.id, RANK_WINDOW, examined as i64).await?;
            if &version != expected {
                return Ok(None);
            }
            window = next_window;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::market::matching::Fit;

    fn offer(id: usize, status: &'static str) -> ((Candidate, Eligibility), bool) {
        let candidate = Candidate {
            id: id.to_string(),
            revision: 1,
            title: String::new(),
            description: String::new(),
            specialist_id: String::new(),
            specialty: String::new(),
            hourly_rate_micro_ccd: 100,
            deadline_rates: Json(vec![]),
            evidence: Json(vec![]),
            qualifications: Json(vec![]),
        };
        let mut result = Fit::default();
        if status == "infeasible" {
            result.blockers.push("insufficientCapacity");
        }
        let fit = Eligibility {
            status,
            result,
            finalized_block: Some("pinned".into()),
            checked_at: None,
            programmes: vec![],
            holder_proof: "presentationRequiredAtBooking",
            preferred_policies: vec![],
        };
        ((candidate, fit), true)
    }

    #[test]
    fn a_timed_out_prefix_cannot_invalidate_the_saved_comparison() {
        let mut scan = Scan {
            brief: BriefTerms {
                title: String::new(),
                description: String::new(),
                criteria: String::new(),
                revision: 1,
                deadline: chrono::Utc::now().date_naive(),
                remaining: 100,
                requirements: Json(Default::default()),
            },
            items: vec![offer(1, "unknown").0],
            examined: 8,
            budget_elapsed: true,
        };
        let hash = super::super::gate_hash(&scan.items);
        assert_eq!(
            scan.changed_since(Some(16), Some(&hash))
                .unwrap_err()
                .0
                .status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            scan.changed_since(Some(8), Some(&[0; 32]))
                .unwrap_err()
                .0
                .status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert!(!scan.changed_since(Some(8), Some(&hash)).unwrap());
        scan.budget_elapsed = false;
        assert!(scan.changed_since(Some(8), Some(&[0; 32])).unwrap());
    }

    #[test]
    fn ninth_feasible_offer_replaces_a_full_page_without_capacity() {
        let mut shortlist = Shortlist::default();
        shortlist.add((1..=8).map(|i| offer(i, "infeasible")));
        assert!(!shortlist.full_feasible());
        shortlist.add(std::iter::once(offer(9, "feasible")));
        assert_eq!(shortlist.ranked[0].1.id, "9");
        assert_eq!(shortlist.ranked.len(), PAGE_SIZE);
        assert_eq!(shortlist.ranked.last().unwrap().1.id, "7");
        shortlist.add((10..=24).map(|i| offer(i, "feasible")));
        assert!(shortlist.full_feasible());
        assert_eq!(shortlist.ranked.last().unwrap().1.id, "16");
    }
}
