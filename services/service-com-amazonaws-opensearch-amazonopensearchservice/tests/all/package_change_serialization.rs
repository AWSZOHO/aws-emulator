// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a client gets when it makes a second change to one domain's package
//! associations while a first one has not landed, driven over the real wire path: a `restJson1`
//! request through the multi-service router into the mounted service.
//!
//! ONE rule:
//!
//! > this service applies ONE change to a domain's package associations at a time, and that
//! > condition is about the DOMAIN: while a change it accepted has not landed, every associate
//! > and every dissociate on that domain is refused with the modelled `ConflictException` (409)
//! > stating the concurrent operation — whichever package the call names, and whatever state
//! > that package's own association is in — and the refused call changes nothing. That is the
//! > ONLY conflict such a call meets: once nothing is in flight the set the
//! > domain holds decides the call, and a request asking for the state an association already
//! > has asks for no change — which either associate serves and reports as it stands, without
//! > changing it.
//!
//! That ordering is what a client racing two calls depends on: it is told its call lost to a
//! change in progress, which it retries, rather than being told the package is already as it
//! asked, which it would read as nothing to do.
//!
//! The rows span what the rule generalises over: the CALL made (both wire forms of associate
//! and both of dissociate), the PACKAGE it names (the one whose change is in flight and
//! another package of the account, which the domain does not hold at all), and the KIND of
//! change in flight (one being put in place and one being removed). The change in flight is
//! held out of reach of the clock through the store the handler writes, reached the way a
//! handler reaches it, so the cases are about the decision rather than about how fast the host
//! runs — and nothing here sleeps: the one wait polls the condition the clock owes.
//!
//! The harness and the per-operation helpers come from [`super::domain_lifecycle`],
//! [`super::package_associations`], [`super::package_dissociation`] and
//! [`super::single_package_association`]; this suite adds no second copy of any of them.

use std::time::{Duration, SystemTime};

use serde_json::json;
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    concurrent_package_operation, DOMAIN_PACKAGE_STATUS_ACTIVE, DOMAIN_PACKAGE_STATUS_ASSOCIATING,
    DOMAIN_PACKAGE_STATUS_DISSOCIATING, PACKAGE_STATUS_AVAILABLE,
};

use super::domain_lifecycle::{create_baseline, error_code, poll_until, Answer, Emulator, PREFIX};
use super::package_associations::{create_package, stored_status, PACKAGE_TYPES};
use super::package_dissociation::{dissociate_many, dissociate_one};

/// How far out of the clock's reach a change in flight is held: the cases take a handful of
/// calls while it is held and never wait for it, so the span only has to be past them.
const HELD_FOR: Duration = Duration::from_secs(600);

/// Which of the four calls that change a domain's package associations a row makes.
///
/// Also what [`super::package_conflict_is_retryable`] walks, so the two suites drive the
/// same four calls rather than holding two copies of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Call {
    /// `AssociatePackages`: `POST /2021-01-01/packages/associateMultiple`.
    AssociateMany,
    /// `AssociatePackage`: `POST /2021-01-01/packages/associate/{PackageID}/{DomainName}`.
    AssociateOne,
    /// `DissociatePackages`: `POST /2021-01-01/packages/dissociateMultiple`.
    DissociateMany,
    /// `DissociatePackage`: `POST /2021-01-01/packages/dissociate/{PackageID}/{DomainName}`.
    DissociateOne,
}

/// The calls, in the order the rows walk them.
pub(crate) const CALLS: [Call; 4] = [
    Call::AssociateMany,
    Call::AssociateOne,
    Call::DissociateMany,
    Call::DissociateOne,
];

/// Make `call` for `package_id` on `domain`.
pub(crate) async fn make(
    emulator: &Emulator,
    call: Call,
    domain: &str,
    package_id: &str,
) -> Answer {
    match call {
        Call::AssociateMany => {
            emulator
                .call(
                    "POST",
                    &format!("{PREFIX}/packages/associateMultiple"),
                    Some(json!({
                        "DomainName": domain,
                        "PackageList": [{ "PackageID": package_id }],
                    })),
                )
                .await
        }
        Call::AssociateOne => {
            emulator
                .call(
                    "POST",
                    &format!("{PREFIX}/packages/associate/{package_id}/{domain}"),
                    Some(json!({})),
                )
                .await
        }
        Call::DissociateMany => {
            dissociate_many(
                emulator,
                json!({ "DomainName": domain, "PackageList": [package_id] }),
            )
            .await
        }
        Call::DissociateOne => dissociate_one(emulator, domain, package_id).await,
    }
}

