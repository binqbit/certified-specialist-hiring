// Both packages live two directories below the workspace. Reuse the same compiled Wasm
// contracts and CIS-4 registration flow as the marketplace integration suite.
#[allow(dead_code)]
#[path = "../../../contracts/marketplace/tests/common/mod.rs"]
mod market;
#[path = "common/proof_fixture.rs"]
mod proof_fixture;

use concordium_rust_sdk::{
    id::{constants::ArCurve, types::GlobalContext},
    web3id::did::Network,
};
use concordium_smart_contract_testing::{Address, Amount, Duration, Energy};
use concordium_std::PublicKeyEd25519;
use ed25519_dalek::{SigningKey, VerifyingKey};
use market::{Fixture, BUYER, FIRST_DAY, SPECIALIST, SPECIALIST_DEPOSIT};
use marketplace::{ConfirmRequest, ContractError, QualificationPolicy, RequestStatus};
use web3id_verifier::{
    chain::EligibilityError,
    proof::{self, ExpectedQualification},
    sign_confirmation, ConfirmationContext,
};

fn verified_confirmation(
    fixture: &Fixture,
    global: &GlobalContext<ArCurve>,
    id: [u8; 32],
    nonce: u8,
) -> ConfirmRequest {
    let request = fixture.request(id);
    let policy = fixture
        .view::<Option<QualificationPolicy>>("viewQualification", &request.terms.qualification)
        .unwrap()
        .unwrap();
    let expected = ExpectedQualification {
        challenge: [nonce; 32],
        network: Network::Testnet,
        registry: policy.registry,
        credential_type: &policy.credential_type,
        qualification_code: &policy.qualification_code,
        specialist: request.terms.specialist,
    };
    let presentation = proof_fixture::presentation(
        global,
        &expected,
        &SigningKey::from_bytes(&[7; 32]),
        &SigningKey::from_bytes(&[6; 32]),
    );
    let issuer: PublicKeyEd25519 = fixture
        .chain
        .contract_invoke(
            BUYER,
            Address::Account(BUYER),
            Energy::from(1_000_000),
            market::payload(
                policy.registry,
                "credential_registry.issuer",
                Amount::zero(),
                &(),
            ),
        )
        .unwrap()
        .parse_return_value()
        .unwrap();
    assert_eq!(issuer, policy.issuer_key);
    let verified_holder = proof::verify(
        &presentation,
        &expected,
        global,
        VerifyingKey::from_bytes(&issuer.0).unwrap().into(),
    )
    .unwrap();
    let context = ConfirmationContext {
        id,
        terms_digest: request.terms_digest,
        qualification: request.terms.qualification,
        market: fixture.address,
        challenge: expected.challenge,
        expires_at: fixture
            .chain
            .block_time()
            .checked_add(Duration::from_minutes(1))
            .unwrap(),
    };
    sign_confirmation(
        &SigningKey::from_bytes(&[9; 32]),
        &fixture.config,
        &context,
        verified_holder,
    )
}

