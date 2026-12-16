// SPDX-License-Identifier: CC0-1.0

//! mgn `RemoveSourceServerAction`, end to end over HTTP.
//!
//! The rule under test: a removal is addressed to one post-migration custom action of a
//! source server of the account the request acts on, so
//!
//! * a `sourceServerID` the account holds no source server under — including one ANOTHER
//!   account's server holds — is the modelled `ResourceNotFoundException` (404) naming the
//!   source server kind in `resourceType` and in the sentence and the id the request asked
//!   for in `resourceId`, and it answers that same refusal however often it is retried
//!   (never an idempotent no-op, and never a source server brought into being by the
//!   call);
//! * on a source server the account does hold, the removal leaves the server holding no
//!   action under that `actionID` and nothing else changed: every other action the server
//!   holds, and every action of every other server, survives it, and the answer is the
//!   model's no-content success (204) carrying no body at all;
//! * an account this service is not initialized for is refused the modelled
//!   `UninitializedAccountException` (400) ahead of any source server lookup.
//!
//! The removal is read back through `ListSourceServerActions`, so what the store holds
//! afterwards is observed through this service's own API rather than through its state.
//!
//! The harness (`Mgn`, `error_code`, the account constants) is the one
//! `application_lifecycle.rs` defines; the source-server seeding and the page reader are
//! `source_server_post_migration_actions.rs`'s, nothing in this API registering a source
//! server.

use serde_json::json;

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, OTHER_ACCOUNT};
use crate::source_server_post_migration_actions::{ids_of, seed_source_servers};

/// How this service names the source server kind in a not-found refusal — in
/// `resourceType` and in the sentence alike, as the sibling suite states it.
const SOURCE_SERVER_KIND: &str = "Source server";

/// The actions seeded on a server before a removal, as `(actionID, order)`: both published
/// ends of the model's `OrderType` range (1001..10000) and a value between them, and both
/// ends of the `ActionID` length (1..64) — the bounds are the model's
/// (`smithy_query(query="operation",operation="RemoveSourceServerAction")`: `ActionID`
/// length 1..64; `PutSourceServerAction`'s `OrderType` range 1001..10000).
fn seeded_actions() -> Vec<(String, i64)> {
    vec![
        ("a".to_string(), 1001),
        ("middle-action-7".to_string(), 5000),
        ("z".repeat(64), 10000),
    ]
}

