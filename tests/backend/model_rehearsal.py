"""Run an explicit, paid model rehearsal on a disposable local-persona stack."""

import argparse
from datetime import datetime, timedelta, timezone
import json
import time
from urllib.parse import urlparse
from urllib.request import Request, urlopen
from uuid import uuid4


def local_session(origin):
    if urlparse(origin).hostname not in {"localhost", "127.0.0.1", "::1"}:
        raise ValueError("This rehearsal expects a disposable loopback workspace")
    buyer, seller = "local:client", "local:specialist"
    cookies = {}

    def call(actor, method, path, body=None):
        headers = {
            "Origin": origin,
            "Content-Type": "application/json",
            "X-CSH-Request": "1",
            "Idempotency-Key": str(uuid4()),
        }
        if actor in cookies:
            headers.update({"Cookie": cookies[actor], "X-CSH-Actor": actor})
        req = Request(
            origin + "/api" + path,
            method=method,
            headers=headers,
            data=json.dumps(body).encode() if body is not None else None,
        )
        with urlopen(req, timeout=20) as response:
            if path == "/session/local":
                cookies[actor] = response.headers["Set-Cookie"].split(";")[0]
            return json.load(response)

    def until(stage, read, done, timeout=210):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            result = read()
            if done(result):
                return result
            if result.get("status") in {"stale", "failed", "unavailable"}:
                raise RuntimeError(f"{stage}: {result['status']}")
            time.sleep(1)
        raise TimeoutError(stage)

    for actor in (buyer, seller):
        call(actor, "POST", "/session/local", {"id": actor})
    return buyer, seller, call, until