#[test]
fn local_credential_booking_and_audit() {
    use auditor_interface::{
        AuditAnswer, AuditVerdict, BinaryDecision, CaseCommitment, ReviewRound, SubmitReview,
        VerdictSource,
    };
    use market::{
        audit::{agreed_terms, audit_view, open_case, opening, POLICY_DOCUMENT, WINDOWS},
        AUDITOR, BUYER_DEPOSIT, INITIAL_PAYMENT, WORK,
    };
    use marketplace::{Reserves, SubmitAuditableRequest};

    let mut fixture = Fixture::new();
    fixture.set_day(FIRST_DAY, 60);
    let request = fixture.request_params(BUYER, 1, agreed_terms(&fixture));
    let id = request.id;
    let buyer_before = fixture.account_balance(BUYER);
    let funding = fixture
        .call(
            BUYER,
            "submitAuditableRequest",
            INITIAL_PAYMENT,
            &SubmitAuditableRequest {
                request,
                policy_document: POLICY_DOCUMENT,
                windows: WINDOWS,
            },
        )
        .unwrap();
    assert_eq!(fixture.balance(), INITIAL_PAYMENT);
    assert_eq!(
        fixture.account_balance(BUYER),
        buyer_before - INITIAL_PAYMENT - funding.transaction_fee
    );

    let global = GlobalContext::generate_size("synthetic booking parameters".into(), 1);
    let confirmation = verified_confirmation(&fixture, &global, id, 1);
    let specialist_before = fixture.account_balance(SPECIALIST);
    let confirmed = fixture.confirm(&confirmation);
    assert_eq!(
        fixture.account_balance(SPECIALIST),
        specialist_before - SPECIALIST_DEPOSIT - confirmed.transaction_fee
    );
    let booked = fixture.request(id);
    assert_eq!(booked.status, RequestStatus::Confirmed);
    assert_eq!(
        booked.reserves,
        Reserves {
            work: WORK,
            buyer: BUYER_DEPOSIT,
            specialist: SPECIALIST_DEPOSIT,
        }
    );
    assert_eq!(fixture.day(FIRST_DAY).reserved_minutes, 60);

    let opening = opening(id);
    let key = open_case(&mut fixture, BUYER, &opening).unwrap();
    assert_eq!(key.consumer, fixture.address);
    fixture.registry_call(
        SPECIALIST,
        "respondCase",
        &CaseCommitment {
            key,
            digest: [0x55; 32],
        },
    );
    fixture
        .chain
        .tick_block_time(Duration::from_millis(WINDOWS.response_ms))
        .unwrap();
    for (round, answer, report) in [
        (ReviewRound::First, AuditAnswer::Insufficient, [0x56; 32]),
        (ReviewRound::Repeat, AuditAnswer::Yes, [0x57; 32]),
    ] {
        assert_eq!(
            audit_view::<Option<AuditVerdict>>(&fixture, "viewVerdict", &key),
            None
        );
        fixture.registry_call(
            AUDITOR,
            "submitReview",
            &SubmitReview {
                key,
                round,
                answer,
                report,
            },
        );
    }
    assert_eq!(
        audit_view::<Option<AuditVerdict>>(&fixture, "viewVerdict", &key),
        Some(AuditVerdict {
            key,
            subject: booked.terms_digest,
            question: opening.question,
            decision: BinaryDecision::Yes,
            source: VerdictSource::Panel(ReviewRound::Repeat),
        })
    );
    assert_eq!(fixture.request(id), booked);
    assert_eq!(fixture.balance(), WORK + BUYER_DEPOSIT + SPECIALIST_DEPOSIT);
    assert_eq!(
        fixture
            .chain
            .contract_balance(fixture.config.auditor_registry),
        Some(Amount::zero())
    );
}

#[test]
fn wallet_proof_funds_a_booking_and_live_cis4_revocation_blocks_the_next_confirmation() {
    let mut fixture = Fixture::new();
    let global = GlobalContext::generate_size("synthetic booking parameters".into(), 1);
    fixture.set_day(FIRST_DAY, 180);
    let terms = fixture.terms(FIRST_DAY, 60);
    let first = fixture.submit(BUYER, 1, terms);
    let second = fixture.submit(BUYER, 2, terms);
    let first_confirmation = verified_confirmation(&fixture, &global, first, 1);
    let second_confirmation = verified_confirmation(&fixture, &global, second, 2);
    fixture.confirm(&first_confirmation);
    let booked = fixture.request(first);
    assert_eq!(booked.status, RequestStatus::Confirmed);
    assert_eq!(booked.reserves.specialist, SPECIALIST_DEPOSIT);
    let pending = fixture.request(second);
    let hours = fixture.day(FIRST_DAY);
    let balance = fixture.balance();
    fixture.revoke();
    let rejected = fixture
        .call(
            SPECIALIST,
            "confirmRequest",
            SPECIALIST_DEPOSIT,
            &second_confirmation,
        )
        .unwrap_err();
    market::assert_rejected(rejected, ContractError::CredentialInactive);
    assert_eq!(fixture.request(first), booked);
    assert_eq!(fixture.request(second), pending);
    assert_eq!(fixture.day(FIRST_DAY), hours);
    assert_eq!(fixture.balance(), balance);
}

struct FinalizedNodeFixture {
    marketplace: concordium_std::ContractAddress,
    id: [u8; 32],
    booking: web3id_verifier::chain::Booking,
    holder: [u8; 32],
    active: std::sync::atomic::AtomicBool,
    holder_query_offline: std::sync::atomic::AtomicBool,
}

#[axum::async_trait]
impl web3id_verifier::http::BookingReader for FinalizedNodeFixture {
    async fn deployment(
        &self,
    ) -> anyhow::Result<(marketplace::Config, concordium_std::ModuleReference)> {
        Ok((self.booking.config, self.booking.marketplace_module))
    }

