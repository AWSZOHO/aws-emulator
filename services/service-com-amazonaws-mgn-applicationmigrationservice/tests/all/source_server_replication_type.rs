// SPDX-License-Identifier: CC0-1.0

//! mgn `UpdateSourceServerReplicationType`, end to end over HTTP.
//!
//! The rules under test:
//!
//! * The call RECORDS the `replicationType` it names on the source server it names,
//!   within the account it acts on, and answers that server's record as the store now
//!   holds it — every other member of the record unchanged. A later
//!   `DescribeSourceServers` reports the same value and selects the server by it, so the
//!   write is what every later reader sees, whichever of the modelled `ReplicationType`
//!   values it names and however often it is written.
//! * A `sourceServerID` the account holds no record of — including one ANOTHER account
//!   holds — is the modelled `ResourceNotFoundException` (404) and writes nothing; an
//!   account this service is not initialized for is the modelled
//!   `UninitializedAccountException` (400), refused ahead of any lookup.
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
    source_server_arn, SourceServer,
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

/// Every modelled `ReplicationType` value can be recorded, in any order and however
/// often: the call answers the record the store now holds, and a later read reports the
/// same value — so the answer is what was written and not what was sent.
#[tokio::test]
async fn every_modelled_replication_type_is_recorded_and_read_back() {
    let (mgn, server) = prepared().await;

    // Each value, then every value a second time in the reverse order: a row following a
    // row that already set it proves the write is idempotent, and reversing the order
    // proves no value is a one-way door.
    let mut sequence: Vec<&str> = REPLICATION_TYPES.to_vec();
    sequence.extend(REPLICATION_TYPES.iter().rev());
    sequence.extend(REPLICATION_TYPES.iter().rev());

    for (step, replication_type) in sequence.iter().enumerate() {
        let case = format!("step {step}: {replication_type}");
        let (status, body) = mgn
            .call(
                "UpdateSourceServerReplicationType",
                &json!({"sourceServerID": server, "replicationType": replication_type}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {body:?}"
        );
        assert_eq!(
            body["replicationType"],
            json!(replication_type),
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
            json!(replication_type),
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

    for replication_type in REPLICATION_TYPES {
        let (status, body) = mgn
            .call(
                "UpdateSourceServerReplicationType",
                &json!({"sourceServerID": server, "replicationType": replication_type}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {replication_type:?}: expected 200, got {status} with {body:?}"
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
                "case {replication_type:?}: {member} must be reported unchanged, got {body:?}"
            );
        }
    }
}

/// The write lands on the server the request named and on no other: a second server of
/// the same account keeps the replication type it held.
#[tokio::test]
async fn the_write_lands_on_the_named_server_only() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    let servers = seed_source_servers(&mgn, EMULATOR_ACCOUNT, 3);

    // One distinct value per server, cycling through the modelled values so the
    // assignment holds for however many the model declares.
    for (ordinal, server) in servers.iter().enumerate() {
        let replication_type = REPLICATION_TYPES[ordinal % REPLICATION_TYPES.len()];
        let (status, body) = mgn
            .call(
                "UpdateSourceServerReplicationType",
                &json!({"sourceServerID": server, "replicationType": replication_type}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {server:?}: expected 200, got {status} with {body:?}"
        );
    }

    for (ordinal, server) in servers.iter().enumerate() {
        let replication_type = REPLICATION_TYPES[ordinal % REPLICATION_TYPES.len()];
        let reported = described(&mgn, server).await;
        assert_eq!(
            reported["replicationType"],
            json!(replication_type),
            "case {server:?}: each server keeps its own replication type, got {reported:?}"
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
        let expected: Vec<String> = servers
            .iter()
            .enumerate()
            .filter(|(ordinal, _)| {
                REPLICATION_TYPES[ordinal % REPLICATION_TYPES.len()] == *replication_type
            })
            .map(|(_, server)| server.clone())
            .collect();
        assert_eq!(
            selected, expected,
            "case {replication_type:?}: the filter selects the servers holding that type, \
             got {page:?}"
        );
    }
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
        for replication_type in REPLICATION_TYPES {
            let (status, error_type, answer) = mgn
                .call_reporting_error_type(
                    "UpdateSourceServerReplicationType",
                    &json!({"sourceServerID": server, "replicationType": replication_type}),
                )
                .await;
            assert_eq!(
                (status, error_code(&answer)),
                (404, "ResourceNotFoundException"),
                "case {case:?} to {replication_type}: expected 404 ResourceNotFoundException, \
                 got {status} with {answer:?}"
            );
            assert_eq!(
                error_type.as_deref(),
                Some("ResourceNotFoundException"),
                "case {case:?} to {replication_type}: expected the x-amzn-errortype header to \
                 name the error shape, got {error_type:?}"
            );
            assert_eq!(
                answer["message"].as_str(),
                Some(format!("{SOURCE_SERVER_KIND} with Id: '{server}' was not found").as_str()),
                "case {case:?} to {replication_type}: the refusal names the kind and the \
                 requested id, got {answer:?}"
            );
            assert_eq!(
                answer["resourceId"].as_str(),
                Some(server.as_str()),
                "case {case:?} to {replication_type}: the refusal reports the requested id, \
                 got {answer:?}"
            );
            assert_eq!(
                answer["resourceType"].as_str(),
                Some(SOURCE_SERVER_KIND),
                "case {case:?} to {replication_type}: the refusal names the resource kind, \
                 got {answer:?}"
            );
        }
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

/// An account this service is not initialized for is refused ahead of any source server
/// lookup, and records nothing.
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
