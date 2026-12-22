// SPDX-License-Identifier: CC0-1.0

//! What a client's first WORKING call gets from the account-gated surface, with its own
//! `InitializeService` ahead of it and nothing else, end to end over HTTP.
//!
//! THE RULE UNDER TEST: an account whose onboarding this store HOLDS — the record
//! `InitializeService` writes — is answered by each operation's OWN contract and never by the
//! account refusal, so every operation whose model declares
//! `UninitializedAccountException` answers a request acting on that account by its OWN
//! contract from its first call after that onboarding: a `@paginated` read answers HTTP 200 with `items`
//! PRESENT as a list, the EMPTY list when the account holds nothing the request selects (and
//! no `nextToken`, nothing following an empty page), and an operation that addresses a
//! resource answers the refusal its own model declares for the condition it finds — this
//! service's `ResourceNotFoundException` (HTTP 404, the sentence naming the kind and the id,
//! `resourceId` the id asked for and `resourceType` that kind) for a typed id the account
//! holds no such resource under, and its `ConflictException` (HTTP 409, the sentence naming
//! the API called) for a request-level precondition that operation states. None of them
//! answers the account refusal, and an empty page is what the store holds rather than a
//! constant: the same reads report the records once the store holds some.
//!
//! The rows differ along what the rule generalises over: WHICH operation is called (five
//! `@paginated` reads across jobs, source servers, source-action jobs, source actions,
//! applications, waves, connectors, imports and exports; a read and a delete addressing a
//! source server by its typed id; and an update stating a precondition on the request), the
//! FORM of the request (members present or absent, each filter member of each read, an empty
//! and a filled id filter, a page size, a date window, the account named explicitly or left
//! to the signature), the ALPHABET of the id asked for across the modelled
//! `^s-[0-9a-zA-Z]{17}$` pattern, and the target value across the whole modelled
//! `ReplicationType` catalog.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and what the account holds is read
//! back through this service's own listings. The harness (`Mgn`, `error_code`, the account
//! constants) is the one `application_lifecycle.rs` defines, and the source-server seeding is
//! `source_server_post_migration_actions.rs`'s — nothing in this API registers a source
//! server (in AWS the replication agent does). That the gate refuses an account this
//! service holds NO record of — which is every account until its onboarding is recorded — is
//! the last test here, and over its own rows `account_gate_needs_onboarding.rs`.

use serde_json::{json, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::ops::types::REPLICATION_TYPE_VALUES;
use service_com_amazonaws_mgn_applicationmigrationservice::state::AGENTLESS_REPLICATION_TYPE;

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT};
use crate::remote_source_action_parameter_prefix::MANAGED_PREFIX;
use crate::source_server_post_migration_actions::seed_source_servers;

/// The refusal a request on the account this emulator serves must never be answered with,
/// the status the model states for it
/// (`smithy_query(query="operation",operation="DescribeJobs")`:
/// `UninitializedAccountException`, `httpError` 400) and the one fixed sentence this service
/// words it with.
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;
const UNINITIALIZED_MESSAGE: &str = "Account not initialized";

/// The modelled refusal for a typed id the account holds no resource under, and its status
/// (`smithy_query(query="shape",shape="ResourceNotFoundException")`: `httpError` 404).
const NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The modelled refusal for a request whose target value an API may not set, and its status
/// (`smithy_query(query="shape",shape="ConflictException")`: `httpError` 409).
const CONFLICT: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// How this service names the source server kind in a not-found refusal — in `resourceType`
/// and in the sentence alike: the API spells this kind out in words wherever it talks about
/// the resource (`smithy_query(query="doc",shape="DeleteSourceServer")`: "Deletes a single
/// source server by ID").
const SOURCE_SERVER_KIND: &str = "Source server";

/// The namespace this service's front end declares its shapes under, which the body's
/// `__type` discriminator carries ahead of the shape's name (see the crate's `service::wire`);
/// the `x-amzn-errortype` header carries the bare name.
const WIRE_NAMESPACE: &str = "com.amazon.mgn";

/// The model's `ReplicationType` values, in model order: the generated catalog rendered from
/// the enumeration shape itself (`smithy_query(query="shape",shape="ReplicationType")`), so a
/// model declaring a further value widens the rows below rather than leaving it untested.
const REPLICATION_TYPES: &[&str] = REPLICATION_TYPE_VALUES;

/// A date inside the modelled `ISO8601DatetimeString` pattern, for the `DescribeJobs` window
/// rows — far enough back that it selects every job a store could hold.
const WINDOW_START: &str = "2020-01-01T00:00:00Z";

