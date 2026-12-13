// SPDX-License-Identifier: CC0-1.0

//! The workspace a logging scope belongs to, for the two operations that address
//! one: `DescribeLoggingOptions` (`GET /logging?workspaceName=…`) and
//! `PutLoggingOptions` (`PUT /logging`).
//!
//! The rule: the two operations treat the `workspaceName` they carry differently,
//! because the model binds it differently.
//!
//! * On the READ it is an OPTIONAL `@httpQuery` parameter of a route that addresses
//!   no resource (`GET /logging`, the account's own configuration), so it NARROWS
//!   the read rather than identifying a resource: the read is never refused for the
//!   value it carries, and a scope this service holds no options for — one no put
//!   has named, including a name no workspace of this account answers to — reports
//!   the level an unconfigured scope reports.
//! * On the WRITE it names the scope the setting is STORED under, so the write
//!   resolves it through the workspace registry and a request naming a workspace
//!   this service does not hold is refused with the modelled
//!   `ResourceNotFoundException` (HTTP 404) stating the resource KIND and the
//!   identifier the request supplied, storing nothing for it.
//!
//! The rows span the whole class rather than one request: both operations,
//! workspace names spanning the modelled `WorkspaceName` form, a workspace that is
//! held, one that was never opened, and one deleted since — and, for the read, a
//! name whose scope the store was seeded with directly, so what it reports cannot be
//! passing for "nothing configured".
//!
//! The expected message is written out BY HAND as an independent oracle: this suite
//! never calls the crate's message helpers, so a handler that drifts to a template
//! of its own cannot agree with itself.
//!
//! Everything is driven over HTTP through the same `MultiServiceRouter` the
//! emulator boots with, so every assertion is about the wire behaviour a client
//! sees.

use std::time::SystemTime;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iotsitewise_awsiotsitewise::ops::types::{
    LoggingOptions, LOGGING_LEVEL_VALUES,
};
use service_com_amazonaws_iotsitewise_awsiotsitewise::state::{service_state, DEFAULT_LOGGING_LEVEL};

use crate::asset_lifecycle::{call, error_code, router, router_with_engine};
use crate::hierarchies_etags_and_refusals::error_message;
use crate::logging_options::{describe, put_level, reported_level, scope_label};
use crate::support::ensure_workspace;

/// The resource KIND this service words a workspace absence with, as the wire
/// reports it.
const WORKSPACE_KIND: &str = "Workspace";

/// Workspace names no `CreateWorkspace` of this suite opens, each inside the
/// modelled `WorkspaceName` (len 1..64, pattern `^[a-zA-Z0-9_-]+$`) so the
/// request reaches the handler at all: the shortest name the length admits, a
/// mixed-case name with both punctuation characters the pattern allows, a
/// digits-only name, and one at the published maximum length.
///
/// Bounds from `smithy_query(query="operation", operation="DescribeLoggingOptions")`,
/// whose `workspaceName` targets `WorkspaceName`.
const UNHELD_WORKSPACES: [&str; 4] = [
    "g",
    "Ghost_9-east",
    "404",
    "gggggggggggggggggggggggggggggggggggggggggggggggggggggggggggggggg",
];

/// How this service states an absence, written out by hand.
fn absent(kind: &str, identifier: &str) -> String {
    format!("{kind} with ID {identifier} not found")
}

/// `DELETE /workspaces/{name}`.
async fn delete_workspace(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    call(router, "DELETE", &format!("/workspaces/{name}"), None).await
}

/// Assert `answer` is the modelled refusal for the absent workspace `workspace`.
fn assert_workspace_absent(label: &str, workspace: &str, status: u16, answer: &Value) {
    assert_eq!(
        status, 404,
        "{label} on the unheld workspace {workspace:?}: a request naming a workspace this \
         service does not hold is refused, got {status} {answer}"
    );
    assert_eq!(
        error_code(answer),
        "ResourceNotFoundException",
        "{label} on the unheld workspace {workspace:?}: unexpected error code in {answer}"
    );
    assert_eq!(
        error_message(answer),
        absent(WORKSPACE_KIND, workspace),
        "{label} on the unheld workspace {workspace:?}: the refusal must name the WORKSPACE as \
         the absent resource, got {answer}"
    );
}