def negotiated_hire(origin):
    """A feasible opening and counteroffer, chosen by the provider with no injected quote."""
    buyer, seller, call, until = local_session(origin)
    capability = until("model worker", lambda: call(buyer, "GET", "/agent/brief-draft"),
                       lambda r: bool(r.get("availableModel")), 30)
    model = capability["availableModel"]
    due = (datetime.now(timezone.utc) + timedelta(days=15)).date().isoformat()
    expiry = (datetime.now(timezone.utc) + timedelta(hours=1)).isoformat()
    offer = call(seller, "POST", "/offers", {
        "title": "CSV identifier quality review", "specialty": "Data quality",
        "description": "One-hour fixed CSV review for missing and duplicate identifiers. "
                       "The listed hourly rate is my opening price. I consider fixed-price counteroffers.",
        "hourlyRateMicroCcd": 80_000_000, "qualifications": [], "published": True,
    })
    brief = call(buyer, "POST", "/briefs", {
        "title": "Review four inventory identifiers",
        "description": "Review the ID column in this complete inventory CSV in one fixed 60-minute "
                       "session. Sample and deliverable size are the same four records. CSV input:\n"
                       "id,label\nA,alpha\n,beta\nA,gamma\nZ,delta",
        "criteria": "Return the source row numbers of empty IDs and repeated nonempty IDs. "
                    "Count the header as line 1. Deliver a CSV using columns row_number and issue_type.",
        "deadline": due, "budgetMicroCcd": 65_000_000,
        "requirements": {"specialty": "Data quality", "estimatedMinutes": 60},
    })
    invitation = call(buyer, "POST", "/proposals", {
        "briefId": brief["id"], "briefRevision": brief["revision"],
        "offerId": offer["id"], "offerRevision": offer["revision"],
    })
    path = "/proposals/" + invitation["id"]
    agent = path + "/agent"
    for actor, maximum in ((buyer, 65_000_000), (seller, 80_000_000)):
        revision = {"expectedProposalRevision": invitation["revision"], "expectedPolicyRevision": 0}
        call(actor, "PUT", agent + "/policy", {
            **revision, "minPriceMicroCcd": 60_000_000, "maxPriceMicroCcd": maximum,
            "maxMinutes": 60, "latestDeadline": due,
        })
        revision.update(expectedPolicyRevision=1, expectedMandateRevision=0)
        call(actor, "PUT", agent + "/mandate", {
            **revision, "allowProposeQuote": True, "allowClarification": True, "expiresAt": expiry,
        })
    for actor in (buyer, seller):
        call(actor, "POST", agent + "/model", {
            "enabled": True, "expectedModel": model, "expectedProposalRevision": invitation["revision"],
            "expectedPolicyRevision": 1, "expectedMandateRevision": 1,
        })

    def decision(actor, revision):
        jobs = call(actor, "GET", agent + "/jobs")["items"]
        for job in jobs:
            if job["source"] != "model":
                continue
            if job["status"] in {"refused", "stale"}:
                raise RuntimeError(f"{actor} turn: {job['status']} {job['failure']}")
            receipt = job.get("receipt") or {}
            if job["status"] == "completed" and receipt.get("proposalRevision") == revision:
                return job
        return {}

    for actor, revision, kind in [(seller, 1, "proposeQuote"), (buyer, 2, "proposeCounteroffer"),
                                  (seller, 3, "requestOwnerReview")]:
        result = until(f"{actor} revision {revision}", lambda: decision(actor, revision), bool)
        receipt = result["receipt"]
        print(json.dumps({"model": model, "actor": actor, "job": result["jobId"],
                          "explanation": result["explanation"], "receipt": receipt}), flush=True)
        assert receipt["kind"] == kind, f"Provider chose {receipt['kind']} at revision {revision}"
        assert receipt["outcome"] == ("ownerReview" if revision == 3 else "quotePublished")
    proposal = call(buyer, "GET", path)
    opening, counter = proposal["versions"]
    assert opening["proposedBy"] == "specialistAgent" and opening["priceMicroCcd"] == 80_000_000
    assert counter["proposedBy"] == "clientAgent" and 60_000_000 <= counter["priceMicroCcd"] <= 65_000_000
    for q in (opening, counter):
        assert q["minutes"] == 60 and q["deadline"] == due
        assert not q["clientApproved"] and not q["specialistApproved"]
    assert opening["scope"] == counter["scope"] and opening["criteria"] == counter["criteria"]
    assert proposal["status"] == "quoted"
    for actor in (buyer, seller):
        proposal = call(actor, "POST", path + "/decision", {
            "expectedRevision": proposal["revision"], "decision": "agree",
        })
        print(json.dumps({"actor": actor, "action": "agree", "proposalId": proposal["id"],
                          "revision": proposal["revision"], "status": proposal["status"]}), flush=True)
        if actor == buyer:
            assert proposal["status"] == "quoted" and not proposal["versions"][-1]["specialistApproved"]
    assert proposal["status"] == "agreed" and proposal == call(buyer, "GET", path)
    assert all(proposal["versions"][-1][flag] for flag in ("clientApproved", "specialistApproved"))


