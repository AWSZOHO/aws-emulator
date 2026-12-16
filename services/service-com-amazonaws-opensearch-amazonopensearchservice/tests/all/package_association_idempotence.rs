// SPDX-License-Identifier: CC0-1.0

//! What this service answers an associate call that asks for the state a domain's
//! association already IS, driven over the real wire path: a `restJson1` request through
//! the multi-service router into the mounted service.
//!
//! TWO rules, one per call:
//!
//! > an `AssociatePackages` BATCH whose member the domain already holds — that package's
//! > content at the version the call would put there, under the prerequisites and the
//! > configuration the call states — asks for no change for that member: the batch is
//! > SERVED, writes nothing for it, and answers with the stored association in the status it
//! > already rests in, so the other packages the batch names are associated beside it.
//! >
//! > the SINGLE-package `AssociatePackage` naming that same association asks for nothing at
//! > all, and is refused with the modelled `ConflictException` (409) stating that the
//! > package is already in the state asked for, leaving the stored association exactly as it
//! > stands.
//! >
//! > Either call meets one further conflict, about the DOMAIN rather than about the
//! > association it names: while a change to that domain's associations has not landed,
//! > every associate and dissociate on it is refused with the modelled `ConflictException`
//! > (409) stating the concurrent operation, and that window outlasts the gap between the
//! > call that starts a change and the SAME client's next call.
//!
//! That is what lets a client reconcile a desired set of associations: it sends the whole
//! set through the batch, has the members already in place reported back as they are and the
//! missing ones made, and the only refusal it has to retry is the one that says another
//! change is still in progress.
//!
//! The rows span what the rule generalises over: the CALL made (both wire forms of
//! associate), the PACKAGE named (one per `PackageType` value, so the content's kind cannot
//! decide the answer), the TERMS the association carries (none, prerequisites, a key store
//! configuration), and the SHAPE of the batch (a repeat alone, a repeat beside a package
//! the domain does not hold at all, and that pair in either order). Nothing here sleeps for
//! a span: every wait polls the condition the clock owes through the suite's one waiter.
//!
//! The harness and the per-operation helpers come from [`super::domain_lifecycle`],
//! [`super::package_associations`] and [`super::package_association_state`] (whose
//! `available_package`, `in_place` and `listed_for_package` this suite calls rather than
//! growing a second copy of); the only thing it adds is the call that states a whole
//! batch's terms.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    concurrent_package_operation, package_already_in_desired_state,
    DOMAIN_PACKAGE_STATUS_ACTIVE, DOMAIN_PACKAGE_STATUS_ASSOCIATING,
};

use super::domain_lifecycle::{create_baseline, error_code, Answer, Emulator, PREFIX};
use super::package_association_state::{available_package, in_place, listed_for_package};
use super::package_associations::{member, stored_status, KEY_ACCESS_ROLE_ARN, PACKAGE_TYPES};

/// The two operations that link a package to a domain. Both go through the store's one
/// association decision, so the rule is asserted through each of them.
const WAYS: [&str; 2] = ["AssociatePackage", "AssociatePackages"];

/// Link the packages `entries` names to `domain` through the operation `way` names, each
/// on the terms its entry states.
///
/// `AssociatePackage` links the ONE package it names, so a row that names several is made
/// through the batch call alone; every row here that uses it names one.
async fn associate(emulator: &Emulator, way: &str, domain: &str, entries: &[Value]) -> Answer {
    match way {
        "AssociatePackage" => {
            let mut terms = entries
                .first()
                .expect("a row makes at least one association")
                .clone();
            let package_id = terms
                .as_object_mut()
                .and_then(|entry| entry.remove("PackageID"))
                .and_then(|named| named.as_str().map(str::to_owned))
                .expect("every entry names its package");
            emulator
                .call(
                    "POST",
                    &format!("{PREFIX}/packages/associate/{package_id}/{domain}"),
                    Some(terms),
                )
                .await
        }
        _ => {
            emulator
                .call(
                    "POST",
                    &format!("{PREFIX}/packages/associateMultiple"),
                    Some(json!({ "DomainName": domain, "PackageList": entries })),
                )
                .await
        }
    }
}

