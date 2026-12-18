// SPDX-License-Identifier: CC0-1.0

//! The ONE gate every call that models no `ResourceNotFoundException` puts an
//! `ApplicationId` through before it acts under the application that id names.
//!
//! RULE under test: an `ApplicationId` naming no application registered in the Region the
//! request was signed for is refused by ONE decision, worded ONE way, whichever such call
//! carried it — `DeregisterApplication`, `GetComponent` and `GetDatabase` alike — and the
//! same decision ADMITS an id that does name a registration, so each of those calls goes
//! on to do its own work. The decision and the wording belong to the Region's partition
//! (`service_com_amazonaws_ssmsap_ssmsap::state::RegionState::registered_application`,
//! beside the 404-family `listed_applications`); each handler only lifts what comes back
//! into the error variant its own model declares.
//!
//! The table spans what the rule generalises over: the operation (one row for each call
//! that used to decide this for itself), how much of a path under the application the
//! request carries beside the id (nothing, a `ComponentId`, a `ComponentId` and a
//! `DatabaseId`), and the form of the `ApplicationId` itself — shortest, longest, digits
//! only, every character class the modelled pattern admits, and the registered id in
//! another case.
//!
//! Every call goes through the real router (the harness
//! `tests/all/application_lifecycle.rs` owns), so the restJson1 routing, the boundary
//! constraint walk, the handler and the error serialization all run exactly as they do in
//! the emulator binary. Nothing reaches into `crate::state`.

use serde_json::{json, Value};

use crate::application_lifecycle::{
    hana_component_id, settle, valid_registration, Emulator, Reply, VALID_REGISTRATION_SID,
};
use crate::validation_message_rendering::{message, VALIDATION_EXCEPTION};

/// The account the refusal names, from the core's single source of truth.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The application this suite registers, so every call has a registration to be admitted
/// against.
const REGISTERED_ID: &str = "GATE-TEST";

/// The `DatabaseName` the shared registration builder declares a credential for, which is
/// the `DatabaseId` of the database that registration holds.
const REGISTERED_DATABASE_ID: &str = "HDB";

/// What a call that models no `ResourceNotFoundException` states for an `ApplicationId`
/// this account and Region hold no registration for: the account the lookup ran in and the
/// reference the request carried.
fn refusal_message(reference: &str) -> String {
    format!("No registered application found for account: {ACCOUNT}, and application: {reference}")
}

/// One call that puts an `ApplicationId` through the gate: how an assertion names it, the
/// restJson1 path the model binds it to, and how a request naming `reference` as its
/// application is built — carrying whatever else that operation needs to reach its own
/// work, so the refusal under test is the id's and not a missing member's.
struct Gate {
    label: &'static str,
    path: &'static str,
    body: fn(&str) -> Value,
}

/// The rows: every operation that answers the unregistered-application condition with the
/// 400 `ValidationException` it models and reads the id under the Region's own partition.
/// `GetApplication` reaches the same refusal through the partition's reference resolver
/// and is pinned by `tests/all/application_reference_refusals.rs`.
const GATES: &[Gate] = &[
    Gate {
        label: "DeregisterApplication",
        path: "/deregister-application",
        body: |reference| json!({ "ApplicationId": reference }),
    },
    Gate {
        // `ComponentId` is modelled `^[\w\d-]+$`; the application is what fails to resolve
        // here, before any component is looked for.
        label: "GetComponent",
        path: "/get-component",
        body: |reference| {
            json!({
                "ApplicationId": reference,
                "ComponentId": "GATE-HANA",
            })
        },
    },
    Gate {
        // A complete path of ids down to a database, so the request names a database and
        // the application is still what fails to resolve.
        label: "GetDatabase",
        path: "/get-database",
        body: |reference| {
            json!({
                "ApplicationId": reference,
                "ComponentId": "GATE-HANA",
                "DatabaseId": "SYSTEMDB",
            })
        },
    },
];

/// `ApplicationId` values inside the modelled class (`@length(1, 60)`,
/// `@pattern ^[\w\d\.-]+$`, from `smithy_query(query="operation",
/// operation="GetDatabase")`) that name no registered application.
fn unregistered_ids() -> Vec<String> {
    vec![
        "NO-SUCH".to_string(),
        // The minimum modelled length.
        "a".to_string(),
        // Word characters, digits, a dot, a hyphen and an underscore.
        "gate.1-2_3".to_string(),
        // Digits only.
        "0".to_string(),
        // The maximum modelled length.
        "G".repeat(60),
        // The registered id in another case: the lookup is exact, and the refusal echoes
        // what the CALLER sent rather than what is stored.
        REGISTERED_ID.to_lowercase(),
    ]
}

