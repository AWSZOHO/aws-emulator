// SPDX-License-Identifier: CC0-1.0

//! How a refused control-plane call is ANNOUNCED on the wire, driven over the real wire path:
//! a `restJson1` HTTP request through the multi-service router into the mounted service, so
//! what is asserted is what a client sees rather than what a handler returned.
//!
//! ONE rule, for every refusal here:
//!
//! > a request this service will not serve is answered as the MODELLED error it is — the
//! > status that error shape's `@httpError` declares, the shape named in the
//! > `x-amzn-errortype` header a `restJson1` client resolves the exception from, and the
//! > sentence AWS words for that error class, whose fixed text is fixed and whose variable
//! > parts come from the request and from this service's own published sets.
//!
//! The two surfaces it is asserted on are the two halves of one bundle:
//!
//! * the single-package associate asked for the association a domain ALREADY holds asks for
//!   nothing this service will do, so it is answered `409 ConflictException` with the fixed
//!   sentence for a state already reached — which carries no part of the request, so a client
//!   that retries an association cannot read the 200 of a fresh association off a redundant
//!   one ([`super::package_association_idempotence`] pins what that refusal leaves behind;
//!   this suite pins how a client is TOLD about it);
//! * a maintenance listing narrowed by a status outside the published set is answered
//!   `400 ValidationException` whose clause advertises the value set of the operation's own
//!   modelled type and nothing wider, so a client reading the refusal for which filter values
//!   are legal is pointed at values this API really takes.
//!
//! The rows span what the rule generalises over: for the conflict, the KIND of content the
//! package holds (one row per `PackageType` value) and the TERMS the association carries; for
//! the clause, the FORM of the rejected value (an unknown word, a published value in another
//! case, a near miss with a separator of its own, the empty value) and whether the domain the
//! request names exists at all — the advertised set is the operation's modelled type either
//! way. Nothing here sleeps for a span: the one wait polls the condition the clock owes
//! through the harness' own waiter.
//!
//! The harness, the per-operation helpers and the sentence this service states a constraint
//! report with come from [`super::domain_lifecycle`], [`super::package_association_state`],
//! [`super::package_associations`] and [`super::constraint_refusal_messages`]; this suite
//! adds no second copy of any of them.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::ops::types::MAINTENANCE_STATUS_VALUES;
use service_common::validation_message::hashed_enum_order;

use super::constraint_refusal_messages::{clause, message, report, value_set};
use super::domain_lifecycle::{create_baseline, Answer, Emulator, PREFIX};
use super::package_association_state::{available_package, in_place};
use super::package_associations::{stored_status, KEY_ACCESS_ROLE_ARN, PACKAGE_TYPES};

/// The whole sentence this service refuses a single-package associate that asks for the
/// state the association already is in with.
///
/// Stated here as the text a client reads, independently of the constant the implementation
/// words it by: it is FIXED for this error class and carries no part of the request, so a
/// change to that constant moves no expectation with it.
const ALREADY_IN_DESIRED_STATE: &str = "Package is already in desired state";

/// The error shape a refusal ANNOUNCES in `x-amzn-errortype` — the header a `restJson1`
/// client resolves the modelled exception from, read without the namespace or the trailing
/// locator a sender may qualify it with.
fn announced(answer: &Answer, case: &str) -> String {
    let raw = answer
        .headers
        .get("x-amzn-errortype")
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected the refusal to be announced in x-amzn-errortype, got \
                 headers {:?} with {:?}",
                answer.headers, answer.body
            )
        })
        .clone();
    let shape = raw.split(':').next().unwrap_or(&raw);
    shape.split('#').next_back().unwrap_or(shape).to_owned()
}

/// `AssociatePackage`: link the ONE package `package_id` names to `domain`, on the terms
/// `terms` states.
async fn associate(emulator: &Emulator, domain: &str, package_id: &str, terms: Value) -> Answer {
    emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/associate/{package_id}/{domain}"),
            Some(terms),
        )
        .await
}

/// The terms a row states for the association it makes and then asks for again: a repeat has
/// to be a repeat of the WHOLE state, so the terms travel on both calls.
fn terms(row: usize) -> Value {
    if row.is_multiple_of(2) {
        json!({})
    } else {
        json!({
            "AssociationConfiguration": {
                "KeyStoreAccessOption": {
                    "KeyStoreAccessEnabled": true,
                    "KeyAccessRoleArn": KEY_ACCESS_ROLE_ARN,
                },
            },
        })
    }
}

