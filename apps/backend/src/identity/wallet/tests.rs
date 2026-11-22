use super::*;
use axum::body::to_bytes;
use ed25519_dalek::{Signer, SigningKey};

struct Signers {
    first: SigningKey,
    second: SigningKey,
    third: SigningKey,
}

impl Signers {
    fn new() -> Self {
        Self {
            first: SigningKey::from_bytes(&[11; 32]),
            second: SigningKey::from_bytes(&[12; 32]),
            third: SigningKey::from_bytes(&[13; 32]),
        }
    }
    fn keys(&self) -> AccountAccessStructure {
        AccountAccessStructure::new(
            2u8.try_into().unwrap(),
            &[
                (
                    0.into(),
                    2u8.try_into().unwrap(),
                    &[
                        (0.into(), self.first.verifying_key()),
                        (1.into(), self.second.verifying_key()),
                    ],
                ),
                (
                    1.into(),
                    1u8.try_into().unwrap(),
                    &[(0.into(), self.third.verifying_key())],
                ),
            ],
        )
    }
    fn sign(&self, account: AccountAddress, message: &str) -> WalletSignature {
        // Browser Wallet hashes the exact account bytes, eight zero bytes and UTF-8 text.
        // Generate the wire format independently of the server verification helper.
        let digest = Sha256::new()
            .chain_update(account.0)
            .chain_update([0; 8])
            .chain_update(message.as_bytes())
            .finalize();
        serde_json::from_value(json!({
            "0":{"0":hex::encode(self.first.sign(&digest).to_bytes()), "1":hex::encode(self.second.sign(&digest).to_bytes())},
            "1":{"0":hex::encode(self.third.sign(&digest).to_bytes())}
        })).unwrap()
    }
}

#[test]
fn message_signature_checks_both_thresholds_every_key_and_the_exact_signed_account() {
    let signer = Signers::new();
    let account = AccountAddress([22; 32]);
    let text = message(
        "https://market.example",
        &account.to_string(),
        &hex::encode([9; 32]),
        1_800_000_000,
    );
    let verified = |sig: &WalletSignature| valid_signature(account, &text, &signer.keys(), sig);
    let mut signature = signer.sign(account, &text);
    assert!(verified(&signature));
    assert!(!valid_signature(
        account.get_alias_unchecked(1),
        &text,
        &signer.keys(),
        &signature
    ));
    assert!(!valid_signature(
        account,
        "different challenge",
        &signer.keys(),
        &signature
    ));
    signature.remove(&1.into());
    assert!(!verified(&signature));
    let mut signature = signer.sign(account, &text);
    signature.get_mut(&0.into()).unwrap().remove(&1.into());
    assert!(!verified(&signature));
    let mut signature = signer.sign(account, &text);
    signature
        .get_mut(&0.into())
        .unwrap()
        .get_mut(&1.into())
        .unwrap()
        .sig[0] ^= 1;
    assert!(!verified(&signature));
    assert_eq!(actor(account).id, actor(account.get_alias_unchecked(0)).id);
}

#[test]
fn configured_origin_requires_exact_scheme_host_port_and_safe_transport() {
    let config = WalletConfig::new("https://node.example:20000", "https://market.example").unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(header::HOST, "market.example".parse().unwrap());
    assert!(config.accepts_request(&headers, false));
    assert!(!config.accepts_request(&headers, true));
    headers.insert(header::ORIGIN, "http://market.example".parse().unwrap());
    assert!(!config.accepts_request(&headers, true));
    headers.insert(header::ORIGIN, "https://market.example".parse().unwrap());
    assert!(config.accepts_request(&headers, true));
    for bad in [
        "http://public.example",
        "https://market.example/path",
        "https://somebody@market.example",
        "file:///tmp/n",
    ] {
        assert!(transport_url(bad).is_err());
    }
}

