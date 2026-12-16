// SPDX-License-Identifier: CC0-1.0

//! mgn `UpdateSourceServerReplicationType`, end to end over HTTP.
//!
//! The rules under test:
//!
//! * The type a request asks for has to be one this API may SET. This operation moves a
//!   source server to AGENTLESS replication, so the agentless value is its accepted target
//!   and every other modelled `ReplicationType` value is refused with the modelled
//!   `ConflictException` (409) and the sentence naming the API that was called. That is a
//!   fact about the request, so it is answered ahead of the ownership lookup: for an id the
//!   account holds no server under the conflict OUTRANKS the `ResourceNotFoundException`
//!   that id would otherwise be refused with.
//! * An accepted request RECORDS the type on the source server it names, within the account
//!   it acts on, and answers that server's record as the store now holds it — every other
//!   member of the record unchanged. A later `DescribeSourceServers` reports the same value
//!   and selects the server by it, so the write is what every later reader sees, however
//!   often it is written.
//! * A `sourceServerID` the account holds no record of — including one ANOTHER account
//!   holds — is the modelled `ResourceNotFoundException` (404) and writes nothing: the
//!   refused id never materialises as a source server. An account this service holds no
//!   onboarding of is the modelled `UninitializedAccountException` (400), refused ahead of
//!   both; the ONE account this emulator serves is onboarded from the moment the store
//!   exists, so a client's very first call to it is answered by this operation's own
//!   contract.
//!
//! Nothing in this service registers a source server (in AWS the replication agent does,
//! and that protocol is not part of this API), so the servers are seeded straight into
//! the store, exactly as `source_server_post_migration_actions.rs` does.
//!
//! The harness (`Mgn`, `error_code`, the region and account constants) is the one
//! `application_lifecycle.rs` defines.

use serde_json::{json, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::ops::types::{
    LifeCycle, LIFE_CYCLE_STATE_VALUES, REPLICATION_TYPE_VALUES,
};
use service_com_amazonaws_mgn_applicationmigrationservice::state::{
    source_server_arn, SourceServer, AGENTLESS_REPLICATION_TYPE,
};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, OTHER_ACCOUNT, REGION};

/// The model's `ReplicationType` values, in model order: the generated catalog rendered
/// from the enumeration shape itself (`smithy_query(query="shape",
/// shape="ReplicationType")`), so a model that declares a further value widens the cases
/// below rather than leaving it untested.
const REPLICATION_TYPES: &[&str] = REPLICATION_TYPE_VALUES;

/// How this service names the source server kind in a not-found refusal — in
/// `resourceType` and in the sentence alike: the API spells this kind out in words
/// wherever it talks about the resource (`smithy_query(query="doc",
/// shape="DeleteSourceServer")`: "Deletes a single source server by ID").
const SOURCE_SERVER_KIND: &str = "Source server";

/// The modelled conflict this API answers a target type it may not set with
/// (`smithy_query(query="shape",shape="ConflictException")`: `httpError` 409).
const CONFLICT: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// The sentence that conflict carries, whose only variable part is the API being called.
fn conflict_message(api: &str) -> String {
    format!(
        "API {api} not executed because server replication type is not valid for this API - see \
         API documentation for details"
    )
}

/// The modelled `ReplicationType` values this API may NOT set — every value of the catalog
/// apart from the agentless one.
fn refused_replication_types() -> Vec<&'static str> {
    REPLICATION_TYPES
        .iter()
        .copied()
        .filter(|value| *value != AGENTLESS_REPLICATION_TYPE)
        .collect()
}

/// A `sourceServerID` of the shape the model requires: `^s-[0-9a-zA-Z]{17}$`, length
/// 19..19 — so every id seeded here is one the service could have minted.
fn server_id(ordinal: usize) -> String {
    format!("s-{ordinal:017}")
}

/// Seed `count` source servers of `account` into the store, answering their ids.
///
/// Each carries the members a registration records beside the replication type (an
/// application, a user-provided id, a life cycle, tags, …), so an answer that reported
/// only the id, or dropped a member it was not asked to change, would show up here.
fn seed_source_servers(mgn: &Mgn, account: &str, count: usize) -> Vec<String> {
    let store = mgn.store();
    let mut state = store.lock();
    (0..count)
        .map(|ordinal| {
            let source_server_id = server_id(ordinal);
            let arn = source_server_arn(REGION, &source_server_id);
            let stored = state.insert_source_server(SourceServer {
                source_server_id: source_server_id.clone(),
                arn,
                account_id: account.to_string(),
                is_archived: false,
                tags: [("env".to_string(), format!("row-{ordinal}"))]
                    .into_iter()
                    .collect(),
                application_id: Some(format!("app-{ordinal:017}")),
                user_provided_id: Some(format!("server {ordinal}")),
                fqdn_for_action_framework: Some(format!("host{ordinal}.example.com")),
                vcenter_client_id: Some(format!("vcc-{ordinal:017}")),
                life_cycle: Some(LifeCycle {
                    // One of the model's `LifeCycleState` values, from the generated
                    // catalog rather than a value written out here.
                    state: Some(LIFE_CYCLE_STATE_VALUES[0].to_string()),
                    ..LifeCycle::default()
                }),
                ..SourceServer::default()
            });
            assert!(stored, "seeding source server {ordinal} must store it");
            source_server_id
        })
        .collect()
}