/// RULE: the single-package associate asked again for the association a domain already holds
/// is answered as the modelled conflict — HTTP 409, `x-amzn-errortype: ConflictException` and
/// the fixed sentence for a state already reached, which names nothing of the request — and
/// it writes nothing.
#[tokio::test]
async fn a_repeat_of_an_association_in_place_is_announced_as_the_modelled_conflict() {
    let emulator = Emulator::new();

    // One row per `PackageType` value, the rows alternating in the terms the association
    // carries: what the rule generalises over is the kind of content and the terms, not
    // either alone. The type set is pinned against the model's own values by
    // `super::package_associations::every_package_type_is_covered`.
    for (row, package_type) in PACKAGE_TYPES.iter().enumerate() {
        let case = format!("AssociatePackage / {package_type} / terms {}", row % 2);
        let domain = format!("announced-conflict-{row}");
        create_baseline(&emulator, &domain).await;
        let package_id = available_package(
            &emulator,
            &format!("announced-package-{row}"),
            package_type,
        )
        .await;

        let made = associate(&emulator, &domain, &package_id, terms(row)).await;
        assert_eq!(
            made.status, 200,
            "case {case}: expected the first association to be accepted, got {} with {:?}",
            made.status, made.body
        );
        // The move from being made to being in place is owed by the CLOCK: the wait is for
        // that condition, never for a stretch of time.
        let settled = in_place(&emulator, &domain, &package_id, &case).await;

        // The identical call, now that the domain IS what it asks for.
        let again = associate(&emulator, &domain, &package_id, terms(row)).await;
        assert_eq!(
            again.status, 409,
            "case {case}: expected HTTP 409 for a request that asks for the state already in \
             place, got {} with {:?}",
            again.status,
            again.body
        );
        assert_eq!(
            announced(&again, &case),
            "ConflictException",
            "case {case}: expected the modelled conflict to be announced, got {:?}",
            again.headers
        );
        let stated = message(&again, &case);
        assert_eq!(
            stated, ALREADY_IN_DESIRED_STATE,
            "case {case}: expected the fixed sentence for a state already reached, got \
             {stated:?}"
        );
        // FIXED text: the sentence carries nothing of the request, so a client cannot be
        // served a sentence that varies with the package or the domain it named.
        for named in [package_id.as_str(), domain.as_str()] {
            assert!(
                !stated.contains(named),
                "case {case}: the sentence states no part of the request, got {stated:?} for \
                 {named:?}"
            );
        }
        // And the refusal is the whole of what happened: the record a later reader sees is
        // the one the first call left.
        assert_eq!(
            in_place(&emulator, &domain, &package_id, &case).await,
            settled,
            "case {case}: the refused call left the stored association exactly as it was"
        );
        assert_eq!(
            stored_status(&emulator, &domain, &package_id).as_deref(),
            settled["DomainPackageStatus"].as_str(),
            "case {case}: the refused call did not move the settled association"
        );
    }
}

/// RULE: a maintenance listing narrowed by a status outside the published set is answered as
/// the modelled validation refusal — HTTP 400, `x-amzn-errortype: ValidationException`, and a
/// clause echoing the rejected value at the wire member it travelled at and advertising the
/// value set of the operation's OWN modelled type, whatever the store holds for the domain
/// the request names.
#[tokio::test]
async fn a_listing_filter_outside_the_set_advertises_the_modelled_value_set() {
    let emulator = Emulator::new();

    /// A domain the account holds, so a row is refused for the filter it names rather than
    /// for the domain.
    const HELD_DOMAIN: &str = "announced-filter";
    /// A domain no account holds, inside `DomainName`'s own pattern: the value set a clause
    /// advertises is the modelled type's whether or not the request resolves to a record.
    const ABSENT_DOMAIN: &str = "announced-filter-absent";

    create_baseline(&emulator, HELD_DOMAIN).await;

    // The clause the refusal has to state, built from the sentence this service states every
    // enumerated value set with and the set the OPERATION models for this member
    // (`smithy_query(query="shape",shape="MaintenanceStatus")`, the generated constant), in
    // the order the front door walks its own table over those values.
    let advertised = value_set(&hashed_enum_order(MAINTENANCE_STATUS_VALUES));

    // (case, the value a request names) — each outside the set this service publishes, so
    // each is a malformed request rather than a filter. The forms differ: an unknown word, a
    // published value in another case, a near miss carrying a separator of its own, and the
    // empty value.
    for (case, named) in [
        ("a status no maintenance surface answers", "ABORTED"),
        ("a published status in mixed case", "Pending"),
        ("a near miss of a modelled status", "TIMED-OUT"),
        ("the empty value", ""),
    ] {
        for (where_case, domain) in [
            ("a domain the account holds", HELD_DOMAIN),
            ("a domain no account holds", ABSENT_DOMAIN),
        ] {
            let case = format!("{case} / {where_case}");
            let answer = emulator
                .call(
                    "GET",
                    &format!(
                        "{PREFIX}/opensearch/domain/{domain}/domainMaintenances?status={named}"
                    ),
                    None,
                )
                .await;
            assert_eq!(
                answer.status, 400,
                "case {case} (status={named:?}): expected HTTP 400, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                announced(&answer, &case),
                "ValidationException",
                "case {case} (status={named:?}): expected the modelled validation refusal to \
                 be announced, got {:?}",
                answer.headers
            );
            let stated = message(&answer, &case);
            assert_eq!(
                stated,
                report(&[clause(named, "status", &advertised)]),
                "case {case} (status={named:?}): expected the clause to echo the value at the \
                 wire member and to advertise the modelled set, got {stated:?}"
            );
        }
    }
}