#[tokio::test]
#[ignore = "requires a migrated disposable PostgreSQL database in CSH_TEST_DATABASE_URL"]
async fn wallet_challenge_consumption_and_session_rotation_in_postgres() {
    let pool =
        PgPool::connect(&env::var("CSH_TEST_DATABASE_URL").expect("set CSH_TEST_DATABASE_URL"))
            .await
            .unwrap();
    let origin = "https://wallet.test";
    let settings = Settings {
        mode: Mode::Wallet,
        wallet: Some(Arc::new(
            WalletConfig::new("http://127.0.0.1:1", origin).unwrap(),
        )),
    };
    let state = SessionState { pool, settings };
    let account = AccountAddress(new_token().unwrap());
    let signer = Signers::new();
    let request = challenge(
        State(state.clone()),
        HeaderMap::new(),
        Ok(Json(ChallengeInput { account })),
    )
    .await
    .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::COOKIE,
        request.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .parse()
            .unwrap(),
    );
    let challenge: serde_json::Value =
        serde_json::from_slice(&to_bytes(request.into_body(), 4096).await.unwrap()).unwrap();
    let input = || VerifyInput {
        challenge: challenge["challenge"].as_str().unwrap().into(),
        signature: signer.sign(account, challenge["message"].as_str().unwrap()),
    };
    let lookup = async |expected: AccountAddress| {
        assert_eq!(expected, account);
        Ok(Some(signer.keys()))
    };
    let unauthorized = verify_challenge(&state, &HeaderMap::new(), input(), origin, lookup)
        .await
        .unwrap_err();
    assert_eq!(unauthorized.status, StatusCode::CONFLICT);
    let mut invalid = input();
    invalid.signature.remove(&0.into());
    let insufficient = verify_challenge(&state, &headers, invalid, origin, lookup)
        .await
        .unwrap_err();
    assert_eq!(insufficient.status, StatusCode::UNAUTHORIZED);
    let (one, two) = tokio::join!(
        verify_challenge(&state, &headers, input(), origin, lookup),
        verify_challenge(&state, &headers, input(), origin, lookup)
    );
    let (session, replay) = match (one, two) {
        (Ok(s), Err(e)) | (Err(e), Ok(s)) => (s, e),
        _ => panic!("only one concurrent verification may issue a session"),
    };
    assert_eq!(replay.status, StatusCode::CONFLICT);
    let set = session.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(set.contains("Secure; Path=/;") && set.starts_with("__Host-csh_wallet_session="));
    let mut authenticated = HeaderMap::new();
    authenticated.insert(
        header::COOKIE,
        set.split(';').next().unwrap().parse().unwrap(),
    );
    assert_eq!(
        require_actor(&state.pool, &authenticated, Mode::Wallet)
            .await
            .unwrap()
            .id,
        actor(account).id
    );
    assert!(require_actor(&state.pool, &authenticated, Mode::Local)
        .await
        .is_err());
    sign_out(State(state.clone()), authenticated.clone())
        .await
        .unwrap();
    assert!(require_actor(&state.pool, &authenticated, Mode::Wallet)
        .await
        .is_err());

    let pending = super::challenge(
        State(state.clone()),
        headers.clone(),
        Ok(Json(ChallengeInput { account })),
    )
    .await
    .unwrap();
    let payload: serde_json::Value =
        serde_json::from_slice(&to_bytes(pending.into_body(), 4096).await.unwrap()).unwrap();
    let nonce = payload["challenge"].as_str().unwrap();
    sqlx::query("UPDATE public.wallet_challenges SET expires_at=clock_timestamp()-interval '1 second' WHERE nonce=$1")
        .bind(hex::decode(nonce).unwrap()).execute(&state.pool).await.unwrap();
    let expired = VerifyInput {
        challenge: nonce.into(),
        signature: signer.sign(account, payload["message"].as_str().unwrap()),
    };
    let err = verify_challenge(&state, &headers, expired, origin, async |_| {
        panic!("expired challenge should not read account keys")
    })
    .await
    .unwrap_err();
    assert_eq!(err.status, StatusCode::CONFLICT);
}
