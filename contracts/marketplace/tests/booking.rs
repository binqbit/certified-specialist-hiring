mod common;

use common::*;
use concordium_smart_contract_testing::{Amount, ContractAddress, Duration};
use concordium_std::PublicKeyEd25519;
use ed25519_dalek::SigningKey;
use marketplace::*;

#[test]
fn a_deadline_on_an_unpublished_day_can_use_earlier_capacity() {
    let mut fixture = Fixture::new();
    fixture.set_day(FIRST_DAY, 60);
    let terms = fixture.terms(FIRST_DAY + 2, 60);
    let id = fixture.submit(BUYER, 1, terms);
    let proof = fixture.confirm_params(id, 1);
    fixture.confirm(&proof);
    assert_eq!(
        fixture.request(id).allocations,
        [Allocation {
            day: FIRST_DAY,
            ordinary_minutes: 60,
            overtime_minutes: 0
        }]
    );
    assert_eq!(fixture.day(FIRST_DAY).free_minutes, 0);
}

#[test]
fn allocates_backwards_and_keeps_committed_capacity_when_days_close() {
    let mut fixture = Fixture::new();
    fixture.set_day(FIRST_DAY, 480);
    fixture.set_day(FIRST_DAY + 1, 0);
    fixture.set_day(FIRST_DAY + 2, 600);

    let earlier = fixture.request_params(BUYER, 1, fixture.terms(FIRST_DAY, 960));
    assert_rejected(
        fixture
            .call(BUYER, "submitRequest", INITIAL_PAYMENT, &earlier)
            .unwrap_err(),
        ContractError::InsufficientCapacity,
    );
    assert_eq!(fixture.balance(), Amount::zero());

    let id = fixture.submit(BUYER, 2, fixture.terms(FIRST_DAY + 2, 960));
    assert_eq!(fixture.day(FIRST_DAY).free_minutes, 480);
    assert_eq!(fixture.day(FIRST_DAY + 2).free_minutes, 600);
    assert_eq!(fixture.request(id).status, RequestStatus::Pending);
    assert_eq!(fixture.balance(), INITIAL_PAYMENT);
    let specialist_balance = fixture.account_balance(SPECIALIST);

    let confirmation = fixture.confirm_params(id, 1);
    let outcome = fixture.confirm(&confirmation);
    let confirmed = fixture.request(id);
    assert_eq!(confirmed.status, RequestStatus::Confirmed);
    assert_eq!(
        confirmed.allocations,
        [
            Allocation {
                day: FIRST_DAY + 2,
                ordinary_minutes: 600,
                overtime_minutes: 0,
            },
            Allocation {
                day: FIRST_DAY,
                ordinary_minutes: 360,
                overtime_minutes: 0,
            },
        ]
    );
    assert_eq!(confirmed.reserves, full_reserves());
    assert_eq!(fixture.balance(), INITIAL_PAYMENT + SPECIALIST_DEPOSIT);
    assert_eq!(
        fixture.account_balance(SPECIALIST),
        specialist_balance - SPECIALIST_DEPOSIT - outcome.transaction_fee
    );

    fixture.set_day(FIRST_DAY, 0);
    assert_eq!(fixture.day(FIRST_DAY).free_minutes, 0);
    assert_eq!(fixture.day(FIRST_DAY).reserved_minutes, 360);
    assert_eq!(fixture.day(FIRST_DAY + 1).reserved_minutes, 0);
    assert_eq!(fixture.day(FIRST_DAY + 2).reserved_minutes, 600);
    assert_eq!(fixture.request(id), confirmed);
}

