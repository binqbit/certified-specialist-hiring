use super::{
    dataset, deliver, market, store_material, work, Fixture, BUYER, DEPLOYMENT, SPECIALIST, ZERO,
};
use concordium_std::Amount;
use ed25519_dalek::SigningKey;
use marketplace::{
    ChangeInvoice, ClaimBalance, ClaimKey, ContractError, Digest, InvoiceRef, Overtime,
    RequestCorrection, WorkOutcome,
};
use serde_json::{json, Value};
use std::{fs, path::Path};

pub(super) async fn run(
    f: &mut Fixture,
    id: Digest,
    key: &SigningKey,
    proposal: &str,
    evidence_dir: &Path,
) -> Value {
    let original = work(f, id);
    let t = f.request(id).terms;
    let source = dataset::source();
    let source_digest = store_material(f, id, proposal, DEPLOYMENT, source.as_bytes()).await;
    let change_text = b"Add 30 minutes and 15 CCD to report all source email fields containing no @ as invalid_email. Keep the existing two columns and include the original ID findings.";
    let document = store_material(f, id, proposal, DEPLOYMENT, change_text).await;
    let added = 30;
    let surcharge = Amount::from_ccd(15);
    // The specialist opens 30 more ordinary minutes in addition to the original shortfall.
    f.set_day(t.first_day, added);
    let invoice = ChangeInvoice {
        id,
        agreement: original.agreement,
        expected_sequence: original.invoice_sequence,
        document,
        remaining_minutes: original.minutes,
        added_minutes: added,
        surcharge,
        first_day: t.first_day,
        last_day: t.last_day,
        deadline: t.deadline,
        overtime: vec![Overtime {
            day: t.first_day,
            minutes: 15,
        }],
    };
    let hash = f
        .call(SPECIALIST, "proposeChange", ZERO, &invoice)
        .unwrap()
        .parse_return_value()
        .unwrap();
    let reference = InvoiceRef {
        id,
        agreement: original.agreement,
        invoice: hash,
    };
    let pending = work(f, id);
    assert_eq!(pending.price, original.price);
    assert_eq!(pending.agreement, original.agreement);
    market::assert_rejected(
        f.call(BUYER, "approveChange", ZERO, &reference)
            .unwrap_err(),
        ContractError::WrongAmount,
    );
    assert_eq!(work(f, id), pending);
    f.call(BUYER, "approveChange", surcharge, &reference)
        .unwrap();
    let amended = work(f, id);
    assert_eq!(amended.minutes, original.minutes + added);
    assert_eq!(amended.price, t.work_price + surcharge);
    assert_eq!(amended.version, original.version + 1);
    assert_eq!(amended.agreement, hash);
    assert_eq!(f.request(id).reserves.work, amended.price);
    let schedule = f.request(id).allocations;
    assert_eq!(schedule.len(), 1);
    assert_eq!(schedule[0].ordinary_minutes, amended.minutes - 15);
    assert_eq!(schedule[0].overtime_minutes, 15);
    let mut findings = dataset::expected_ids(&source);
    for (index, line) in source.lines().enumerate().skip(1) {
        let (_, email) = line.split_once(',').expect("two synthetic CSV fields");
        if !email.contains('@') {
            findings.push((index + 1, "invalid_email"));
        }
    }
    findings.sort_unstable();
    let complete = "row_number,issue_type\n3,empty_id\n4,duplicate_id\n5,invalid_email\n";
    let mut expected = String::from("row_number,issue_type\n");
    for (line, issue) in findings {
        expected.push_str(&format!("{line},{issue}\n"));
    }
    assert_eq!(
        expected, complete,
        "delivered CSV must match the source and both scopes"
    );
    let first = "row_number,issue_type\n3,empty_id\n";
    assert_ne!(first, expected);
    fs::write(evidence_dir.join("source.csv"), source.as_bytes()).unwrap();
    fs::write(evidence_dir.join("first-delivery.csv"), first).unwrap();
    fs::write(evidence_dir.join("accepted-delivery.csv"), complete).unwrap();
    let v1 = deliver(f, id, key, proposal, DEPLOYMENT, first.as_bytes()).await;
    let reason = store_material(
        f,
        id,
        proposal,
        DEPLOYMENT,
        b"Include the duplicate ID at line 4 and the invalid email at line 5, as already agreed.",
    )
    .await;
    f.call(
        BUYER,
        "requestCorrection",
        ZERO,
        &RequestCorrection {
            delivery: v1,
            reason,
        },
    )
    .unwrap();
    assert_eq!(work(f, id).corrections, 1);
    assert_eq!(work(f, id).price, amended.price);
    let v2 = deliver(f, id, key, proposal, DEPLOYMENT, complete.as_bytes()).await;
    market::assert_rejected(
        f.call(BUYER, "acceptDelivery", ZERO, &v1).unwrap_err(),
        ContractError::InvalidDelivery,
    );
    f.call(BUYER, "acceptDelivery", ZERO, &v2).unwrap();
    assert_eq!(work(f, id).outcome, Some(WorkOutcome::Accepted));
    let mut receipts = Vec::new();
    for (name, account, amount) in [
        (
            "specialist",
            SPECIALIST,
            amended.price + t.specialist_deposit,
        ),
        ("client", BUYER, t.buyer_deposit),
    ] {
        let claim = ClaimKey { id, account };
        let credit: ClaimBalance = f.view("viewClaimBalance", &claim).unwrap();
        assert_eq!(credit.credited, amount);
        assert_eq!(credit.withdrawn, ZERO);
        let before = f.account_balance(account);
        let withdrawal = f.call(account, "withdraw", ZERO, &id).unwrap();
        assert_eq!(
            f.account_balance(account),
            before + amount - withdrawal.transaction_fee
        );
        let ledger: ClaimBalance = f.view("viewClaimBalance", &claim).unwrap();
        assert_eq!(ledger.credited, ledger.withdrawn);
        market::assert_rejected(
            f.call(account, "withdraw", ZERO, &id).unwrap_err(),
            ContractError::NothingClaimable,
        );
        receipts.push(json!({"role":name,"withdrawnMicroCcd":amount.micro_ccd(),"withdrawalFeeMicroCcd":withdrawal.transaction_fee.micro_ccd()}));
    }
    assert_eq!(f.balance(), ZERO);
    json!({"sourceSha256":hex::encode(source_digest),"sourceRecords":100,"sourceRowOne":"header",
        "change":{"offeredBy":"specialist","approvedBy":"buyer","addedMinutes":added,"surchargeMicroCcd":surcharge.micro_ccd(),
        "documentSha256":hex::encode(document),"agreement":hex::encode(hash),"minutes":amended.minutes,"priceMicroCcd":amended.price.micro_ccd(),
        "ordinaryMinutes":schedule[0].ordinary_minutes,"overtimeMinutes":schedule[0].overtime_minutes},
        "correction":{"requestedBy":"buyer","submittedBy":"specialist","surchargeMicroCcd":0,"reasonSha256":hex::encode(reason),"supersededDeliverySha256":hex::encode(v1.content),"acceptedDeliverySha256":hex::encode(v2.content),"staleAcceptance":"InvalidDelivery","acceptedFindingsCsv":complete},
        "outcome":"Accepted","withdrawals":receipts,"escrowMicroCcd":f.balance().micro_ccd()})
}
