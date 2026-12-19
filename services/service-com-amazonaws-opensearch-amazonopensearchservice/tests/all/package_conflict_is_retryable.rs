// SPDX-License-Identifier: CC0-1.0

//! What a client gets when it RE-ISSUES the associate or dissociate it was refused for a
//! change in progress, driven over the real wire path: a `restJson1` request through the
//! multi-service router into the mounted service.
//!
//! ONE rule:
//!
//! > the `ConflictException` (409) an associate or a dissociate meets is about a change to
//! > the DOMAIN's package associations being IN FLIGHT — never about the package already
//! > being in the state the call asks for. While such a change has not landed, every one of
//! > these calls is refused with the service's concurrent-operation sentence; once it has
//! > landed, the IDENTICAL call is SERVED: one that asks for the state the association
//! > already has reports it as it stands and writes nothing, and one that asks for a change
//! > makes that change.
//!
//! That is what a client depends on to tell a conflict it should retry from a terminal one:
//! the refusal is a window that closes by itself, so the call it refused succeeds
//! afterwards, and no call is ever refused for asking again for what a domain already has.
//!
//! The rows span what the rule generalises over: the CALL re-issued (all four wire forms
//! that change a domain's associations), and the PACKAGE it names (the one whose change was
//! in flight, so the retry asks for the state already in place, and another package of the
//! account the domain does not hold, so the retry asks for a change). Nothing here sleeps
//! for a span: the change is held out of the clock's reach and handed back to it through
//! the store the handler writes, and the one wait polls the condition the clock then owes.
//!
//! The harness, the four calls and the hold come from [`super::domain_lifecycle`],
//! [`super::package_associations`], [`super::package_association_state`] and
//! [`super::package_change_serialization`] (which pins the refusal itself, over every call
//! and both kinds of change in flight); this suite adds no second copy of any of them, and
//! asserts only what happens once that window closes.

use std::time::SystemTime;

use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    concurrent_package_operation, package_already_in_desired_state, DOMAIN_PACKAGE_STATUS_ACTIVE,
    DOMAIN_PACKAGE_STATUS_ASSOCIATING, DOMAIN_PACKAGE_STATUS_DISSOCIATING,
};

use super::domain_lifecycle::{create_baseline, error_code, poll_until, Emulator};
use super::package_association_state::{available_package, listed_for_package};
use super::package_associations::{stored_status, PACKAGE_TYPES};
use super::package_change_serialization::{hold_change, make, move_due, Call};

/// Which package the re-issued call names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// The package whose own change was in flight, so the retry asks for the state the
    /// domain's association already has.
    AlreadyInPlace,
    /// Another package of the account, which the domain does not hold at all, so the retry
    /// asks for a change.
    NotOnTheDomain,
}

/// One re-issued call: which of the four it is, which package it names, and the
/// `DomainPackageStatus` the association of that package rests in once it is served.
struct Row {
    case: &'static str,
    call: Call,
    target: Target,
    settled: &'static str,
}

/// The re-issued calls, one row per wire form and per package the retry can name.
const ROWS: [Row; 6] = [
    Row {
        case: "AssociatePackage naming the package already in place",
        call: Call::AssociateOne,
        target: Target::AlreadyInPlace,
        settled: DOMAIN_PACKAGE_STATUS_ACTIVE,
    },
    Row {
        case: "AssociatePackages naming the package already in place",
        call: Call::AssociateMany,
        target: Target::AlreadyInPlace,
        settled: DOMAIN_PACKAGE_STATUS_ACTIVE,
    },
    Row {
        case: "DissociatePackage naming the package already in place",
        call: Call::DissociateOne,
        target: Target::AlreadyInPlace,
        settled: DOMAIN_PACKAGE_STATUS_DISSOCIATING,
    },
    Row {
        case: "DissociatePackages naming the package already in place",
        call: Call::DissociateMany,
        target: Target::AlreadyInPlace,
        settled: DOMAIN_PACKAGE_STATUS_DISSOCIATING,
    },
    Row {
        case: "AssociatePackage naming a package the domain does not hold",
        call: Call::AssociateOne,
        target: Target::NotOnTheDomain,
        settled: DOMAIN_PACKAGE_STATUS_ASSOCIATING,
    },
    Row {
        case: "AssociatePackages naming a package the domain does not hold",
        call: Call::AssociateMany,
        target: Target::NotOnTheDomain,
        settled: DOMAIN_PACKAGE_STATUS_ASSOCIATING,
    },
];

