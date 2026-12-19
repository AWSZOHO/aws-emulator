// SPDX-License-Identifier: CC0-1.0

//! The one line a host's lifecycle is read against by the delete that acts on it:
//! whether the removal of that host from its environment has still to be STARTED.
//!
//! THE RULE, stated once on the record (`evs::state::StoredHost::is_live`): a host whose
//! `HostState` is neither `DELETING` nor `DELETED` is one whose removal has not started,
//! so `DeleteEnvironmentHost` starts it — the host goes `DELETING` and its record is
//! re-stamped — and a host on the other side of that line is `@idempotent`-reported
//! exactly as it stands, neither restarting the removal nor moving `modifiedAt`. The
//! handler asks the record that question rather than spelling the comparison out, which
//! is what keeps the delete and every other reading of a host's lifecycle on ONE
//! definition of the line, the way the sibling child-record delete asks
//! `evs::state::StoredConnector::is_live` (`tests/all/connector_deletion.rs` owns the
//! connector half).
//!
//! What the rule generalises over, and so what the table below spans: every `HostState`
//! the model declares, on both sides of the line — and the two readings that must agree
//! about each one, the predicate the record states and the branch the delete takes over
//! the wire.
//!
//! `DELETING` and `DELETED` are reached over the wire by the delete itself, but
//! `CREATE_FAILED` and `UPDATE_FAILED` are reached by nothing a client can call, so every
//! row's state is seeded through this service's own store — as
//! `tests/all/environment_deletion_hosts.rs` seeds the same catalog — which keeps the row
//! set exactly the modelled one. Everything the rule is about is then driven as a client
//! drives it.

use serde_json::{json, Value};
use service_com_amazonaws_evs_amazonelasticvmwareservice as evs;

use crate::environment_lifecycle::{call, create_settled, emulator, error_type, settle, Emulator};

/// Every `HostState` the model declares (source:
/// `smithy_query(query="shape", shape="HostState")` — `CREATING | CREATED | UPDATING |
/// DELETING | DELETED | CREATE_FAILED | UPDATE_FAILED`), paired with whether a host in
/// that state is one whose removal from its environment has NOT started: the live side of
/// the line the record single-homes.
const HOST_STATE_SIDES: &[(&str, bool)] = &[
    // The ESX host is being built, has joined the environment, is being reconfigured, or
    // concluded without joining it: the removal has not started, so a delete starts it.
    ("CREATING", true),
    ("CREATED", true),
    ("UPDATING", true),
    ("CREATE_FAILED", true),
    ("UPDATE_FAILED", true),
    // The removal has started: the ESX host is being removed, or it is gone.
    ("DELETING", false),
    ("DELETED", false),
];

/// A `modifiedAt` in the past, written onto the record under test so that a delete that
/// re-stamps it is visibly distinguishable from a delete that must leave it exactly as it
/// stands — without either assertion depending on how fast the host runs.
const MARKER_MODIFIED_AT_MS: i64 = 1_700_000_000_000;

/// The host name a row drives its delete against, satisfying the modelled `HostName`
/// pattern `^([a-zA-Z0-9\-]*)$`. DNS hostnames are unique across environments, so each
/// row gets its own.
fn host_name_for(state: &str) -> String {
    format!("esx-{}", state.to_ascii_lowercase().replace('_', "-"))
}

