# Local hiring rehearsal, 26 November 2026

One client hired the same specialist for two separate briefs. Both proposals went from discovery to final withdrawals. The API and worker ran against disposable PostgreSQL. GPT-6 Luna answered the draft, search, research and negotiation requests. Scripted participants used the authenticated owner endpoints. The specialist’s offer was a CSV review of 100 records, due 11 December, with a private client budget of 65 CCD.

## Search and dialogue

Three specialists published new offers alongside their three existing catalogue entries. The client requested the synthetic Data QA V1 programme and asked for each empty ID and every repeated nonempty ID after its first occurrence, with the source line and issue type. The client shared a checked CSV format reference. Olena’s dated work sample described her own contribution. The sample was a specialist declaration.

| Offer | Observed result |
| --- | --- |
| Olena, 60 CCD/hour | Matched both the declared programme and the requested checks. The agent recommended verification before inviting her. The local catalogue supplied no finalized calendar or credential status. |
| Daniel, 85 CCD/hour | Matched the declared programme. A 60-minute estimate exceeded the client's 65 CCD budget. |
| Sofia, 50 CCD/hour | Offered a format and delimiter check. Her offer lacked the requested programme and did not enter the two-candidate comparison. |

The client invited Olena. She asked whether the header counted as line one and which labels to use. The client confirmed `empty_id` and `duplicate_id`. Both roles received private research reports. The client’s report identified support for the work and outstanding questions. The specialist reviewed the task, project material and effort. In the dispute branch, three research jobs ended without a usable report. The observed statuses included `failed` and `stale`. Two fresh requests on the same proposal then produced one report per role. The API’s generic failure status did not establish a cause.

| Stage | What the rehearsal observed | Who had authority |
| --- | --- | --- |
| Draft and shortlist | The model prepared a draft and ranked the two offers listing the required programme. | The client saved the brief, selected the programme and invited the specialist. |
| Clarification | The participants shared the row numbering rule. A separate model turn asked about qualification and woke the other party’s agent. With insufficient evidence, that agent’s backend handed the question to its owner. | Either agent can ask within its mandate. A personal or custom question needs the recipient’s answer. |
| Quote and counteroffer | For the normal job the specialist agent referred pricing to its owner. In the disputed job the specialist proposed 80 CCD, and the client agent flagged the 65 CCD ceiling. The API refused to record client approval at 80 CCD. | An authorized agent can publish new numeric terms within its limits. A specialist’s own published quote records that specialist’s approval. An agent-authored quote records neither party’s approval. |
| Agreement | The specialist offered 60 CCD for 60 minutes. The client accepted quote revision 2 in the normal branch and revision 3 in the dispute branch. | Both owners must approve the same immutable quote. A newer version needs its own approvals. |
| Funding and work | The client funded the booking. The specialist proved the credential, put up the deposit and reserved time. The delivery signer issued an access receipt for exact bytes. | Wallet actions belong to participants. The client approves additional payment and accepts a delivered version. Assigned auditors vote on a disputed claim. |

In a separate control, authorized structured HTTP actions produced a specialist-agent quote of 80 CCD and a client-agent counteroffer of 60 CCD. Both approvals stayed false until the owners acted. In a live model control with all four example rows supplied and permission to quote, the specialist model still requested human review and said the quote action was unavailable. The recorded mandate was active when the worker handled the turn, permitted a 60 CCD quote for 60 minutes and had no open question blocking publication. The runs established the delegated action path and also showed that the model can hand a price decision back unnecessarily. The counteroffer in the structured control came from the test driver.

A third terminal outcome stopped before booking. The specialist could not confirm authorship of an example and answered `notKnown`. The client tried to accept an 85 CCD quote against a 65 CCD ceiling. The API returned HTTP 422, retained the unapproved revision, recorded the client’s subsequent decline and returned HTTP 409 on the booking route.

## Normal job

The accepted quote was 60 CCD for 60 minutes. After funding, ordinary capacity fell to 45 minutes. Confirmation failed without touching the pending booking. The specialist explicitly supplied the missing 15 minutes on the work date and confirmed with their deposit. Those minutes carried no surcharge.

