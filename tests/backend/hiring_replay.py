"""Replay two approved local proposals through private delivery and final withdrawals."""

import argparse
from collections import Counter
import csv
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from delivery_storage import ROOT, node


def verify_auditor_fees(outcome):
    report_fees = Counter()
    for round_name in ("first", "repeat"):
        for report in outcome["audit"][round_name]["reports"]:
            report_fees[report["auditor"]] += report["networkFeeMicroCcd"]

    payouts = outcome["payouts"]
    gross_paid = 0
    for withdrawal in payouts["withdrawals"]:
        account = withdrawal["account"]
        if account not in report_fees:
            continue
        gross = withdrawal["creditedMicroCcd"]
        fee = withdrawal["withdrawNetworkFeeMicroCcd"]
        balance_change = withdrawal["accountAfterMicroCcd"] - withdrawal["accountBeforeMicroCcd"]
        if balance_change != gross - fee or withdrawal["withdrawnMicroCcd"] != gross:
            raise ValueError(f"Withdrawal does not reconcile for auditor {account}")
        reports = report_fees.pop(account)
        gross_paid += gross
        print(f"Auditor {account} in microCCD: gross {gross}, reports {reports}, "
              f"withdrawal fee {fee}, net {balance_change - reports}")
    if report_fees or gross_paid != payouts["auditFeesMicroCcd"]:
        raise ValueError("Auditor withdrawals do not account for all completed reviews")


def verify_findings(output):
    normal = output / "normal"
    accepted = json.loads((normal / "chain-receipt.json").read_bytes())["outcome"]
    disputed = json.loads((output / "dispute/chain-receipt.json").read_bytes())["outcome"]
    evidence = disputed["evidence"]
    source = (normal / "source.csv").read_bytes()
    first = (normal / "first-delivery.csv").read_bytes()
    final = (normal / "accepted-delivery.csv").read_bytes()
    if source != evidence["sourceCsv"].encode() or first != evidence["deliveredCsv"].encode():
        raise ValueError("The two cases must refer to the same source and first delivery")
    for content, digest in (
        (source, accepted["sourceSha256"]),
        (first, accepted["correction"]["supersededDeliverySha256"]),
        (first, disputed["deliveryDigest"]),
        (final, accepted["correction"]["acceptedDeliverySha256"]),
    ):
        if hashlib.sha256(content).hexdigest() != digest:
            raise ValueError("CSV bytes do not match the receipt")

    def rows(content, headers):
        reader = csv.DictReader(io.StringIO(content.decode()))
        if reader.fieldnames != headers:
            raise ValueError(f"Unexpected CSV columns: {reader.fieldnames}")
        return list(reader)

    source_rows = rows(source, ["id", "email"])
    if len(source_rows) != 100:
        raise ValueError("The approved brief requires 100 records")
    seen = set()
    original, added = [], []
    for line, row in enumerate(source_rows, 2):
        if not row["id"]:
            original.append((line, "empty_id"))
        elif row["id"] in seen:
            original.append((line, "duplicate_id"))
        seen.add(row["id"])
        if "@" not in row["email"]:
            added.append((line, "invalid_email"))

    def findings(content):
        return [(int(row["row_number"]), row["issue_type"])
                for row in rows(content, ["row_number", "issue_type"])]

    missing = sorted(set(original) - set(findings(first)))
    if missing != [(4, "duplicate_id")] or missing != list(map(tuple, evidence["missingFromReport"])):
        raise ValueError("The performance claim must identify the omitted agreed finding")
    if sorted(findings(final)) != sorted(original + added):
        raise ValueError("The accepted report must satisfy the original and added requirements")
    verify_auditor_fees(disputed)


def replay(weed, output):
    output.mkdir(parents=True, exist_ok=True)
    if any(output.iterdir()):
        raise ValueError("Choose an empty output directory for this run")
    agents = output / "agents"
    agents.mkdir()
    for branch in ("normal", "dispute"):
        name = f"{branch}-proposal.json"
        shutil.copyfile(ROOT / "tests/fixtures/hiring" / name, agents / name)

    with tempfile.TemporaryDirectory(prefix="csh-hiring-") as tmp:
        root = Path(tmp)
        secrets = root / "secrets"
        env = {k: v for k, v in os.environ.items() if not k.startswith(("CSH_", "OPENAI_"))}
        env["CSH_BACKEND_SECRETS_DIR"] = str(secrets)
        subprocess.run([ROOT / "infra/backend/manage", "--delivery", "init"],
                       cwd=ROOT, env=env, check=True)
        keys = secrets / "delivery"
        with node(weed, root / "store", keys / "s3_identities") as endpoint:
            env.update(
                CSH_S3_ENDPOINT=endpoint,
                CSH_S3_BUCKET="csh-delivery",
                CSH_S3_REGION="us-east-1",
                CSH_S3_ACCESS_KEY_FILE=str(keys / "s3_signer_id"),
                CSH_S3_SECRET_KEY_FILE=str(keys / "s3_signer_secret"),
                CSH_REHEARSAL_S3_WRITER_ID_FILE=str(keys / "s3_api_id"),
                CSH_REHEARSAL_S3_WRITER_SECRET_FILE=str(keys / "s3_api_secret"),
                CSH_REHEARSAL_DIR=str(output),
                CSH_REHEARSAL_DAY="2026-11-26",
            )
            subprocess.run([
                "cargo", "test", "--locked", "-p", "backend", "--lib",
                "booking::work::signing::rehearsal::replay_agreed_proposals_to_withdrawal",
                "--", "--exact", "--ignored",
            ], cwd=ROOT, env=env, check=True)

    # Cargo also succeeds if its filter matches zero tests. Require fresh receipts
    # linking both contract executions to the approved inputs.
    for branch in ("normal", "dispute"):
        proposal = json.loads((agents / f"{branch}-proposal.json").read_text())
        path = output / branch / "chain-receipt.json"
        receipt = json.loads(path.read_text())
        if receipt["booking"]["sourceProposal"] != proposal["id"] or receipt["scenario"] != branch:
            raise ValueError(f"Unexpected proposal in {path}")
        print(f"{branch}: {path}")
    verify_findings(output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--weed", type=Path, required=True, help="Local SeaweedFS binary")
    parser.add_argument("--output", type=Path, required=True, help="Empty directory for receipts")
    args = parser.parse_args()
    replay(args.weed.resolve(strict=True), args.output.resolve())