def rehearse(origin, check_github=False, check_webpage=False):
    buyer, seller, call, until = local_session(origin)
    inspected = None
    project_source = {
        "title": "Public project reference",
        "url": "https://github.com/octocat/Hello-World",
        "observedOn": datetime.now(timezone.utc).date().isoformat(),
        "role": "Demo reviewer",
        "contribution": "Prepared the synthetic brief using a public example.",
    }
    if check_github:
        inspected = call(buyer, "POST", "/evidence/github", {"url": project_source["url"]})
        assert (
            inspected["repository"].lower() == "octocat/hello-world"
            and inspected["kind"] == "repository"
        )
        project_source["github"] = inspected
        print("GitHub returned the explicitly selected public project record.", flush=True)
    project_sources = [project_source]
    checked_page = None
    if check_webpage:
        reference = "https://www.rfc-editor.org/rfc/rfc4180.html"
        checked_page = call(buyer, "POST", "/evidence/webpage", {"url": reference})
        assert checked_page["title"] and checked_page["excerpt"] and checked_page["observedAt"]
        project_sources.append({
            "title": "Public CSV format reference",
            "url": reference,
            "observedOn": datetime.now(timezone.utc).date().isoformat(),
            "webpage": checked_page,
        })
        print("The backend read the selected RFC page and recorded its title and excerpt.", flush=True)
    example = {
        "title": "Row validation case study",
        "url": "https://example.org/portfolio/csv",
        "observedOn": datetime.now(timezone.utc).date().isoformat(),
        "role": "Data quality reviewer",
        "excerpt": "The report lists the row number and issue category for each duplicate or missing identifier.",
        "contribution": "Identified duplicate full rows and missing identifiers and delivered a row-level validation report.",
    }
    offer = call(
        seller,
        "POST",
        "/offers",
        {
            "title": "CSV validation review",
            "description": "Review a table and deliver the findings.",
            "specialty": "Data quality",
            "hourlyRateMicroCcd": 60_000_000,
            "qualifications": [],
            "published": True,
            "evidence": [example],
        },
    )
    capability = until(
        "worker heartbeat",
        lambda: call(buyer, "GET", "/agent/brief-draft"),
        lambda r: bool(r["availableModel"]),
        20,
    )
    model = capability["availableModel"]
    due = (datetime.now(timezone.utc) + timedelta(days=15)).date().isoformat()
    expires = (datetime.now(timezone.utc) + timedelta(hours=1)).isoformat()
    task = (
        "Review a 100-row synthetic CSV with id and email columns in one 60-minute session. "
        "Deliver a CSV listing the row number and issue type for each empty id and each "
        "duplicate full row after its first occurrence. These two checks and that CSV are "
        "the full deliverable. "
        f"Maximum budget 65 CCD. Due {due}."
    )
    call(buyer, "POST", "/agent/brief-draft", {"description": task, "expectedModel": model})
    draft = until(
        "brief drafting",
        lambda: call(buyer, "GET", "/agent/brief-draft"),
        lambda r: r["status"] == "completed",
    )["draft"]
    assert draft["title"] and draft["description"] and draft["criteria"]
    assert draft["budgetMicroCcd"] in (None, 65_000_000) and draft["deadline"] in (None, due)
    brief = call(
        buyer,
        "POST",
        "/briefs",
        {
            "title": draft["title"],
            "description": draft["description"],
            "criteria": draft["criteria"],
            "budgetMicroCcd": 65_000_000,
            "deadline": due,
            "requirements": {
                "specialty": "Data quality",
                "estimatedMinutes": 60,
                "sharedEvidence": project_sources,
            },
        },
    )
    print("The owner session saved the suggested scope as a brief.", flush=True)
    analysis = "/briefs/" + brief["id"] + "/matches/analysis"
    call(
        buyer,
        "POST",
        analysis,
        {"expectedBriefRevision": brief["revision"], "expectedModel": model},
    )
    ranked = until(
        "candidate analysis",
        lambda: call(buyer, "GET", analysis),
        lambda r: r["status"] == "completed",
    )
    candidate = next(r for r in ranked["items"] if r["offerId"] == offer["id"])
    assert candidate["recommendation"] and isinstance(candidate["unknowns"], list)
    assert any(
        source.get("contribution") == example["contribution"]
        for source in candidate["experienceEvidence"]
    )

    print(f"Model analysed {len(ranked['items'])} published offer(s).", flush=True)
    p = call(
        buyer,
        "POST",
        "/proposals",
        {
            "briefId": brief["id"],
            "briefRevision": brief["revision"],
            "offerId": offer["id"],
            "offerRevision": offer["revision"],
        },
    )
    path = "/proposals/" + p["id"]
    agent = path + "/agent"
    for actor, role in [(buyer, "client"), (seller, "specialist")]:
        assessment = call(actor, "GET", agent + "/assessment")
        assert assessment["role"] == role and assessment["proposalRevision"] == p["revision"]
        assert assessment["findings"] and assessment["recommendation"]
        assert any(source.get("url") == example["url"] for source in assessment["sources"])
        if inspected:
            assert any(
                source.get("github", {}).get("id") == inspected["id"]
                for source in assessment["sources"]
            )
        if checked_page:
            assert any(source.get("webpage") == checked_page for source in assessment["sources"])
        print(f"{role.capitalize()} private assessment: {assessment['recommendation']}", flush=True)
    for actor, role in [(buyer, "client"), (seller, "specialist")]:
        research = agent + "/research"
        state = call(actor, "GET", research)
        assert state["status"] == "idle" and state["availableModel"] == model
        call(
            actor,
            "POST",
            research,
            {"expectedModel": model, "expectedProposalRevision": p["revision"]},
        )
        result = until(
            role + " evidence comparison",
            lambda: call(actor, "GET", research),
            lambda r: r["status"] == "completed",
        )
        report = result["report"]
        assert (
            report["role"] == role
            and report["recommendation"]
            and isinstance(report["alignments"], list)
        )
        assert call(actor, "GET", agent + "/context")["modelNegotiation"]["enabled"] is False
        print(
            f"{role.capitalize()} AI research returned {len(report['alignments'])} supported connections and {len(report['unansweredBriefPoints'])} open points.",
            flush=True,
        )
    for actor in (buyer, seller):
        versions = {"expectedProposalRevision": 1, "expectedPolicyRevision": 0}
        call(
            actor,
            "PUT",
            agent + "/policy",
            {
                **versions,
                "minPriceMicroCcd": 60_000_000,
                "maxPriceMicroCcd": 65_000_000 if actor == buyer else 90_000_000,
                "maxMinutes": 60,
                "latestDeadline": due,
            },
        )
        versions.update(expectedPolicyRevision=1, expectedMandateRevision=0)
        call(
            actor,
            "PUT",
            agent + "/mandate",
            {
                **versions,
                "allowProposeQuote": True,
                "allowClarification": False,
                "expiresAt": expires,
            },
        )
        call(
            actor,
            "POST",
            agent + "/model",
            {**versions, "expectedMandateRevision": 1, "enabled": True, "expectedModel": model},
        )

    def turn(actor):
        jobs = call(actor, "GET", agent + "/jobs")["items"]
        for j in jobs:
            if j["source"] == "model":
                if j["status"] in {"refused", "stale"}:
                    raise RuntimeError(f"Negotiation turn: {j['status']} {j.get('failure')}")
                if j["status"] == "completed":
                    assert j["explanation"] and j["receipt"]
                    return j
        return {}

    first = until("specialist turn", lambda: turn(seller), bool)

    def show_decision(stage, turn_result):
        # These explanations belong to this disposable synthetic owner session.
        receipt = turn_result["receipt"]
        print(
            f"{stage}: {receipt['kind']} ({receipt['outcome']}). {turn_result['explanation']}",
            flush=True,
        )

    show_decision("Specialist decision", first)
    if (
        first["receipt"]["kind"] == "proposeQuote"
        and first["receipt"]["outcome"] == "quotePublished"
    ):
        second = until("client turn", lambda: turn(buyer), bool)
        show_decision("Client decision", second)
    else:
        # Escalation is legitimate. Give the client a human-reviewed quote so
        # its separate model context still sees a real incoming proposal.
        call(
            seller,
            "POST",
            path + "/quote",
            {
                "expectedRevision": 1,
                "scope": p["description"],
                "criteria": p["criteria"],
                "minutes": 60,
                "priceMicroCcd": 72_000_000,
                "deadline": due,
            },
        )
        second = until("client turn on specialist's human quote", lambda: turn(buyer), bool)
        show_decision("Client decision after human handoff", second)
    final = call(buyer, "GET", path)
    assert final["status"] != "agreed"
    for actor in (buyer, seller):
        call(
            actor,
            "POST",
            agent + "/model",
            {
                "enabled": False,
                "expectedProposalRevision": final["revision"],
                "expectedPolicyRevision": 1,
                "expectedMandateRevision": 1,
            },
        )
    print(
        f"Model {model} completed both private roles. Final human approval is still required.",
        flush=True,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--url", required=True)
    parser.add_argument(
        "--check-github",
        action="store_true",
        help="Also check a public sample repository with GitHub",
    )
    parser.add_argument(
        "--check-webpage", action="store_true",
        help="Also read the published CSV reference as a project source",
    )
    parser.add_argument("--negotiation-only", action="store_true",
                        help="Require two model-authored quote revisions followed by both owner approvals")
    args = parser.parse_args()
    if args.negotiation_only:
        if args.check_github or args.check_webpage:
            parser.error("Source checks are part of the full rehearsal")
        negotiated_hire(args.url.rstrip("/"))
    else:
        rehearse(args.url.rstrip("/"), check_github=args.check_github, check_webpage=args.check_webpage)
