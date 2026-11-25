//! Shared immutable quote revisions for specialists and explicitly authorized agents.
use super::{decisions::approve, find, lock};
use crate::market::{
    actor, amount, conflict, current_deadline, field, forbidden, invalid, mutation::Mutation,
    Market, Payload, Reply, Result,
};
use axum::{
    extract::{Path, State},
    http::HeaderMap,
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::market) struct Quote {
    expected_revision: i32,
    scope: String,
    criteria: String,
    price_micro_ccd: i64,
    minutes: i32,
    deadline: String,
}

#[derive(Clone, Copy)]
pub(in crate::market) enum Author {
    Specialist,
    SpecialistAgent,
    ClientAgent,
}

impl Author {
    fn name(self) -> &'static str {
        match self {
            Self::Specialist => "specialist",
            Self::SpecialistAgent => "specialistAgent",
            Self::ClientAgent => "clientAgent",
        }
    }
}

impl Quote {
    // Called after locking this proposal. A delegated numeric quote can change
    // the price, effort and date, but must preserve the exact shared work.
    pub(in crate::market) async fn from_shared_scope(
        db: &mut PgConnection,
        id: &str,
        expected_revision: i32,
        price_micro_ccd: i64,
        minutes: i32,
        deadline: String,
    ) -> Result<Self> {
        let (scope, criteria) = sqlx::query_as(
            "SELECT coalesce(q.scope,p.description),coalesce(q.criteria,p.criteria)
             FROM public.market_proposals p LEFT JOIN public.market_quotes q
               ON q.proposal_id=p.id AND q.revision=p.revision
             WHERE p.id=$1 AND p.revision=$2",
        )
        .bind(id)
        .bind(expected_revision)
        .fetch_one(db)
        .await?;
        Ok(Self {
            expected_revision,
            scope,
            criteria,
            price_micro_ccd,
            minutes,
            deadline,
        })
    }

    pub(in crate::market) fn validate(&self) -> Result<NaiveDate> {
        field(&self.scope, 4000, "Scope")?;
        field(&self.criteria, 4000, "Acceptance criteria")?;
        amount(self.price_micro_ccd)?;
        if self.minutes <= 0 {
            return Err(invalid("Estimated effort must be at least one minute."));
        }
        current_deadline(&self.deadline)
    }

    // Both human and delegated quotes enter the same immutable revision history.
    pub(in crate::market) async fn publish(
        self,
        db: &mut PgConnection,
        id: &str,
        author: Author,
        expires_at: Option<DateTime<Utc>>,
    ) -> Result<Option<i32>> {
        let next = sqlx::query_scalar::<_, i32>(
            "UPDATE public.market_proposals SET status='quoted', revision=revision+1
             WHERE id=$1 AND ($2::timestamptz IS NULL OR clock_timestamp() < $2)
             RETURNING revision",
        )
        .bind(id)
        .bind(expires_at)
        .fetch_optional(&mut *db)
        .await?;
        let Some(next) = next else { return Ok(None) };
        sqlx::query(
            "INSERT INTO public.market_quotes(proposal_id,revision,scope,criteria,price_micro_ccd,minutes,deadline,proposed_by)
             VALUES($1,$2,$3,$4,$5,$6,$7::text::date,$8)",
        )
        .bind(id)
        .bind(next)
        .bind(self.scope)
        .bind(self.criteria)
        .bind(self.price_micro_ccd)
        .bind(self.minutes)
        .bind(self.deadline)
        .bind(author.name())
        .execute(&mut *db)
        .await?;
        if matches!(author, Author::Specialist) {
            approve(db, id, next, "specialist").await?;
        }
        Ok(Some(next))
    }
}

pub(in crate::market) async fn quote(
    State(m): State<Market>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Payload(input): Payload<Quote>,
) -> Reply {
    let participant = actor(&m, &headers).await?;
    let mut change =
        Mutation::begin(&m, &participant, &headers, &format!("quote:{id}"), &input).await?;
    if let Some(v) = change.previous {
        return Ok(Json(v));
    }
    let current = lock(&mut change.tx, &id, &participant, input.expected_revision).await?;
    if participant.id != current.specialist_id {
        return Err(forbidden());
    }
    let deadline = input.validate()?;
    super::matching::require_bookable(&mut change.tx, &id, input.minutes, deadline).await?;
    input
        .publish(&mut change.tx, &id, Author::Specialist, None)
        .await?
        .ok_or_else(conflict)?;
    let item = find(&mut change.tx, &id, &participant.id).await?;
    change.finish(json!(item)).await
}
