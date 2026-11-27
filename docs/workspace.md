# Marketplace workspace

Start the backend stack, then open the specialist directory at `/`. Its URL keeps the active search, specialty and sort order so you can share a filtered view. The qualification guide is at `/guide` and the private workspace is at `/workspace`. Rust serves the React application and JSON API at the same origin. The browser stores the session in an HTTP-only cookie. PostgreSQL holds private briefs, published and draft service offers, invitations and quote revisions. [Start the stack](../README.md#run-the-marketplace-workspace) · [Open the directory](http://127.0.0.1:8080)

## Public information

Every wallet participant has one public account URL, `/accounts/<address>`, whether they act as a client, a specialist, or both. Paste a full Concordium address into the directory search and choose **View account**, or follow a participant link from an offer or shared proposal. Account aliases resolve to the same canonical address used for wallet ownership. The page shows the public photo, published services and, when a chain deployment is configured, the qualification portfolio. An address with no published activity can still be opened. An empty page reveals neither registration nor private activity. Synthetic local personas have no Concordium account URL.

The Rust API serves the public guide at `/how-it-works/`, the privacy policy at `/privacy/` and the terms of use at `/terms/`. All three pages are readable without signing in or enabling JavaScript. The footer links to the specialist directory, qualification guide and workspace. Its Help section includes a direct email link for product and privacy requests. The privacy policy identifies the operator. Update the operator’s name and email address in [the public contact file](../apps/web/site/contact.json). Review the published notices when the operator, data processing, or booking capabilities change.

Certified uses Concordium for wallet sign-in. If a deployment later adds Google OAuth, configure its verified public domain and matching homepage and privacy URLs in Google’s consent settings. [Google Cloud app verification requirements](https://support.google.com/cloud/answer/13464321?hl=en)

## Try the local journey

1. In **Specialist directory**, search by service, specialist, issuer or qualification, filter by specialty, or sort by lowest hourly rate. Open **CSV data quality review** to inspect Olena Kovalenko’s service and the source for her listed qualification. Choose **Qualifications** in the main navigation to find recommended programmes and issuer verification resources. On a phone, open the navigation menu to reach it.
2. Choose **Sign in → Maya Chen**, then **Create a brief**. Enter the scope, acceptance criteria, UTC deadline and private spending limit. You can also record a preferred target. Choose **Save private brief → Find a specialist**, open Olena’s offer, then choose **Share a brief**. Inspect the shared fields, select a required qualification if applicable, then choose **Share brief**. The invitation freezes the brief, offer and listed qualifications at those revisions. Both budget figures stay private.
3. In a second browser profile, sign in as **Olena Kovalenko**. Open **My workspace → Proposals**, select Maya’s brief and choose **Prepare quote**. Review the scope, acceptance criteria and deadline. Enter the fixed price in CCD and the effort in minutes, then **Send quote**. Use **Revise quote** to send a new version while negotiation remains open. Both parties can inspect previous quotes.
4. As Maya, open the proposal and choose **Refresh proposal**. Review the latest quote, remaining work budget and qualification requirement. Choose **Agree to terms**, review the version and **Confirm agreement**. Each agreed work price counts against the same brief’s limit. Above the remaining limit, Maya can edit her private budget or Olena can revise the quote. The local **Booking** section records the boundary between this agreement and wallet funding.
5. From the directory, choose **Offer a service**. Fill in the form and save a private draft, or select **Publish in directory** when ready. Open **My workspace → My offers** to manage it. Edit the saved offer and clear that checkbox to unpublish it. Existing invitations retain the snapshot shared with their recipients.

The demo enables five synthetic local accounts and seeds three sample services. Anyone with access to the loopback workspace can choose any of those accounts. Use synthetic content for this profile. Data persists in the PostgreSQL volume, including changes to the visibility of a sample offer. Start `./infra/backend/manage --production up` for a separate public directory. It shows published services belonging to real accounts and accepts wallet sign-in once the node and public origin are configured. [Compose deployment settings](backend-operations.md#choose-a-deployment)

## Specialist profile photo

Sign in and open **My workspace → My offers → Profile photo**. Choose **Upload photo** to publish a JPEG, PNG or WebP image up to 5 MiB. The image can be up to 8192 pixels per side and 24 megapixels in total. The server crops the centre to a square, respects camera orientation and stores a 256 × 256 WebP thumbnail in PostgreSQL. It discards the original file and its metadata.

The same photo appears beside the specialist’s name across their public offers. Use **Change photo** to replace it or **Remove photo** to return to initials. Photo changes apply to the account independently of offer revisions, agreements and on-chain qualifications.

## Private negotiation settings

Open a proposal in **My workspace → Proposals**. Under **Private agent settings and activity**, each owner can set their private limits and grant time-limited permission for clarifications and numeric offers. A counteroffer or delegated quote needs both owners’ approval on that revision. With an AI-enabled worker, each owner can start or stop model turns under those permissions and read the rationale in their private activity. An owner can end their private review or resume it with a specific next action. Each participant sees their own drafts and review requests. Both can read a published quote through the proposal’s usual history. [Internal negotiation agents](agent-integration.md)

## Wallet sign-in and booking

Wallet sign-in requires a Testnet node, a configured public origin and Concordium Wallet for Web. Booking also requires a deployed marketplace and audit contract, a published qualification policy, an issued credential in the specialist’s wallet, and a matching Web3 ID verifier. Set the following environment variables on the host before starting or updating the Compose stack.

| Setting | Purpose |
| --- | --- |
| `CSH_LOCAL_PERSONAS=false` | Enables the deployment to use wallet accounts. |
| `CSH_PUBLIC_ORIGIN` | Exact browser origin, including a nondefault port. For a remote deployment, terminate HTTPS and preserve the original Host header. |
| `CSH_TESTNET_NODE` | Concordium gRPC v2 endpoint origin. Remote endpoints require HTTPS. The server checks Testnet genesis and reads finalized blocks. |
| `CSH_MARKET_INDEX`, `CSH_MARKET_SUBINDEX`, `CSH_MARKET_MODULE` | Instance coordinates and exact module reference for the deployed marketplace. |
| `CSH_DELIVERY_PUBLIC_KEY` | Ed25519 public key of the separate access signer for work-enabled bookings. Configure the delivery overlay and check the signer before funding. |
| `CSH_VERIFIER_URL` | Fixed verifier origin for the same network, instance, module and verifier key. Remote origins require HTTPS. Loopback URLs resolve inside the API container. |

Choose **Sign in with Concordium Wallet** and approve the short-lived message bound to the origin and selected account. The server checks the signatures against the account’s finalized keys and thresholds. Spending requires a separate transaction approval. Changing the wallet account or network ends the current workspace session. The API holds no spending key. [Configure the Web3 ID verifier](../services/web3id-verifier/README.md)

1. As the specialist, open **My workspace → My offers → On-chain booking settings**. Choose **Browse published auditor lists** or enter the publisher and ID of a list. Review its exact revision and members, then approve the offer update in Wallet. Under **Daily availability**, review the civil date, free minutes and published day boundaries before approving the update.
2. When creating or editing a directory offer, add a qualification with its issuer and source. To bind a wallet booking, import a published Web3 ID policy with matching registry evidence from the specialist's finalized portfolio, or supply the exact policy ID. The client can inspect **On-chain portfolio** on the offer page, then select the qualification when sharing a brief. Issuer resources and published policy metadata help assess the programme. The specialist proves possession later for that specific booking.
3. After agreement, open **Booking** as the client. Select the independent panel members, strict-majority threshold, separate fallback auditor, dispute policy, four review windows and each party’s compensation limit. For work-enabled deployments also review the access signer, review duration and number of included corrections. **Review funding and fees** shows the fixed work price and separate deposits. Each deposit covers the fees for both possible panel rounds, the fallback and that party’s compensation limit. Approve **Fund request in Wallet** after reviewing the amounts. Wallet displays the network fee separately.
4. As the specialist, open the same proposal’s **Booking** section. Review the funded request and the selected terms. If ordinary availability falls short, allocate the missing minutes across distinct eligible dates. Choose **Prove qualification in Wallet**, inspect the disclosure request, then **Confirm booking and deposit in Wallet**. Confirmation reserves the agreed hours and specialist deposit together. Before confirmation the client can withdraw a pending request. The agreed date runs through 23:59:59.999 UTC, and expiry is the earlier of that deadline and 48 hours from preparation.
5. **Refresh finalized state** shows the status and separate reserves reported by the contract. Before Wallet opens, the backend reserves one action for the signed-in account and booking. After an interruption, open the booking on either device to see the pending action. The worker checks a returned transaction hash and records the finalized result. If Wallet closed before returning a hash, look it up in Wallet and enter it under **Check finalized result**. Clear the attempt only after checking that Wallet did not submit it. Recent wallet activity includes the result and any contract rejection code. An attempt marked unsubmitted stays available for recovery. If Wallet later returns its hash, the worker reconciles it separately from any newer action. If the live booking or work view returns a service error, the signed-in wallet can still read its last recorded transaction status, hash and rejection reason from the database. Signing and recovery actions resume when the live view loads. The booking ID is stable for the same agreement and deployment.

Open **Work and review** on a confirmed work-enabled booking to submit a version, download the exact private bytes or act on a correction, change invoice or dispute. The independent signer checks the finalized specialist submission and reads the stored bytes. Recording its receipt in Wallet starts the agreed review clock. Acceptance or settlement credits each payee, who can then withdraw. The workspace shows the credited, withdrawn and available amounts. Earlier bookings funded through the legacy entrypoint retain their original behavior.

**Review withdrawal** shows the gross credit, the estimated network fee and the resulting change to the connected account balance. The estimate uses the finalized balance block and the account’s minimum valid signature count. An additional signature or a change in network rates can affect the fee shown by Wallet. If the estimate is unavailable, check the fee in Wallet before signing. An auditor choosing tariffs also pays the network fee for each report they submit. A first round and a repeat round can therefore incur two report fees before one withdrawal.

The parties can agree a replacement for a fallback arbitrator whose window elapsed. A compromise or late acceptance splits fees for completed reviews, and the specialist covers the last microCCD if the total is odd. The contract credits the unused deposits back to their respective owners.

Panel members and fallback auditors can find assigned bookings under **My workspace → Audit cases** with their Testnet account. Open the booking to see the current round, deadline and evidence. When a vote is available, choose an answer and attach the report before reviewing the wallet action.

## Public registries

Sign in with a Testnet wallet and open **My workspace → Public registries**. Under **Auditor terms**, publish your availability, the hash of your published terms, and separate fees for the first round, repeat round and fallback assignment. Under **Auditor lists**, open a list ID under your own account to create or revise a named list of registered auditor addresses. Wallet shows the exact update and network fee. Existing offers can keep using their selected revision.

The list directory contains publications observed by this workspace. To add one published elsewhere, open **My offers → On-chain booking settings → Browse published auditor lists** and look up its publisher and ID. The API reads the finalized revision before adding the reference. Selecting a directory entry fills the offer form. Review and sign the offer separately.

**My qualification portfolio** publishes up to 16 claims under your wallet account. You can add a published programme ID or an external award with an issuer and public verification URL. Removing a claim updates the current portfolio. Previous on-chain publications remain public. **Publish a certification programme** registers the issuer's CIS-4 policy and returns its ID after finalization. [Guide for issuers](web3-id-credentials.md#publish-and-select-a-policy)

If a registry publication is interrupted, return to the same account and browser and check its finalization. For a missing hash, find the transaction in Wallet and enter its hash. A successful result must match the account, contract, method and encoded publication.

## API

All routes below begin with `/api`. Private reads require the session cookie. Send `X-CSH-Request: 1` on mutations. Include `X-CSH-Actor` with the current actor ID on authenticated product mutations, and on sign-out to protect against a session switch in another tab. For offer, brief, invitation, quote and decision writes, send one `Idempotency-Key` per intent. Retry with the same key and original payload. For edits or decisions, send the revision the owner reviewed. A revision conflict requires a fresh read before applying a new change.

| Resource | Operations |
| --- | --- |
| `/session`, `/session/local`, `/session/challenge`, `/session/verify` | Read or end a session, select a synthetic local account or prove control of a wallet account. |
| `/accounts/{address}` | Read a public Testnet account by its full address or any Concordium alias. Returns the canonical address, public photo URL and published offers. Available when local personas are disabled. |
| `/evidence/github`, `/evidence/webpage` | POST the selected `url` to preview its dated GitHub record or the public page’s title and text. The owner chooses which checked material to attach. |
| `/profile/avatar` | Replace the signed-in account’s photo with `PUT` and a raw image body with the matching `Content-Type`. Remove it with `DELETE`. Both return `avatarUrl`, which is null after removal. |
| `/avatars/{actor_id}/{digest}` | Read the current public thumbnail. Follow the URL supplied by the session or offer response. |
| `/offers`, `/offers/mine`, `/offers/{id}` | Browse published services, inspect private drafts as the owner, create and revise listings. |
| `/qualifications/recommendations`, `/chain/specialists/{account}/qualifications` | Read the advisory catalogue or inspect the specialist’s portfolio at a pinned finalized block. |
| `/briefs`, `/briefs/{id}` | Create, list, read and edit the owner’s private briefs and budgets. |
| `/agent/brief-draft` | Request an AI suggestion for the signed-in account or read the current result. The owner reviews and saves the brief separately. |
| `/briefs/{id}/matches/analysis` | Request a private comparison of the most relevant offers across the catalogue or read the report and its evidence. |
| `/briefs/{id}/matches` | Check up to eight published offers per page against the owner’s remaining budget, specialty, accepted and preferred policies, effort and deadline. Pass the returned `next` as `after` for the next page. The requested date, alternatives and registry evidence share a finalized block. Missing evidence is reported explicitly. |
| `/proposals/{id}/eligibility` | Check the selected qualification, current booking settings and calendar for the latest shared terms. Only the two participants can read this result. The specialist proves possession when confirming. |
| `/proposals`, `/proposals/{id}`, `/proposals/{id}/quote`, `/proposals/{id}/decision` | Invite a specialist, view a shared snapshot and quote revisions, agree or decline. |
| `/proposals/{id}/agent/clarifications`, `/proposals/{id}/agent/clarifications/{questionId}/answer` | Participants ask a question or reply with a note and evidence for the current revision. |
| `/proposals/{id}/agent/{context,assessment,research,policy,mandate,intents,model}` | Read the participant’s negotiation context, manage owner permissions and evaluate or inspect private actions. [Methods and payloads](agent-integration.md#http-interface) |
| `/proposals/{id}/agent/jobs`, `/proposals/{id}/agent/reviews/{review}/resolve` | Queue an owner-scoped action, inspect its outcome or resolve a pending private review. |
| `/registry/account`, `/registry/lists`, `/registry/lists/inspect` | Read the signed-in wallet’s finalized auditor terms and qualification profile, page through observed lists, or look up a public list by publisher and ID. |
| `/specialist/setup`, `/specialist/setup/offer`, `/specialist/setup/availability` | Read the signed-in specialist’s setup and prepare their own wallet updates. |
| `/proposals/{id}/booking`, `/proposals/{id}/booking/prepare` | Read the current booking or prepare the buyer’s reviewed funding call. |
| `/proposals/{id}/wallet-attempts`, `/proposals/{id}/wallet-attempts/{attempt}` | GET recent attempts for the signed-in wallet. POST a reviewed booking or work update with a fresh UUID before signing. POST `attach` with the hash returned by the wallet, `recover` with a manually retrieved finalized hash or `cancel` for a confirmed unsubmitted attempt. Each journal entry binds the target deployment, sender, method, microCCD amount and parameter digest. |
| `/proposals/{id}/booking/finalized` | Read the last finalized block and booking state reconciled by the worker. |
| `/proposals/{id}/work`, `/work/assignments` | Read the current version, case, allowable actions and account balance, or find assigned cases. |
| `/proposals/{id}/work/materials/{agreement}/{kind}/{digest}`, `/proposals/{id}/work/materials/{digest}` | Upload raw bytes with PUT, or retrieve an authorized private attachment with GET. The SHA-256 digest must match the contents. The per-file limit is 16 MiB. |
| `/chain`, `/chain/challenges`, `/chain/presentations` | Read deployment pins, request a booking challenge and verify a presentation through the configured verifier. |

## Verification

Push and pull-request CI assign the checks to three jobs.

| Job | Checks |
| --- | --- |
| `backend` | Rust formatting and Clippy, ordinary backend tests, database integration tests and signer readiness on a disposable PostgreSQL instance. |
| `workspace` | Compose configuration, API and browser journeys, production startup, monitoring and backup recovery. Each deployment scenario has its own projects and volumes. They share the runner's Docker build cache. |
| `test` (Local contract tests) | Compiled Wasm contracts, Web3 ID proofs, wallet and wire-format interoperability, private delivery and withdrawals. |

Run the workspace and browser journeys locally with the following commands.

```sh
npm --prefix tests/e2e ci
(cd tests/e2e && npx --no-install playwright install --only-shell chromium)
python3 tests/backend/check.py --browser
```

The suite starts disposable Compose projects, tests concurrent writes and access checks, restores the database, and opens Chromium in separate client, specialist and observer sessions. For a single browser scenario, set `CSH_WEB_BASE_URL` to the origin of an already running disposable demo and run, for example, `npm --prefix tests/e2e test -- specs/agent-turns.spec.js`. Set `CSH_CHROMIUM_PATH` to use an existing Chromium executable.

For frontend development, run `npm --prefix apps/web ci`, then `npm --prefix apps/web run dev` against the default local backend at port 8080. Set `CSH_DEV_API_ORIGIN` to target another local API. The dev proxy preserves the browser’s Host header for same-origin session and upload checks. The app shell owns the base theme. Feature directories own their responsive layouts. [App shell and theme](../apps/web/src/app)

The local contract profile executes the workspace funding payload against the marketplace, audit and CIS-4 Wasm modules and checks Web3 ID proof interoperability. Public Testnet confirmation requires a separate run with an issued credential, wallet consent and funded accounts. [Run the local contract environment](../README.md#run-the-local-contract-environment)

### Public Testnet acceptance

Use the same work-enabled marketplace, audit instance, CIS-4 registry and synthetic credential throughout. Sign in from separate browser profiles as the funded client and specialist. Start with sufficient ordinary minutes and testnet CCD for two independent requests. Record the genesis hash, instance addresses, module references, wallet version and the two request IDs.

1. Fund A and B with the required deposits. While the credential is active, use the specialist’s wallet to produce a separate authorization for each request. Leave B open in a separate tab without reloading it so the authorization stays in memory.
2. Confirm A. Have the test issuer revoke the credential and wait for that transaction to finalize. While B’s authorization is still fresh and its required hours are available, check that B cannot confirm. If the wallet’s simulation rejects the call, record the simulation and its block. A finalized rejection needs its own transaction hash. Read both requests, the calendar and all three reserves after the attempt.
3. Cancel B as the client, or expire it after its deadline. Verify that the contract returned the work price and client deposit together. On A, submit private work, verify the downloaded bytes as the client, record the access receipt, accept the same version and withdraw the specialist’s credit. Compare the change in account balances with the contract amounts and account for the separate network fees.
4. Reopen the booking from another browser signed in with the same account. Compare the journal entries and final booking state with the transactions on the node. Retain the public hashes and the recorded results. Keep private delivery bytes, wallet presentations and signing material out of the demo.