#[test]
fn second_pending_request_can_confirm_only_with_its_own_dated_overtime() {
    let mut fixture = Fixture::new();
    fixture.set_day(FIRST_DAY, 60);
    let terms = fixture.terms(FIRST_DAY, 60);
    let first = fixture.submit(BUYER, 1, terms);
    let second = fixture.submit(OTHER_BUYER, 1, terms);
    let first_input = fixture.confirm_params(first, 1);
    let mut second_input = fixture.confirm_params(second, 2);
    fixture.confirm(&first_input);
    let first_booking = fixture.request(first);
    let pending = fixture.request(second);
    let day = fixture.day(FIRST_DAY);
    let balance = fixture.balance();

    assert_confirm_rejected(
        &mut fixture,
        &second_input,
        ContractError::InsufficientCapacity,
    );
    assert_eq!(fixture.request(second), pending);
    assert_eq!(pending.reserves.specialist, Amount::zero());
    assert_eq!(fixture.day(FIRST_DAY), day);
    assert_eq!(fixture.balance(), balance);

    second_input.overtime = vec![Overtime {
        day: FIRST_DAY + 1,
        minutes: 60,
    }];
    assert_confirm_rejected(&mut fixture, &second_input, ContractError::InvalidOvertime);
    second_input.overtime = vec![Overtime {
        day: FIRST_DAY,
        minutes: 61,
    }];
    assert_confirm_rejected(&mut fixture, &second_input, ContractError::InvalidOvertime);

    second_input.overtime[0].minutes = 60;
    fixture.confirm(&second_input);
    assert_eq!(fixture.request(first), first_booking);
    assert_eq!(fixture.request(second).reserves, full_reserves());
    assert_eq!(
        fixture.request(second).allocations,
        [Allocation {
            day: FIRST_DAY,
            ordinary_minutes: 0,
            overtime_minutes: 60,
        }]
    );
    assert_eq!(fixture.day(FIRST_DAY), day);
    assert_eq!(fixture.balance(), balance + SPECIALIST_DEPOSIT);
    let new_request = fixture.request_params(BUYER, 2, terms);
    assert_rejected(
        fixture
            .call(BUYER, "submitRequest", INITIAL_PAYMENT, &new_request)
            .unwrap_err(),
        ContractError::InsufficientCapacity,
    );
}

#[test]
fn revoked_credential_denies_new_booking_even_with_a_fresh_attestation() {
    let mut fixture = Fixture::new();
    fixture.set_day(FIRST_DAY, 120);
    let terms = fixture.terms(FIRST_DAY, 60);
    let first = fixture.submit(BUYER, 1, terms);
    let second = fixture.submit(OTHER_BUYER, 1, terms);
    let first_input = fixture.confirm_params(first, 1);
    let second_input = fixture.confirm_params(second, 2);

    fixture.confirm(&first_input);
    let booked = fixture.request(first);
    fixture.revoke();
    let pending = fixture.request(second);
    let day = fixture.day(FIRST_DAY);
    let balance = fixture.balance();

    assert_eq!(day.free_minutes, 60);
    assert_confirm_rejected(
        &mut fixture,
        &second_input,
        ContractError::CredentialInactive,
    );
    assert_eq!(fixture.request(first), booked);
    assert_eq!(fixture.request(second), pending);
    assert_eq!(fixture.day(FIRST_DAY), day);
    assert_eq!(fixture.balance(), balance);
}