/// The `DomainPackageDetails` an accepted call answered with, in request order, whichever
/// of the two operations answered it.
fn reported(answer: &Answer, way: &str, case: &str) -> Vec<Value> {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200 from {way}, got {} with {:?}",
        answer.status, answer.body
    );
    match way {
        "AssociatePackage" => vec![answer.body["DomainPackageDetails"].clone()],
        _ => answer.body["DomainPackageDetailsList"]
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: expected a DomainPackageDetailsList from {way}, got {:?}",
                    answer.body
                )
            })
            .clone(),
    }
}

/// The terms a row states for the association it repeats — everything an association
/// records beside the version of the content, so the repeat is a repeat of the WHOLE state
/// rather than of the package id alone.
fn terms(row: usize, prerequisite: &str) -> Value {
    match row % 3 {
        0 => json!({}),
        1 => json!({ "PrerequisitePackageIDList": [prerequisite] }),
        _ => json!({
            "AssociationConfiguration": {
                "KeyStoreAccessOption": {
                    "KeyStoreAccessEnabled": true,
                    "KeyAccessRoleArn": KEY_ACCESS_ROLE_ARN,
                },
            },
        }),
    }
}

/// RULE: the single-package call asking for the association the domain already holds is
/// REFUSED as the conflict it is, while the batch naming that same association is served,
/// changes nothing, and reports it as it stands — and the packages the batch names that are
/// NOT on the domain are associated beside it.
#[tokio::test]
async fn an_associate_that_asks_for_the_state_already_in_place_changes_nothing() {
    let emulator = Emulator::new();

    // One row per `PackageType` value times each operation that makes an association, each
    // stating different terms: what the rule generalises over is the kind of content, the
    // call and the terms the association carries, not any one of them alone. The type set
    // is pinned against the model's own values by
    // `super::package_associations::every_package_type_is_covered`.
    for (row, package_type) in PACKAGE_TYPES.iter().enumerate() {
        for (position, way) in WAYS.iter().enumerate() {
            let case = format!("{way} / {package_type} / terms {}", row % 3);
            let domain = format!("repeat-{row}-{position}");
            create_baseline(&emulator, &domain).await;

            // A package the domain can hold as a prerequisite of the one the row repeats,
            // associated first so terms that name one can be satisfied. Only the rows whose
            // terms name a prerequisite need it.
            let prerequisite = if row % 3 == 1 {
                let prerequisite = available_package(
                    &emulator,
                    &format!("repeat-prerequisite-{row}-{position}"),
                    PACKAGE_TYPES[0],
                )
                .await;
                let seeded = associate(
                    &emulator,
                    way,
                    &domain,
                    &[json!({ "PackageID": prerequisite })],
                )
                .await;
                reported(&seeded, way, &case);
                in_place(&emulator, &domain, &prerequisite, &case).await;
                prerequisite
            } else {
                String::new()
            };
            let held = available_package(
                &emulator,
                &format!("repeat-package-{row}-{position}"),
                package_type,
            )
            .await;

            let mut entry = terms(row, &prerequisite);
            entry["PackageID"] = json!(held);
            let first = associate(&emulator, way, &domain, &[entry.clone()]).await;
            let made = reported(&first, way, &case);
            assert_eq!(
                member(&made[0], "DomainPackageStatus", &case),
                DOMAIN_PACKAGE_STATUS_ASSOCIATING,
                "case {case}: the first call puts the content in place, got {made:?}"
            );
            in_place(&emulator, &domain, &held, &case).await;
            let settled = listed_for(&emulator, &domain, &held, &case).await;

            // The identical call, now that the domain IS what it asks for: the batch
            // reports the association in the status it already reached, and the
            // single-package call is refused as a conflict with that state.
            let again = associate(&emulator, way, &domain, &[entry.clone()]).await;
            if *way == "AssociatePackage" {
                assert_eq!(
                    again.status, 409,
                    "case {case}: expected HTTP 409 from the single-package repeat, got {} \
                     with {:?}",
                    again.status, again.body
                );
                assert_eq!(
                    error_code(&again),
                    "ConflictException",
                    "case {case}: expected the modelled conflict refusal, got {:?}",
                    again.body
                );
                assert_eq!(
                    again.body["message"].as_str(),
                    package_already_in_desired_state().message.as_deref(),
                    "case {case}: expected the service's sentence for a package already in \
                     the state asked for, got {:?}",
                    again.body
                );
            } else {
                let repeat = reported(&again, way, &case);
                assert_eq!(
                    member(&repeat[0], "DomainPackageStatus", &case),
                    DOMAIN_PACKAGE_STATUS_ACTIVE,
                    "case {case}: a repeat reports the association as it stands, got {repeat:?}"
                );
                assert_eq!(
                    member(&repeat[0], "PackageVersion", &case),
                    member(&settled, "PackageVersion", &case),
                    "case {case}: a repeat reports the version in place, got {repeat:?}"
                );
            }
            // NOTHING was written: the record a later reader sees is the one the first call
            // left, down to the instant its status last moved.
            let after = listed_for(&emulator, &domain, &held, &case).await;
            assert_eq!(
                after, settled,
                "case {case}: a repeat left the stored association exactly as it was"
            );
            assert_eq!(
                stored_status(&emulator, &domain, &held).as_deref(),
                Some(DOMAIN_PACKAGE_STATUS_ACTIVE),
                "case {case}: a repeat did not move the settled association"
            );

            // And the same call naming a package the domain does NOT hold beside the one it
            // does associates that package: the repeat is not a refusal of the batch. Both
            // orders are made, because the entry that starts a change arms the in-flight
            // gate the other entry would meet if the batch were decided entry by entry
            // instead of as a whole.
            if *way == "AssociatePackages" {
                let fresh = available_package(
                    &emulator,
                    &format!("repeat-fresh-{row}-{position}"),
                    PACKAGE_TYPES[1],
                )
                .await;
                let mut added = terms(row, &prerequisite);
                added["PackageID"] = json!(fresh);
                // The order is a dimension of the BATCH rather than of the package's
                // content, so one row walks both and the rest make the plainer one: the
                // decision the second order pins is the same whatever type the packages are.
                let orders: Vec<(&str, Vec<Value>)> = if row == 0 {
                    vec![
                        ("the repeat first", vec![entry.clone(), added.clone()]),
                        ("the repeat last", vec![added.clone(), entry.clone()]),
                    ]
                } else {
                    vec![("the repeat first", vec![entry.clone(), added.clone()])]
                };
                for (order, entries) in orders {
                    let case = format!("{case} / {order}");
                    // The second order needs its own package the domain does not hold: the
                    // first one put `fresh` on it. The change the first order started is
                    // waited out — the condition, not a span — so the batch below is not
                    // the one the in-flight gate refuses.
                    let entries = if order == "the repeat last" {
                        in_place(&emulator, &domain, &fresh, &case).await;
                        let later = available_package(
                            &emulator,
                            &format!("repeat-later-{row}-{position}"),
                            PACKAGE_TYPES[2],
                        )
                        .await;
                        let mut added = terms(row, &prerequisite);
                        added["PackageID"] = json!(later);
                        vec![added, entry.clone()]
                    } else {
                        entries
                    };
                    let making = entries
                        .iter()
                        .position(|named| named["PackageID"] != entry["PackageID"])
                        .unwrap_or_else(|| panic!("case {case}: a batch names a second package"));
                    let repeating = 1 - making;
                    let made_package = entries[making]["PackageID"]
                        .as_str()
                        .unwrap_or_else(|| panic!("case {case}: every entry names its package"))
                        .to_string();

                    let batch = associate(&emulator, way, &domain, &entries).await;
                    let both = reported(&batch, way, &case);
                    assert_eq!(
                        both.len(),
                        2,
                        "case {case}: the batch reports a row per package it named, got {both:?}"
                    );
                    assert_eq!(
                        member(&both[repeating], "DomainPackageStatus", &case),
                        DOMAIN_PACKAGE_STATUS_ACTIVE,
                        "case {case}: the member already in place is reported as it stands, \
                         got {both:?}"
                    );
                    assert_eq!(
                        member(&both[making], "DomainPackageStatus", &case),
                        DOMAIN_PACKAGE_STATUS_ASSOCIATING,
                        "case {case}: the member the domain did not hold is being put in \
                         place, got {both:?}"
                    );
                    assert_eq!(
                        stored_status(&emulator, &domain, &made_package).as_deref(),
                        Some(DOMAIN_PACKAGE_STATUS_ASSOCIATING),
                        "case {case}: the association the batch made is the one persisted"
                    );
                    assert_eq!(
                        stored_status(&emulator, &domain, &held).as_deref(),
                        Some(DOMAIN_PACKAGE_STATUS_ACTIVE),
                        "case {case}: the batch left the settled association alone"
                    );
                }
            }
        }
    }
}

