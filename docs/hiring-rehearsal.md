# Local hiring rehearsal, 26 November 2026

One client hired the same specialist for two separate briefs. Both proposals went from discovery to final withdrawals. The API and worker ran against disposable PostgreSQL. GPT-6 Luna answered the draft, search, research and negotiation requests. Scripted participants used the authenticated owner endpoints. The specialist’s offer was a CSV review of 100 records, due 11 December, with a private client budget of 65 CCD.

The original observations below include failures. The [follow-up verification](#follow-up-verification) records which failures could be reproduced, what changed and where a public wallet is still needed.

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

## Follow-up verification

### Agent negotiation

The original specialist turn combined permission to publish a price with diagnostics for later booking. In a live reproduction the model calculated 80 CCD for a one-hour session, then asked its owner to act because the synthetic invitation lacked a booking credential. Clarifying the wording alone still produced unnecessary handoffs on fully specified work. The worker now supplies the actions authorized for this role and revision. The specialist supplies effort from the brief and can choose to price it at the published rate. The client can propose a lower authorized bid for the same work. Publishing on Testnet still checks whether the concrete terms are bookable.

| Live provider control | Observed through the API and the real model worker |
| --- | --- |
| Two new invitations for a fixed one-hour session | On both, the specialist agent published 80 CCD, the client agent countered at 60 CCD, and the specialist agent sent quote revision 3 to its owner. Scope, minutes and date stayed the same. Neither quote carried an owner approval. The first owner's decision left the proposal quoted. The second owner's decision completed agreement on that revision. |
| Original four-row offer, brief and quote-only mandate | The specialist agent published the authorized 60 CCD for 60 minutes. The client agent handed the feasible terms to its owner. |
| Unknown dataset size and acceptance criteria | The specialist agent asked a clarification question. The proposal had no price or quote revision at that point. |

The two bilateral proposal IDs were `b89019c0-3828-4bfb-acaf-e3373c66d274` and `f08a68f0-8215-4be9-a6a3-b347100984bb`. Their client ceiling was 65 CCD. Owner decisions used separate authenticated synthetic participant sessions. Each worker chose its action on the first attempt in these two runs. A separate controlled-provider check sent an effort estimate whose rate-derived price exceeded the mandate. The worker saved a private draft for the owner and left the shared proposal revision unchanged. Different tasks or model responses can still warrant a handoff. The offline work and settlement replay uses the original saved 100-row agreements. [Live provider rehearsal command](agent-integration.md#recovery-and-verification) · [Bilateral rehearsal](../tests/backend/model_rehearsal.py)

### Proposal research

On database schema 24, GPT-6 Luna completed one private report per participant. Giving the client permission to negotiate immediately hid their completed report as stale. The quote revision, price limits, shared facts and underlying evidence were identical. The old fingerprint included the negotiation grant. Separately, a later change could obscure a failed job behind a stale status. The three historical unsuccessful requests retained too little information to attribute each of them to a specific cause.

The same PostgreSQL database was migrated to schema 25 and the migration command was repeated. The specialist kept the original report ID and could still read the report after granting their agent permission. The already stale client digest could no longer be matched to the historical inputs. Both participants then explicitly requested new research. A change confined to the negotiating mandate preserved both results. Publishing a 60 CCD quote advanced the proposal revision and both old reports became stale with reason `inputsChanged`. Each participant requested a new report for that revision. All four post-upgrade reports completed against the real provider.

The worker now records a finite reason when a job fails. The API can report a later change of inputs separately. A controlled-provider test covers a response citing an unavailable source. A temporary failure reading finalized eligibility can be rechecked without sending another model request. [Research lifecycle and diagnostics](agent-integration.md)

### Auditor costs

The Wasm replay recorded the account balance and charged transaction fee for each report and final withdrawal. Both verdict rounds were needed. This example uses a single signature per transaction and a local price of one microCCD per unit of energy.

| Gross credit in CCD | First report fee | Repeat report fee | Withdrawal fee | Total wallet change after all three transactions |
| ---: | ---: | ---: | ---: | ---: |
| 0.001350 | 0.002117 | 0.002078 | 0.002044 | −0.004889 CCD |
| 0.001100 | 0.002036 | 0.002409 | 0.002044 | −0.005389 CCD |

The withdrawal simulation consumed 1,803 energy. The serialized update and its signature added 241, matching the 2,044 charged by the local engine. The wallet review estimates the withdrawal separately and verifies that the simulated transfer matches the displayed credit before opening the signing request. New auditors must enter each tariff explicitly. They can choose zero or account for the cost of each report in their published price. [Wallet workflow](workspace.md#public-registries)

For comparison, a read-only query of public Testnet block **51,333,547** (`b59e8b0d819b8885364bd5287a85c1c8043e18ea7814ed4260847107a0ebadfe`, 26 November 2026 at 20:42:08 UTC) returned EUR/energy of 1/50,000 and microCCD/EUR of 1,559,289,428,212,480,000/3,886,204,641. Repricing the locally measured 2,044 energy at that block gives **16.402573 test CCD**. This is a historical estimate calculated from two observations. A public withdrawal receipt requires a deployed marketplace, a funded participant and a finalized transaction. The separate public wallet acceptance run also requires an issued credential and cooperation from its holder and issuer. [Concordium Testnet endpoint](https://docs.concordium.com/en/mainnet/tutorials/setup-env.html) · [Public acceptance procedure](workspace.md#public-testnet-acceptance)