/// An initialized emulator holding one seeded source server of the served account,
/// answering that server's id.
async fn prepared() -> (Mgn, String) {
    let mgn = Mgn::new();
    mgn.initialize().await;
    let servers = seed_source_servers(&mgn, EMULATOR_ACCOUNT, 1);
    let server = servers
        .into_iter()
        .next()
        .expect("one source server was seeded");
    (mgn, server)
}

/// The record `DescribeSourceServers` reports for `server`, or `Value::Null`.
async fn described(mgn: &Mgn, server: &str) -> Value {
    let (status, page) = mgn
        .call(
            "DescribeSourceServers",
            &json!({"filters": {"sourceServerIDs": [server]}}),
        )
        .await;
    assert_eq!(
        status, 200,
        "DescribeSourceServers expected 200, got {status} with {page:?}"
    );
    page["items"]
        .as_array()
        .and_then(|items| items.first().cloned())
        .unwrap_or(Value::Null)
}

/// The type this API may set can be recorded however often: the call answers the record the
/// store now holds, and a later read reports the same value — so the answer is what was
/// written and not what was sent.
#[tokio::test]
async fn the_accepted_replication_type_is_recorded_and_read_back() {
    let (mgn, server) = prepared().await;

    // The same value three times over: a row following a row that already set it proves the
    // write is idempotent rather than a one-way door.
    for step in 0..3 {
        let case = format!("step {step}: {AGENTLESS_REPLICATION_TYPE}");
        let (status, body) = mgn
            .call(
                "UpdateSourceServerReplicationType",
                &json!({"sourceServerID": server, "replicationType": AGENTLESS_REPLICATION_TYPE}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {body:?}"
        );
        assert_eq!(
            body["replicationType"],
            json!(AGENTLESS_REPLICATION_TYPE),
            "case {case:?}: the answer reports the recorded replication type, got {body:?}"
        );
        assert_eq!(
            body["sourceServerID"],
            json!(server),
            "case {case:?}: the answer reports the server it was called on, got {body:?}"
        );

        let reported = described(&mgn, &server).await;
        assert_eq!(
            reported["replicationType"],
            json!(AGENTLESS_REPLICATION_TYPE),
            "case {case:?}: a later read reports the recorded value, got {reported:?}"
        );
        assert_eq!(
            reported, body,
            "case {case:?}: the answer is the record a later read reports, got {reported:?}"
        );
    }
}

/// The answer carries the server's WHOLE record — every member the registration stored —
/// and the write changes nothing but the replication type.
#[tokio::test]
async fn the_answer_reports_the_whole_record_and_changes_nothing_else() {
    let (mgn, server) = prepared().await;
    let before = described(&mgn, &server).await;

    let (status, body) = mgn
        .call(
            "UpdateSourceServerReplicationType",
            &json!({"sourceServerID": server, "replicationType": AGENTLESS_REPLICATION_TYPE}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {AGENTLESS_REPLICATION_TYPE:?}: expected 200, got {status} with {body:?}"
    );
    for member in [
        "sourceServerID",
        "arn",
        "isArchived",
        "tags",
        "applicationID",
        "userProvidedID",
        "fqdnForActionFramework",
        "vcenterClientID",
        "lifeCycle",
    ] {
        assert_eq!(
            body[member], before[member],
            "case {AGENTLESS_REPLICATION_TYPE:?}: {member} must be reported unchanged, got \
             {body:?}"
        );
    }
}

/// The write lands on the server the request named and on no other: the other servers of the
/// same account keep the replication type they held, and the later selection follows the
/// recorded value.
#[tokio::test]
async fn the_write_lands_on_the_named_server_only() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    let servers = seed_source_servers(&mgn, EMULATOR_ACCOUNT, 3);
    // The middle server, so the rows on either side of it are both shown untouched.
    let named = servers[1].clone();

    let (status, body) = mgn
        .call(
            "UpdateSourceServerReplicationType",
            &json!({"sourceServerID": named, "replicationType": AGENTLESS_REPLICATION_TYPE}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {named:?}: expected 200, got {status} with {body:?}"
    );

    for server in &servers {
        let reported = described(&mgn, server).await;
        let expected = if *server == named {
            json!(AGENTLESS_REPLICATION_TYPE)
        } else {
            Value::Null
        };
        assert_eq!(
            reported["replicationType"], expected,
            "case {server:?}: expected the replication type {expected:?}, got {reported:?}"
        );
    }

    // The selection a later caller makes follows the recorded value: a server is selected
    // by the type it holds and by no other.
    for replication_type in REPLICATION_TYPES {
        let (status, page) = mgn
            .call(
                "DescribeSourceServers",
                &json!({"filters": {"replicationTypes": [replication_type]}}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {replication_type:?}: DescribeSourceServers expected 200, got {status} \
             with {page:?}"
        );
        let selected: Vec<String> = page["items"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .map(|item| {
                        item["sourceServerID"]
                            .as_str()
                            .unwrap_or("<absent>")
                            .to_string()
                    })
                    .collect()
            })
            .unwrap_or_default();
        let expected: Vec<String> = if *replication_type == AGENTLESS_REPLICATION_TYPE {
            vec![named.clone()]
        } else {
            Vec::new()
        };
        assert_eq!(
            selected, expected,
            "case {replication_type:?}: the filter selects the servers holding that type, \
             got {page:?}"
        );
    }
}

/// A replication type this API may not set is the modelled `ConflictException`, whatever the
/// `sourceServerID` names: a server the account holds, a server of another account, and an id
/// nothing registered alike — so the conflict OUTRANKS the not-found refusal — and the refused
/// call records nothing.
#[tokio::test]
async fn a_replication_type_this_api_may_not_set_is_refused_ahead_of_the_lookup() {
    let (mgn, held) = prepared().await;
    let unowned = seed_source_servers(&mgn, OTHER_ACCOUNT, 1)
        .into_iter()
        .next()
        .expect("one source server was seeded");
    let unknown = "s-zzzzzzzzzzzzzzzzz".to_string();
    let expected_message = conflict_message("UpdateSourceServerReplicationType");

    let refused_types = refused_replication_types();
    assert!(
        !refused_types.is_empty(),
        "the modelled values {REPLICATION_TYPES:?} must carry a value this API may not set"
    );
    for (case, server) in [
        ("a server the account holds", &held),
        ("a server of another account", &unowned),
        ("an id nothing registered", &unknown),
    ] {
        for replication_type in &refused_types {
            let (status, error_type, answer) = mgn
                .call_reporting_error_type(
                    "UpdateSourceServerReplicationType",
                    &json!({"sourceServerID": server, "replicationType": replication_type}),
                )
                .await;
            assert_eq!(
                (status, error_code(&answer)),
                (CONFLICT_STATUS, CONFLICT),
                "case {case:?} to {replication_type}: expected {CONFLICT_STATUS} {CONFLICT}, \
                 got {status} with {answer:?}"
            );
            assert_eq!(
                error_type.as_deref(),
                Some(CONFLICT),
                "case {case:?} to {replication_type}: expected the x-amzn-errortype header to \
                 name the error shape, got {error_type:?}"
            );
            assert_eq!(
                answer["message"].as_str(),
                Some(expected_message.as_str()),
                "case {case:?} to {replication_type}: expected the sentence \
                 {expected_message:?}, got {answer:?}"
            );
        }
    }

    // Nothing was recorded on the server the account holds, and no server was created for
    // the id nothing registered.
    let reported = described(&mgn, &held).await;
    assert!(
        reported["replicationType"].is_null(),
        "a refused call records nothing, got {reported:?}"
    );
    let (status, page) = mgn
        .call(
            "DescribeSourceServers",
            &json!({"filters": {"sourceServerIDs": [unknown]}}),
        )
        .await;
    assert_eq!(
        (status, page["items"].as_array().map(Vec::len)),
        (200, Some(0)),
        "a refused id must not materialise as a source server, got {status} with {page:?}"
    );
}

/// A `sourceServerID` the account holds no record of is the modelled
/// `ResourceNotFoundException` — including an id ANOTHER account's server holds — and the
/// refused call records nothing.
#[tokio::test]
async fn an_unheld_source_server_is_refused_and_records_nothing() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    // One server of another account: an id that resolves to a record this account cannot
    // see, which is a different condition from an id nothing was registered under.
    let unowned = seed_source_servers(&mgn, OTHER_ACCOUNT, 1)
        .into_iter()
        .next()
        .expect("one source server was seeded");
    let unknown = "s-zzzzzzzzzzzzzzzzz".to_string();

    for (case, server) in [
        ("a server of another account", &unowned),
        ("an id nothing registered", &unknown),
    ] {
        let (status, error_type, answer) = mgn
            .call_reporting_error_type(
                "UpdateSourceServerReplicationType",
                &json!({"sourceServerID": server, "replicationType": AGENTLESS_REPLICATION_TYPE}),
            )
            .await;
        assert_eq!(
            (status, error_code(&answer)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected 404 ResourceNotFoundException, got {status} with {answer:?}"
        );
        assert_eq!(
            error_type.as_deref(),
            Some("ResourceNotFoundException"),
            "case {case:?}: expected the x-amzn-errortype header to name the error shape, got \
             {error_type:?}"
        );
        assert_eq!(
            answer["message"].as_str(),
            Some(format!("{SOURCE_SERVER_KIND} with Id: '{server}' was not found").as_str()),
            "case {case:?}: the refusal names the kind and the requested id, got {answer:?}"
        );
        assert_eq!(
            answer["resourceId"].as_str(),
            Some(server.as_str()),
            "case {case:?}: the refusal reports the requested id, got {answer:?}"
        );
        assert_eq!(
            answer["resourceType"].as_str(),
            Some(SOURCE_SERVER_KIND),
            "case {case:?}: the refusal names the resource kind, got {answer:?}"
        );
    }

    // The refused calls left the other account's server as it was: a refusal is not a
    // write under another key.
    mgn.store()
        .lock()
        .initialized_accounts
        .insert(OTHER_ACCOUNT);
    let (status, page) = mgn
        .call(
            "DescribeSourceServers",
            &json!({"accountID": OTHER_ACCOUNT, "filters": {"sourceServerIDs": [unowned]}}),
        )
        .await;
    assert_eq!(
        status, 200,
        "the owning account reads its own server, got {status} with {page:?}"
    );
    assert!(
        page["items"][0]["replicationType"].is_null(),
        "a refused call records nothing, got {page:?}"
    );
}

/// RULE: the ONE account this emulator serves is onboarded from the moment the store exists,
/// so a client's very first call is answered by this operation's own contract: for a
/// well-formed id the account holds no server under, the not-found refusal for the type this
/// API sets and the conflict for a type it does not, with no source server left behind.
#[tokio::test]
async fn the_served_account_is_answered_from_its_very_first_call() {
    // A store nothing has called: no `InitializeService` runs in this test.
    let mgn = Mgn::new();
    let unheld = "s-0a1b2c3d4e5f6g7h8".to_string();

    let (status, answer) = mgn
        .call(
            "UpdateSourceServerReplicationType",
            &json!({"sourceServerID": unheld, "replicationType": AGENTLESS_REPLICATION_TYPE}),
        )
        .await;
    assert_eq!(
        (status, error_code(&answer)),
        (404, "ResourceNotFoundException"),
        "the first call of a store nothing has called must be answered by this operation's own \
         contract, got {status} with {answer:?}"
    );
    assert_eq!(
        answer["message"].as_str(),
        Some(format!("{SOURCE_SERVER_KIND} with Id: '{unheld}' was not found").as_str()),
        "the refusal names the kind and the requested id, got {answer:?}"
    );

    for replication_type in refused_replication_types() {
        let (status, answer) = mgn
            .call(
                "UpdateSourceServerReplicationType",
                &json!({"sourceServerID": unheld, "replicationType": replication_type}),
            )
            .await;
        assert_eq!(
            (status, error_code(&answer)),
            (CONFLICT_STATUS, CONFLICT),
            "case {replication_type:?}: expected the conflict to outrank the not-found refusal, \
             got {status} with {answer:?}"
        );
    }

    let (status, page) = mgn
        .call(
            "DescribeSourceServers",
            &json!({"filters": {"sourceServerIDs": [unheld]}}),
        )
        .await;
    assert_eq!(
        (status, page["items"].as_array().map(Vec::len)),
        (200, Some(0)),
        "the refused id must never materialise as a source server, got {status} with {page:?}"
    );
}

/// An account this service holds no onboarding of is refused ahead of any source server
/// lookup and ahead of the replication type the request asks for, and records nothing.
#[tokio::test]
async fn an_uninitialized_account_is_refused() {
    let (mgn, server) = prepared().await;
    mgn.withdraw_initialization();

    for replication_type in REPLICATION_TYPES {
        let (status, answer) = mgn
            .call(
                "UpdateSourceServerReplicationType",
                &json!({"sourceServerID": server, "replicationType": replication_type}),
            )
            .await;
        assert_eq!(
            (status, error_code(&answer)),
            (400, "UninitializedAccountException"),
            "case {replication_type:?}: expected 400 UninitializedAccountException, got \
             {status} with {answer:?}"
        );
        assert_eq!(
            answer["message"].as_str(),
            Some("Account not initialized"),
            "case {replication_type:?}: the refusal carries the service's sentence, got \
             {answer:?}"
        );
    }

    // Even for a server the store holds: the gate is ahead of the lookup, and nothing was
    // recorded on it.
    let held = mgn
        .store()
        .lock()
        .source_servers
        .get(&server)
        .and_then(|held| held.replication_type.clone());
    assert_eq!(
        held, None,
        "a refused call records no replication type, got {held:?}"
    );
}
