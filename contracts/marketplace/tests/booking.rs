mod common;

use common::*;
use concordium_smart_contract_testing::{
    Account, AccountAddress, Amount, ContractAddress, Duration,
};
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
fn an_unpublished_deadline_day_respects_its_published_neighbors() {
    let mut fixture = Fixture::new();
    fixture.set_day(FIRST_DAY, 60);
    fixture.set_day(FIRST_DAY + 2, 0);
    let mut terms = fixture.terms(FIRST_DAY + 1, 60);
    for deadline in [
        start_of(FIRST_DAY + 1),
        start_of(FIRST_DAY + 2)
            .checked_add(Duration::from_millis(1))
            .unwrap(),
    ] {
        terms.deadline = deadline;
        let input = fixture.request_params(BUYER, 1, terms);
        assert_submit_rejected(&mut fixture, &input, ContractError::InvalidCalendar);
    }

    terms.deadline = start_of(FIRST_DAY + 2);
    let id = fixture.submit(BUYER, 1, terms);
    fixture.set_day(FIRST_DAY + 1, 0);
    let proof = fixture.confirm_params(id, 1);
    fixture.confirm(&proof);
    assert_eq!(fixture.request(id).allocations[0].day, FIRST_DAY);
}

#[test]
fn sparse_deadline_bounds_account_for_extreme_utc_offsets() {
    let mut fixture = Fixture::new();
    let offset = Duration::from_hours(14);
    let previous = DayAvailability {
        day: FIRST_DAY,
        starts_at: start_of(FIRST_DAY).checked_add(offset).unwrap(),
        ends_at: start_of(FIRST_DAY + 1).checked_add(offset).unwrap(),
        free_minutes: 60,
    };
    let next = DayAvailability {
        day: FIRST_DAY + 4,
        starts_at: start_of(FIRST_DAY + 4).checked_sub(offset).unwrap(),
        ends_at: start_of(FIRST_DAY + 5).checked_sub(offset).unwrap(),
        free_minutes: 0,
    };
    for date in [previous, next] {
        fixture
            .call(SPECIALIST, "setDayAvailability", Amount::zero(), &date)
            .unwrap();
    }
    let mut terms = fixture.terms(FIRST_DAY + 2, 60);
    for deadline in [
        previous.ends_at,
        next.starts_at
            .checked_add(Duration::from_millis(1))
            .unwrap(),
    ] {
        terms.deadline = deadline;
        let input = fixture.request_params(BUYER, 1, terms);
        assert_submit_rejected(&mut fixture, &input, ContractError::InvalidCalendar);
    }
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
fn confirms_a_full_year_of_capacity_and_dated_overtime() {
    let mut fixture = Fixture::new();
    let last_day = FIRST_DAY + 365;
    for day in FIRST_DAY..=last_day {
        fixture.set_day(day, 1);
    }
    let terms = fixture.terms(last_day, 366);
    let id = fixture.submit(BUYER, 1, terms);
    let competing = fixture.submit(OTHER_BUYER, 1, terms);
    let input = fixture.confirm_params(id, 1);
    let normal_outcome = fixture.confirm(&input);
    let booked = fixture.request(id);

    let mut extra = fixture.confirm_params(competing, 2);
    extra.overtime = (FIRST_DAY..=last_day)
        .map(|day| Overtime { day, minutes: 1 })
        .collect();
    let overtime_outcome = fixture.confirm(&extra);
    assert!(
        overtime_outcome.energy_used < normal_outcome.energy_used,
        "dated overtime should skip writes to ordinary capacity: {} vs {} NRG",
        overtime_outcome.energy_used.energy,
        normal_outcome.energy_used.energy,
    );
    let overtime_booking = fixture.request(competing);
    assert_eq!(booked.allocations.len(), 366);
    assert_eq!(overtime_booking.allocations.len(), 366);
    for (index, day) in (FIRST_DAY..=last_day).rev().enumerate() {
        assert_eq!(
            booked.allocations[index],
            Allocation {
                day,
                ordinary_minutes: 1,
                overtime_minutes: 0
            }
        );
        assert_eq!(
            overtime_booking.allocations[index],
            Allocation {
                day,
                ordinary_minutes: 0,
                overtime_minutes: 1
            }
        );
        let state = fixture.day(day);
        assert_eq!((state.free_minutes, state.reserved_minutes), (0, 1));
    }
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

    let wrong_network = Config {
        network: [42; 32],
        ..fixture.config
    };
    modified = input.clone();
    fixture.sign(&mut modified, &wrong_network, fixture.address);
    assert_confirm_rejected(&mut fixture, &modified, ContractError::InvalidAttestation);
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
    let mut fixture = Fixture::new();
    fixture.set_day(FIRST_DAY, 60);
    let id = fixture.submit(BUYER, 1, fixture.terms(FIRST_DAY, 60));
    let proof = fixture.confirm_params(id, 1);
    // Model a registry whose instance no longer runs the module selected at publication.
    fixture
        .chain
        .contracts
        .get_mut(&fixture.registry)
        .unwrap()
        .module_reference =
        fixture.chain.contracts[&fixture.config.auditor_registry].module_reference;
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
                    trusted_list: LIST,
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
            enabled: false,
            trusted_list: LIST,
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

#[test]
fn submitted_fee_quote_survives_new_rates_list_revisions_and_offer_changes() {
    let mut fixture = Fixture::new();
    fixture.set_day(FIRST_DAY, 120);
    let terms = fixture.terms(FIRST_DAY, 60);
    let mut input = fixture.request_params(BUYER, 1, terms);
    let original = fixture.quote(&input.panel);
    let id = fixture.submit(BUYER, 2, terms);
    let approval = fixture.confirm_params(id, 1);

    input.panel.threshold = 2;
    assert_submit_rejected(&mut fixture, &input, ContractError::InvalidPanel);
    input.panel.threshold = 1;
    fixture.set_auditor(AUDITOR, 2, [850, 550, 1_400]);
    fixture.set_auditor(FALLBACK, 2, [1_100, 650, 1_300]);
    assert_ne!(terms.panel_digest, fixture.quote_digest(&input.panel));
    assert_submit_rejected(&mut fixture, &input, ContractError::PanelQuoteChanged);

    let new_list = ListRef {
        revision: 2,
        ..LIST
    };
    fixture.set_auditor(OTHER_BUYER, 1, [300, 200, 900]);
    fixture.publish_list(new_list, vec![AUDITOR, FALLBACK, OTHER_BUYER]);
    fixture
        .call(
            SPECIALIST,
            "setOffer",
            Amount::zero(),
            &SetOffer {
                revision: 2,
                enabled: true,
                trusted_list: new_list,
            },
        )
        .unwrap();

    input.terms.offer_revision = 2;
    input.terms.panel_digest = fixture.quote_digest(&input.panel);
    assert_submit_rejected(&mut fixture, &input, ContractError::InvalidPanel);
    input.panel.list = new_list;
    input.panel.members.push(OTHER_BUYER);
    input.panel.threshold = 2;
    input.terms.panel_digest = fixture.quote_digest(&input.panel);
    fixture
        .call(BUYER, "submitRequest", INITIAL_PAYMENT, &input)
        .unwrap();
    let newer = fixture.request(input.id);
    assert_eq!(newer.panel, fixture.quote(&input.panel));
    assert_eq!(newer.panel.threshold, 2);
    assert_eq!(newer.panel.first_round_fee, Amount::from_micro_ccd(1_150));
    assert_eq!(newer.panel.repeat_round_fee, Amount::from_micro_ccd(750));
    assert_eq!(
        newer.panel.arbitration_budget,
        Amount::from_micro_ccd(3_200)
    );
    assert_ne!(newer.terms_digest, approval.terms_digest);
    let mut substituted = approval.clone();
    substituted.terms_digest = newer.terms_digest;
    assert_confirm_rejected(&mut fixture, &substituted, ContractError::TermsMismatch);

    fixture.confirm(&approval);
    assert_eq!(fixture.request(id).panel, original);
    assert_eq!(fixture.request(id).terms, terms);
    assert_eq!(
        original.members[0].fees.first_round,
        Amount::from_micro_ccd(700)
    );
    assert_eq!(
        original.fallback.fees.fallback,
        Amount::from_micro_ccd(1_200)
    );
}

#[test]
fn full_size_panel_survives_booking_confirmation_and_request_view() {
    let mut fixture = Fixture::new();
    fixture.set_day(FIRST_DAY, 60);
    let mut input = fixture.request_params(BUYER, 1, fixture.terms(FIRST_DAY, 60));
    let mut members = Vec::new();
    for tag in 40..72 {
        let account = AccountAddress([tag; 32]).get_alias_unchecked(0);
        fixture
            .chain
            .create_account(Account::new(account, Amount::from_ccd(100)));
        fixture.set_auditor(account, 1, [160, 70, 400]);
        members.push(account);
    }
    let list = ListRef {
        revision: 2,
        ..LIST
    };
    let mut listed = members.clone();
    listed.push(FALLBACK);
    fixture.publish_list(list, listed);
    fixture
        .call(
            SPECIALIST,
            "setOffer",
            Amount::zero(),
            &SetOffer {
                trusted_list: list,
                revision: 2,
                enabled: true,
            },
        )
        .unwrap();

    input.panel = PanelSelection {
        list,
        members: members.clone(),
        threshold: 24,
        fallback: FALLBACK,
    };
    input.terms.offer_revision = 2;
    input.terms.panel_digest = fixture.quote_digest(&input.panel);
    fixture
        .call(BUYER, "submitRequest", INITIAL_PAYMENT, &input)
        .unwrap();
    let pending = fixture.request(input.id);
    assert_eq!(pending.panel, fixture.quote(&input.panel));

    let proof = fixture.confirm_params(input.id, 1);
    fixture.confirm(&proof);
    let booked = fixture.request(input.id);
    assert_eq!(booked.status, RequestStatus::Confirmed);
    assert_eq!(booked.panel, pending.panel);
    assert_eq!(booked.panel.members.len(), 32);
    assert_eq!(booked.panel.threshold, 24);
    assert_eq!(booked.panel.list, list);
    assert_eq!(booked.panel.fallback.account, FALLBACK);
    for (seat, account) in booked.panel.members.iter().zip(members) {
        assert_eq!(seat.account, account);
        assert_eq!(seat.revision, 1);
        assert_eq!(seat.terms_hash, [account.0[0]; 32]);
    }
    assert_eq!(
        booked.panel.first_round_fee,
        Amount::from_micro_ccd(32 * 160)
    );
    assert_eq!(
        booked.panel.repeat_round_fee,
        Amount::from_micro_ccd(32 * 70)
    );
    assert_eq!(
        booked.panel.arbitration_budget,
        Amount::from_micro_ccd(32 * (160 + 70) + 1_200)
    );
}

#[test]
fn offers_pin_publisher_and_revision_and_parties_cannot_adjudicate_their_booking() {
    let mut fixture = Fixture::new();
    fixture.set_day(FIRST_DAY, 60);
    let untrusted = ListRef {
        key: ListKey {
            publisher: OTHER_BUYER,
            ..LIST.key
        },
        ..LIST
    };
    fixture.publish_list(untrusted, vec![AUDITOR, FALLBACK]);
    let mut input = fixture.request_params(BUYER, 1, fixture.terms(FIRST_DAY, 60));
    input.panel.list = untrusted;
    input.terms.panel_digest = fixture.quote_digest(&input.panel);
    assert_submit_rejected(&mut fixture, &input, ContractError::InvalidPanel);

    let next = ListRef {
        revision: 2,
        ..LIST
    };
    let offer = SetOffer {
        revision: 2,
        enabled: true,
        trusted_list: next,
    };
    assert_rejected(
        fixture
            .call(SPECIALIST, "setOffer", Amount::zero(), &offer)
            .unwrap_err(),
        ContractError::InvalidOffer,
    );
    fixture.set_auditor(BUYER, 1, [100, 70, 150]);
    fixture.set_auditor(SPECIALIST, 1, [200, 60, 140]);
    fixture.publish_list(next, vec![AUDITOR, FALLBACK, BUYER, SPECIALIST]);
    fixture
        .call(SPECIALIST, "setOffer", Amount::zero(), &offer)
        .unwrap();
    input.terms.offer_revision = 2;
    input.panel.list = next;
    for (member, fallback) in [
        (BUYER.get_alias_unchecked(12), FALLBACK),
        (SPECIALIST.get_alias_unchecked(24), FALLBACK),
        (AUDITOR, BUYER.get_alias_unchecked(8)),
        (AUDITOR, SPECIALIST.get_alias_unchecked(16)),
    ] {
        input.panel.members = vec![member];
        input.panel.fallback = fallback;
        input.terms.panel_digest = fixture.quote_digest(&input.panel);
        assert_submit_rejected(&mut fixture, &input, ContractError::InvalidPanel);
    }
}

#[test]
fn marketplace_requires_the_pinned_auditor_registry_for_a_trusted_offer() {
    let mut fixture = Fixture::new();
    let config = Config {
        auditor_registry_module: [0xf1; 32].into(),
        ..fixture.config
    };
    let market_module = fixture.chain.contracts[&fixture.address].module_reference;
    fixture.address = init_instance(
        &mut fixture.chain,
        market_module,
        "init_marketplace",
        &config,
    );
    let offer = SetOffer {
        revision: 1,
        enabled: true,
        trusted_list: LIST,
    };
    assert_rejected(
        fixture
            .call(SPECIALIST, "setOffer", Amount::zero(), &offer)
            .unwrap_err(),
        ContractError::AuditorRegistryUnavailable,
    );
    assert_eq!(
        fixture
            .view::<Option<SetOffer>>("viewOffer", &SPECIALIST)
            .unwrap(),
        None
    );
}

#[test]
fn each_deposit_must_fund_the_agreed_auditor_cost_independently() {
    let mut fixture = Fixture::new();
    fixture.set_day(FIRST_DAY, 60);
    let mut input = fixture.request_params(BUYER, 1, fixture.terms(FIRST_DAY, 60));
    let exact = Amount::from_micro_ccd(700 + 400 + 1_200);
    let one_short = exact - Amount::from_micro_ccd(1);
    for (buyer_deposit, specialist_deposit) in [
        (one_short, SPECIALIST_DEPOSIT),
        (BUYER_DEPOSIT, one_short),
        (BUYER_DEPOSIT, Amount::zero()),
    ] {
        input.terms.buyer_deposit = buyer_deposit;
        input.terms.specialist_deposit = specialist_deposit;
        assert_submit_rejected(
            &mut fixture,
            &input,
            ContractError::InsufficientDisputeDeposit,
        );
    }
    input.terms.buyer_deposit = exact;
    input.terms.specialist_deposit = exact;
    fixture
        .call(BUYER, "submitRequest", WORK + exact, &input)
        .unwrap();
    let confirmation = fixture.confirm_params(input.id, 1);
    fixture
        .call(SPECIALIST, "confirmRequest", exact, &confirmation)
        .unwrap();
    assert_eq!(fixture.request(input.id).panel.arbitration_budget, exact);
    assert_eq!(fixture.balance(), WORK + exact + exact);
}

fn assert_submit_rejected(fixture: &mut Fixture, input: &SubmitRequest, expected: ContractError) {
    let balance = fixture.balance();
    let buyer_before = fixture.account_balance(BUYER);
    let payment = input.terms.work_price + input.terms.buyer_deposit;
    let error = fixture
        .call(BUYER, "submitRequest", payment, input)
        .unwrap_err();
    assert_eq!(
        fixture.account_balance(BUYER),
        buyer_before - error.transaction_fee
    );
    assert_rejected(error, expected);
    assert_eq!(fixture.balance(), balance);
    assert_rejected(
        fixture
            .view::<Request>("viewRequest", &input.id)
            .unwrap_err(),
        ContractError::RequestNotFound,
    );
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

#[test]
fn booking_calendar_preserves_sparse_and_committed_capacity_and_bounds_the_view() {
    let mut f = Fixture::new();
    f.set_day(FIRST_DAY, 120);
    let request = f.submit(BUYER, 1, f.terms(FIRST_DAY, 45));
    f.confirm(&f.confirm_params(request, 1));
    // The day after a query still bounds the deadline on an unpublished date.
    let day = FIRST_DAY + 3;
    let offset = Duration::from_hours(2);
    f.call(
        SPECIALIST,
        "setDayAvailability",
        Amount::zero(),
        &DayAvailability {
            day,
            starts_at: start_of(day).checked_sub(offset).unwrap(),
            ends_at: start_of(day + 1).checked_sub(offset).unwrap(),
            free_minutes: 60,
        },
    )
    .unwrap();
    let calendar = |first_day, last_day| {
        f.view::<Vec<BookingDay>>(
            "viewBookingCalendar",
            &BookingCalendarQuery {
                specialist: SPECIALIST,
                first_day,
                last_day,
            },
        )
    };
    let days = calendar(FIRST_DAY, FIRST_DAY + 365).unwrap();
    assert_eq!(days.len(), 366);
    assert_eq!(days[0].capacity, Some(f.day(FIRST_DAY)));
    assert_eq!(days[0].capacity.unwrap().free_minutes, 75);
    assert!(days[0].utc_deadline_valid);
    assert!(days[1].capacity.is_none() && days[1].utc_deadline_valid);
    assert!(days[2].capacity.is_none() && !days[2].utc_deadline_valid);
    assert!(!calendar(day - 1, day - 1).unwrap()[0].utc_deadline_valid);
    // At the limits there is no neighbour on one side of the ordinal.
    for edge in [0, u32::MAX] {
        let days = calendar(edge, edge).unwrap();
        assert!(days[0].capacity.is_none() && days[0].utc_deadline_valid);
    }
    assert!(calendar(FIRST_DAY, FIRST_DAY + 366).is_err());
    assert!(calendar(FIRST_DAY, FIRST_DAY - 1).is_err());
}