/// The error SHAPE a refusal names: the bare name in the `x-amzn-errortype` header a client
/// resolves the shape from, and the same name fully qualified in the body's `__type`.
fn assert_error_shape(case: &str, error_type: Option<&str>, body: &Value, expected: &str) {
    assert_eq!(
        error_type,
        Some(expected),
        "case {case:?}: expected the x-amzn-errortype header to name {expected:?}, got \
         {error_type:?}"
    );
    let qualified = format!("{WIRE_NAMESPACE}#{expected}");
    assert_eq!(
        body["__type"].as_str(),
        Some(qualified.as_str()),
        "case {case:?}: expected the discriminator {qualified:?}, got {:?}",
        body["__type"]
    );
}

/// The `@paginated` reads this suite spans, as (case, operation, request): one row per
/// filter member of the reads the account gate fronts, plus a page size, a date window and
/// the account named explicitly — so what decides the answer is the account's record and the
/// operation's own contract and nothing else.
///
/// The filter members are the model's
/// (`smithy_query(query="shape",shape="DescribeJobsRequestFilters,
/// DescribeSourceServersRequestFilters,ListRemoteSourceActionJobsRequestFilters,
/// ListRemoteSourceActionsRequestFilters")`).
fn paginated_reads() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("DescribeJobs, no members", "DescribeJobs", json!({})),
        (
            "DescribeJobs, an empty jobIDs filter",
            "DescribeJobs",
            json!({"filters": {"jobIDs": []}}),
        ),
        (
            "DescribeJobs, a jobIDs filter naming a job nothing holds",
            "DescribeJobs",
            json!({"filters": {"jobIDs": ["mgnjob-00000000000000000"]}}),
        ),
        (
            "DescribeJobs, a date window and a page size",
            "DescribeJobs",
            json!({"filters": {"fromDate": WINDOW_START}, "maxResults": 1}),
        ),
        (
            "DescribeJobs, the served account named explicitly",
            "DescribeJobs",
            json!({"accountID": EMULATOR_ACCOUNT}),
        ),
        (
            "DescribeSourceServers, no members",
            "DescribeSourceServers",
            json!({}),
        ),
        (
            "DescribeSourceServers, filtered to the unarchived servers",
            "DescribeSourceServers",
            json!({"filters": {"isArchived": false}}),
        ),
        (
            "DescribeSourceServers, every id, application and state filter",
            "DescribeSourceServers",
            json!({
                "filters": {
                    "sourceServerIDs": ["s-00000000000000000"],
                    "applicationIDs": ["app-00000000000000000"],
                    "replicationTypes": [AGENTLESS_REPLICATION_TYPE],
                    "lifeCycleStates": [],
                },
                "maxResults": 1000,
            }),
        ),
        (
            "DescribeSourceServers, the served account named explicitly",
            "DescribeSourceServers",
            json!({"accountID": EMULATOR_ACCOUNT}),
        ),
        (
            "ListRemoteSourceActionJobs, no members",
            "ListRemoteSourceActionJobs",
            json!({}),
        ),
        (
            "ListRemoteSourceActionJobs, a filter naming a job nothing holds",
            "ListRemoteSourceActionJobs",
            json!({"filters": {"remoteSourceActionJobIDs": ["rsajob-00000000000000000"]}}),
        ),
        (
            "ListRemoteSourceActionJobs, an empty filter and a page size",
            "ListRemoteSourceActionJobs",
            json!({"filters": {"remoteSourceActionJobIDs": []}, "maxResults": 5}),
        ),
        (
            "ListRemoteSourceActions, no members",
            "ListRemoteSourceActions",
            json!({}),
        ),
        ("ListApplications, no members", "ListApplications", json!({})),
        ("ListWaves, no members", "ListWaves", json!({})),
        ("ListConnectors, no members", "ListConnectors", json!({})),
        ("ListImports, no members", "ListImports", json!({})),
        ("ListExports, a page size", "ListExports", json!({"maxResults": 10})),
    ]
}

