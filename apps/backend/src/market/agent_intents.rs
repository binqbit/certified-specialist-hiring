use super::agent_dialogue::{self, Answer, ReviewReason, Topic};
use super::agent_settings::{self, Settings};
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

impl Intent {
    pub(super) fn check_versions(&self, revision: i32, settings: &Settings) -> Result<()> {
        if revision != self.expected_proposal_revision
            || settings.policy_revision != self.expected_policy_revision
            || settings.mandate_revision != self.expected_mandate_revision
        {
            return Err(conflict());
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct NumericTerms {
    pub price_micro_ccd: i64,
    pub minutes: i32,
    pub deadline: String,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Action {
    RequestOwnerReview {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<ReviewReason>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        terms: Option<NumericTerms>,
    },
    ProposeQuote(NumericTerms),
    ProposeCounteroffer(NumericTerms),
    AskClarification {
        topic: Topic,
    },
    AnswerClarification {
        #[serde(rename = "clarificationId")]
        clarification_id: String,
        answer: Answer,
    },
}

struct Outcome {
    kind: &'static str,
    status: &'static str,
    reason: &'static str,
    terms: Option<NumericTerms>,
    quote_revision: Option<i32>,
    review_id: Option<String>,
    clarification_id: Option<String>,
}

impl Outcome {
    fn new(kind: &'static str, status: &'static str, reason: &'static str) -> Self {
        Self {
            kind,
            status,
            reason,
            terms: None,
            quote_revision: None,
            review_id: None,
            clarification_id: None,
        }
    }
}

async fn numeric(
    change: &mut Mutation<'_>,
    id: &str,
    buyer: bool,
    revision: i32,
    terms: NumericTerms,
    settings: &Settings,
) -> Result<Outcome> {
    let kind = if buyer {
        "proposeCounteroffer"
    } else {
        "proposeQuote"
    };
    let mut result = Outcome::new(kind, "draft", "quoteMandateRequired");
    let (price, minutes) = (terms.price_micro_ccd, terms.minutes);
    let quote = Quote::from_shared_scope(
        &mut change.tx,
        id,
        revision,
        price,
        minutes,
        terms.deadline.clone(),
    )
    .await?;
    let date = quote.validate()?;
    result.terms = Some(terms);
    let Some(expiry) = settings.expires_at.filter(|_| settings.can_propose_quote) else {
        return Ok(result);
    };
    if settings.min_price_micro_ccd.is_none_or(|min| price < min)
        || settings.max_price_micro_ccd.is_none_or(|max| price > max)
        || settings.max_minutes.is_none_or(|max| minutes > max)
        || settings.latest_deadline.is_none_or(|max| date > max)
    {
        result.reason = "outsidePolicy";
        return Ok(result);
    }
    if buyer {
        // Lock the brief before reading its remaining budget, so an agreement
        // on a sibling proposal cannot consume the same budget mid-publication.
        if !matching::client_terms_allowed(&mut change.tx, id, date).await? {
            result.reason = "outsidePolicy";
            return Ok(result);
        }
        let fits: bool = sqlx::query_scalar(
            "SELECT $2 <= b.budget_micro_ccd-coalesce(s.cost,0)
             FROM public.market_proposals p JOIN public.market_briefs b ON b.id=p.brief_id
             LEFT JOIN public.market_agreed_costs s ON s.brief_id=b.id WHERE p.id=$1",
        )
        .bind(id)
        .bind(price)
        .fetch_one(&mut *change.tx)
        .await?;
        if !fits {
            result.reason = "outsidePolicy";
            return Ok(result);
        }
    }
    match matching::quote_eligibility(&mut change.tx, id, minutes, date).await? {
        matching::QuoteEligibility::Bookable => {}
        matching::QuoteEligibility::Infeasible => {
            result.reason = "bookingInfeasible";
            return Ok(result);
        }
        matching::QuoteEligibility::Unknown => {
            result.reason = "bookingUnverified";
            return Ok(result);
        }
    }
    let author = if buyer {
        Author::ClientAgent
    } else {
        Author::SpecialistAgent
    };
    result.quote_revision = quote
        .publish(&mut change.tx, id, author, Some(expiry))
        .await?;
    if result.quote_revision.is_some() {
        result.status = "quotePublished";
        result.reason = "withinMandate";
    }
    Ok(result)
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
        None,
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
    model_session: Option<(&str, Option<&str>)>,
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
    input.check_versions(revision, &settings)?;
    if let Some((generation, model)) = model_session {
        agent_model::check(
            &mut change.tx,
            id,
            &participant.id,
            generation,
            model,
            &settings,
        )
        .await?;
    }
    if model_session.is_some()
        && matches!(
            input.action,
            Action::ProposeQuote(_) | Action::ProposeCounteroffer(_)
        )
    {
        agent_dialogue::check_model_quote(&mut change.tx, id, revision).await?;
    }
    let buyer = participant.id != current.specialist_id;
    let mut result = match input.action {
        Action::RequestOwnerReview { reason, terms } => {
            if let Some(t) = &terms {
                amount(t.price_micro_ccd)?;
                if t.minutes < 1 {
                    return Err(invalid("Effort must be positive."));
                }
                NaiveDate::parse_from_str(&t.deadline, "%Y-%m-%d")
                    .map_err(|_| invalid("Invalid review deadline."))?;
            }
            let mut result =
                Outcome::new("requestOwnerReview", "ownerReview", "requestedByOwnerAgent");
            result.review_id = Some(
                agent_dialogue::open_review(
                    &mut change,
                    id,
                    &participant.id,
                    revision,
                    &settings,
                    reason.unwrap_or(ReviewReason::OwnerDecision),
                    terms.as_ref(),
                )
                .await?,
            );
            result.terms = terms;
            result
        }
        Action::ProposeQuote(terms) => {
            if buyer {
                return Err(forbidden());
            }
            numeric(&mut change, id, false, revision, terms, &settings).await?
        }
        Action::ProposeCounteroffer(terms) => {
            if !buyer {
                return Err(forbidden());
            }
            if !current.is_quoted() {
                return Err(invalid("A counteroffer requires a shared quote."));
            }
            numeric(&mut change, id, true, revision, terms, &settings).await?
        }
        Action::AskClarification { topic } => {
            topic.check_recipient(buyer)?;
            let mut result =
                Outcome::new("askClarification", "draft", "clarificationMandateRequired");
            if let Some(expiry) = settings.expires_at.filter(|_| settings.can_clarify) {
                result.clarification_id = agent_dialogue::ask(
                    &mut change.tx,
                    id,
                    &participant.id,
                    revision,
                    topic,
                    Some(expiry),
                    None,
                )
                .await?;
                if result.clarification_id.is_some() {
                    result.status = "questionShared";
                    result.reason = "withinMandate";
                }
            }
            result
        }
        Action::AnswerClarification {
            clarification_id,
            answer,
        } => {
            let mut result = Outcome::new(
                "answerClarification",
                "draft",
                "clarificationMandateRequired",
            );
            if let Some(expiry) = settings.expires_at.filter(|_| settings.can_clarify) {
                if agent_dialogue::answer(
                    &mut change.tx,
                    id,
                    &participant.id,
                    revision,
                    &clarification_id,
                    answer,
                    expiry,
                )
                .await?
                {
                    result.status = "answerShared";
                    result.reason = "withinMandate";
                    result.clarification_id = Some(clarification_id);
                }
            }
            result
        }
    };

    if result.status == "draft" {
        if let Some(terms) = &result.terms {
            result.review_id = Some(
                agent_dialogue::open_review(
                    &mut change,
                    id,
                    &participant.id,
                    revision,
                    &settings,
                    result.reason,
                    Some(terms),
                )
                .await?,
            );
        }
    }
    if let Some((generation, _)) = model_session {
        if matches!(result.status, "ownerReview" | "draft") {
            agent_model::stop(&mut change.tx, id, &participant.id, Some(generation)).await?;
        }
    }
    let created_at: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO public.agent_intent_receipts
            (proposal_id,owner_id,request_key,kind,outcome,reason,proposal_revision,policy_revision,mandate_revision,quote_revision)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)
         RETURNING created_at",
    )
    .bind(id)
    .bind(&participant.id)
    .bind(change.key().to_owned())
    .bind(result.kind)
    .bind(result.status)
    .bind(result.reason)
    .bind(revision)
    .bind(settings.policy_revision)
    .bind(settings.mandate_revision)
    .bind(result.quote_revision)
    .fetch_one(&mut *change.tx)
    .await?;

    change.complete(json!({
        "proposalId": id, "kind":result.kind, "outcome":result.status, "reason":result.reason, "terms":result.terms,
        "reviewId":result.review_id,"clarificationId":result.clarification_id,
        "proposalRevision":revision, "policyRevision":settings.policy_revision,
        "mandateRevision":settings.mandate_revision, "quoteRevision":result.quote_revision, "createdAt":created_at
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