/// RULE: the conflict is the change in flight, so the identical call is served once that
/// change lands — reporting an association that already is what it asks for as it stands,
/// and making the change it asks for otherwise.
#[tokio::test]
async fn a_call_refused_for_a_change_in_flight_is_served_once_that_change_lands() {
    let emulator = Emulator::new();
    // Two packages of the account whose content is in place, so an association of either is
    // admitted; their TYPE decides nothing here, and the suites named in the module docs
    // assert the rule over every `PackageType` value.
    let in_place = available_package(&emulator, "retryable-in-place", PACKAGE_TYPES[0]).await;
    let elsewhere = available_package(&emulator, "retryable-elsewhere", PACKAGE_TYPES[1]).await;
    let concurrent = concurrent_package_operation()
        .message
        .unwrap_or_default();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // A domain of its own per row: a row that takes the package off the domain decides
        // nothing for the next row's call.
        let domain = format!("retryable-{index}");
        create_baseline(&emulator, &domain).await;

        // The change every row starts from, held out of the clock's reach so the refusal
        // below is about the decision rather than about how fast this host runs.
        let started = make(&emulator, Call::AssociateOne, &domain, &in_place).await;
        assert_eq!(
            started.status, 200,
            "case {case}: expected the association that starts the change to be accepted, \
             got {} with {:?}",
            started.status, started.body
        );
        hold_change(&emulator, &domain, &in_place);
        assert_eq!(
            stored_status(&emulator, &domain, &in_place).as_deref(),
            Some(DOMAIN_PACKAGE_STATUS_ASSOCIATING),
            "case {case}: expected the change to be held in flight"
        );

        let target = match row.target {
            Target::AlreadyInPlace => &in_place,
            Target::NotOnTheDomain => &elsewhere,
        };

        // While the change has not landed, the call is refused for it — with the status,
        // the modelled error and the sentence the service words that condition with.
        let refused = make(&emulator, row.call, &domain, target).await;
        assert_eq!(
            refused.status, 409,
            "case {case}: expected HTTP 409 while the change is in flight, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            error_code(&refused),
            "ConflictException",
            "case {case}: expected the modelled conflict refusal, got {:?}",
            refused.body
        );
        assert_eq!(
            refused.body["message"].as_str(),
            Some(concurrent.as_str()),
            "case {case}: expected the service's sentence for a concurrent operation, got {:?}",
            refused.body
        );

        // The clock is handed the change back and lands it with no call having asked for the
        // move: the wait is for that CONDITION, not for a stretch of time.
        move_due(&emulator, &domain, &in_place, SystemTime::now());
        poll_until(case, || async {
            stored_status(&emulator, &domain, &in_place).as_deref()
                == Some(DOMAIN_PACKAGE_STATUS_ACTIVE)
        })
        .await;
        let landed = listed_for_package(&emulator, &domain, &in_place, case)
            .await
            .unwrap_or_else(|| panic!("case {case}: the landed association is listed"));

        // And the IDENTICAL call is answered on its own terms now that nothing is in flight:
        // the single-package associate naming an association that already is what it asks for
        // refuses it as the conflict it is, and every other row is served, leaving the
        // association in the status this row states.
        let served = make(&emulator, row.call, &domain, target).await;
        if row.call == Call::AssociateOne && row.target == Target::AlreadyInPlace {
            assert_eq!(
                (served.status, error_code(&served)),
                (409, "ConflictException".to_string()),
                "case {case}: expected the single-package associate to refuse a request for the \
                 state already in place, got {} with {:?}",
                served.status,
                served.body
            );
            assert_eq!(
                served.body["message"].as_str(),
                package_already_in_desired_state().message.as_deref(),
                "case {case}: expected the sentence for a state already reached, got {:?}",
                served.body
            );
            assert_eq!(
                listed_for_package(&emulator, &domain, &in_place, case).await,
                Some(landed),
                "case {case}: the refused call left the association exactly as it was"
            );
            continue;
        }
        assert_eq!(
            served.status, 200,
            "case {case}: expected the identical call to be served once the change landed, \
             got {} with {:?}",
            served.status, served.body
        );
        assert_eq!(
            stored_status(&emulator, &domain, target).as_deref(),
            Some(row.settled),
            "case {case}: expected the association the served call left to be {:?}",
            row.settled
        );

        if row.target == Target::NotOnTheDomain {
            // The association that was in flight is where the clock left it: the retry made
            // the one that was missing and touched nothing else.
            assert_eq!(
                listed_for_package(&emulator, &domain, &in_place, case).await,
                Some(landed),
                "case {case}: the served call left the landed association exactly as it was"
            );
        } else if row.settled == DOMAIN_PACKAGE_STATUS_ACTIVE {
            // A call asking for the state the association already has writes NOTHING: the
            // record a later reader sees is the one the first call left, down to the instant
            // its status last moved.
            assert_eq!(
                listed_for_package(&emulator, &domain, &in_place, case).await,
                Some(landed),
                "case {case}: a call that asks for no change left the association as it was"
            );
        }
    }
}