/// The addressed-id refusals this suite spans, as (case, operation, request, the id asked
/// for): a read and a delete of a source server's post-migration actions, over ids differing
/// in their body alphabet inside the modelled `^s-[0-9a-zA-Z]{17}$` pattern.
///
/// `RemoveSourceServerAction` requires an `actionID` too
/// (`smithy_query(query="operation",operation="RemoveSourceServerAction")`: `ActionID`
/// length 1..64), so each of its rows carries one the server would have to hold.
fn addressed_refusals() -> Vec<(&'static str, &'static str, Value, &'static str)> {
    vec![
        (
            "ListSourceServerActions, an all-digit sourceServerID",
            "ListSourceServerActions",
            json!({"sourceServerID": "s-00000000000000000"}),
            "s-00000000000000000",
        ),
        (
            "ListSourceServerActions, an all-letter sourceServerID and a filter",
            "ListSourceServerActions",
            json!({"sourceServerID": "s-zzzzzzzzzzzzzzzzz", "filters": {"actionIDs": []}}),
            "s-zzzzzzzzzzzzzzzzz",
        ),
        (
            "ListSourceServerActions, a mixed-case sourceServerID and a page size",
            "ListSourceServerActions",
            json!({"sourceServerID": "s-A1b2C3d4E5f6G7h8I", "maxResults": 100}),
            "s-A1b2C3d4E5f6G7h8I",
        ),
        (
            "RemoveSourceServerAction, an all-digit sourceServerID",
            "RemoveSourceServerAction",
            json!({"sourceServerID": "s-00000000000000000", "actionID": "a"}),
            "s-00000000000000000",
        ),
        (
            "RemoveSourceServerAction, an all-letter sourceServerID",
            "RemoveSourceServerAction",
            json!({"sourceServerID": "s-zzzzzzzzzzzzzzzzz", "actionID": "installagent1"}),
            "s-zzzzzzzzzzzzzzzzz",
        ),
        (
            "RemoveSourceServerAction, a mixed-case sourceServerID, the served account named",
            "RemoveSourceServerAction",
            json!({
                "sourceServerID": "s-A1b2C3d4E5f6G7h8I",
                "actionID": "a1",
                "accountID": EMULATOR_ACCOUNT,
            }),
            "s-A1b2C3d4E5f6G7h8I",
        ),
    ]
}

/// The modelled `ReplicationType` values `UpdateSourceServerReplicationType` may NOT set:
/// every value of the catalog apart from the agentless one this API moves a server to.
fn refused_replication_types() -> Vec<&'static str> {
    REPLICATION_TYPES
        .iter()
        .copied()
        .filter(|value| *value != AGENTLESS_REPLICATION_TYPE)
        .collect()
}

/// The sentence the replication-type conflict carries, whose only variable part is the API
/// being called.
fn conflict_message(api: &str) -> String {
    format!(
        "API {api} not executed because server replication type is not valid for this API - see \
         API documentation for details"
    )
}

/// The `items` list an answer reports, or `None` when the member is absent or is no list at
/// all — the difference between an empty PAGE and an omitted member.
fn items(answer: &Value) -> Option<&Vec<Value>> {
    answer["items"].as_array()
}

/// RULE: every `@paginated` read the account gate fronts answers a client's first call on an
/// onboarded account with HTTP 200 and an `items` list — empty, because the store holds
/// nothing — and no `nextToken`, nothing following an empty page.
#[tokio::test]
async fn every_gated_read_answers_an_empty_page_on_a_first_call() {
    for (case, operation, body) in paginated_reads() {
        // A fresh emulator per row, with the client's own onboarding call and NO other call
        // ahead of the row's own: what the read is answered by is the record that call wrote.
        let mgn = Mgn::new();
        mgn.initialize().await;
        let (status, error_type, answer) = mgn.call_reporting_error_type(operation, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 on a client's first call, got {status} with {answer:?}"
        );
        assert_eq!(
            error_type, None,
            "case {case:?}: a served read carries no error-type header, got {error_type:?}"
        );
        assert_ne!(
            error_code(&answer),
            UNINITIALIZED,
            "case {case:?}: the account this emulator serves must never be told to onboard \
             itself, got {answer:?}"
        );
        assert_eq!(
            items(&answer).map(Vec::len),
            Some(0),
            "case {case:?}: expected items as the empty list, got {answer:?}"
        );
        assert!(
            answer["nextToken"].is_null(),
            "case {case:?}: an empty page has nothing following it, got {:?}",
            answer["nextToken"]
        );
    }
}