The specialist later proposed **30 more minutes for 15 CCD** to also flag email fields containing no `@`. The client approved and funded that separate change. The revised work total became **90 minutes and 75 CCD**. The original 65 CCD ceiling had governed the pre-hire quote. The additional 15 CCD required a new wallet action from the client.

The first private delivery reported the empty ID on line 3 and missed both the duplicate on line 4 and the newly agreed email check on line 5. The client used the included correction. The specialist delivered the revised CSV, the access signer checked its bytes, and the contract rejected acceptance of the superseded file. The client accepted the corrected version. The specialist withdrew 76.002300 CCD including their deposit. The client withdrew their 1.002300 CCD deposit. The contract balance reached zero and repeated withdrawals failed.

## Disputed job

Here the original 60-minute, 60 CCD agreement stayed active. After the first delivery, the client requested an included correction for the missing duplicate. The specialist proposed an extra 30 minutes and 0.25 CCD. The client withheld approval, then the specialist withdrew the invoice. The booking kept its original price, deadline, allocations and reserves. The contract has an explicit withdrawal action for the specialist. The client expresses refusal by withholding approval.

The client opened a performance claim over **line 4 in the original scope**. Its ID repeated line 2 despite a different email address. The initial delivery listed only the empty ID on line 3. A CSV comparison reproduced the omission. The client committed the agreed criterion and private evidence, and the specialist filed a response. In the separate audit contract, two assigned test reviewers split 1–1. Applying a verdict at that point failed. The fresh votes in the repeat round were 2–0 in favour of the client. The agreed threshold was two. This repeat review follows an inconclusive round. The protocol provides no appeal of an already final platform verdict.

| Recipient | Gross withdrawal in CCD | What it included |
| --- | ---: | --- |
| Client | 61.103650 | 60 work principal, 1.003650 returned deposit and 0.100000 compensation |
| Specialist | 0.901200 | Remaining specialist deposit after 0.100000 compensation and 0.002450 in actual audit fees |
| Two panel members | 0.001350 and 0.001100 | Their first- and repeat-round reports |
| Fallback | 0 | No assignment was needed |

All 62.007300 CCD were accounted for. The contract held zero after withdrawal. Each reviewer’s withdrawal cost 0.002044 CCD in the local engine, more than their synthetic fee. This matters when choosing test tariffs and interpreting a gross credit as a net payment. The reviewers’ votes were scripted. The service verified who could submit them and which outcome the votes authorized.

## Evidence and replay

The two saved API proposals preserve their IDs, quote revisions, scope, criteria, price, deadline, selected programme and owner approvals. During replay, the test maps the two local personas to funded test accounts. Account identity is part of the agreement commitment, so each receipt records both the original and the wallet-mapped digest. The marketplace, audit and CIS-4 modules execute in the local Concordium Wasm engine. The test issues and proves a synthetic credential, invokes the verifier and contract, and reads back the private bytes from SeaweedFS before signing access. Browser Wallet sign-in, a public network transaction and a human auditor’s independent assessment require separate evidence. [Approved proposals](../tests/fixtures/hiring) · [Public Testnet acceptance](workspace.md#public-testnet-acceptance)

Build the local contract modules and supply the SeaweedFS 4.55 binary. Run the following command from the repository root with an empty output directory. It replays the two saved agreements without calling the model. Each branch emits a receipt. The runner independently recomputes the expected findings from the 100 input rows and checks the exported files against the recorded digests. [Build the contracts](../contracts/marketplace/README.md) · [Private storage prerequisites](backend-operations.md#private-delivery)

```sh
python3 tests/backend/hiring_replay.py --weed /absolute/path/to/weed --output .local/hiring-replay
```

The normal request ID was `5fc51a36b8ace41b09ddaedb9e3130db96df764a513c1407d883faf9095c14f0`. The disputed request ID was `bd0a2b243cbf798118f41b24fb6049065b2d527cc219daa778a7a2e3f8919d37` and its audit case was `9b4a84db28da6880a750d7c927af394b93505cce799f710c188cffe18bb76306`.
