#[allow(dead_code)]
mod common;
#[path = "common/revocation.rs"]
mod revocation;

use common::*;
use concordium_smart_contract_testing::{AccountAddress, Address, Amount, Energy, Signer};
use marketplace::{ContractError, Event, QualificationClaim, QualificationProfile, RequestStatus};

fn external(title: &str, url: &str) -> QualificationClaim {
    QualificationClaim::External {
        title: title.into(),
        issuer: "Example Certification Board".into(),
        verification_url: url.into(),
    }
}

fn profile(revision: u64, claims: Vec<QualificationClaim>) -> QualificationProfile {
    QualificationProfile { revision, claims }
}

fn read(f: &Fixture, account: AccountAddress) -> Option<QualificationProfile> {
    f.view("viewQualifications", &account).unwrap()
}

#[test]
fn a_specialist_owns_one_ordered_profile_across_account_aliases_and_can_clear_it() {
    let mut f = Fixture::new();
    let alias = SPECIALIST.get_alias_unchecked(17);
    assert_eq!(read(&f, alias), None);
    let claims = vec![
        external("Архітектор", "HTTPS://видавець.example/диплом?id=42#proof"),
        QualificationClaim::Web3Id {
            qualification: f.qualification,
        },
    ];
    let original = profile(1, claims.clone());
    let update = f
        .call(alias, "setMyQualifications", Amount::zero(), &original)
        .unwrap();
    f.assert_event(
        &update,
        Event::ProfileQualificationsSet {
            specialist: SPECIALIST,
            revision: 1,
        },
    );
    assert_eq!(read(&f, SPECIALIST), Some(original.clone()));

    let other = profile(
        1,
        vec![external(
            "Technical writing",
            "https://board.example/verify",
        )],
    );
    f.call(OTHER_BUYER, "setMyQualifications", Amount::zero(), &other)
        .unwrap();
    assert_eq!(read(&f, OTHER_BUYER), Some(other.clone()));
    assert_eq!(read(&f, alias), Some(original));

    let mut reordered = claims;
    reordered.reverse();
    let replacement = profile(2, reordered);
    f.call(
        SPECIALIST,
        "setMyQualifications",
        Amount::zero(),
        &replacement,
    )
    .unwrap();
    assert_eq!(read(&f, alias), Some(replacement));
    let cleared = profile(3, vec![]);
    f.call(alias, "setMyQualifications", Amount::zero(), &cleared)
        .unwrap();
    for stale in [0, 2, 3] {
        let retry = profile(stale, vec![external("Old", "https://board.example/older")]);
        assert_rejected(
            f.call(SPECIALIST, "setMyQualifications", Amount::zero(), &retry)
                .unwrap_err(),
            ContractError::InvalidProfile,
        );
    }
    assert_eq!(read(&f, alias), Some(cleared));
    assert_eq!(read(&f, OTHER_BUYER), Some(other));
}