    async fn profile(
        &self,
        _: concordium_std::AccountAddress,
    ) -> anyhow::Result<web3id_verifier::discovery::Portfolio> {
        use web3id_verifier::discovery::{Listing, Portfolio, RegistryEvidence};
        Ok(Portfolio {
            marketplace: self.marketplace,
            marketplace_module: self.booking.marketplace_module,
            block: self.booking.block.bytes,
            genesis: self.booking.config.network,
            revision: Some(1),
            claims: vec![
                Listing::Web3Id {
                    id: self.booking.request.terms.qualification,
                    policy: Box::new(self.booking.qualification.clone()),
                    registry_evidence: RegistryEvidence::Matched {
                        issuer_metadata_url: "https://example.invalid/issuer".into(),
                        issuer_metadata_hash: None,
                        schema_url: "https://example.invalid/schema".into(),
                        schema_hash: hex::encode(self.booking.qualification.schema_hash),
                    },
                },
                Listing::External {
                    title: "Custom course".into(),
                    issuer: "Independent centre".into(),
                    verification_url: "https://example.invalid/public".into(),
                },
            ],
        })
    }
    async fn booking(&self, id: [u8; 32]) -> anyhow::Result<web3id_verifier::chain::Booking> {
        anyhow::ensure!(id == self.id, EligibilityError::BookingNotFound);
        Ok(self.booking.clone())
    }

    async fn active_holder(
        &self,
        booking: &web3id_verifier::chain::Booking,
        holder: [u8; 32],
    ) -> anyhow::Result<()> {
        anyhow::ensure!(booking.block == self.booking.block);
        anyhow::ensure!(
            !self
                .holder_query_offline
                .load(std::sync::atomic::Ordering::SeqCst),
            "test node unreachable"
        );
        anyhow::ensure!(
            holder == self.holder && self.active.load(std::sync::atomic::Ordering::SeqCst),
            EligibilityError::CredentialInactive
        );
        Ok(())
    }
}

