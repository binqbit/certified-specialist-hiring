"""Confirm owner-only candidate matching, versioned pricing and issuer restrictions."""
from datetime import datetime, timedelta, timezone
from uuid import uuid4
import json
from urllib.error import HTTPError
from urllib.request import Request, urlopen


def check_matching(origin):
    buyer, seller = "local:client", "local:specialist"
    sessions = {}

    def request(method, path, owner, body=None, expected=200):
        headers = {"Origin": origin, "X-CSH-Request": "1", "Idempotency-Key": uuid4().hex}
        if owner in sessions:
            headers.update({"Cookie": sessions[owner], "X-CSH-Actor": owner})
        if body is not None:
            headers["Content-Type"] = "application/json"
        req = Request(origin + "/api" + path, method=method, headers=headers,
                      data=None if body is None else json.dumps(body).encode())
        try:
            response = urlopen(req, timeout=10)
        except HTTPError as error:
            response = error
        with response:
            data = response.read()
            assert response.status == expected, (path, response.status, data[:500])
            if path == "/session/local":
                sessions[owner] = response.headers["Set-Cookie"].split(";")[0]
            return json.loads(data)

    for owner in [buyer, seller]:
        request("POST", "/session/local", owner, {"id": owner})
    deadline = (datetime.now(timezone.utc).date() + timedelta(days=15)).isoformat()
    required_id, other_id = "ab"*32, "cd"*32
    def qualification(policy):
        return {"title": "Data QA", "issuer": "Issuer 1", "url": "https://issuer.example/",
                "policyId": policy}
    sample = {"title": "Offer matching check", "specialty": "Data quality", "description": "Review a CSV.",
              "hourlyRateMicroCcd": 50_000_000, "published": True,
              "qualifications": [qualification(required_id), qualification(other_id)]}
    rates = [{"withinDays": 1, "multiplierBps": 12500}]
    offer = request("POST", "/offers", seller, {**sample, "deadlineRates": rates})
    updated = request("PUT", "/offers/" + offer["id"], seller, {**sample, "expectedRevision": 1})
    assert updated["deadlineRates"] == rates and updated["revision"] == 2
    request("PUT", "/offers/"+offer["id"], seller, {**sample, "expectedRevision": 2,
            "deadlineRates": [rates[0], rates[0]]}, 422)
    approved = {"title": "Public scope", "url": "https://client.example/doc", "observedOn": "2023-01-01"}
    inputs = {"title": "Matching brief", "description": "Review public data",
              "criteria": "Provide report", "budgetMicroCcd": 102_345_678, "deadline": deadline}
    requirements = {"specialty": "Data quality", "estimatedMinutes": 75,
                    "acceptedPolicyIds": [required_id], "sharedEvidence": [approved]}
    brief = request("POST", "/briefs", buyer, {**inputs,"requirements": requirements})
    base = "/briefs/" + brief["id"]
    current = request("PUT", base, buyer, {**inputs,"expectedRevision": 1})
    assert current["requirements"] == brief["requirements"]
    request("GET", base+"/matches", seller, expected=404)
    page = request("GET", base+"/matches", buyer)
    items = list(page["items"])
    while page["next"]:
        page = request("GET", base+"/matches?after="+page["next"], buyer)
        items.extend(page["items"])
    fit = next(x for x in items if x["offerId"] == offer["id"])["assessment"]
    assert fit["status"] == "unknown" and fit["finalizedBlock"] is None
    assert "capacityUnknown" in fit["unknowns"] and "registryUnavailable" in fit["unknowns"]
    invite = {"briefId":brief["id"], "briefRevision":2, "offerId":offer["id"], "offerRevision":2}
    request("POST","/proposals",buyer,{**invite,"requiredQualification":qualification(other_id)},422)
    proposal = request("POST","/proposals",buyer,{**invite,"requiredQualification":qualification(required_id)})
    agent_path="/proposals/"+proposal["id"]+"/agent/context"
    buyer_context=request("GET",agent_path,buyer)
    seller_context=request("GET",agent_path,seller)
    assert buyer_context["private"]["matching"]["acceptedPolicyIds"] == [required_id]
    assert "acceptedPolicyIds" not in json.dumps(seller_context)
    assert seller_context["shared"]["offer"]["deadlineRates"] == rates
    assert buyer_context["shared"]["brief"]["evidence"] == [approved]
    public_check = request("GET","/proposals/"+proposal["id"]+"/eligibility",seller)
    assert "effortNeeded" in public_check["unknowns"]
    assert str(inputs["budgetMicroCcd"]) not in json.dumps(public_check)

if __name__ == "__main__":
    import sys
    check_matching(sys.argv[1])
    print("Owner matching, immutable pricing, issuer restrictions and unknown chain evidence passed.")
