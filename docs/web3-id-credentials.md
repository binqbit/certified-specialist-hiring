# Professional qualifications on Concordium

A certification centre can give a qualified specialist a wallet credential that a client can require when booking work. The centre assesses the specialist, signs the qualification and manages its expiry and revocation. A client chooses which issuer and qualification to trust. The marketplace checks that policy again when the specialist confirms the booking.

## Qualifications a centre could issue

These programmes already exist. The links below identify how employers can verify them today. Accepting one in this marketplace requires an authorized issuer to issue a compatible Web3 ID credential and a client to choose that issuer’s published policy for the booking. We found no issuer-published Concordium registry for these four programmes in the sources reviewed on 22 November 2026.

| Existing programme | Example booking requirement | Published verification route |
| --- | --- | --- |
| AWS Certified Cloud Practitioner | Foundational understanding of AWS Cloud for a cloud-cost review | AWS provides shareable digital badges through Credly. [Certification](https://aws.amazon.com/certification/certified-cloud-practitioner/) · [Badge verification](https://aws.amazon.com/certification/certification-digital-badges/) |
| Microsoft Certified: Azure Fundamentals | Familiarity with Azure services and governance for an introductory architecture workshop | A holder can share a validated certification from their Microsoft Learn profile. [Certification](https://learn.microsoft.com/en-us/credentials/certifications/azure-fundamentals/) · [Sharing and validation](https://learn.microsoft.com/en-us/credentials/certifications/cred-share-validate) |
| Certified Kubernetes Administrator (CKA) | Kubernetes administration skills for a cluster operations engagement | The Linux Foundation and CNCF created the qualification, and the Linux Foundation provides certification verification. [Certification](https://training.linuxfoundation.org/certification/certified-Kubernetes-administrator-cka/) · [Verification FAQ](https://training.linuxfoundation.org/about/faqs/certification-faq/) |
| Professional Scrum Master I (PSM I) | Knowledge of Scrum for a team facilitation engagement | Scrum.org offers a credential holder search and a digital badge. [Certification](https://www.scrum.org/assessments/professional-scrum-master-i-certification) · [Holder search](https://www.scrum.org/certification-list) |

## Find suitable qualifications and inspect a specialist's evidence

The marketplace publishes default recommendations by specialty. For cloud foundations the buyer can choose the programme relevant to the work, such as AWS or Azure. Each entry identifies the issuer, the programme or exam code, what it assesses, and issuer-controlled sources for verification. Clients may also consider programmes and independent certifications outside this catalogue. [Machine-readable catalogue](../crates/marketplace-chain/catalog/recommendations.json)

Specialists can call `setMyQualifications` with a new revision and a list of claims. A `Web3Id` claim points to a published policy digest. An `External` claim supplies an award title, a named issuer and a public verification URL. Use a shareable credential page that the holder is comfortable putting on chain. Anyone can read the current entry with `viewQualifications(account)`. A finalized profile update establishes which account published the claim.

For example, a buyer's agent can read the defaults and the specialist's profile before the client funds the booking. Set `VERIFIER_URL` to the service URL and `SPECIALIST_ACCOUNT` to the specialist's Base58 account.

```sh
curl -fsS "$VERIFIER_URL/v1/recommendations" |
  jq '.specialties[] | select(.id == "kubernetes-administration")'
curl -fsS "$VERIFIER_URL/v1/specialists/$SPECIALIST_ACCOUNT/qualifications"
```

Read the programme description to establish relevance to the task. An exam identifier denotes the assessment for a certification. For an external claim, start from the issuer's official verification route and check the holder, award and current status there, with the specialist's consent where required. For an independent centre, establish who operates it, how it assessed the specialist and where the centre itself publishes its registry and signing key. Profile-supplied links are leads for investigation. The verifier never fetches them on the specialist's behalf. If the issuer or award cannot be corroborated, report what remains unknown to the buyer.

A catalogue entry's `policyPins` enumerates explicitly attributed Web3 ID policies as `{genesisHash, policyId}` pairs. All four example programmes currently have empty lists. A profile's `recommendedFor` lists specialty IDs only when both the network genesis hash and the policy digest match a catalogue pin. The match identifies the policy. A Web3 ID listing also carries `registryEvidence.state`. A value of `matched` means the registry module, issuer key, type and schema matched at the reported finalized block. The response includes the on-chain issuer metadata and schema references for inspection. A changed pin produces `mismatch`; an unavailable registry produces `unknown`. The agent should report those states to the client. The holder proves the required credential for the specific request with their wallet. A submitted profile, a familiar issuer name, a public badge link or a catalogue recommendation alone cannot authorize confirmation. A buyer who trusts an independent centre can select its published policy even when it has no catalogue match.

For example, a specialist can list a calibration course awarded by a small laboratory. An agent can report that the specialist named the laboratory and supplied a public verification link, check whether the laboratory itself confirms the award, and explain its relevance to the job. If the laboratory issues the course through CIS-4, the client can require its precise policy for booking regardless of the default recommendations. Registry provenance and a holder's proof answer different questions.

## What exists on Concordium

Concordium documented a deployed Web3 ID issuer flow for Concordia's Telegram and Discord accounts. Each bot attested ownership of an account on its own platform. Its source illustrates how independent issuers sign credentials and register their lifecycle on chain. This is an example of account ownership, with no professional skill claim. [Concordium Wallet release notes](https://docs.concordium.com/en/mainnet/technical-reference/release-notes.html) · [Issuer implementation](https://github.com/Concordium/concordium-web3id/tree/cd2eba92588cb53f4953428a104afff9f69d137a/examples/some-issuer)

Concordium Academy announced NFT certificates of completion for developers who passed its beginner, intermediate and advanced assignments in April 2024. These awards provide a concrete candidate for a future issuer integration. The Academy describes an NFT format. Booking verification requires a centre-issued CIS-4 credential using the policy below. [Academy announcement](https://www.concordium.com/article/concordium-academy-relaunch)

Concordium also publishes an educational example with degree type, degree name and graduation date. The university name and award in that example are illustrative. Its schema shows where a centre can define qualification attributes. [Official education credential example](https://github.com/Concordium/concordium-web3id/tree/cd2eba92588cb53f4953428a104afff9f69d137a/examples/json-schemas/education-certificate)

## Issue a qualification for bookings

1. **Define the award.** Choose a stable qualification code of up to 31 ASCII bytes, for example `example-cloud-foundations` for a synthetic course. Choose a credential type, for example `ProfessionalQualification`. Publish the JSON schema and human-readable metadata over HTTPS. Use a versioned URL and record SHA-256 of the exact schema bytes. Publish only class-level metadata through the registry. [Marketplace schema](../tests/fixtures/web3id/issuer-qualification.schema.json)
2. **Identify the issuer.** Set up the CIS-4 registry with the credential type, issuer public key and schema reference including its SHA-256 hash. Publish the network genesis hash, registry address, module reference, issuer verification key, credential type, schema hash and qualification code through the centre's authenticated channel. Anyone can publish the corresponding policy using `publishQualification` after marketplace launch. On first publication the contract checks the pinned module, issuer key, credential type and schema reference against the registry. The same policy always returns the same digest and can be published again without adding a duplicate. A buyer verifies who controls the registry using the centre's published address and key. A familiar name or code alone provides no evidence of that relationship. A centre issuing its own assessment of external evidence identifies itself as the issuer and describes the assessment accurately. [Concordium issuer setup](https://docs.concordium.com/en/mainnet/how-to/web3-id/issuer.html) · [CIS-4 standard](https://proposals.concordium.com/CIS/cis-4.html)
3. **Bind the qualification holder.** In an authenticated award-holder session, verify the award against the centre's records. Have the holder sign a fresh, session-bound challenge with the intended Concordium specialist account. Verify the account signature and network server-side. Canonicalize the verified account to alias zero and encode its Base58Check string. Put its first 25 characters in `specialistAccountPrefix` and the remaining 25 in `specialistAccountSuffix`. A Web3 ID string attribute holds at most 31 UTF-8 bytes. The two fields together preserve the entire account address.
4. **Issue to the holder's wallet.** The issuer dApp calls `addWeb3IdCredential`. The wallet supplies the credential holder DID to the issuer callback. Bind it, the verified account and the awarded code in the same authenticated issuance session. The issuer backend sets those three attributes, validity dates and public credential metadata, registers the holder in the correct CIS-4 instance and returns the signed proof and randomness to the wallet. The generic issuer's private `POST /v0/issue` and `GET /v0/status/:transactionHash` implement registration and status reporting. Confirm finalization and success. Keep the generic issuance endpoint behind the centre's award checks and keep signing keys on the issuer backend. [Issuer API and example request](https://github.com/Concordium/concordium-web3id/tree/cd2eba92588cb53f4953428a104afff9f69d137a/services/web3id-issuer) · [Wallet credential issuance](https://www.npmjs.com/package/@concordium/browser-wallet-api-helpers)
5. **Use and maintain it.** The buyer selects the exact issuer and qualification policy in the funded request’s `Terms.qualification`. The specialist reviews and confirms those terms. The specialist’s offer supplies their trusted auditor list independently of the buyer’s choice of qualification issuer. The wallet asks the holder to reveal the code and both account fragments to the verifier for one booking challenge. The contract checks the attestation and the current CIS-4 status in the confirmation transaction. The centre handles expirations, corrections and revocation against its award records. A replacement uses a new holder credential and the appropriate registry lifecycle transition. [Wallet verification client](../packages/booking-wallet/README.md) · [Web3 ID proof verification](https://docs.concordium.com/en/mainnet/how-to/web3-id/create-proofs.html)

The private presentation travels between the holder's browser and the verifier. On-chain confirmation exposes the credential holder public key, which can link this holder's bookings. Keep names, email addresses, transcripts, certificate numbers and private evidence outside registry URLs and transactions.

## Publish and select a policy

In the Testnet workspace, open **Public registries → Publish a certification programme**. Enter the registry index, subindex, module reference, issuer public key, credential type, schema SHA-256 and qualification code from the centre. Approve the publication in Wallet. After finalization, copy the policy ID into **My qualification portfolio** to publish a claim under your account. The specialist proves possession separately when confirming a booking. [Wallet workspace](workspace.md#public-registries)

For CLI publication, use the generated `target/concordium/marketplace.schema.bin` matching the deployed instance. For a testnet centre using the sample schema above, set `REGISTRY_INDEX`, `REGISTRY_SUBINDEX`, `REGISTRY_MODULE` and `ISSUER_KEY` to its verified registry coordinates and lowercase 32-byte hex values. This example generates the public contract parameter on the local machine.

```sh
python3 - <<'PYTHON' > qualification.json
import hashlib, json, os
from pathlib import Path
schema = Path('tests/fixtures/web3id/issuer-qualification.schema.json').read_bytes()
print(json.dumps({
    "registry": {"index": int(os.environ["REGISTRY_INDEX"]), "subindex": int(os.environ["REGISTRY_SUBINDEX"])},
    "registry_module": os.environ["REGISTRY_MODULE"],
    "issuer_key": os.environ["ISSUER_KEY"],
    "credential_type": "ProfessionalQualification",
    "schema_hash": list(hashlib.sha256(schema).digest()),
    "qualification_code": "example-cloud-foundations"
}))
PYTHON
```

Set `MARKET_INDEX` and `MARKET_SUBINDEX` to the marketplace instance. These Bash commands use the public testnet node and the local contract schema. The first call simulates publication and returns the 32-byte policy digest and an energy estimate. To publish, set `PUBLISHER` to the sending account and `PUBLICATION_ENERGY` to an appropriate transaction energy limit, then review and sign the update.

```bash
options=(--subindex "$MARKET_SUBINDEX" --schema target/concordium/marketplace.schema.bin
         --grpc-ip grpc.testnet.concordium.com --grpc-port 20000 --secure)
concordium-client contract invoke "$MARKET_INDEX" "${options[@]}" \
  --entrypoint publishQualification --parameter-json qualification.json
concordium-client contract update "$MARKET_INDEX" "${options[@]}" \
  --entrypoint publishQualification --parameter-json qualification.json \
  --sender "$PUBLISHER" --energy "$PUBLICATION_ENERGY"
```

A buyer can list policy digests from the registry in publication order. Start at zero, request at most 32 per page and advance by the returned count until the page is empty. Save the chosen digest as a JSON array of 32 byte values in `selected-policy.json`. Read the entire record and match the network, issuer registry and key against the certification centre's own records. Check the module, credential type, schema hash and qualification code before copying that digest into the booking's `Terms.qualification`. The booking preserves the buyer’s selection when other policies are added. [Concordium CLI invocation](https://docs.concordium.com/en/mainnet/tutorials/counter/counter-contract.html)

```bash
printf '%s\n' '{"start":0,"limit":32}' > page.json
concordium-client contract invoke "$MARKET_INDEX" "${options[@]}" \
  --entrypoint listQualifications --parameter-json page.json
concordium-client contract invoke "$MARKET_INDEX" "${options[@]}" \
  --entrypoint viewQualification --parameter-json selected-policy.json
```

## Competition evidence

The Trusted Agents Hackathon calls for an end-to-end flow on Concordium testnet using at least one Concordium component. This project uses original Web3 ID third-party credentials to gate booking. A testnet demonstration would show an actual wallet presentation, successful finalized confirmation and a subsequent rejection after issuer revocation. A locally generated SDK proof and local Wasm execution establish separate integration evidence. Adjudication of the project's competition submission belongs to the organizers. [Encode programme](https://www.encodeclub.com/programmes/concordium-trusted-agents-hackathon) · [Concordium announcement](https://www.concordium.com/article/concordium-trusted-agents-hackathon-encode-club)