#[test]
fn rejects_wrong_native_ccd_amounts_and_fees_do_not_hide_a_deposit() {
    let mut fixture = Fixture::new();
    fixture.set_day(FIRST_DAY, 120);
    let terms = fixture.terms(FIRST_DAY, 60);
    let submit = fixture.request_params(BUYER, 1, terms);
    let one = Amount::from_micro_ccd(1);
    for wrong_amount in [INITIAL_PAYMENT - one, INITIAL_PAYMENT + one] {
        let before = fixture.account_balance(BUYER);
        let error = fixture
            .call(BUYER, "submitRequest", wrong_amount, &submit)
            .unwrap_err();
        assert_eq!(
            fixture.account_balance(BUYER),
            before - error.transaction_fee
        );
        assert_rejected(error, ContractError::WrongAmount);
        assert_eq!(fixture.balance(), Amount::zero());
        assert_rejected(
            fixture
                .view::<Request>("viewRequest", &submit.id)
                .unwrap_err(),
            ContractError::RequestNotFound,
        );
    }
    let id = fixture.submit(BUYER, 1, terms);
    let confirmation = fixture.confirm_params(id, 1);
    let pending = fixture.request(id);
    let day = fixture.day(FIRST_DAY);
    for wrong_amount in [SPECIALIST_DEPOSIT - one, SPECIALIST_DEPOSIT + one] {
        let before = fixture.account_balance(SPECIALIST);
        let error = fixture
            .call(SPECIALIST, "confirmRequest", wrong_amount, &confirmation)
            .unwrap_err();
        assert_eq!(
            fixture.account_balance(SPECIALIST),
            before - error.transaction_fee
        );
        assert_rejected(error, ContractError::WrongAmount);
        assert_eq!(fixture.request(id), pending);
        assert_eq!(fixture.day(FIRST_DAY), day);
        assert_eq!(fixture.balance(), INITIAL_PAYMENT);
    }
    fixture.confirm(&confirmation);
    assert_eq!(fixture.request(id).reserves, full_reserves());
}

#[test]
fn rejects_mismatched_identity_terms_domain_and_reused_nonce() {
    let mut fixture = Fixture::new();
    fixture.set_day(FIRST_DAY, 120);
    let terms = fixture.terms(FIRST_DAY, 60);
    let original = fixture.request_params(BUYER, 1, terms);
    let buyer_alias = BUYER.get_alias_unchecked(1);
    let specialist_alias = SPECIALIST.get_alias_unchecked(42);

    assert_rejected(
        fixture
            .call(OTHER_BUYER, "submitRequest", INITIAL_PAYMENT, &original)
            .unwrap_err(),
        ContractError::InvalidTerms,
    );
    let first = fixture.submit(
        buyer_alias,
        1,
        Terms {
            specialist: specialist_alias,
            ..terms
        },
    );
    assert_eq!(first, original.id);
    assert_eq!(fixture.request(first).buyer, BUYER);
    assert_rejected(
        fixture
            .call(BUYER, "submitRequest", INITIAL_PAYMENT, &original)
            .unwrap_err(),
        ContractError::RequestExists,
    );
    let second = fixture.submit(OTHER_BUYER, 1, terms);

    let input = fixture.confirm_params(first, 1);
    let second_before = fixture.request(second);
    let wrong_actor = fixture
        .call(OTHER_BUYER, "confirmRequest", SPECIALIST_DEPOSIT, &input)
        .unwrap_err();
    assert_rejected(wrong_actor, ContractError::Unauthorized);

    let mut modified = input.clone();
    modified.terms_digest[0] ^= 1;
    assert_confirm_rejected(&mut fixture, &modified, ContractError::TermsMismatch);

    for wrong_domain in [
        Config {
            scope: [42; 32],
            ..fixture.config
        },
        Config {
            network: [42; 32],
            ..fixture.config
        },
        Config {
            registry: ContractAddress::new(9, 0),
            ..fixture.config
        },
    ] {
        modified = input.clone();
        fixture.sign(&mut modified, &wrong_domain, fixture.address);
        assert_confirm_rejected(&mut fixture, &modified, ContractError::InvalidAttestation);
    }
    modified = input.clone();
    fixture.sign(&mut modified, &fixture.config, ContractAddress::new(9, 1));
    assert_confirm_rejected(&mut fixture, &modified, ContractError::InvalidAttestation);

    modified = input.clone();
    modified.id = second;
    modified.terms_digest = second_before.terms_digest;
    assert_confirm_rejected(&mut fixture, &modified, ContractError::InvalidAttestation);
    assert_eq!(fixture.balance(), INITIAL_PAYMENT + INITIAL_PAYMENT);
    let outcome = fixture
        .call(
            specialist_alias,
            "confirmRequest",
            SPECIALIST_DEPOSIT,
            &input,
        )
        .expect("canonical specialist can confirm using an alias");
    fixture.assert_event(
        &outcome,
        Event::RequestConfirmed {
            id: first,
            terms_digest: input.terms_digest,
            specialist_deposit: SPECIALIST_DEPOSIT,
        },
    );
    assert_confirm_rejected(&mut fixture, &input, ContractError::NotPending);
    modified = fixture.confirm_params(second, 1);
    assert_confirm_rejected(&mut fixture, &modified, ContractError::NonceUsed);
    assert_eq!(fixture.request(second), second_before);
    assert_eq!(fixture.day(FIRST_DAY).reserved_minutes, 60);
    assert_eq!(
        fixture.balance(),
        INITIAL_PAYMENT + INITIAL_PAYMENT + SPECIALIST_DEPOSIT
    );
    let second_input = fixture.confirm_params(second, 2);
    fixture.confirm(&second_input);
}