/// The row the domain's listing reports for one association, which must be there.
async fn listed_for(emulator: &Emulator, domain: &str, package_id: &str, case: &str) -> Value {
    listed_for_package(emulator, domain, package_id, case)
        .await
        .unwrap_or_else(|| panic!("case {case}: the domain lists the association"))
}

/// RULE (the conflict half): the ONE refusal an associate meets is the change in flight on
/// the DOMAIN, and that window outlasts the gap between the call that starts a change and
/// the same client's next call — so a client that issues its next call straight away is
/// told to come back rather than overtaking the change.
#[tokio::test]
async fn a_change_in_flight_refuses_the_same_client_s_next_call_with_the_concurrent_sentence() {
    let emulator = Emulator::new();
    let expected = concurrent_package_operation().message.unwrap_or_default();

    for (position, way) in WAYS.iter().enumerate() {
        let case = format!("{way} / the client's next call");
        let domain = format!("next-call-{position}");
        create_baseline(&emulator, &domain).await;
        let held = available_package(
            &emulator,
            &format!("next-call-package-{position}"),
            PACKAGE_TYPES[0],
        )
        .await;
        let other = available_package(
            &emulator,
            &format!("next-call-other-{position}"),
            PACKAGE_TYPES[1],
        )
        .await;

        let started = associate(&emulator, way, &domain, &[json!({ "PackageID": held })]).await;
        reported(&started, way, &case);

        // Issued with NO wait at all, the way a client's next call arrives: the change the
        // call above started has not landed, so this one is refused for it — whichever
        // package it names.
        for (named, package_id) in [
            ("the package whose change is in flight", &held),
            ("another package of the account", &other),
        ] {
            let case = format!("{case} / {named}");
            let refused =
                associate(&emulator, way, &domain, &[json!({ "PackageID": package_id })]).await;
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
                Some(expected.as_str()),
                "case {case}: expected the service's sentence for a concurrent operation, \
                 got {:?}",
                refused.body
            );
            assert_eq!(
                stored_status(&emulator, &domain, &other),
                None,
                "case {case}: the refused call associated nothing"
            );
        }

        // Once the change has landed, the identical call for the package already in place
        // is answered on its own terms — the batch serves it, the single-package call
        // refuses it as a conflict with the state it asks for — and the one for the other
        // package makes its association: the refusal above was the change in flight, not
        // either request.
        in_place(&emulator, &domain, &held, &case).await;
        let repeat = associate(&emulator, way, &domain, &[json!({ "PackageID": held })]).await;
        if *way == "AssociatePackage" {
            assert_eq!(
                (repeat.status, error_code(&repeat).as_str()),
                (409, "ConflictException"),
                "case {case}: expected the single-package repeat to be refused as a conflict, \
                 got {} with {:?}",
                repeat.status,
                repeat.body
            );
            assert_eq!(
                repeat.body["message"].as_str(),
                package_already_in_desired_state().message.as_deref(),
                "case {case}: expected the sentence for a package already in the state asked \
                 for, got {:?}",
                repeat.body
            );
        } else {
            let settled = reported(&repeat, way, &case);
            assert_eq!(
                member(&settled[0], "DomainPackageStatus", &case),
                DOMAIN_PACKAGE_STATUS_ACTIVE,
                "case {case}: the repeat of a settled association is served, got {settled:?}"
            );
        }
        let accepted = associate(&emulator, way, &domain, &[json!({ "PackageID": other })]).await;
        let made = reported(&accepted, way, &case);
        assert_eq!(
            member(&made[0], "DomainPackageStatus", &case),
            DOMAIN_PACKAGE_STATUS_ASSOCIATING,
            "case {case}: the other package is put in place once nothing is in flight, \
             got {made:?}"
        );
    }
}