/// RULE: the empty page is what the store HOLDS, not a constant — the same reads, on the same
/// onboarded store, report the records once a client's own calls have placed some.
#[tokio::test]
async fn the_same_reads_report_the_records_the_store_holds() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    // Nothing in this API registers a source server, so the fleet the rows below read is
    // seeded, exactly as the sibling suites seed theirs.
    let servers = seed_source_servers(&mgn, EMULATOR_ACCOUNT, 2);

    let (status, described) = mgn.call("DescribeSourceServers", &json!({})).await;
    let reported: Vec<&str> = items(&described)
        .map(|items| {
            items
                .iter()
                .filter_map(|server| server["sourceServerID"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        (status, reported.as_slice()),
        (
            200,
            servers
                .iter()
                .map(String::as_str)
                .collect::<Vec<&str>>()
                .as_slice()
        ),
        "DescribeSourceServers must report the fleet the store holds, got {status} with \
         {described:?}"
    );

    // A job the client's own start records.
    let (status, started) = mgn
        .call("StartTest", &json!({"sourceServerIDs": [servers[0].clone()]}))
        .await;
    assert_eq!(
        status, 202,
        "StartTest expected 202 on a first call, got {status} with {started:?}"
    );
    let job_id = started["job"]["jobID"]
        .as_str()
        .unwrap_or_else(|| panic!("no jobID in {started:?}"))
        .to_string();
    let (status, jobs) = mgn
        .call("DescribeJobs", &json!({"filters": {"jobIDs": [job_id.clone()]}}))
        .await;
    let reported: Vec<&str> = items(&jobs)
        .map(|items| items.iter().filter_map(|job| job["jobID"].as_str()).collect())
        .unwrap_or_default();
    assert_eq!(
        (status, reported.as_slice()),
        (200, [job_id.as_str()].as_slice()),
        "DescribeJobs must report the job the start recorded, got {status} with {jobs:?}"
    );

    // And a source action job, whose own preconditions are two creates this service serves on
    // the same store.
    let (status, connector) = mgn
        .call(
            "CreateConnector",
            &json!({"name": "migration-connector", "ssmInstanceID": "i-0123456789abcdefg"}),
        )
        .await;
    assert_eq!(
        status, 201,
        "CreateConnector expected 201 on a first call, got {status} with {connector:?}"
    );
    let (status, action) = mgn
        .call(
            "CreateRemoteSourceAction",
            &json!({
                "name": "collect-inventory",
                "ssmParameterName": format!("{MANAGED_PREFIX}mgn-inventory"),
            }),
        )
        .await;
    assert_eq!(
        status, 201,
        "CreateRemoteSourceAction expected 201, got {status} with {action:?}"
    );
    let server_arn = described["items"][0]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("no arn in {described:?}"))
        .to_string();
    let (status, job) = mgn
        .call(
            "StartRemoteSourceActionJob",
            &json!({
                "remoteSourceActionArns": [action["arn"].clone()],
                "connectorArn": connector["arn"].clone(),
                "sourceServerArns": [server_arn],
            }),
        )
        .await;
    assert_eq!(
        status, 202,
        "StartRemoteSourceActionJob expected 202, got {status} with {job:?}"
    );
    let action_job_id = job["remoteSourceActionJob"]["remoteSourceActionJobID"]
        .as_str()
        .unwrap_or_else(|| panic!("no remoteSourceActionJobID in {job:?}"))
        .to_string();
    let (status, listed) = mgn.call("ListRemoteSourceActionJobs", &json!({})).await;
    let reported: Vec<&str> = items(&listed)
        .map(|items| {
            items
                .iter()
                .filter_map(|job| job["remoteSourceActionJobID"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        (status, reported.as_slice()),
        (200, [action_job_id.as_str()].as_slice()),
        "ListRemoteSourceActionJobs must report the job the start recorded, got {status} with \
         {listed:?}"
    );

    // The read a source server DOES hold is served too, which is what makes the refusals in
    // the next test follow the lookup rather than refuse every id of their kind.
    let (status, actions) = mgn
        .call(
            "ListSourceServerActions",
            &json!({"sourceServerID": servers[0].clone()}),
        )
        .await;
    assert_eq!(
        (status, items(&actions).map(Vec::len)),
        (200, Some(0)),
        "ListSourceServerActions on a server the account holds must be served, got {status} with \
         {actions:?}"
    );
}

/// RULE: an operation addressing a source server by its typed id answers an id the account
/// holds no server under with the modelled not-found refusal — naming the kind, quoting the id
/// asked for and reporting both in `resourceId` and `resourceType` — on a client's first call.
#[tokio::test]
async fn an_unheld_source_server_is_the_modeled_not_found_on_a_first_call() {
    for (case, operation, body, requested_id) in addressed_refusals() {
        let mgn = Mgn::new();
        mgn.initialize().await;
        let (status, error_type, answer) = mgn.call_reporting_error_type(operation, &body).await;
        assert_eq!(
            (status, error_code(&answer)),
            (NOT_FOUND_STATUS, NOT_FOUND),
            "case {case:?}: expected {NOT_FOUND_STATUS} {NOT_FOUND} on a client's first call, got \
             {status} with {answer:?}"
        );
        assert_error_shape(case, error_type.as_deref(), &answer, NOT_FOUND);
        let expected_message = format!("{SOURCE_SERVER_KIND} with Id: '{requested_id}' was not found");
        assert_eq!(
            answer["message"].as_str(),
            Some(expected_message.as_str()),
            "case {case:?}: expected the sentence {expected_message:?}, got {:?}",
            answer["message"]
        );
        assert_eq!(
            (
                answer["resourceId"].as_str(),
                answer["resourceType"].as_str()
            ),
            (Some(requested_id), Some(SOURCE_SERVER_KIND)),
            "case {case:?}: the refusal must report the id asked for and the kind, got {answer:?}"
        );
    }
}

/// RULE: a request-level precondition an operation states is answered by that operation's own
/// modelled refusal on a client's first call — for `UpdateSourceServerReplicationType`, a
/// target type it may not set is the modelled conflict and its sentence naming the API called,
/// whatever the `sourceServerID` names.
#[tokio::test]
async fn a_replication_type_this_api_may_not_set_is_the_conflict_on_a_first_call() {
    let refused_types = refused_replication_types();
    assert!(
        !refused_types.is_empty(),
        "the modelled values {REPLICATION_TYPES:?} must carry a value this API may not set"
    );
    let expected_message = conflict_message("UpdateSourceServerReplicationType");

    for replication_type in refused_types {
        // Two ids of the modelled shape, one the store holds a server under and one nothing
        // registered: the conflict is about the request, so both are answered with it.
        let mgn = Mgn::new();
        mgn.initialize().await;
        let held = seed_source_servers(&mgn, EMULATOR_ACCOUNT, 1)
            .into_iter()
            .next()
            .expect("one source server was seeded");
        for (case, server) in [
            ("a server the account holds", held.clone()),
            ("an id nothing registered", "s-zzzzzzzzzzzzzzzzz".to_string()),
        ] {
            let case = format!("{case}, to {replication_type}");
            let (status, error_type, answer) = mgn
                .call_reporting_error_type(
                    "UpdateSourceServerReplicationType",
                    &json!({"sourceServerID": server, "replicationType": replication_type}),
                )
                .await;
            assert_eq!(
                (status, error_code(&answer)),
                (CONFLICT_STATUS, CONFLICT),
                "case {case:?}: expected {CONFLICT_STATUS} {CONFLICT} on a client's first call, \
                 got {status} with {answer:?}"
            );
            assert_error_shape(&case, error_type.as_deref(), &answer, CONFLICT);
            assert_eq!(
                answer["message"].as_str(),
                Some(expected_message.as_str()),
                "case {case:?}: expected the sentence {expected_message:?}, got {:?}",
                answer["message"]
            );
        }
    }
}

/// RULE: the gate is what an account this service holds NO record of is answered about — so
/// every answer above follows from the record the client's own onboarding call wrote and not
/// from the gate being gone.
#[tokio::test]
async fn the_same_calls_are_the_account_refusal_once_no_record_is_held() {
    let reads = paginated_reads()
        .into_iter()
        .map(|(case, operation, body)| (case.to_string(), operation, body));
    let addressed = addressed_refusals()
        .into_iter()
        .map(|(case, operation, body, _)| (case.to_string(), operation, body));
    let updates = REPLICATION_TYPES.iter().map(|replication_type| {
        (
            format!("UpdateSourceServerReplicationType, to {replication_type}"),
            "UpdateSourceServerReplicationType",
            json!({
                "sourceServerID": "s-00000000000000000",
                "replicationType": replication_type,
            }),
        )
    });

    for (case, operation, body) in reads.chain(addressed).chain(updates) {
        let mgn = Mgn::new();
        mgn.withdraw_initialization();
        let (status, error_type, answer) = mgn.call_reporting_error_type(operation, &body).await;
        assert_eq!(
            (status, error_code(&answer)),
            (UNINITIALIZED_STATUS, UNINITIALIZED),
            "case {case:?}: an account with no record must be refused about the account, got \
             {status} with {answer:?}"
        );
        assert_error_shape(&case, error_type.as_deref(), &answer, UNINITIALIZED);
        assert_eq!(
            answer["message"].as_str(),
            Some(UNINITIALIZED_MESSAGE),
            "case {case:?}: expected the fixed sentence {UNINITIALIZED_MESSAGE:?}, got {:?}",
            answer["message"]
        );
    }
}