/// Assert the read answered `workspace` with `level` rather than refusing it.
fn assert_reads_level(label: &str, workspace: &str, status: u16, answer: &Value, level: &str) {
    assert_eq!(
        status, 200,
        "{label} on the workspace {workspace:?}: the read is never refused for the \
         workspaceName it carries, got {status} {answer}"
    );
    assert_eq!(
        reported_level(answer),
        level,
        "{label} on the workspace {workspace:?}: expected {level}, got {answer}"
    );
}

/// A `workspaceName` no workspace holds is SERVED by the read — at the level an
/// unconfigured scope reports — and REFUSED by the write, over every name form the
/// model admits, while the account-wide scope and a workspace that IS held keep
/// answering what their puts stored.
#[tokio::test]
async fn an_unheld_workspace_is_served_by_the_read_and_refused_by_the_write() {
    let (router, engine) = router_with_engine();
    let state = service_state(&*engine).expect("the iotsitewise store");

    // One workspace that IS held, so an answer below can be wrong only about the
    // workspace it names and not about the route or the setting.
    let held = "Plant_1-east";
    ensure_workspace(&router, held).await;
    let (status, body) = put_level(&router, Some(held), "ERROR").await;
    assert_eq!(status, 200, "put ERROR on the held workspace: {status} {body}");
    let (status, body) = put_level(&router, None, "OFF").await;
    assert_eq!(status, 200, "put OFF on the account-wide scope: {status} {body}");

    let configured_before = state.lock().logging_options.len();

    for workspace in UNHELD_WORKSPACES {
        // The read answers the scope's level — nothing has configured it, so the
        // unconfigured default — rather than refusing the name.
        let (status, answer) = describe(&router, Some(workspace)).await;
        assert_reads_level(
            "DescribeLoggingOptions",
            workspace,
            status,
            &answer,
            DEFAULT_LOGGING_LEVEL,
        );

        // The write IS refused, for every level the model carries, and it stores
        // nothing — so no scope is left behind for a workspace nothing holds.
        for level in LOGGING_LEVEL_VALUES {
            let (status, answer) = put_level(&router, Some(workspace), level).await;
            assert_workspace_absent(
                &format!("PutLoggingOptions {level}"),
                workspace,
                status,
                &answer,
            );
        }
        assert!(
            !state.lock().logging_options.contains_key(workspace),
            "the refused put and the served read left a logging scope stored for the unheld \
             workspace {workspace:?}"
        );
    }

    let configured_after = state.lock().logging_options.len();
    assert_eq!(
        configured_after, configured_before,
        "the calls changed the number of stored logging scopes from {configured_before} to \
         {configured_after}"
    );

    // The scopes that DO exist still answer with what the puts stored.
    for (scope, level) in [(Some(held), "ERROR"), (None, "OFF")] {
        let (status, body) = describe(&router, scope).await;
        assert_eq!(
            status,
            200,
            "describe {} after the calls: got {status} {body}",
            scope_label(scope)
        );
        assert_eq!(
            reported_level(&body),
            level,
            "describe {} after the calls: expected {level}, got {body}",
            scope_label(scope)
        );
    }
}

/// A scope the STORE carries for a workspace the registry does not hold is
/// REPORTED by the read and refused by the write: the read follows the setting it
/// addresses, so what it answers cannot be passing for "nothing configured", while
/// the write still resolves the workspace it would store under.
#[tokio::test]
async fn a_stored_scope_without_its_workspace_is_read_but_not_written() {
    let (router, engine) = router_with_engine();
    let state = service_state(&*engine).expect("the iotsitewise store");

    // Seeded straight into the store — the state a workspace-less scope would be,
    // at a level no unconfigured scope reports, so the answer is visibly the stored
    // one.
    let orphan = "orphaned-scope";
    let level = LOGGING_LEVEL_VALUES
        .iter()
        .find(|candidate| **candidate != DEFAULT_LOGGING_LEVEL)
        .expect("a modelled level other than the unconfigured default");
    state.lock().set_logging_options(
        Some(orphan),
        LoggingOptions {
            level: (*level).to_string(),
        },
        SystemTime::now(),
    );

    let (status, answer) = describe(&router, Some(orphan)).await;
    assert_reads_level("DescribeLoggingOptions", orphan, status, &answer, level);

    let (status, answer) = put_level(&router, Some(orphan), level).await;
    assert_workspace_absent("PutLoggingOptions", orphan, status, &answer);
}

