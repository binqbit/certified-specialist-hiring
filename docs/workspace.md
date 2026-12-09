# Using the marketplace

The directory opens at `/`. Search for a specialty, service, issuer or specialist, or open `/guide` to explore recommended qualifications. You can share a filtered directory URL. A wallet participant's public profile at `/accounts/<address>` shows their public photo, published offers and, when configured, their on-chain qualification portfolio. Their briefs, budgets and negotiations are private.

## Try the local journey

Use synthetic content because anyone who can access the local demo can select its sample accounts. Open the client and specialist in separate browser profiles to keep their sessions independent. [Start the local demo](../README.md#run-the-demo)

1. Choose **Sign in → Maya Chen**, then **Create a brief**. Set the title to `Review an import CSV`, the scope to `Check 100 rows for missing IDs and duplicates`, and the acceptance criteria to `Return a CSV listing the row number and issue type`. Set the private budget limit to `100` CCD and choose a future UTC deadline. Select **Save private brief**, then **Find a specialist**.
2. Open **CSV data quality review** and review Olena's listed qualification. Choose **Share a brief**, select the saved brief if needed and choose **Share brief**. Olena receives a snapshot of the brief and offer. Maya's budget stays private.
3. In the other browser profile, choose **Sign in → Olena Kovalenko**, then **My workspace → Proposals**. Open the invitation and choose **Prepare quote**. Keep the brief's scope, acceptance criteria and deadline, enter `72` CCD and `60` minutes, then choose **Send quote**. Sending the quote records Olena's approval of those terms.
4. As Maya, select **Refresh proposal**, review the quote, then choose **Agree to terms → Confirm agreement**. Both profiles show **Agreed terms** after refreshing the proposal. An agent-authored quote needs separate approval from both people. Wallet funding and delivery require a configured Testnet deployment.

Both people can work manually. For optional brief drafting, candidate comparison, private research or delegated negotiation, see [Marketplace agents](agent-integration.md).

## Publish a service

Choose **Offer a service**, enter the description, rate and qualifications, then save a draft or select **Publish in directory**. Manage the listing under **My workspace → My offers**. You can unpublish a service while the offers already shared in invitations keep their agreed snapshots.

Under **My offers → Profile photo**, upload a JPEG, PNG or WebP image up to 5 MiB. The service displays a square thumbnail. Removing the photo restores the account's initials. A portfolio entry or link is a claim by its publisher. You can inspect the issuer and source before deciding which qualification to require.

## Wallet sign-in and booking

The operator configures the public origin, a Testnet node, the contract deployment, verifier and independent delivery signer. The specialist needs an eligible credential in Concordium Wallet for Web. A funded client and specialist use separate accounts and approve each transaction in their own wallets. Switching accounts or networks ends that wallet session. If verification is temporarily unavailable, retry the wallet check to reopen the private workspace. [Deployment settings](backend-operations.md#choose-a-deployment) · [Verifier setup](../services/web3id-verifier/README.md)

1. **Set up the offer.** As the specialist, use **My offers → On-chain booking settings** to select the trusted auditor list and publish daily capacity. Include the appropriate published Web3 ID policy on the offer. The client selects the required programme when sharing the brief.
2. **Fund the agreed revision.** In **Booking**, the client selects independent reviewers, the voting threshold and a separate fallback. Review the dispute fees and windows, compensation caps, delivery signer, review period and included corrections. The wallet funding amount covers the fixed price and the client's dispute deposit. The network fee is separate.
3. **Confirm.** The specialist reviews the funded terms, proves the qualification in Wallet and signs confirmation with their deposit. The contract reserves the hours and deposit together. If capacity changed, the specialist can explicitly add eligible dated overtime. A pending request can be withdrawn before expiry or refunded on expiry.
4. **Review delivery.** Open **Work and review**. The specialist submits the exact version. Recording the independent signer's access receipt starts the review window. The client can read the private file, accept it or request an included correction. Additional scope or fees require separate approval. Assigned reviewers find cases under **My workspace → Audit cases**.
5. **Withdraw.** After acceptance, settlement or a final ruling, each payee can inspect their credit and request a withdrawal. Wallet shows the network fee before signing.

The workspace requires a contract with delivery and payouts to fund new work or add a specialist deposit. For an older pending booking, the client can still withdraw before expiry, or a participant can trigger the refund once it expires. These actions use the finalized request even if the original funding review is missing. Existing confirmed bookings follow the rules of the contract that holds their funds.

If a browser closes during signing, reopen the booking under the same account and inspect the recorded attempt. If Wallet submitted a transaction but the workspace has no hash, copy its hash from Wallet and choose **Check finalized result**. Clear an unsubmitted attempt only after checking Wallet. This avoids sending the same payment twice.

## Public registries

Under **My workspace → Public registries**, reviewers publish their terms and separate tariffs for the first round, repeat round and fallback. List publishers choose registered reviewers and publish a named list. Browse lists observed by the workspace or look one up by publisher and ID. Existing bookings retain their quoted panel and fees.

A specialist can publish up to 16 portfolio claims, including programme references and external qualifications with a verification link. A certification centre can publish a policy for its issuer registry. The client chooses which issuer to accept. Previous publications remain part of the public record. [Guide for issuers](web3-id-credentials.md)

## Public Testnet acceptance

Use a test issuer that can revoke the specialist's credential, a work-enabled marketplace and its audit contract. Record the network, contract instances and module references. Use two separate funded requests with enough ordinary capacity to confirm either one after the other.

1. While the credential is active, obtain a fresh specialist authorization for each request. Keep the second authorization in its open tab.
2. Confirm the first request and have the issuer revoke the credential. After revocation finalizes, try confirming the second while its authorization and capacity are still valid. Record the simulated rejection or the finalized transaction and its block. Check both requests, capacity and reserves.
3. Withdraw or expire the pending request. Check the return of its price and client deposit. On the confirmed request, privately deliver the file, check the received bytes, record the access receipt, accept the version and withdraw. Account for network fees separately when comparing balances.
4. Reopen the booking in another browser signed in with the same account. Compare the workspace history with finalized transactions. Retain public transaction references separately from wallet presentations, signing keys and private files.

[Run the offline equivalent](development.md#run-the-contract-suite)