/// Write `seeded_actions` onto `server`, asserting each write is stored.
async fn write_actions(mgn: &Mgn, server: &str) {
    for (action_id, order) in seeded_actions() {
        let (status, body) = mgn
            .call(
                "PutSourceServerAction",
                &json!({
                    "sourceServerID": server,
                    "actionID": action_id,
                    "actionName": "validate connectivity",
                    "documentIdentifier": "AWSMigration-ValidateNetworkConnectivity",
                    "order": order,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {action_id:?}: PutSourceServerAction expected 200, got {status} with \
             {body:?}"
        );
    }
}

/// The `actionID`s `server` holds, in the order a listing reports them.
async fn held_actions(mgn: &Mgn, server: &str) -> Vec<String> {
    let (status, page) = mgn
        .call(
            "ListSourceServerActions",
            &json!({"sourceServerID": server, "maxResults": 100}),
        )
        .await;
    assert_eq!(
        status, 200,
        "ListSourceServerActions expected 200, got {status} with {page:?}"
    );
    ids_of(&page)
}

/// A removal drops exactly the action it names: the server holds every other action it
/// held, and a removal naming an `actionID` the server never held drops nothing. Each
/// removal answers the no-content success, carrying no body.
#[tokio::test]
async fn a_removal_drops_the_named_action_and_leaves_every_other() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    let servers = seed_source_servers(&mgn, EMULATOR_ACCOUNT, 2);
    let (first, second) = (servers[0].clone(), servers[1].clone());
    write_actions(&mgn, &first).await;
    write_actions(&mgn, &second).await;

    let seeded: Vec<String> = seeded_actions()
        .into_iter()
        .map(|(action_id, _order)| action_id)
        .collect();
    // Each row removes one action from the FIRST server; the rows span the ends of the
    // run order and an id no action carries. The second server holds the same ids
    // throughout, so a removal cannot be reaching a server it was not addressed to.
    let rows: Vec<(&str, String, Vec<String>)> = vec![
        (
            "the action that runs first, shortest id",
            seeded[0].clone(),
            vec![seeded[1].clone(), seeded[2].clone()],
        ),
        (
            "an id the server never held",
            "absent-action".to_string(),
            vec![seeded[1].clone(), seeded[2].clone()],
        ),
        (
            "the action that runs last, longest id",
            seeded[2].clone(),
            vec![seeded[1].clone()],
        ),
        (
            "the last action the server holds",
            seeded[1].clone(),
            Vec::new(),
        ),
        (
            "a repeated removal of that same action",
            seeded[1].clone(),
            Vec::new(),
        ),
    ];

    for (case, action_id, remaining) in rows {
        let (status, _error_type, raw) = mgn
            .call_http_raw(
                "POST",
                "/RemoveSourceServerAction",
                Some(&json!({"sourceServerID": first, "actionID": action_id})),
            )
            .await;
        assert_eq!(
            status, 204,
            "case {case:?}: RemoveSourceServerAction expected 204, got {status} with \
             {:?}",
            String::from_utf8_lossy(&raw)
        );
        assert!(
            raw.is_empty(),
            "case {case:?}: a no-content answer carries no body, got {:?}",
            String::from_utf8_lossy(&raw)
        );
        assert_eq!(
            held_actions(&mgn, &first).await,
            remaining,
            "case {case:?}: the server holds every action but the one removed"
        );
        assert_eq!(
            held_actions(&mgn, &second).await,
            seeded,
            "case {case:?}: another server's actions are untouched by the removal"
        );
    }
}

/// A `sourceServerID` the account holds no source server under is refused the modelled
/// `ResourceNotFoundException`, with the same code, sentence and resource members however
/// often it is retried — and the refusal brings no source server into being.
#[tokio::test]
async fn an_unheld_source_server_is_refused_repeatably() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    // A server of ANOTHER account: an id that resolves to a record this account cannot
    // see, which is a different condition from an id nothing was registered under.
    let unowned = seed_source_servers(&mgn, OTHER_ACCOUNT, 1)
        .into_iter()
        .next()
        .expect("one source server was seeded");

    // The rows differ in what the id is (another account's, never registered) and in the
    // `actionID` named with it (both ends of the modelled 1..64 length).
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a source server of another account",
            unowned.clone(),
            "cleanupstep7".to_string(),
        ),
        (
            "an id nothing registered, shortest action id",
            "s-zzzzzzzzzzzzzzzzz".to_string(),
            "a".to_string(),
        ),
        (
            "another id nothing registered, longest action id",
            "s-0000000000000abcd".to_string(),
            "z".repeat(64),
        ),
    ];

    for (case, server, action_id) in rows {
        for attempt in ["first removal", "repeated removal"] {
            let (status, error_type, answer) = mgn
                .call_reporting_error_type(
                    "RemoveSourceServerAction",
                    &json!({"sourceServerID": server, "actionID": action_id}),
                )
                .await;
            assert_eq!(
                (status, error_code(&answer)),
                (404, "ResourceNotFoundException"),
                "case {case:?} ({attempt}): expected 404 ResourceNotFoundException, got \
                 {status} with {answer:?}"
            );
            assert_eq!(
                error_type.as_deref(),
                Some("ResourceNotFoundException"),
                "case {case:?} ({attempt}): expected the x-amzn-errortype header to name \
                 the error shape, got {error_type:?}"
            );
            assert_eq!(
                answer["message"].as_str(),
                Some(format!("{SOURCE_SERVER_KIND} with Id: '{server}' was not found").as_str()),
                "case {case:?} ({attempt}): the refusal names the kind and the requested \
                 id, got {answer:?}"
            );
            assert_eq!(
                answer["resourceId"].as_str(),
                Some(server.as_str()),
                "case {case:?} ({attempt}): the refusal reports the requested id, got \
                 {answer:?}"
            );
            assert_eq!(
                answer["resourceType"].as_str(),
                Some(SOURCE_SERVER_KIND),
                "case {case:?} ({attempt}): the refusal names the resource kind, got \
                 {answer:?}"
            );
        }
    }

    // A refusal registers nothing: the other account's server is the only one the store
    // holds, and it holds no action either.
    mgn.store()
        .lock()
        .initialized_accounts
        .insert(OTHER_ACCOUNT);
    let (status, page) = mgn
        .call(
            "DescribeSourceServers",
            &json!({"filters": {"sourceServerIDs": ["s-zzzzzzzzzzzzzzzzz"]}}),
        )
        .await;
    assert_eq!(
        (status, page["items"].as_array().map(Vec::len)),
        (200, Some(0)),
        "the refused removals registered no source server, got {status} with {page:?}"
    );
    let (status, page) = mgn
        .call(
            "ListSourceServerActions",
            &json!({"sourceServerID": unowned, "accountID": OTHER_ACCOUNT}),
        )
        .await;
    assert_eq!(
        (status, ids_of(&page)),
        (200, Vec::new()),
        "the refused removals wrote nothing onto the other account's server, got \
         {status} with {page:?}"
    );
}

/// An account this service is not initialized for is refused the modelled
/// `UninitializedAccountException`, ahead of any source server lookup — so the refusal is
/// the same for a server the account holds and for one it does not.
#[tokio::test]
async fn an_uninitialized_account_is_refused_ahead_of_the_server_lookup() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    let held = seed_source_servers(&mgn, EMULATOR_ACCOUNT, 1)
        .into_iter()
        .next()
        .expect("one source server was seeded");
    write_actions(&mgn, &held).await;
    mgn.withdraw_initialization();

    for (case, server) in [
        ("a source server the account holds", held.clone()),
        ("an id nothing registered", "s-zzzzzzzzzzzzzzzzz".to_string()),
    ] {
        let (status, answer) = mgn
            .call(
                "RemoveSourceServerAction",
                &json!({"sourceServerID": server, "actionID": "a"}),
            )
            .await;
        assert_eq!(
            (status, error_code(&answer)),
            (400, "UninitializedAccountException"),
            "case {case:?}: expected 400 UninitializedAccountException, got {status} with \
             {answer:?}"
        );
        assert_eq!(
            answer["message"].as_str(),
            Some("Account not initialized"),
            "case {case:?}: the refusal carries the service's sentence, got {answer:?}"
        );
    }

    // The refused removals changed nothing: once the account is onboarded again the
    // server still holds every action written on it.
    mgn.store()
        .lock()
        .initialized_accounts
        .insert(EMULATOR_ACCOUNT);
    let seeded: Vec<String> = seeded_actions()
        .into_iter()
        .map(|(action_id, _order)| action_id)
        .collect();
    assert_eq!(
        held_actions(&mgn, &held).await,
        seeded,
        "a refused removal drops nothing"
    );
}