/// A workspace deleted since loses its scope with it: what the put configured
/// while the workspace was held is gone once it is, so the read reports the
/// unconfigured default again and the write is refused — and the account-wide
/// scope, which belongs to no workspace, is untouched by the delete.
#[tokio::test]
async fn a_deleted_workspace_takes_its_scope_with_it() {
    let router = router();

    let (status, body) = put_level(&router, None, "INFO").await;
    assert_eq!(status, 200, "seed the account-wide scope: {status} {body}");

    // The rows differ along the name form and the level configured, so the case
    // does not turn on either.
    let longest = "d".repeat(64);
    let cases: [(&str, &str); 3] = [("d", "ERROR"), ("Doomed_1-east", "OFF"), (&longest, "INFO")];

    for (workspace, level) in cases {
        ensure_workspace(&router, workspace).await;

        let (status, body) = put_level(&router, Some(workspace), level).await;
        assert_eq!(
            status, 200,
            "put {level} on the held workspace {workspace}: got {status} {body}"
        );
        let (status, body) = describe(&router, Some(workspace)).await;
        assert_eq!(
            status, 200,
            "describe the held workspace {workspace}: got {status} {body}"
        );
        assert_eq!(
            reported_level(&body),
            level,
            "describe the held workspace {workspace} after putting {level}: got {body}"
        );

        let (status, body) = delete_workspace(&router, workspace).await;
        assert_eq!(
            status, 200,
            "delete the workspace {workspace}: got {status} {body}"
        );

        // The scope went with the workspace, so the read reports the unconfigured
        // default: the setting is gone, and the read still answers.
        let (status, answer) = describe(&router, Some(workspace)).await;
        assert_reads_level(
            "DescribeLoggingOptions",
            workspace,
            status,
            &answer,
            DEFAULT_LOGGING_LEVEL,
        );
        let (status, answer) = put_level(&router, Some(workspace), level).await;
        assert_workspace_absent("PutLoggingOptions", workspace, status, &answer);
    }

    let (status, body) = describe(&router, None).await;
    assert_eq!(status, 200, "describe the account-wide scope: {status} {body}");
    assert_eq!(
        reported_level(&body),
        "INFO",
        "the account-wide scope after every workspace was deleted: got {body}"
    );
}

/// A workspace that is held reports and takes its own setting, and a newly opened
/// one starts at the unconfigured default: the scope a read addresses is the one it
/// reports.
#[tokio::test]
async fn a_held_workspace_reports_and_takes_its_own_setting() {
    let router = router();

    // The rows span the modelled `WorkspaceName` form: the shortest name, a
    // mixed-case name with both allowed punctuation characters, a digits-only
    // name and one at the published maximum length.
    let longest = "h".repeat(64);
    let workspaces: [&str; 4] = ["h", "Held_1-west", "2026", &longest];

    for workspace in workspaces {
        ensure_workspace(&router, workspace).await;

        let (status, body) = describe(&router, Some(workspace)).await;
        assert_eq!(
            status, 200,
            "describe the freshly opened workspace {workspace}: got {status} {body}"
        );
        assert_eq!(
            reported_level(&body),
            DEFAULT_LOGGING_LEVEL,
            "a freshly opened workspace {workspace} must report the unconfigured default \
             {DEFAULT_LOGGING_LEVEL}: got {body}"
        );

        for level in LOGGING_LEVEL_VALUES {
            let (status, body) = put_level(&router, Some(workspace), level).await;
            assert_eq!(
                status, 200,
                "put {level} on the held workspace {workspace}: got {status} {body}"
            );
            let (status, body) = describe(&router, Some(workspace)).await;
            assert_eq!(
                status, 200,
                "describe the held workspace {workspace} after putting {level}: got {status} \
                 {body}"
            );
            assert_eq!(
                reported_level(&body),
                *level,
                "describe the held workspace {workspace} after putting {level}: got {body}"
            );
        }
    }
}