#[test]
fn invalid_or_duplicate_claims_and_contract_senders_preserve_the_previous_profile() {
    let mut f = Fixture::new();
    let web3 = QualificationClaim::Web3Id {
        qualification: f.qualification,
    };
    let credential = external(
        "Synthetic credential",
        "https://issuer.example:8443/verify#id-123",
    );
    let original = profile(1, vec![credential.clone()]);
    f.call(SPECIALIST, "setMyQualifications", Amount::zero(), &original)
        .unwrap();
    let bad_url = "https://issuer.example/".to_owned() + &"x".repeat(2049);
    let too_many: Vec<_> = (1..=17)
        .map(|id| external("Certificate", &format!("https://issuer.example/{id}")))
        .collect();
    for bad in [
        vec![web3.clone(), web3],
        vec![credential.clone(), credential.clone()],
        vec![external("  ", "https://issuer.example")],
        vec![external(&"x".repeat(161), "https://issuer.example")],
        vec![external("Bad HTTPS URL", "https:///no-host")],
        vec![external("Bad protocol", "http://issuer.example")],
        vec![external(
            "URL with user information",
            "https://issuer.example:secret@unrelated.example/verify",
        )],
        vec![external(
            "Invalid link",
            "https://issuer.example:65536/verify",
        )],
        vec![external("Not a URL", "some text")],
        vec![external("Link exceeds limit", &bad_url)],
        too_many,
    ] {
        assert_rejected(
            f.call(
                SPECIALIST,
                "setMyQualifications",
                Amount::zero(),
                &profile(2, bad),
            )
            .unwrap_err(),
            ContractError::InvalidProfile,
        );
    }
    let unpublished = profile(
        2,
        vec![QualificationClaim::Web3Id {
            qualification: [0xff; 32],
        }],
    );
    assert_rejected(
        f.call(
            SPECIALIST,
            "setMyQualifications",
            Amount::zero(),
            &unpublished,
        )
        .unwrap_err(),
        ContractError::InvalidQualification,
    );
    let payload = payload(
        f.address,
        "marketplace.setMyQualifications",
        Amount::zero(),
        &profile(2, vec![]),
    );
    let forbidden = f
        .chain
        .contract_update(
            Signer::with_one_key(),
            SPECIALIST,
            Address::Contract(f.address),
            Energy::from(500_000),
            payload,
        )
        .unwrap_err();
    assert_rejected(forbidden, ContractError::Unauthorized);
    assert_eq!(read(&f, SPECIALIST), Some(original));

    // Even a maximum-size portfolio can use one issuer's shared lookup page.
    let base = "https://board.example/";
    let shared = base.to_owned() + &"a".repeat(2048 - base.len());
    let full = (0..16)
        .map(|id| QualificationClaim::External {
            title: format!("{id:0160}"),
            issuer: "I".repeat(160),
            verification_url: shared.clone(),
        })
        .collect();
    let limit_profile = profile(2, full);
    f.call(
        SPECIALIST,
        "setMyQualifications",
        Amount::zero(),
        &limit_profile,
    )
    .unwrap();
    assert_eq!(read(&f, SPECIALIST), Some(limit_profile));
    let cleared = profile(3, vec![]);
    f.call(SPECIALIST, "setMyQualifications", Amount::zero(), &cleared)
        .unwrap();
    assert_eq!(read(&f, SPECIALIST), Some(cleared));
}

#[test]
fn public_claims_are_optional_and_never_replace_booking_verification() {
    let mut f = Fixture::new();
    f.set_day(FIRST_DAY, 120);
    let terms = f.terms(FIRST_DAY, 60);
    assert!(read(&f, SPECIALIST).is_none());
    let legitimate = f.submit(BUYER, 1, terms);
    let accepted = f.confirm_params(legitimate, 1);
    f.confirm(&accepted);
    assert_eq!(f.request(legitimate).status, RequestStatus::Confirmed);

    let external_only = profile(
        1,
        vec![external("Data QA", "https://board.example/awards/7")],
    );
    let id = f.submit(BUYER, 2, terms);
    let proof = f.confirm_params(id, 2);
    f.revoke();
    let pending = f.request(id);
    let day = f.day(FIRST_DAY);
    let escrow = f.balance();
    let web3_claim = profile(
        2,
        vec![QualificationClaim::Web3Id {
            qualification: f.qualification,
        }],
    );
    for claim in [external_only, web3_claim] {
        f.call(SPECIALIST, "setMyQualifications", Amount::zero(), &claim)
            .unwrap();
        assert_eq!(read(&f, SPECIALIST), Some(claim));
        assert_rejected(
            f.call(SPECIALIST, "confirmRequest", SPECIALIST_DEPOSIT, &proof)
                .unwrap_err(),
            ContractError::CredentialInactive,
        );
        assert_eq!(f.request(id), pending);
        assert_eq!(f.balance(), escrow);
        assert_eq!(f.day(FIRST_DAY), day);
    }
}