/// The kind of change a row holds in flight on the domain.
#[derive(Debug, Clone, Copy)]
enum Held {
    /// An association being put in place, which is what an accepted associate leaves.
    BeingPutInPlace,
    /// An association being removed, which is what an accepted dissociate leaves.
    BeingRemoved,
}

impl Held {
    /// The status the association the row holds in flight rests in.
    fn status(self) -> &'static str {
        match self {
            Self::BeingPutInPlace => DOMAIN_PACKAGE_STATUS_ASSOCIATING,
            Self::BeingRemoved => DOMAIN_PACKAGE_STATUS_DISSOCIATING,
        }
    }
}

/// The `PackageStatus` the store holds for `package_id`, read the way a handler reads it so a
/// status the clock already owed is materialised by the read.
fn stored_package_status(emulator: &Emulator, package_id: &str) -> Option<String> {
    let store = emulator.store();
    let mut guard = store.lock();
    guard.settle_packages(SystemTime::now());
    guard
        .packages
        .get(package_id)
        .map(|package| package.status.clone())
}

/// Two packages of the account whose content is in place, so an association of either is
/// accepted.
///
/// The wait polls the CONDITION the clock owes the copy rather than a stretch of time.
async fn available_pair(emulator: &Emulator) -> Vec<String> {
    let mut ids = Vec::new();
    for (index, package_type) in PACKAGE_TYPES.iter().take(2).enumerate() {
        let id = create_package(emulator, &format!("race-package-{index}"), package_type).await;
        poll_until(&format!("the content of package {index}"), || async {
            stored_package_status(emulator, &id).as_deref() == Some(PACKAGE_STATUS_AVAILABLE)
        })
        .await;
        ids.push(id);
    }
    ids
}

/// Hold the change in flight on `package_id`'s association with `domain` out of the clock's
/// reach.
///
/// Every due instant the accepted call wrote — the status move it owes, and the removal a
/// dissociate owes — is moved [`HELD_FOR`] out, through the store the handler writes and
/// reached the way a handler reaches it, so what the cases assert is the DECISION a call made
/// while a change is in flight takes rather than how fast the host runs.
///
/// [`super::package_conflict_is_retryable`] holds a change the same way before letting the
/// clock have it back, rather than holding a second copy of this.
pub(crate) fn hold_change(emulator: &Emulator, domain: &str, package_id: &str) {
    move_due(emulator, domain, package_id, SystemTime::now() + HELD_FOR);
}

/// Move every due instant the association between `domain` and `package_id` carries to
/// `due`, through the store the handler writes and reached the way a handler reaches it.
pub(crate) fn move_due(emulator: &Emulator, domain: &str, package_id: &str, due: SystemTime) {
    let store = emulator.store();
    let mut guard = store.lock();
    let domain = guard
        .domains
        .get_mut(domain)
        .unwrap_or_else(|| panic!("case hold_change({domain:?}): the domain must exist"));
    let association = domain
        .package_associations
        .get_mut(package_id)
        .unwrap_or_else(|| {
            panic!("case hold_change({package_id:?}): the association must have been made")
        });
    if let Some(owed) = association.owed.as_mut() {
        owed.due = due;
    }
    if association.removal_due.is_some() {
        association.removal_due = Some(due);
    }
}

/// Put `domain` into the state `held` names, with its first package's change in flight and
/// held there.
async fn given_change_in_flight(emulator: &Emulator, held: Held, domain: &str, ids: &[String]) {
    create_baseline(emulator, domain).await;
    let associated = make(emulator, Call::AssociateMany, domain, &ids[0]).await;
    assert_eq!(
        associated.status, 200,
        "case {held:?}: expected the association to be accepted, got {} with {:?}",
        associated.status, associated.body
    );
    if matches!(held, Held::BeingRemoved) {
        // A removal is asked for of an association that has LANDED, so the wait is for the
        // condition the clock owes the association, not for a stretch of time.
        poll_until(&format!("{held:?}: the association landing"), || async {
            stored_status(emulator, domain, &ids[0]).as_deref() == Some(DOMAIN_PACKAGE_STATUS_ACTIVE)
        })
        .await;
        let removing = make(emulator, Call::DissociateOne, domain, &ids[0]).await;
        assert_eq!(
            removing.status, 200,
            "case {held:?}: expected the removal to be accepted, got {} with {:?}",
            removing.status, removing.body
        );
    }
    hold_change(emulator, domain, &ids[0]);
    assert_eq!(
        stored_status(emulator, domain, &ids[0]).as_deref(),
        Some(held.status()),
        "case {held:?}: expected the change to be held in flight"
    );
}