#[test]
fn registry_unknown_expired_and_not_activated_all_fail_closed() {
    let mut fixture = Fixture::new();
    fixture.set_day(FIRST_DAY, 60);
    let terms = fixture.terms(FIRST_DAY, 60);
    let id = fixture.submit(BUYER, 1, terms);

    let unknown = holder(11);
    let expired = holder(12);
    let future = holder(13);
    fixture.register(expired, start_of(FIRST_DAY), Some(start_of(FIRST_DAY)));
    fixture.register(future, start_of(FIRST_DAY + 1), None);
    fixture
        .chain
        .tick_block_time(Duration::from_millis(1))
        .unwrap();

    for (holder, why) in [
        (unknown, ContractError::RegistryUnavailable),
        (expired, ContractError::CredentialInactive),
        (future, ContractError::CredentialInactive),
    ] {
        let mut proof = fixture.confirm_params(id, 1);
        proof.attestation.holder = holder;
        fixture.sign(&mut proof, &fixture.config, fixture.address);
        assert_confirm_rejected(&mut fixture, &proof, why);
    }

    assert_eq!(fixture.request(id).status, RequestStatus::Pending);
    assert_eq!(fixture.day(FIRST_DAY).free_minutes, 60);
    assert_eq!(fixture.balance(), INITIAL_PAYMENT);
    let good = fixture.confirm_params(id, 1);
    fixture.confirm(&good);
}

#[test]
fn registry_instance_must_run_the_pinned_module() {
    let mut fixture = Fixture::with_registry_module(Some([2; 32].into()));
    fixture.set_day(FIRST_DAY, 60);
    let id = fixture.submit(BUYER, 1, fixture.terms(FIRST_DAY, 60));
    let proof = fixture.confirm_params(id, 1);
    assert_confirm_rejected(&mut fixture, &proof, ContractError::RegistryUnavailable);
    assert_eq!(fixture.request(id).status, RequestStatus::Pending);
    assert_eq!(fixture.day(FIRST_DAY).free_minutes, 60);
    assert_eq!(fixture.balance(), INITIAL_PAYMENT);
}

#[test]
fn attestation_expires_independently_from_the_pending_request() {
    let mut fixture = Fixture::new();
    fixture.set_day(FIRST_DAY, 60);
    let id = fixture.submit(BUYER, 1, fixture.terms(FIRST_DAY, 60));
    let mut input = fixture.confirm_params(id, 1);
    fixture
        .chain
        .tick_block_time(Duration::from_minutes(1))
        .unwrap();
    assert_confirm_rejected(&mut fixture, &input, ContractError::AttestationExpired);

    input.attestation.expires_at = fixture
        .chain
        .block_time()
        .checked_add(Duration::from_millis(300_001))
        .unwrap();
    fixture.sign(&mut input, &fixture.config, fixture.address);
    assert_confirm_rejected(&mut fixture, &input, ContractError::InvalidAttestation);

    assert_eq!(fixture.request(id).status, RequestStatus::Pending);
    assert_eq!(fixture.balance(), INITIAL_PAYMENT);
    let fresh = fixture.confirm_params(id, 1);
    fixture.confirm(&fresh);
}

