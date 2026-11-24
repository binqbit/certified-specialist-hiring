"""Run two owner-scoped turns across worker restarts on a disposable local stack."""
import json
import time
from datetime import datetime, timedelta, timezone
from urllib.request import Request, urlopen
from uuid import uuid4


def check_worker_turns(origin, stop_worker, start_worker):
    buyer, seller = "local:client", "local:specialist"
    cookies = {}

    def request(actor, method, path, body=None):
        headers = {"Origin": origin, "Content-Type": "application/json", "X-CSH-Request": "1",
                   "Idempotency-Key": str(uuid4())}
        if actor in cookies:
            headers.update({"Cookie": cookies[actor], "X-CSH-Actor": actor})
        with urlopen(Request(origin + "/api" + path, method=method, headers=headers,
                             data=json.dumps(body).encode() if body is not None else None), timeout=10) as res:
            if path == "/session/local":
                cookies[actor] = res.headers["Set-Cookie"].split(";")[0]
            return json.load(res)

    def await_receipt(actor, predicate):
        until = time.monotonic() + 30
        while time.monotonic() < until:
            receipt = next((r for r in request(actor,"GET",agent+"/intents")["items"] if predicate(r)), None)
            if receipt:
                return receipt
            time.sleep(0.2)
        raise AssertionError("The worker did not record the expected private turn")

    now = datetime.now(timezone.utc)
    deadline = (now + timedelta(days=14)).date().isoformat()
    for owner in (buyer, seller):
        request(owner,"POST","/session/local",{"id":owner})
    brief = request(buyer,"POST","/briefs",{"title":"Recover a negotiation","description":"Review CSV",
        "criteria":"List empty cells","budgetMicroCcd":15_000_000,"deadline":deadline})
    offer = request(buyer,"GET","/offers/sample-data-quality")
    proposal = request(buyer,"POST","/proposals",{"briefId":brief["id"],"briefRevision":1,
        "offerId":offer["id"],"offerRevision":offer["revision"]})
    base = "/proposals/"+proposal["id"]
    agent = base+"/agent"
    def versions(owner):
        v=request(owner,"GET",agent+"/context")
        return dict(expectedProposalRevision=v["revision"],expectedPolicyRevision=v["settings"]["policyRevision"],
                    expectedMandateRevision=v["settings"]["mandateRevision"])
    for owner in (buyer,seller):
        request(owner,"PUT",agent+"/policy",{"expectedProposalRevision":1,"expectedPolicyRevision":0,
            "minPriceMicroCcd":1,"maxPriceMicroCcd":15_000_000,"maxMinutes":60,"latestDeadline":deadline})
        request(owner,"PUT",agent+"/mandate",{**versions(owner),"allowProposeQuote":True,
            "expiresAt":(now+timedelta(hours=1)).isoformat()})
    terms={"minutes":45,"priceMicroCcd":10_000_000,"deadline":deadline}
    stop_worker()
    try:
        created=request(seller,"POST",agent+"/jobs",{**terms,**versions(seller),"kind":"proposeQuote"})
        jobs=request(seller,"GET",agent+"/jobs")["items"]
        assert jobs[0]["jobId"] == created["jobId"] and jobs[0]["status"] == "pending"
        assert request(buyer,"GET",agent+"/jobs")["items"] == []
    finally:
        start_worker()
    review=await_receipt(buyer,lambda r:r["kind"]=="requestOwnerReview")
    assert review["terms"]==terms and review["proposalRevision"]==2
    stop_worker()
    try:
        counter={**terms,"priceMicroCcd":9_000_000,"kind":"proposeCounteroffer",**versions(buyer)}
        resolved=request(buyer,"POST",agent+"/reviews/"+review["reviewId"]+"/resolve",
                         {"expectedProposalRevision":2,"resolution":"resume","nextIntent":counter})
        assert resolved["jobId"]
    finally:
        start_worker()
    await_receipt(seller,lambda r:r["kind"]=="requestOwnerReview" and r["proposalRevision"]==3)
    p=request(buyer,"GET",base)
    assert p["revision"]==3 and p["status"]=="quoted"
    assert [(q["proposedBy"],q["priceMicroCcd"]) for q in p["versions"]]==[
        ("specialistAgent",10_000_000),("clientAgent",9_000_000)]
    assert all(not q["clientApproved"] and not q["specialistApproved"] for q in p["versions"])
