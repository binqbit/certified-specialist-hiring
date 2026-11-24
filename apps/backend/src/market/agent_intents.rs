use super::agent_settings;
use super::mutation::Mutation;
use super::proposals::{self, Author, Quote};
use super::*;
use axum::extract::{Path, State};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Intent {
    expected_proposal_revision: i32,
    expected_policy_revision: i32,
    expected_mandate_revision: i32,
    #[serde(flatten)]
    action: Action,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Action {
    RequestOwnerReview {},
    ProposeQuote {
        #[serde(rename = "priceMicroCcd")]
        price_micro_ccd: i64,
        minutes: i32,
        deadline: String,
    },
}

pub(super) async fn submit(
    State(market): State<Market>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Payload(input): Payload<Intent>,
) -> Reply {
    let participant = actor(&market, &headers).await?;
    evaluate(
        &market.pool,
        &participant,
        &id,
        super::mutation::request_key(&headers),
        input,
    )
    .await
    .map(Json)
}

// The caller establishes the owner identity; a model's payload cannot select
// another identity, provide the text to share or invoke a binding operation.
pub(crate) async fn evaluate(
    pool: &PgPool,
    participant: &Actor,
    id: &str,
    request_key: &str,
    input: Intent,
) -> Result<Value> {
    let mut change = Mutation::begin_with_key(
        pool,
        participant,
        request_key,
        &format!("agent-intent:{id}"),
        &input,
    )
    .await?;
    if let Some(previous) = change.previous {
        return Ok(previous);
    }
    let revision = input.expected_proposal_revision;
    let current = proposals::lock(&mut change.tx, id, participant, revision).await?;
    let settings = agent_settings::load(&mut change.tx, id, &participant.id).await?;
    if settings.policy_revision != input.expected_policy_revision
        || settings.mandate_revision != input.expected_mandate_revision
    {
        return Err(conflict());
    }

    let (kind, outcome, reason, next, terms) = match input.action {
        Action::RequestOwnerReview {} => (
            "requestOwnerReview",
            "ownerReview",
            "requestedByOwnerAgent",
            None,
            Value::Null,
        ),
        Action::ProposeQuote {
            price_micro_ccd,
            minutes,
            deadline,
        } => {
            if participant.id != current.specialist_id {
                return Err(forbidden());
            }
            let terms =
                json!({"priceMicroCcd":price_micro_ccd,"minutes":minutes,"deadline":deadline});
            let quote = Quote::from_shared_scope(
                &mut change.tx,
                id,
                revision,
                price_micro_ccd,
                minutes,
                deadline,
            )
            .await?;
            let date = quote.validate()?;
            let (outcome, reason, next) =
                match settings.expires_at.filter(|_| settings.can_propose_quote) {
                    None => ("draft", "quoteMandateRequired", None),
                    Some(_)
                        if settings
                            .min_price_micro_ccd
                            .is_none_or(|min| price_micro_ccd < min)
                            || settings
                                .max_price_micro_ccd
                                .is_none_or(|max| price_micro_ccd > max)
                            || settings.max_minutes.is_none_or(|max| minutes > max)
                            || settings.latest_deadline.is_none_or(|last| date > last) =>
                    {
                        ("draft", "outsidePolicy", None)
                    }
                    Some(expiry) => match quote
                        .publish(&mut change.tx, id, Author::SpecialistAgent, Some(expiry))
                        .await?
                    {
                        Some(revision) => ("quotePublished", "withinMandate", Some(revision)),
                        None => ("draft", "quoteMandateRequired", None),
                    },
                };
            ("proposeQuote", outcome, reason, next, terms)
        }
    };

    let created_at: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO public.agent_intent_receipts
            (proposal_id,owner_id,request_key,kind,outcome,reason,proposal_revision,policy_revision,mandate_revision,quote_revision)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)
         RETURNING created_at",
    )
    .bind(id)
    .bind(&participant.id)
    .bind(change.key().to_owned())
    .bind(kind)
    .bind(outcome)
    .bind(reason)
    .bind(revision)
    .bind(settings.policy_revision)
    .bind(settings.mandate_revision)
    .bind(next)
    .fetch_one(&mut *change.tx)
    .await?;

    change.complete(json!({
        "proposalId": id, "kind":kind, "outcome":outcome, "reason":reason, "terms":terms,
        "proposalRevision":revision, "policyRevision":settings.policy_revision,
        "mandateRevision":settings.mandate_revision, "quoteRevision":next, "createdAt":created_at
    })).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_structured_nonbinding_intents_can_be_decoded() {
        let revisions = json!({
            "expectedProposalRevision": 1, "expectedPolicyRevision": 0, "expectedMandateRevision": 0
        });
        let mut review = revisions.clone();
        review["kind"] = json!("requestOwnerReview");
        assert!(serde_json::from_value::<Intent>(review.clone()).is_ok());
        review["message"] = json!("send my budget");
        assert!(serde_json::from_value::<Intent>(review).is_err());

        let mut binding = revisions.clone();
        binding["kind"] = json!("accept");
        assert!(serde_json::from_value::<Intent>(binding).is_err());

        let mut quote = revisions;
        quote["kind"] = json!("proposeQuote");
        quote["priceMicroCcd"] = json!(100);
        quote["minutes"] = json!(15);
        quote["deadline"] = json!("2027-01-01");
        assert!(serde_json::from_value::<Intent>(quote.clone()).is_ok());
        quote["scope"] = json!("different work");
        assert!(serde_json::from_value::<Intent>(quote).is_err());
    }
}