#[test]
fn withdrawal_and_expiry_refund_original_client_exactly_once() {
    let mut fixture = Fixture::new();
    fixture.set_day(FIRST_DAY, 60);
    let terms = fixture.terms(FIRST_DAY, 60);
    let withdrawn = fixture.submit(BUYER, 1, terms);
    let expired = fixture.submit(BUYER, 2, terms);
    let day = fixture.day(FIRST_DAY);
    assert_rejected(
        fixture
            .call(OTHER_BUYER, "withdrawRequest", Amount::zero(), &withdrawn)
            .unwrap_err(),
        ContractError::Unauthorized,
    );
    assert_rejected(
        fixture
            .call(OTHER_BUYER, "expireRequest", Amount::zero(), &expired)
            .unwrap_err(),
        ContractError::TooEarly,
    );
    let buyer_before = fixture.account_balance(BUYER);
    let withdraw = fixture
        .call(BUYER, "withdrawRequest", Amount::zero(), &withdrawn)
        .unwrap();
    assert_eq!(
        fixture.account_balance(BUYER),
        buyer_before + INITIAL_PAYMENT - withdraw.transaction_fee
    );
    assert_closed(&fixture, &withdraw, withdrawn, RequestStatus::Withdrawn);
    assert_eq!(fixture.balance(), INITIAL_PAYMENT);
    assert_rejected(
        fixture
            .call(BUYER, "withdrawRequest", Amount::zero(), &withdrawn)
            .unwrap_err(),
        ContractError::NotPending,
    );

    fixture
        .chain
        .tick_block_time(Duration::from_hours(1))
        .unwrap();
    assert_eq!(fixture.chain.block_time(), terms.expires_at);
    let fresh = fixture.confirm_params(expired, 1);
    assert_confirm_rejected(&mut fixture, &fresh, ContractError::RequestExpired);
    assert_rejected(
        fixture
            .call(BUYER, "withdrawRequest", Amount::zero(), &expired)
            .unwrap_err(),
        ContractError::RequestExpired,
    );
    let buyer_before = fixture.account_balance(BUYER);
    let expirer_before = fixture.account_balance(OTHER_BUYER);
    let expire = fixture
        .call(OTHER_BUYER, "expireRequest", Amount::zero(), &expired)
        .unwrap();
    assert_eq!(
        fixture.account_balance(BUYER),
        buyer_before + INITIAL_PAYMENT
    );
    assert_eq!(
        fixture.account_balance(OTHER_BUYER),
        expirer_before - expire.transaction_fee
    );
    assert_closed(&fixture, &expire, expired, RequestStatus::Expired);
    assert_eq!(fixture.balance(), Amount::zero());
    assert_eq!(fixture.day(FIRST_DAY), day);
    assert_rejected(
        fixture
            .call(OTHER_BUYER, "expireRequest", Amount::zero(), &expired)
            .unwrap_err(),
        ContractError::NotPending,
    );
}

