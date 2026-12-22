// SPDX-License-Identifier: CC0-1.0

//! The store-maintenance pass a request of this service runs, driven over the wire.
//!
//! RULE under test: ANY request this service answers runs the store's single maintenance
//! pass before it answers — the pass materialises every change the clock already owed at
//! that instant, in every Region — so the store a request leaves behind is the same one
//! any other operation arriving at that instant would have left. Whether the operation
//! resolves a record of the account, of the Region it is signed for, or of neither does
//! not narrow that: the pass is owed by the request, not by what the request reports.
//!
//! Every call goes through `MultiServiceRouter::dispatch` (the harness
//! `tests/all/application_lifecycle.rs` owns), so the restJson1 routing, the boundary
//! constraint walk, the handler and the response serialization all run exactly as they do
//! in the emulator binary. The ONE thing done through `crate::state` is READING the stored
//! status, because what is under test is what the request did to the STORE and not what it
//! reported: a read of this service's own API would itself run the pass and so could not
//! tell which request ran it. Nothing here waits a fixed time for the clock — every wait
//! looks again for the condition it waits on until a generous deadline passes.
//!
//! The rows span what the rule generalises over: the operation the next request is (a
//! listing of the service's own catalogue, which resolves nothing of the account or the
//! Region; a listing of this Region's applications; a read refused for an application the
//! Region does not hold; a tag read bound entirely to the URI), the HTTP method and route
//! it is modelled with, and whether it resolves the application whose owed change the pass
//! materialises.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_ssmsap_ssmsap::state::{
    APPLICATION_STATUS_ACTIVATED, APPLICATION_STATUS_REGISTERING, TRANSITION_SPAN,
};

use crate::application_lifecycle::{valid_registration, Emulator, REGION};
use crate::resource_tags::{application_arn, tags_path};

/// The application each row registers, whose registration the clock then owes a terminal
/// status.
const APPLICATION: &str = "HDB-PASS";

/// An `ApplicationId` nothing is registered under, so the row that names it is answered by
/// a refusal — which runs the pass like every answer does.
const MISSING_APPLICATION: &str = "pass-absent";

/// How long the owed change is given to come due before the build is called broken.
/// Generous on purpose: nothing in the emulator sleeps for a due instant, so this only
/// stops a broken build looking forever and pins nothing about how fast the host runs.
fn settle_budget() -> Duration {
    TRANSITION_SPAN + Duration::from_secs(60)
}

/// How long each poll waits before sending the row's request again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One request to run the pass with: the route it addresses and the body it carries.
struct Request {
    /// How an assertion names the row.
    label: &'static str,
    method: &'static str,
    path: fn() -> String,
    /// `None` is no bytes at all, which is what a client sends for an operation whose
    /// every member is bound to the URI.
    body: fn() -> Option<Value>,
}

/// The rows: one per operation shape that can be the next request to arrive.
fn requests() -> Vec<Request> {
    vec![
        Request {
            label: "a listing of the configuration check catalogue",
            method: "POST",
            path: || "/list-configuration-check-definitions".to_string(),
            body: || Some(json!({})),
        },
        Request {
            label: "a listing of this Region's applications",
            method: "POST",
            path: || "/list-applications".to_string(),
            body: || Some(json!({})),
        },
        Request {
            label: "a read refused for an application this Region does not hold",
            method: "POST",
            path: || "/get-application".to_string(),
            body: || Some(json!({ "ApplicationId": MISSING_APPLICATION })),
        },
        Request {
            label: "a tag read of the registered application",
            method: "GET",
            path: || tags_path(&application_arn(REGION, APPLICATION)),
            body: || None,
        },
    ]
}

/// The status the STORE holds for `APPLICATION`, which no request of this service reports
/// without first running the pass under test.
fn stored_status(emulator: &Emulator) -> String {
    let mut status = String::new();
    emulator.with_state(|state| {
        status = state
            .region(REGION)
            .applications
            .get(APPLICATION)
            .map(|application| application.status.clone())
            .unwrap_or_default();
    });
    status
}

/// Register the application the rows share, and answer the status the store holds for it
/// once the registration has been answered.
async fn register(emulator: &Emulator, label: &str) -> String {
    let reply = emulator
        .send("/register-application", valid_registration(APPLICATION, "HANA"))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {label:?}: expected HTTP 200 from RegisterApplication, got {reply:?}"
    );
    stored_status(emulator)
}

#[tokio::test]
async fn any_request_materialises_the_change_the_clock_already_owed() {
    for request in requests() {
        let label = request.label;
        let emulator = Emulator::new();

        // The registration leaves the application in its transient status with the
        // terminal one owed at an instant of the store's own. Nothing but a request can
        // materialise that, so this reads the transient status however long the host takes
        // to get here.
        let registering = register(&emulator, label).await;
        assert_eq!(
            registering, APPLICATION_STATUS_REGISTERING,
            "case {label:?}: expected the store to hold {APPLICATION_STATUS_REGISTERING} \
             while the terminal status is still owed, got {registering:?}"
        );

        // The row's request, and nothing else, until the store holds the status the clock
        // owed: the request is the only thing that can have materialised it.
        let deadline = Instant::now() + settle_budget();
        loop {
            let reply = emulator
                .send_request(request.method, REGION, &(request.path)(), (request.body)())
                .await;
            let held = stored_status(&emulator);
            if held == APPLICATION_STATUS_ACTIVATED {
                break;
            }
            assert_eq!(
                held, APPLICATION_STATUS_REGISTERING,
                "case {label:?}: the store may hold only the owed statuses, got {held:?} \
                 after {reply:?}"
            );
            assert!(
                Instant::now() < deadline,
                "case {label:?}: expected the request to materialise the owed \
                 {APPLICATION_STATUS_ACTIVATED}, the store still holds {held:?} after \
                 {reply:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}
