"""Run an explicit, paid model rehearsal on a disposable local-persona stack."""

import argparse
from datetime import datetime, timedelta, timezone
import json
import time
from urllib.parse import urlparse
from urllib.request import Request, urlopen
from uuid import uuid4


def rehearse(origin):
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
            "requirements": {"specialty": "Data quality", "estimatedMinutes": 60},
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
    assert any(r["offerId"] == "sample-data-quality" for r in ranked["items"])
    print(f"Model analysed {len(ranked['items'])} published offer(s).", flush=True)
    p = call(
        buyer,
        "POST",
        "/proposals",
        {
            "briefId": brief["id"],
            "briefRevision": brief["revision"],
            "offerId": "sample-data-quality",
            "offerRevision": 1,
        },
    )
    path = "/proposals/" + p["id"]
    agent = path + "/agent"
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
    rehearse(parser.parse_args().url.rstrip("/"))
