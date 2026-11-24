"""Check the first-party negotiation adapter on a disposable local API and PostgreSQL."""

import json
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timedelta, timezone
from urllib.error import HTTPError
from urllib.request import Request, urlopen
from uuid import uuid4


def check_agent_negotiation(api_url):
    origin = api_url.rstrip("/")
    sessions = {}
    client, specialist, observer, cloud = "local:client", "local:specialist", "local:observer", "local:cloud"
    now = datetime.now(timezone.utc)
    due = (now + timedelta(days=14)).date().isoformat()

    def call(method, path, actor=None, body=None, *, key=None, expected=200):
        headers = {"Content-Type": "application/json", "Origin": origin, "X-CSH-Request": "1"}
        if actor:
            headers.update({"X-CSH-Actor": actor, "Cookie": sessions[actor]})
        if body is not None:
            headers["Idempotency-Key"] = key if key is not None else uuid4().hex
        request = Request(origin + "/api" + path, method=method, headers=headers,
                          data=json.dumps(body).encode() if body is not None else None)
        try:
            response = urlopen(request, timeout=10)
        except HTTPError as error:
            response = error
        with response:
            payload = response.read()
            assert response.status == expected, (method, path, expected, response.status, payload[:300])
            if path == "/session/local":
                sessions[body["id"]] = response.headers["Set-Cookie"].split(";")[0]
            return json.loads(payload)

    for participant in (client, specialist, observer, cloud):
        call("POST", "/session/local", body={"id": participant})
    offer = call("GET", "/offers/sample-data-quality")
    cloud_offer = call("GET", "/offers/sample-cloud")
    brief_input = {"title": "Negotiation adapter case", "description": "Review the synthetic dataset.",
                   "criteria": "Return a CSV completeness report.", "budgetMicroCcd": 123_456_789,
                   "targetBudgetMicroCcd": 76_543_210, "deadline": due}
    brief = call("POST", "/briefs", client, brief_input)
    invite = {"briefId": brief["id"], "briefRevision": brief["revision"], "offerId": offer["id"],
              "offerRevision": offer["revision"], "requiredQualification": offer["qualifications"][0]}
    opened = call("POST", "/proposals", client, invite)
    proposal = "/proposals/" + opened["id"]
    agent = proposal + "/agent"
    policy = agent + "/policy"
    mandate = agent + "/mandate"
    intents = agent + "/intents"

    def context(actor):
        return call("GET", agent + "/context", actor)

    def revisions(actor):
        view = context(actor)
        return {"expectedProposalRevision": view["revision"],
                "expectedPolicyRevision": view["settings"]["policyRevision"],
                "expectedMandateRevision": view["settings"]["mandateRevision"]}

    def verify_outcome(response, outcome, reason):
        assert (response["outcome"], response["reason"]) == (outcome, reason), response

    call("GET", agent + "/context", expected=401)
    call("GET", agent + "/context", observer, expected=404)
    buyer, seller = context(client), context(specialist)
    assert buyer["role"] == "client" and seller["role"] == "specialist"
    assert buyer["shared"] == seller["shared"]
    claim = buyer["shared"]["qualifications"]
    assert claim["source"] == "specialistDeclaration" and claim["holderProof"] == "notEvaluated"
    assert claim["required"] == invite["requiredQualification"]
    assert buyer["private"]["budgetMicroCcd"] == brief_input["budgetMicroCcd"]
    assert buyer["private"]["targetBudgetMicroCcd"] == brief_input["targetBudgetMicroCcd"]
    assert buyer["private"]["remainingBudgetMicroCcd"] == brief_input["budgetMicroCcd"]
    for private_value in (brief_input["budgetMicroCcd"], brief_input["targetBudgetMicroCcd"]):
        assert str(private_value) not in json.dumps(seller)

    # A sibling agreement reduces the buyer's remaining budget without changing this proposal.
    sibling = call("POST", "/proposals", client, {**invite, "offerId": cloud_offer["id"],
                   "offerRevision": cloud_offer["revision"], "requiredQualification": None})
    sibling_path = "/proposals/" + sibling["id"]
    sibling_quote = {"expectedRevision": 1, "scope": "Sibling job", "criteria": "One earlier report",
                     "priceMicroCcd": 1_234_567, "minutes": 10, "deadline": due}
    call("POST", sibling_path + "/quote", cloud, sibling_quote)
    call("POST", sibling_path + "/decision", client, {"decision": "agree", "expectedRevision": 2})
    assert context(client)["private"]["remainingBudgetMicroCcd"] == brief_input["budgetMicroCcd"] - sibling_quote["priceMicroCcd"]
    assert context(specialist)["shared"] == seller["shared"]

    original = revisions(specialist)
    assert original == {"expectedProposalRevision": 1, "expectedPolicyRevision": 0, "expectedMandateRevision": 0}
    quote = {"kind": "proposeQuote", "priceMicroCcd": 30_000_000, "minutes": 55, "deadline": due}
    initial = {**quote, **original}
    call("POST", intents, observer, initial, expected=404)
    call("POST", intents, client, initial, expected=403)
    call("POST", intents, specialist, initial, key="", expected=422)
    call("POST", intents, specialist, {**initial, "kind": "fundBooking"}, expected=422)
    call("POST", intents, specialist, {**initial, "scope": "private budget injected into shared quote"}, expected=422)
    verify_outcome(call("POST", intents, specialist, initial), "draft", "quoteMandateRequired")
    assert call("GET", proposal, client) == opened

    policy_input = {"minPriceMicroCcd": 25_100_001, "maxPriceMicroCcd": 47_600_002,
                    "maxMinutes": 85, "latestDeadline": due, "expectedProposalRevision": 1,
                    "expectedPolicyRevision": 0}
    call("PUT", policy, observer, policy_input, expected=404)
    call("PUT", policy, client, policy_input, expected=403)
    call("PUT", policy, specialist, policy_input)
    call("PUT", policy, specialist, policy_input, expected=409)
    assert revisions(specialist)["expectedPolicyRevision"] == 1
    assert not context(specialist)["settings"]["canProposeQuote"]
    buyer_view = json.dumps(context(client))
    assert all(str(policy_input[field]) not in buyer_view for field in ("minPriceMicroCcd", "maxPriceMicroCcd"))

    grant = {**revisions(specialist), "allowProposeQuote": True, "expiresAt": (now + timedelta(hours=1)).isoformat()}
    call("PUT", mandate, observer, grant, expected=404)
    call("PUT", mandate, specialist, grant)
    active = revisions(specialist)
    assert active["expectedMandateRevision"] == 1 and context(specialist)["settings"]["canProposeQuote"]
    call("POST", intents, specialist, {**quote, **active, "expectedPolicyRevision": 0}, expected=409)
    for changed in ({"priceMicroCcd": policy_input["minPriceMicroCcd"] - 1},
                    {"priceMicroCcd": policy_input["maxPriceMicroCcd"] + 1},
                    {"minutes": policy_input["maxMinutes"] + 1},
                    {"deadline": (now + timedelta(days=15)).date().isoformat()}):
        result = call("POST", intents, specialist, {**quote, **active, **changed})
        verify_outcome(result, "draft", "outsidePolicy")
    assert call("GET", proposal, client) == opened

    # Concurrent retries publish one shared quote with unchanged scope, terms and qualification.
    key = uuid4().hex
    with ThreadPoolExecutor(max_workers=2) as workers:
        twins = list(workers.map(lambda _: call("POST", intents, specialist, {**active, **quote}, key=key), range(2)))
    assert twins[0] == twins[1]
    verify_outcome(twins[0], "quotePublished", "withinMandate")
    call("POST", intents, specialist, {**active, **quote, "minutes": 30}, key=key, expected=409)
    call("POST", intents, specialist, {**active, **quote}, expected=409)
    quoted = call("GET", proposal, client)
    assert quoted["status"] == "quoted" and quoted["revision"] == 2 and len(quoted["versions"]) == 1
    assert quoted["requiredQualification"] == opened["requiredQualification"]
    published = quoted["versions"][0]
    assert published["scope"] == opened["description"] and published["criteria"] == opened["criteria"]
    assert all(published[field] == quote[field] for field in ("minutes", "deadline", "priceMicroCcd"))

    # New shared work needs fresh permission. Numeric re-quotes then preserve that work.
    manual = {"expectedRevision": quoted["revision"], "scope": "Review only the first CSV column.",
              "criteria": "Document its completeness.", "priceMicroCcd": 41_000_000, "minutes": 60, "deadline": due}
    changed_scope = call("POST", proposal + "/quote", specialist, manual)
    assert not context(specialist)["settings"]["canProposeQuote"]
    verify_outcome(call("POST", intents, specialist, {**revisions(specialist), **quote}), "draft", "quoteMandateRequired")
    restored = call("POST", proposal + "/quote", specialist, {
        **manual, "expectedRevision": changed_scope["revision"],
        "scope": opened["description"], "criteria": opened["criteria"]})
    assert not context(specialist)["settings"]["canProposeQuote"]
    verify_outcome(call("POST", intents, specialist, {**revisions(specialist), **quote}), "draft", "quoteMandateRequired")

    call("POST", proposal + "/quote", specialist, {**manual, "expectedRevision": restored["revision"]})
    call("PUT", mandate, specialist, {**grant, **revisions(specialist)})
    before_requote = revisions(specialist)
    verify_outcome(call("POST", intents, specialist, {**before_requote, **quote}), "quotePublished", "withinMandate")
    quoted = call("GET", proposal, client)
    assert quoted["revision"] == 6 and len(quoted["versions"]) == 5
    assert quoted["versions"][-1]["scope"] == manual["scope"] and quoted["versions"][-1]["criteria"] == manual["criteria"]

    # A stale revoke cannot withdraw a replacement grant. A numeric quote alone
    # cannot prevent the owner from revoking the same grant they were viewing.
    call("PUT", mandate, specialist, {**active, "allowProposeQuote": False}, expected=409)
    assert context(specialist)["settings"]["canProposeQuote"]
    revoked = call("PUT", mandate, specialist, {**before_requote, "allowProposeQuote": False})
    assert not revoked["canProposeQuote"] and revoked["mandateRevision"] == before_requote["expectedMandateRevision"] + 1
    assert call("POST", intents, specialist, {**active, **quote}, key=key) == twins[0]
    call("POST", intents, specialist, {**quote, **active, "expectedProposalRevision": quoted["revision"]}, expected=409)
    verify_outcome(call("POST", intents, specialist, {**quote, **revisions(specialist)}), "draft", "quoteMandateRequired")
    assert not context(specialist)["settings"]["canProposeQuote"]

    # A newer policy needs its own grant, even if the old grant still has time left.
    call("PUT", mandate, specialist, {**grant, **revisions(specialist)})
    before_policy_change = revisions(specialist)
    call("PUT", policy, specialist, {**policy_input,
         "expectedProposalRevision": before_policy_change["expectedProposalRevision"],
         "expectedPolicyRevision": before_policy_change["expectedPolicyRevision"], "maxMinutes": 80})
    assert not context(specialist)["settings"]["canProposeQuote"]
    call("POST", intents, specialist, {**quote, **before_policy_change}, expected=409)
    verify_outcome(call("POST", intents, specialist, {**quote, **revisions(specialist)}), "draft", "quoteMandateRequired")

    short_expiry = datetime.now(timezone.utc) + timedelta(seconds=2)
    call("PUT", mandate, specialist, {**revisions(specialist), "allowProposeQuote": True,
                                     "expiresAt": short_expiry.isoformat()})
    expiring = revisions(specialist)
    time.sleep(max(0, (short_expiry - datetime.now(timezone.utc)).total_seconds()) + 0.15)
    verify_outcome(call("POST", intents, specialist, {**quote, **expiring}), "draft", "quoteMandateRequired")
    assert not context(specialist)["settings"]["canProposeQuote"]
    assert call("GET", proposal, client) == quoted

    call("GET", intents, observer, expected=404)
    assert call("GET", intents, client)["items"] == []
    review = call("POST", intents, client, {**revisions(client), "kind": "requestOwnerReview"})
    verify_outcome(review, "ownerReview", "requestedByOwnerAgent")
    private_history = call("GET", intents, client)["items"]
    assert len(private_history) == 1 and private_history[0]["reason"] == "requestedByOwnerAgent"
    assert all(entry["reason"] != "requestedByOwnerAgent" for entry in call("GET", intents, specialist)["items"])
    assert call("GET", proposal, specialist) == quoted
    decision = {"expectedRevision": quoted["revision"], "decision": "agree"}
    first = call("POST", proposal + "/decision", client, decision)
    assert first["status"] == "quoted" and first["revision"] == quoted["revision"]
    assert first["versions"][-1]["clientApproved"] and not first["versions"][-1]["specialistApproved"]
    assert first["versions"][-1]["proposedBy"] == "specialistAgent"
    available = brief_input["budgetMicroCcd"] - sibling_quote["priceMicroCcd"]
    assert context(client)["private"]["remainingBudgetMicroCcd"] == available
    call("GET", proposal + "/booking", client, expected=409)
    closed = call("POST", proposal + "/decision", specialist, decision)
    assert closed["status"] == "agreed" and closed["versions"][-1]["specialistApproved"]
    assert context(client)["private"]["remainingBudgetMicroCcd"] == available - quote["priceMicroCcd"]
    call("POST", intents, specialist, {**quote, **revisions(specialist)}, expected=409)
    assert call("GET", proposal, specialist) == closed


if __name__ == "__main__":
    check_agent_negotiation(sys.argv[1])
    print("Agent negotiation context, authority, idempotency, escalation and private history passed.")