/// Register the application every admitted row names, and wait out the status change the
/// clock owes it. The emulator never sleeps; this is the test waiting for the clock, which
/// is the only thing that can make the pending change due.
async fn register_gate_application(emulator: &Emulator) {
    let reply = emulator
        .send(
            "/register-application",
            valid_registration(REGISTERED_ID, "HANA"),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {REGISTERED_ID:?}: expected 200 from RegisterApplication, got {reply:?}"
    );
    settle().await;
}

/// RULE: one decision, one wording — every call that reads an `ApplicationId` under the
/// Region's partition refuses one that names no registration at the same status, in the
/// same error shape and in the same sentence, and nothing of the call's own work runs.
#[tokio::test]
async fn every_call_refuses_an_unregistered_application_id_in_one_wording() {
    let emulator = Emulator::new();
    register_gate_application(&emulator).await;

    for gate in GATES {
        for reference in unregistered_ids() {
            let case = format!("{} / {reference:?}", gate.label);
            let reply: Reply = emulator.send(gate.path, (gate.body)(&reference)).await;

            assert_eq!(
                reply.status, 400,
                "case {case}: expected 400, got {reply:?}"
            );
            assert_eq!(
                reply.code(),
                VALIDATION_EXCEPTION,
                "case {case}: expected {VALIDATION_EXCEPTION}, got {reply:?}"
            );
            let actual = message(&reply);
            let expected = refusal_message(&reference);
            assert_eq!(
                actual, expected,
                "case {case}: expected {expected:?}, got {actual:?}"
            );
            assert!(
                reply.member("Component").is_none() && reply.member("Database").is_none(),
                "case {case}: a refused reference reports nothing, got {reply:?}"
            );
        }
    }

    // The registered application is untouched by every refusal above: it is still
    // readable, so none of the refused calls reached the work behind the gate.
    let fetched = emulator
        .send("/get-application", json!({ "ApplicationId": REGISTERED_ID }))
        .await;
    assert_eq!(
        fetched.status, 200,
        "case {REGISTERED_ID:?}: the registered application is still readable, got {fetched:?}"
    );
}

/// RULE, the other side: the SAME decision admits an id that does name a registration of
/// this Region, so each call goes on to its own work — the component read, the database
/// read and the deregistration are all answered for the registered id.
#[tokio::test]
async fn the_same_decision_admits_a_registered_application_id() {
    let emulator = Emulator::new();
    register_gate_application(&emulator).await;

    let component_id = hana_component_id(VALID_REGISTRATION_SID);
    let component = emulator
        .send(
            "/get-component",
            json!({ "ApplicationId": REGISTERED_ID, "ComponentId": component_id }),
        )
        .await;
    assert_eq!(
        component.status, 200,
        "case GetComponent: expected 200 for the registered application, got {component:?}"
    );
    assert!(
        component.member("Component").is_some(),
        "case GetComponent: expected a component, got {component:?}"
    );

    let database = emulator
        .send(
            "/get-database",
            json!({
                "ApplicationId": REGISTERED_ID,
                "ComponentId": component_id,
                "DatabaseId": REGISTERED_DATABASE_ID,
            }),
        )
        .await;
    assert_eq!(
        database.status, 200,
        "case GetDatabase: expected 200 for the registered application, got {database:?}"
    );
    assert!(
        database.member("Database").is_some(),
        "case GetDatabase: expected a database, got {database:?}"
    );

    // Last, because it ends the registration the two reads above needed.
    let deregistered = emulator
        .send(
            "/deregister-application",
            json!({ "ApplicationId": REGISTERED_ID }),
        )
        .await;
    assert_eq!(
        deregistered.status, 200,
        "case DeregisterApplication: expected 200 for the registered application, got \
         {deregistered:?}"
    );

    // And the gate now refuses the id every one of those calls was admitted for, in the
    // one wording: the registration it named has ended.
    let again = emulator
        .send(
            "/get-component",
            json!({ "ApplicationId": REGISTERED_ID, "ComponentId": component_id }),
        )
        .await;
    assert_eq!(
        again.status, 400,
        "case GetComponent after deregistration: expected 400, got {again:?}"
    );
    let actual = message(&again);
    let expected = refusal_message(REGISTERED_ID);
    assert_eq!(
        actual, expected,
        "case GetComponent after deregistration: expected {expected:?}, got {actual:?}"
    );
}
