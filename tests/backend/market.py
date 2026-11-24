"""Exercise workspace privacy, snapshots and concurrency on a disposable local API."""

import json
import sys
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timedelta, timezone
from urllib.error import HTTPError
from urllib.request import Request, urlopen
from uuid import uuid4


def check_market(api_url):
    origin = api_url.rstrip("/")
    sessions = {}
    deadline = (datetime.now(timezone.utc) + timedelta(days=30)).date().isoformat()

    def call(method, path, actor=None, body=None, key=None, expect=200):
        headers = {"Content-Type": "application/json", "Origin": origin, "X-CSH-Request": "1"}
        if actor:
            headers.update({"X-CSH-Actor": actor, "Cookie": sessions[actor]})
        if body is not None:
            headers["Idempotency-Key"] = key or uuid4().hex
        request = Request(origin + "/api" + path, method=method, headers=headers,
                          data=json.dumps(body).encode() if body is not None else None)
        try:
            response = urlopen(request, timeout=10)
        except HTTPError as err:
            response = err
        with response:
            result = json.load(response)
            if expect is not None:
                assert response.status == expect, (method, path, response.status, result)
            else:
                return response.status, result
            if path == "/session/local":
                sessions[result["actor"]["id"]] = response.headers["Set-Cookie"].split(";")[0]
            return result

    client, specialist, observer = "local:client", "local:specialist", "local:observer"
    for actor in (client, specialist, observer):
        call("POST", "/session/local", body={"id": actor})
    samples = call("GET", "/offers")
    assert len({offer["ownerId"] for offer in samples}) >= 3
    claim = {"title": "Test programme", "issuer": "Test issuer", "url": "https://example.invalid/programme",
             "policyId": "ab" * 32}
    offer = {"title": "Test service", "description": "Scope for a test", "specialty": "Data",
             "hourlyRateMicroCcd": 32_000_000, "qualifications": [claim], "published": True}
    call("POST", "/offers", specialist, {**offer, "qualifications": [{**claim, "policyId": "a" * 63}]}, expect=422)
    listing = call("POST", "/offers", specialist, offer)
    offer_url = "/offers/" + listing["id"]
    assert listing == call("GET", offer_url)
    call("PUT", offer_url, observer, {**offer, "expectedRevision": 1}, expect=404)

    brief = {"title": "Review a dataset", "description": "Only this text can be shared.",
             "criteria": "Report missing values.", "budgetMicroCcd": 123_456_987, "deadline": deadline}
    call("POST", "/briefs", client, {**brief, "targetBudgetMicroCcd": brief["budgetMicroCcd"] + 1}, expect=422)
    key = uuid4().hex
    with ThreadPoolExecutor(max_workers=2) as workers:
        twins = list(workers.map(lambda _: call("POST", "/briefs", client, brief, key), range(2)))
    assert twins[0] == twins[1]
    brief_id = twins[0]["id"]
    assert twins[0]["targetBudgetMicroCcd"] is None
    assert twins[0]["remainingBudgetMicroCcd"] == brief["budgetMicroCcd"]
    assert sum(b["id"] == brief_id for b in call("GET", "/briefs", client)) == 1
    call("POST", "/briefs", client, {**brief, "title": "Changed"}, key, expect=409)
    call("GET", "/briefs/" + brief_id, specialist, expect=404)
    assert all(b["id"] != brief_id for b in call("GET", "/briefs", observer))

    invite = {"briefId": brief_id, "offerId": listing["id"], "offerRevision": 1,
              "briefRevision": 1, "requiredQualification": claim}
    call("POST", "/proposals", client, {**invite, "requiredQualification": {**claim, "policyId": "cd" * 32}}, expect=422)
    proposal = call("POST", "/proposals", client, invite)
    proposal_url = "/proposals/" + proposal["id"]
    assert "remainingBudgetMicroCcd" not in proposal and "targetBudgetMicroCcd" not in proposal
    assert "budgetMicroCcd" not in proposal and str(brief["budgetMicroCcd"]) not in json.dumps(proposal)
    assert proposal["requiredQualification"] == claim and proposal["qualifications"] == [claim]
    call("GET", proposal_url, observer, expect=404)
    call("POST", "/proposals", client, invite, expect=409)

    call("PUT", offer_url, specialist, {**offer, "qualifications": [], "published": False, "expectedRevision": 1})
    call("GET", offer_url, expect=404)
    assert not call("GET", offer_url, specialist)["published"]
    call("PUT", "/briefs/" + brief_id, client, {**brief, "title": "Changed title", "targetBudgetMicroCcd": 65_000_000, "expectedRevision": 1})
    assert call("POST", "/briefs", client, brief, key) == twins[0]
    assert call("GET", proposal_url, specialist) == proposal

    quote = {"expectedRevision": 1, "scope": "Read the dataset", "criteria": "Share the report.",
             "priceMicroCcd": 55_000_000, "minutes": 75, "deadline": deadline}
    call("POST", proposal_url + "/quote", client, quote, expect=403)
    with ThreadPoolExecutor(max_workers=2) as workers:
        quotes = list(workers.map(
            lambda text: call("POST", proposal_url + "/quote", specialist,
                              {**quote, "scope": text}, expect=None), ("First quote", "Second quote")))
    assert sorted(status for status, _ in quotes) == [200, 409], quotes
    version = next(record for status, record in quotes if status == 200)
    assert len(version["versions"]) == 1 and version["revision"] == 2
    revised = call("POST", proposal_url + "/quote", specialist, {**quote, "expectedRevision": 2})
    assert revised["versions"][0] == version["versions"][0] and len(revised["versions"]) == 2
    decision = {"decision": "agree", "expectedRevision": 3}
    call("POST", proposal_url + "/decision", observer, decision, expect=404)
    call("POST", proposal_url + "/decision", specialist, decision, expect=403)
    call("POST", proposal_url + "/decision", client, {**decision, "expectedRevision": 2}, expect=409)
    agreed = call("POST", proposal_url + "/decision", client, decision)
    assert agreed["status"] == "agreed"
    assert revised["versions"][-1]["specialistApproved"] and not revised["versions"][-1]["clientApproved"]
    assert agreed["versions"] == [*revised["versions"][:-1], {**revised["versions"][-1], "clientApproved": True}]
    assert call("GET", proposal_url, specialist) == call("GET", proposal_url, client) == agreed
    call("POST", proposal_url + "/quote", specialist, {**quote, "expectedRevision": 4}, expect=409)


    # Distinct proposals share the same private owner's current work-price ceiling.
    # A missing target on a legacy edit preserves it, and an explicit null clears it.
    private = "/briefs/" + brief_id
    assert call("GET", private, client)["remainingBudgetMicroCcd"] == brief["budgetMicroCcd"] - 55_000_000
    call("PUT", private, client, {**brief, "budgetMicroCcd": 10_000_000, "expectedRevision": 2}, expect=422)
    edited = call("PUT", private, client, {**brief, "budgetMicroCcd": 100_000_000, "expectedRevision": 2})
    assert edited["targetBudgetMicroCcd"] == 65_000_000 and edited["remainingBudgetMicroCcd"] == 45_000_000
    competing = []
    for provider in (specialist, observer):
        other = call("POST", "/offers", provider, offer)
        shared = call("POST", "/proposals", client, {**invite, "briefRevision": 3, "offerId": other["id"]})
        path = "/proposals/" + shared["id"]
        call("POST", path + "/quote", provider, {**quote, "priceMicroCcd": 35_000_000})
        competing.append(path)

    def accept(path):
        return call("POST", path + "/decision", client, {"decision": "agree", "expectedRevision": 2}, expect=None)

    with ThreadPoolExecutor(max_workers=2) as workers:
        outcomes = list(workers.map(accept, competing))
    assert sorted(status for status, _ in outcomes) == [200, 422], outcomes
    assert call("GET", private, client)["remainingBudgetMicroCcd"] == 10_000_000
    blocked = next(path for path, (status, _) in zip(competing, outcomes) if status == 422)
    assert call("GET", blocked, client)["status"] == "quoted"
    adjusted = call("PUT", private, client, {**brief, "budgetMicroCcd": 125_000_000,
                                           "targetBudgetMicroCcd": None, "expectedRevision": 3})
    assert adjusted["targetBudgetMicroCcd"] is None
    assert accept(blocked)[0] == 200
    assert call("GET", private, client)["remainingBudgetMicroCcd"] == 0


if __name__ == "__main__":
    check_market(sys.argv[1])
    print("Marketplace ownership, private budget, snapshots, idempotent retries and concurrent revisions passed.")