/// Add one host to `environment` over the wire and settle the build the clock owes it.
async fn add_host(router: &Emulator, case: &str, environment: &str, host_name: &str) {
    let (status, body) = call(
        router,
        "CreateEnvironmentHost",
        &json!({
            "environmentId": environment,
            "host": {
                "hostName": host_name,
                "keyName": "evs-key",
                "instanceType": "i4i.metal",
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: adding host {host_name} expected HTTP 200, got {status} ({}) {body}",
        error_type(&body)
    );
    settle(router);
}

/// Put the stored host into `host_state`, stamped [`MARKER_MODIFIED_AT_MS`] and owing no
/// transition, so the state under test is the one the handler sees.
fn force_host_state(router: &Emulator, environment: &str, host_name: &str, host_state: &str) {
    let state = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let mut store = state.lock();
    let stored = store
        .environments
        .get_mut(environment)
        .unwrap_or_else(|| panic!("the store holds environment {environment}"))
        .hosts
        .get_mut(host_name)
        .unwrap_or_else(|| panic!("environment {environment} holds host {host_name}"));
    stored.state = host_state.to_string();
    stored.modified_at_ms = MARKER_MODIFIED_AT_MS;
    stored.pending = None;
}

/// What the RECORD itself says about the line: the predicate the state module
/// single-homes, read off the stored host the delete below acts on.
fn stored_host_is_live(router: &Emulator, environment: &str, host_name: &str) -> bool {
    let state = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let store = state.lock();
    store
        .environments
        .get(environment)
        .unwrap_or_else(|| panic!("the store holds environment {environment}"))
        .hosts
        .get(host_name)
        .unwrap_or_else(|| panic!("environment {environment} holds host {host_name}"))
        .is_live()
}

/// One host of one environment, as `ListEnvironmentHosts` reports it — a client's reading
/// of the record the delete acts on.
async fn listed_host(router: &Emulator, case: &str, environment: &str, host_name: &str) -> Value {
    let (status, body) = call(
        router,
        "ListEnvironmentHosts",
        &json!({ "environmentId": environment }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: listing hosts expected HTTP 200, got {status} ({}) {body}",
        error_type(&body)
    );
    body["environmentHosts"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no environmentHosts in {body}"))
        .iter()
        .find(|host| host["hostName"].as_str() == Some(host_name))
        .unwrap_or_else(|| panic!("case {case:?}: no host {host_name} in {body}"))
        .clone()
}

/// The `modifiedAt` a reported host carries, as a comparable number.
fn modified_at(case: &str, host: &Value) -> f64 {
    host["modifiedAt"]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case:?}: a reported host carries modifiedAt, got {host}"))
}

#[tokio::test]
async fn the_host_teardown_line_is_the_one_the_record_states() {
    let router = emulator();

    // Every modelled state has a row, so the table and the catalog cannot drift apart.
    for state in evs::ops::types::HOST_STATE_VALUES {
        assert!(
            HOST_STATE_SIDES.iter().any(|(row, _)| row == state),
            "the table must cover the modelled state {state:?}, got {HOST_STATE_SIDES:?}"
        );
    }
    assert_eq!(
        HOST_STATE_SIDES.len(),
        evs::ops::types::HOST_STATE_VALUES.len(),
        "the table must name only modelled states, got {HOST_STATE_SIDES:?}"
    );

    for (state, removal_not_started) in HOST_STATE_SIDES {
        let case = format!("DeleteEnvironmentHost against a {state} host");
        let environment = create_settled(&router, Some(&host_name_for(state))).await;
        let host_name = host_name_for(state);
        add_host(&router, &case, &environment, &host_name).await;
        force_host_state(&router, &environment, &host_name, state);

        // The two readings of the line that must agree: the record's own predicate...
        let record_calls_it_live = stored_host_is_live(&router, &environment, &host_name);
        assert_eq!(
            record_calls_it_live, *removal_not_started,
            "case {case:?}: expected the record to call a {state} host live={removal_not_started}, \
             got {record_calls_it_live}"
        );

        // ...and the branch the delete takes over the wire.
        let before = listed_host(&router, &case, &environment, &host_name).await;
        let (status, body) = call(
            &router,
            "DeleteEnvironmentHost",
            &json!({ "environmentId": &environment, "hostName": &host_name }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the delete expected HTTP 200, got {status} ({}) {body}",
            error_type(&body)
        );
        let reported = body["host"].clone();

        if *removal_not_started {
            assert_eq!(
                reported["hostState"],
                json!("DELETING"),
                "case {case:?}: starting the removal must leave the host DELETING, got {reported}"
            );
            assert!(
                modified_at(&case, &reported) > modified_at(&case, &before),
                "case {case:?}: starting the removal must re-stamp the record, got {} after {}",
                modified_at(&case, &reported),
                modified_at(&case, &before)
            );
            // And the clock owes the started removal its terminal state.
            settle(&router);
            let settled = listed_host(&router, &case, &environment, &host_name).await;
            assert_eq!(
                settled["hostState"],
                json!("DELETED"),
                "case {case:?}: the clock owes a removed host DELETED, got {settled}"
            );
        } else {
            // A record on the other side of the line owes the clock nothing, so what a
            // later reader sees is what the delete reported: exactly the record as it
            // stood.
            let after = listed_host(&router, &case, &environment, &host_name).await;
            assert_eq!(
                reported, before,
                "case {case:?}: a host already going away is reported as it stands, got {reported} \
                 after {before}"
            );
            assert_eq!(
                after, before,
                "case {case:?}: a repeated delete must leave the record as it stands, got {after} \
                 after {before}"
            );
            assert_eq!(
                modified_at(&case, &reported),
                modified_at(&case, &before),
                "case {case:?}: a repeated delete must not move modifiedAt, got {reported}"
            );
        }
    }
}
