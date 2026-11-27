# Professional qualifications on Concordium

A specialist can list an award on their profile, and a client can ask for a particular issuer’s wallet credential when booking. The profile helps the client discover evidence. To confirm the booking, the specialist proves that they hold the exact credential the client selected and that it is bound to their Concordium account.

## Qualifications a centre could issue

The marketplace recommends programmes by specialty and provides issuer-controlled resources for checking them. These four examples have published verification routes. The marketplace catalogue currently has no attributed Concordium registry for them. A certification centre can use the issuance steps below to make its award verifiable at booking.

| Existing programme | Relevant work | Verification resource |
| --- | --- | --- |
| AWS Certified Cloud Practitioner | Introductory AWS cloud, billing or governance review | [AWS digital certification badges](https://aws.amazon.com/certification/certification-digital-badges/) |
| Microsoft Certified: Azure Fundamentals | Introductory Azure architecture or governance workshop | [Microsoft Learn credential sharing and verification](https://learn.microsoft.com/en-us/credentials/certifications/cred-share-validate) |
| Certified Kubernetes Administrator (CKA) | Kubernetes cluster administration | [Linux Foundation certification verification](https://training.linuxfoundation.org/certification/verify/) |
| Professional Scrum Master I (PSM I) | Scrum team facilitation | [Scrum.org certification holder search](https://www.scrum.org/certification-list) |

## Find suitable qualifications and inspect a specialist's evidence

An external profile claim identifies the title, issuer and public verification URL the specialist supplied. For instance, an independent laboratory can confirm its own calibration course through an award record. Check the award through the issuer’s authenticated verification channel, with the specialist’s consent where required. Anyone may publish a programme and clients can trust an independent centre outside the default recommendations.

A Web3 ID profile claim identifies a published policy. The verifier checks the registry module, issuer key, credential type and schema together at a finalized block. It reports `matched`, `mismatch` or `unknown` if the registry cannot be read. A default recommendation matches only when the registry check succeeds and the catalogue attributes the exact policy ID on that network. Establish who controls the registry through the centre’s own records. The wallet supplies proof of possession for the individual booking. [Verifier endpoints](../services/web3id-verifier/README.md#qualifications-for-discovery)

## What exists on Concordium

Concordium’s Concordia issuers demonstrate the Web3 ID issuance and registry lifecycle for Telegram and Discord account ownership. Concordium Academy has described NFT certificates of completion for assignments. A centre wishing to use an existing qualification for bookings can issue a CIS-4 credential for it. [Concordia issuer example](https://github.com/Concordium/concordium-web3id/tree/cd2eba92588cb53f4953428a104afff9f69d137a/examples/some-issuer) · [Academy certificates](https://www.concordium.com/article/concordium-academy-relaunch)

## Issue a qualification for bookings

1. **Define the award.** Choose a stable qualification code of up to 31 UTF-8 bytes, using letters, digits, dots, hyphens or underscores for the example schema. Choose a credential type, such as `ProfessionalQualification`. Publish the schema and class-level metadata on versioned HTTPS URLs. Record the SHA-256 of the exact schema bytes. [Example qualification schema](../tests/fixtures/web3id/issuer-qualification.schema.json)
2. **Set up the CIS-4 registry.** Configure the credential type, issuer public key and schema reference with its hash. Publish the network genesis hash, registry address and module reference, issuer key, credential type, schema hash and qualification code through the centre’s own authenticated channel. If the centre assesses external evidence, identify the centre as the issuer and explain its assessment. [Concordium issuer setup](https://docs.concordium.com/en/mainnet/how-to/web3-id/issuer.html) · [CIS-4 standard](https://proposals.concordium.com/CIS/cis-4.html)
3. **Bind the award to the correct account.** Verify the award against the centre’s records. In that authenticated session, have its holder sign a fresh challenge with the intended Concordium specialist account. Verify the signature and network server-side. Encode the canonical alias-zero address as Base58Check. Set the string attributes `specialistAccountPrefix` to the first 25 characters and `specialistAccountSuffix` to the rest. Set `qualificationCode` to the award code.
4. **Issue to the holder’s wallet.** Request issuance through the wallet, bind the returned credential holder DID to the same session and sign those three attributes. Set validity dates and register the holder with the correct CIS-4 instance. Confirm finalization before treating issuance as complete. Keep signing keys and private award checks on the issuer’s backend. [Issuer API example](https://github.com/Concordium/concordium-web3id/tree/cd2eba92588cb53f4953428a104afff9f69d137a/services/web3id-issuer)
5. **Maintain the award.** The centre manages expiry, corrections and revocation. A previously successful presentation can be rejected at booking confirmation if the registry status changes. The holder public key is visible in a confirmed transaction and can link bookings. Keep personal records, certificate numbers and private evidence out of on-chain metadata and URLs. [Wallet verification flow](../packages/booking-wallet/README.md)

## Publish and select a policy

In the Testnet workspace, open **Public registries → Publish a certification programme**. Enter the registry details, schema hash and qualification code published by the centre. Review the transaction in Wallet. Once finalized, the policy has an immutable ID. Republishing the same policy returns the same ID. A specialist can add it to **My qualification portfolio**. The client chooses the issuer and exact policy when preparing the booking. The specialist proves the three required attributes and the marketplace checks the active credential in the confirmation transaction. [Workspace registries](workspace.md#public-registries) · [Contract interface](../contracts/marketplace/README.md#credential-verification)