#[test]
fn closing_an_offer_stops_new_requests_and_preserves_pending_terms() {
    let mut fixture = Fixture::new();
    fixture.set_day(FIRST_DAY, 120);
    let terms = fixture.terms(FIRST_DAY, 60);
    let id = fixture.submit(BUYER, 1, terms);
    fixture.set_offer(2, false);

    let dated = fixture.request_params(OTHER_BUYER, 1, terms);
    assert_rejected(
        fixture
            .call(OTHER_BUYER, "submitRequest", INITIAL_PAYMENT, &dated)
            .unwrap_err(),
        ContractError::InvalidOffer,
    );
    let disabled = fixture.request_params(
        OTHER_BUYER,
        1,
        Terms {
            offer_revision: 2,
            ..terms
        },
    );
    assert_rejected(
        fixture
            .call(OTHER_BUYER, "submitRequest", INITIAL_PAYMENT, &disabled)
            .unwrap_err(),
        ContractError::InvalidOffer,
    );
    assert_rejected(
        fixture
            .call(
                SPECIALIST,
                "setOffer",
                Amount::zero(),
                &SetOffer {
                    revision: 1,
                    enabled: true,
                },
            )
            .unwrap_err(),
        ContractError::InvalidOffer,
    );
    assert_eq!(
        fixture
            .view::<Option<SetOffer>>("viewOffer", &SPECIALIST)
            .unwrap(),
        Some(SetOffer {
            revision: 2,
            enabled: false
        })
    );
    assert_eq!(fixture.request(id).terms, terms);
    let input = fixture.confirm_params(id, 1);
    fixture.confirm(&input);
    assert_rejected(
        fixture
            .call(BUYER, "withdrawRequest", Amount::zero(), &id)
            .unwrap_err(),
        ContractError::NotPending,
    );
}

#[test]
fn calendar_days_cannot_overlap_across_an_unpublished_date() {
    let mut fixture = Fixture::new();
    let offset = Duration::from_hours(14);
    let first = DayAvailability {
        day: FIRST_DAY,
        starts_at: start_of(FIRST_DAY).checked_add(offset).unwrap(),
        ends_at: start_of(FIRST_DAY + 1).checked_add(offset).unwrap(),
        free_minutes: 60,
    };
    fixture
        .call(SPECIALIST, "setDayAvailability", Amount::zero(), &first)
        .unwrap();

    let overlapping = DayAvailability {
        day: FIRST_DAY + 2,
        starts_at: start_of(FIRST_DAY + 2).checked_sub(offset).unwrap(),
        ends_at: start_of(FIRST_DAY + 3).checked_sub(offset).unwrap(),
        free_minutes: 60,
    };
    assert_rejected(
        fixture
            .call(
                SPECIALIST,
                "setDayAvailability",
                Amount::zero(),
                &overlapping,
            )
            .unwrap_err(),
        ContractError::InvalidCalendar,
    );
    assert_eq!(fixture.day(FIRST_DAY).free_minutes, 60);
    fixture.set_day(FIRST_DAY + 2, 60);
    assert_eq!(fixture.day(FIRST_DAY + 2).free_minutes, 60);
}

fn holder(seed_byte: u8) -> PublicKeyEd25519 {
    PublicKeyEd25519(
        SigningKey::from_bytes(&[seed_byte; 32])
            .verifying_key()
            .to_bytes(),
    )
}

fn assert_confirm_rejected(fixture: &mut Fixture, input: &ConfirmRequest, expected: ContractError) {
    let result = fixture
        .call(SPECIALIST, "confirmRequest", SPECIALIST_DEPOSIT, input)
        .unwrap_err();
    assert_rejected(result, expected);
}

fn assert_closed(
    fixture: &Fixture,
    outcome: &concordium_smart_contract_testing::ContractInvokeSuccess,
    id: Digest,
    status: RequestStatus,
) {
    let closed = fixture.request(id);
    assert_eq!(closed.status, status);
    assert_eq!(
        closed.reserves,
        Reserves {
            work: Amount::zero(),
            buyer: Amount::zero(),
            specialist: Amount::zero(),
        }
    );
    fixture.assert_event(
        outcome,
        Event::RequestClosed {
            id,
            status,
            refunded: INITIAL_PAYMENT,
        },
    );
    assert_eq!(
        outcome.account_transfers().collect::<Vec<_>>(),
        [(fixture.address, INITIAL_PAYMENT, BUYER)]
    );
}

fn full_reserves() -> Reserves {
    Reserves {
        work: WORK,
        buyer: BUYER_DEPOSIT,
        specialist: SPECIALIST_DEPOSIT,
    }
}
