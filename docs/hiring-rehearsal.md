# Rehearse a hiring agreement

Two saved agreements follow the same specialist from a request to review a 100-row CSV through final payment. One job ends with an accepted correction. The other reaches a repeat audit. Use the local replay to check the work, private file access and settlements with fresh accounts and contracts.

## Run the replay

From the repository root, run the offline contract suite. It builds the required modules, starts private storage and checks both agreements.

```sh
docker compose -f compose.yaml up --build --exit-code-from test test
```

To keep the files and receipts on the host, build the native contract artifacts and supply the SeaweedFS 4.55 `weed` binary. The output directory must be new or empty. [Contract build and test environment](development.md#run-the-contract-suite)

```sh
python3 tests/backend/hiring_replay.py \
  --weed /absolute/path/to/weed \
  --output .local/hiring-replay
```

Each branch writes a `chain-receipt.json`. The replay checks the approved terms, file digests, independently recomputed CSV findings and final balances. It maps the saved local participants to funded test accounts, creates a synthetic credential and verifies its proof against CIS-4. The recorded proposal digest and the wallet-mapped digest capture the change in participant identity. [Approved input agreements](../tests/fixtures/hiring)

## How the parties reached agreement

In the original local API and model rehearsal on 26 November 2026, the client asked for missing IDs and duplicates, with a line number and issue type for each finding. The private budget was 65 CCD. Two offers listed the requested qualification. Olena's rate was 60 CCD per hour, Daniel's was 85 CCD, and a third offer covered only format checks. The client invited Olena. Her work sample was self-declared. The parties clarified how to count the header row and agreed to 60 CCD for 60 minutes.

| Stage | Agent action | Participant action |
| --- | --- | --- |
| Discovery | Draft the brief, compare published evidence and flag uncertain qualifications or cost. | The client selects the programme, saves the brief and invites a specialist. |
| Negotiation | Ask a question or publish a quote or counteroffer within the owner's mandate. Hand questions about personal experience or unsupported commitments to the owner. | Client and specialist approve the same revision. A proposal authored by an agent still needs both decisions. A participant can decline and stop before funding. |
| Booking | Present the terms, deposits, availability and unresolved checks. | The client funds the booking. The specialist presents the credential and confirms with their deposit and reserved time. |
| Work and audit | Show what is due and make agreed evidence available to the authorized participants. | The specialist submits changes or delivery. The client approves extra payment, requests a correction, accepts the work or opens a claim. Assigned auditors issue their own decisions. |

The offline command starts from the two saved, approved proposals. Running a new live conversation requires a configured model worker and a separately authorized model call. Public-wallet acceptance also requires a funded Testnet deployment and an issued credential. [Agent workflow](agent-integration.md) · [Public Testnet acceptance](workspace.md#public-testnet-acceptance)

## Accepted correction

1. The funded job requires 60 minutes, but only 45 ordinary minutes remain on the requested date. The specialist supplies the additional 15 minutes and confirms. This covers the originally quoted work at its agreed price.
2. The specialist proposes a new email-format check for 30 more minutes and 15 CCD. The client approves and funds it. The revised job totals 90 minutes and 75 CCD.
3. The first delivery misses a duplicate and the added email issue. The client uses the included correction. The signer reads the revised file and the client accepts it. The superseded version can no longer be accepted.
4. The specialist withdraws 76.002300 CCD, including the returned deposit. The client withdraws their 1.002300 CCD deposit. The contract balance reaches zero and repeated withdrawals fail.

## Declined extra work and audit

1. The specialist proposes an extra 30 minutes for 0.25 CCD. The client withholds approval and the specialist withdraws the invoice. The original 60-minute, 60 CCD terms remain in force.
2. The client opens a claim about the duplicate on line 4, which belonged to the original scope. The specialist files a response. Two assigned reviewers split 1–1. Settlement is unavailable without a verdict.
3. The second round reaches the agreed threshold of two votes for the client. This repeat round resolves an inconclusive first round. The final verdict binds the marketplace settlement.

| Recipient | Gross local credit |
| --- | ---: |
| Client, including work principal, remaining deposit and compensation | 61.103650 CCD |
| Specialist after compensation and audit fees | 0.901200 CCD |
| Two reviewers for their first- and second-round reports | 0.001350 and 0.001100 CCD |
| Fallback reviewer | 0 CCD |

The four withdrawals account for all 62.007300 CCD and leave the contract balance at zero. The example tariffs are deliberately small. Under the replay's local fee schedule, submitting reports and withdrawing costs each reviewer more than their gross credit. The receipt records fees and net wallet changes separately. Reviewers in this scenario are scripted participants. A public receipt and an independent human assessment require a separate engagement.