/// RULE: while a change to a domain's package associations has not landed, every associate and
/// dissociate on that domain is refused for the change in progress — whichever package it
/// names — and changes nothing.
#[tokio::test]
async fn a_change_in_flight_refuses_every_package_call_on_the_domain_alike() {
    let emulator = Emulator::new();
    let ids = available_pair(&emulator).await;
    let expected = concurrent_package_operation().message;

    for (held, domain) in [
        (Held::BeingPutInPlace, "pkg-race-associating"),
        (Held::BeingRemoved, "pkg-race-dissociating"),
    ] {
        given_change_in_flight(&emulator, held, domain, &ids).await;

        for call in CALLS {
            for (target, package_id) in [
                ("the package whose change is in flight", &ids[0]),
                ("another package of the account", &ids[1]),
            ] {
                let case = format!("{held:?} / {call:?} / {target}");
                let refused = make(&emulator, call, domain, package_id).await;
                assert_eq!(
                    refused.status, 409,
                    "case {case}: expected HTTP 409, got {} with {:?}",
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
                    expected.as_deref(),
                    "case {case}: expected the service's sentence for a concurrent operation, \
                     got {:?}",
                    refused.body
                );
                // Nothing the refused call named changed: the change in flight is where it
                // was, and the other package is still not on the domain at all.
                assert_eq!(
                    stored_status(&emulator, domain, &ids[0]).as_deref(),
                    Some(held.status()),
                    "case {case}: the refused call left the change in flight alone"
                );
                assert_eq!(
                    stored_status(&emulator, domain, &ids[1]),
                    None,
                    "case {case}: the refused call associated nothing"
                );
            }
        }
    }
}

/// RULE (the other half): once nothing is in flight, the set the domain holds decides the
/// call — so a request asking for the state an association already has is served and changes
/// nothing, through either associate, and a request that asks for a change the domain can
/// make is served and makes it.
#[tokio::test]
async fn once_nothing_is_in_flight_a_repeat_changes_nothing() {
    let emulator = Emulator::new();
    let ids = available_pair(&emulator).await;
    let domain = "pkg-race-settled";
    create_baseline(&emulator, domain).await;

    let associated = make(&emulator, Call::AssociateMany, domain, &ids[0]).await;
    assert_eq!(
        associated.status, 200,
        "case the first association: expected 200, got {} with {:?}",
        associated.status, associated.body
    );
    poll_until("the association landing", || async {
        stored_status(&emulator, domain, &ids[0]).as_deref() == Some(DOMAIN_PACKAGE_STATUS_ACTIVE)
    })
    .await;

    for call in [Call::AssociateMany, Call::AssociateOne] {
        let case = format!("{call:?} of an association that already is what it asks for");
        let repeated = make(&emulator, call, domain, &ids[0]).await;
        // Neither call writes anything: the batch reports the association as it stands and
        // the single-package call refuses the request as the conflict it is. The conflict a
        // client has to RETRY is the change in flight above, not either of these.
        let expected = if call == Call::AssociateOne { 409 } else { 200 };
        assert_eq!(
            repeated.status, expected,
            "case {case}: expected {expected}, got {} with {:?}",
            repeated.status, repeated.body
        );
        assert_eq!(
            stored_status(&emulator, domain, &ids[0]).as_deref(),
            Some(DOMAIN_PACKAGE_STATUS_ACTIVE),
            "case {case}: the repeat left the settled association alone"
        );
    }

    // And a call that asks for a change the domain CAN make is served, which is what makes the
    // repeats above leave the association alone rather than the domain being closed for
    // business.
    let accepted = make(&emulator, Call::AssociateOne, domain, &ids[1]).await;
    assert_eq!(
        accepted.status, 200,
        "case \"another package while nothing is in flight\": expected 200, got {} with {:?}",
        accepted.status, accepted.body
    );
    assert_eq!(
        stored_status(&emulator, domain, &ids[1]).as_deref(),
        Some(DOMAIN_PACKAGE_STATUS_ASSOCIATING),
        "case \"another package while nothing is in flight\": the package is being put in place"
    );
}