async fn post(
    app: &axum::Router,
    path: &str,
    value: &serde_json::Value,
) -> (axum::http::StatusCode, serde_json::Value) {
    use axum::{
        body::{to_bytes, Body},
        http::Request,
    };
    use tower::ServiceExt;
    let response = app
        .clone()
        .oneshot(
            Request::post(path)
                .header("Content-Type", "application/json")
                .body(Body::from(serde_json::to_vec(value).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, json)
}

#[tokio::test]
async fn verifier_http_authorizes_once_and_returns_parameters_accepted_by_the_marketplace() {
    use concordium_std::OwnedContractName;
    use serde_json::json;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    use web3id_verifier::{chain::Booking, http::router};
    let mut fixture = Fixture::new();
    // The HTTP verifier checks wall-clock freshness. Advance the local chain before booking.
    let now: u64 = chrono::Utc::now().timestamp_millis().try_into().unwrap();
    let elapsed = now - fixture.chain.block_time().timestamp_millis();
    fixture
        .chain
        .tick_block_time(Duration::from_millis(elapsed))
        .unwrap();
    let tomorrow = u32::try_from(now / market::DAY_MS).unwrap() + 1;
    fixture.set_day(tomorrow, 120);
    let mut terms = fixture.terms(tomorrow, 60);
    terms.first_day = tomorrow;
    let id = fixture.submit(BUYER, 3, terms);
    let policy = fixture
        .view::<Option<QualificationPolicy>>("viewQualification", &terms.qualification)
        .unwrap()
        .unwrap();
    let reader = Arc::new(FinalizedNodeFixture {
        marketplace: fixture.address,
        id,
        holder: fixture.holder.0,
        active: AtomicBool::new(true),
        holder_query_offline: AtomicBool::new(false),
        booking: Booking {
            marketplace_module: fixture.chain.contracts[&fixture.address].module_reference,
            block: [60; 32].into(),
            time_ms: now,
            config: fixture.config,
            request: fixture.request(id),
            issuer: VerifyingKey::from_bytes(&policy.issuer_key.0)
                .unwrap()
                .into(),
            qualification: policy,
            global: GlobalContext::generate_size("synthetic HTTP chain".into(), 1),
            registry_name: OwnedContractName::new("init_credential_registry".into()).unwrap(),
        },
    });
    let app = router(
        reader.clone(),
        fixture.address,
        Network::Testnet,
        SigningKey::from_bytes(&[9; 32]),
    );
    // Agents can inspect a public declaration; this grants no credential authorization.
    use tower::ServiceExt;
    for uri in [
        "/v1/ready".to_string(),
        "/v1/recommendations".to_string(),
        format!(
            "/v1/specialists/{}/qualifications",
            SPECIALIST.get_alias_unchecked(1)
        ),
    ] {
        let response = app
            .clone()
            .oneshot(
                axum::http::Request::get(&uri)
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), 128 * 1024)
            .await
            .unwrap();
        let result: serde_json::Value = serde_json::from_slice(&body).unwrap();
        if uri == "/v1/ready" {
            assert_eq!(result["genesisHash"], hex::encode(fixture.config.network));
            assert_eq!(
                result["marketplaceModule"],
                reader.booking.marketplace_module.to_string()
            );
        } else if uri == "/v1/recommendations" {
            assert!(result["specialties"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["id"] == "cloud-foundations"));
        } else {
            assert_eq!(result["account"], SPECIALIST.to_string());
            assert_eq!(
                result["claims"][0]["holderEvidence"],
                "presentationRequired"
            );
            assert_eq!(result["claims"][0]["recommendedFor"], json!([]));
            assert_eq!(result["claims"][0]["registryEvidence"]["state"], "matched");
            assert_eq!(
                result["claims"][0]["registryEvidence"]["schemaHash"],
                result["claims"][0]["schemaHash"]
            );
            assert_eq!(
                result["claims"][1]["holderEvidence"],
                "independentIssuerCheckRequired"
            );
            assert_eq!(
                result["claims"][1]["verificationUrl"],
                "https://example.invalid/public"
            );
        }
    }
    let wrong_key = router(
        reader.clone(),
        fixture.address,
        Network::Testnet,
        SigningKey::from_bytes(&[0xe1; 32]),
    );
    let offline = wrong_key
        .oneshot(
            axum::http::Request::get("/v1/ready")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        offline.status(),
        axum::http::StatusCode::SERVICE_UNAVAILABLE
    );
    let request = json!({"requestId": hex::encode(id)});
    let (status, _) = post(
        &app,
        "/v1/challenges",
        &json!({"requestId":hex::encode([0;32])}),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
    let make_response = |challenge: &serde_json::Value| {
        let expected = ExpectedQualification {
            challenge: hex::decode(challenge["challenge"].as_str().unwrap())
                .unwrap()
                .try_into()
                .unwrap(),
            network: Network::Testnet,
            registry: reader.booking.qualification.registry,
            credential_type: &reader.booking.qualification.credential_type,
            qualification_code: &reader.booking.qualification.qualification_code,
            specialist: terms.specialist,
        };
        let presentation = proof_fixture::presentation(
            &reader.booking.global,
            &expected,
            &SigningKey::from_bytes(&[7; 32]),
            &SigningKey::from_bytes(&[6; 32]),
        );
        json!({"challenge":challenge["challenge"], "presentation":presentation})
    };

    let (status, challenge) = post(&app, "/v1/challenges", &request).await;
    assert!(status.is_success(), "{status}: {challenge}");
    assert_eq!(
        challenge["termsDigest"],
        hex::encode(reader.booking.request.terms_digest)
    );
    assert_eq!(
        challenge["agreementHash"],
        hex::encode(terms.agreement_hash)
    );
    assert_eq!(challenge["policyId"], hex::encode(terms.qualification));
    assert_eq!(
        challenge["marketplaceModule"],
        reader.booking.marketplace_module.to_string()
    );
    assert_eq!(
        challenge["finalizedBlock"],
        reader.booking.block.to_string()
    );
    let submission = make_response(&challenge);
    reader.active.store(false, Ordering::SeqCst);
    let (status, denied) = post(&app, "/v1/presentations", &submission).await;
    assert_eq!(status, axum::http::StatusCode::CONFLICT);
    assert!(denied.get("parameter").is_none());
    reader.active.store(true, Ordering::SeqCst);

    let (_, challenge) = post(&app, "/v1/challenges", &request).await;
    reader.holder_query_offline.store(true, Ordering::SeqCst);
    let (status, denied) = post(&app, "/v1/presentations", &make_response(&challenge)).await;
    assert_eq!(status, axum::http::StatusCode::SERVICE_UNAVAILABLE);
    assert!(denied.get("parameter").is_none());
    reader.holder_query_offline.store(false, Ordering::SeqCst);

    let (status, challenge) = post(&app, "/v1/challenges", &request).await;
    assert!(status.is_success(), "{status}: {challenge}");
    let submission = make_response(&challenge);
    let (status, response) = post(&app, "/v1/presentations", &submission).await;
    assert!(status.is_success(), "{status}: {response}");
    assert_eq!(response["requestId"], hex::encode(id));
    let bytes = hex::decode(response["parameter"].as_str().unwrap()).unwrap();
    let input: ConfirmRequest = concordium_std::from_bytes(&bytes).unwrap();
    assert_eq!(concordium_std::to_bytes(&input), bytes);
    fixture.confirm(&input);
    assert_eq!(fixture.request(id).status, RequestStatus::Confirmed);

    let (status, denied) = post(&app, "/v1/presentations", &submission).await;
    assert!(!status.is_success());
    assert!(denied.get("parameter").is_none());
}
