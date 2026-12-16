// SPDX-License-Identifier: CC0-1.0

//! One name, one connector: the rule every mgn operation that STORES a connector name
//! holds to, over HTTP.
//!
//! THE RULES UNDER TEST:
//!
//! * Within an account a connector's name identifies the connector, compared EXACTLY, so
//!   a request that would leave two of the account's connectors under one name — a
//!   `CreateConnector` under a taken name AND an `UpdateConnector` renaming onto one — is
//!   refused with the modelled `ConflictException` (409,
//!   `smithy_query(query="shape",shape="ConflictException")`: `errorKind` client,
//!   `httpError` 409) carrying the condition's own `code`, and NOTHING is written: the
//!   connector the request named keeps the name it had and the holder keeps its id.
//! * A rename that takes the name from nobody is servable: a connector renamed to the
//!   name it already carries, a name differing from another connector's only in case
//!   (`ConnectorName` is compared exactly), and a name a `DeleteConnector` freed.
//! * The refusals are ordered by what the request can be answered about at all: a
//!   `connectorID` the account holds no record of is the modelled
//!   `ResourceNotFoundException` (404) even when the name the request asks for is taken,
//!   and a `ssmCommandConfig` the service does not accept is the modelled
//!   `ValidationException` (400) ahead of the name conflict.
//! * Every answer a connector is reported on carries `ssmCommandConfig` — the structure
//!   whose `s3OutputEnabled` and `cloudWatchOutputEnabled` are both `@required`
//!   (`smithy_query(query="shape",shape="ConnectorSsmCommandConfig")`) — so a connector
//!   created with no configuration reports both flags `false` rather than no member.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same
//! restJson1 deserialize → handle → serialize path a client drives, and reads the stored
//! name back through this service's own `ListConnectors`.
//!
//! The harness (`Mgn`, `error_code`) is the one `application_lifecycle.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn};

/// The modelled refusal a conflicting request carries, and its status.
const CONFLICT: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// The `code` the duplicate-connector-name condition carries, and the sentence the
/// service words it with: wholly fixed text that quotes no part of the request.
const NAME_TAKEN_CODE: &str = "ConnectorNameAlreadyExists";
const NAME_TAKEN_MESSAGE: &str = "Connector with the same name already exists.";

/// Well-formed `ssmInstanceID`s (`@length` 19..20, `@pattern`
/// `(^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$)`): one SSM instance runs one connector of
/// an account, so each connector a row creates needs its own.
const INSTANCES: [&str; 3] = [
    "i-0123456789abcdefg",
    "mi-0123456789abcdefg",
    "i-00000000000000000",
];

/// The name the SECOND connector of a row carries before it is renamed: a plain
/// `ConnectorName` no row below also uses.
const SECOND_NAME: &str = "second-connector";

/// A `connectorID` in the modelled `^connector-[0-9a-zA-Z]{17}$` shape that no create
/// here mints.
const UNKNOWN_CONNECTOR_ID: &str = "connector-zzzzzzzzzzzzzzzzz";

/// The names the rule is driven over: the class it generalises over, inside the modelled
/// `ConnectorName` (`@length` 1..256, `@pattern` `^[A-Za-z0-9_-]+$`) — a plain name, a
/// single character, the length maximum, digits only, and one carrying both punctuation
/// characters the pattern admits.
fn connector_names() -> Vec<(&'static str, String)> {
    vec![
        ("a plain name", "first-connector".to_string()),
        ("a single-character name", "c".to_string()),
        ("a name at the modelled maximum length", "n".repeat(256)),
        ("a name of digits only", "12345".to_string()),
        (
            "a name carrying an underscore and a hyphen",
            "Connector_2-prod".to_string(),
        ),
    ]
}

fn member(body: &Value, name: &str) -> String {
    body[name].as_str().unwrap_or("<absent>").to_string()
}

/// Create one connector, asserting the create was served, and answer its record.
async fn create(mgn: &Mgn, case: &str, name: &str, instance: &str) -> Value {
    let (status, created) = mgn
        .call(
            "CreateConnector",
            &json!({"name": name, "ssmInstanceID": instance}),
        )
        .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateConnector {name:?} expected 201, got {status} with {created:?}"
    );
    created
}

/// The connector `connector_id` names, as `ListConnectors` reports it.
async fn listed(mgn: &Mgn, case: &str, connector_id: &str) -> Value {
    let (status, page) = mgn
        .call(
            "ListConnectors",
            &json!({"filters": {"connectorIDs": [connector_id]}}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListConnectors expected 200, got {status} with {page:?}"
    );
    page["items"][0].clone()
}

/// Assert that `body` is the modelled duplicate-name conflict, worded as the service
/// words it.
fn assert_name_taken(case: &str, status: u16, body: &Value) {
    assert_eq!(
        (status, error_code(body)),
        (CONFLICT_STATUS, CONFLICT),
        "case {case:?}: a taken connector name must be {CONFLICT_STATUS} {CONFLICT}, got \
         {status} with {body:?}"
    );
    assert_eq!(
        body["code"].as_str(),
        Some(NAME_TAKEN_CODE),
        "case {case:?}: the refusal states the condition's code, got {:?}",
        body["code"]
    );
    assert_eq!(
        body["message"].as_str(),
        Some(NAME_TAKEN_MESSAGE),
        "case {case:?}: the refusal states the condition, got {:?}",
        body["message"]
    );
}

/// RULE: a name one of the account's connectors holds cannot be taken by another — not by
/// a create and not by a rename — and the refused request writes nothing.
#[tokio::test]
async fn a_taken_connector_name_is_refused_to_a_create_and_to_a_rename() {
    for (case, taken) in connector_names() {
        let mgn = Mgn::new();
        mgn.initialize().await;

        let holder = create(&mgn, case, &taken, INSTANCES[0]).await;
        let holder_id = member(&holder, "connectorID");

        // A create under the taken name mints nothing, whatever instance it names.
        let (status, refused) = mgn
            .call(
                "CreateConnector",
                &json!({"name": taken, "ssmInstanceID": INSTANCES[1]}),
            )
            .await;
        assert_name_taken(case, status, &refused);

        // A second connector, then a rename of it onto the taken name: the SAME rule, on
        // the operation that writes rather than mints.
        let second = create(&mgn, case, SECOND_NAME, INSTANCES[1]).await;
        let second_id = member(&second, "connectorID");
        let (status, refused) = mgn
            .call(
                "UpdateConnector",
                &json!({"connectorID": second_id, "name": taken}),
            )
            .await;
        assert_name_taken(case, status, &refused);

        // Nothing moved: the renamed connector keeps the name it had, and the holder is
        // still the one connector carrying the name.
        let after = listed(&mgn, case, &second_id).await;
        assert_eq!(
            after["name"].as_str(),
            Some(SECOND_NAME),
            "case {case:?}: a refused rename must leave the stored name alone, got {after:?}"
        );
        let holder_after = listed(&mgn, case, &holder_id).await;
        assert_eq!(
            holder_after["name"].as_str(),
            Some(taken.as_str()),
            "case {case:?}: the holder must keep the name, got {holder_after:?}"
        );
        let (_, page) = mgn.call("ListConnectors", &json!({})).await;
        let names: Vec<String> = page["items"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|item| member(item, "name"))
            .collect();
        assert_eq!(
            names,
            vec![taken.clone(), SECOND_NAME.to_string()],
            "case {case:?}: the account holds exactly the two connectors it created, got \
             {page:?}"
        );

        // A rename to the name the connector ALREADY carries takes the name from nobody,
        // so it is servable — and the connector's effective SSM output configuration is
        // reported on that answer like on every other.
        let (status, kept) = mgn
            .call(
                "UpdateConnector",
                &json!({"connectorID": second_id, "name": SECOND_NAME}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a connector keeping its own name expected 200, got {status} with \
             {kept:?}"
        );
        assert_eq!(
            kept["ssmCommandConfig"],
            json!({"s3OutputEnabled": false, "cloudWatchOutputEnabled": false}),
            "case {case:?}: a connector created with no configuration reports both required \
             flags false, got {:?}",
            kept["ssmCommandConfig"]
        );
    }
}

/// RULE: the comparison is EXACT, so two names differing only in case are two names — a
/// create and a rename may each take one.
#[tokio::test]
async fn connector_names_differing_only_in_case_are_two_names() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    let lower = create(&mgn, "lower case", "prod-connector", INSTANCES[0]).await;
    let upper = create(&mgn, "upper case", "PROD-CONNECTOR", INSTANCES[1]).await;
    assert_ne!(
        member(&lower, "connectorID"),
        member(&upper, "connectorID"),
        "two names differing in case are two connectors, got {lower:?} and {upper:?}"
    );

    let third = create(&mgn, "mixed case", "Prod-Connector", INSTANCES[2]).await;
    let (status, renamed) = mgn
        .call(
            "UpdateConnector",
            &json!({"connectorID": member(&third, "connectorID"), "name": "pROD-cONNECTOR"}),
        )
        .await;
    assert_eq!(
        status, 200,
        "a rename to a case variant of another connector's name expected 200, got {status} \
         with {renamed:?}"
    );
    assert_eq!(
        renamed["name"].as_str(),
        Some("pROD-cONNECTOR"),
        "the rename must be stored, got {renamed:?}"
    );
}

/// RULE: a name no connector holds any more — one a delete freed — is a name a rename may
/// take; and the refusals a request can run into are ordered by what it can be answered
/// about at all.
#[tokio::test]
async fn a_freed_connector_name_is_available_and_the_refusals_are_ordered() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    let doomed = create(&mgn, "the connector to delete", "retired-name", INSTANCES[0]).await;
    let keeper = create(&mgn, "the connector to rename", SECOND_NAME, INSTANCES[1]).await;
    let doomed_id = member(&doomed, "connectorID");
    let keeper_id = member(&keeper, "connectorID");

    // While the name is held, the rename is refused.
    let (status, refused) = mgn
        .call(
            "UpdateConnector",
            &json!({"connectorID": keeper_id, "name": "retired-name"}),
        )
        .await;
    assert_name_taken("a held name", status, &refused);

    let (status, _) = mgn
        .call("DeleteConnector", &json!({"connectorID": doomed_id}))
        .await;
    assert_eq!(status, 204, "DeleteConnector expected 204, got {status}");

    // Once the record is gone the name identifies no connector, so the same rename is
    // served and every later read reports it.
    let (status, renamed) = mgn
        .call(
            "UpdateConnector",
            &json!({"connectorID": keeper_id, "name": "retired-name"}),
        )
        .await;
    assert_eq!(
        status, 200,
        "a rename onto a freed name expected 200, got {status} with {renamed:?}"
    );
    let after = listed(&mgn, "a freed name", &keeper_id).await;
    assert_eq!(
        after["name"].as_str(),
        Some("retired-name"),
        "the stored name must be the renamed one, got {after:?}"
    );

    // An id the account holds no record of is answered about the connector, not about the
    // name — even though another connector holds the name the request asks for.
    let (status, missing) = mgn
        .call(
            "UpdateConnector",
            &json!({"connectorID": UNKNOWN_CONNECTOR_ID, "name": "retired-name"}),
        )
        .await;
    assert_eq!(
        (status, error_code(&missing)),
        (404, "ResourceNotFoundException"),
        "an unknown connectorID must be 404 ResourceNotFoundException, got {status} with \
         {missing:?}"
    );

    // A configuration the service does not accept is refused ahead of the name conflict:
    // a request carrying BOTH is told about the member it carries wrongly.
    let third = create(&mgn, "the name holder", SECOND_NAME, INSTANCES[2]).await;
    assert_eq!(
        third["name"].as_str(),
        Some(SECOND_NAME),
        "the name the rename below conflicts with must be held, got {third:?}"
    );
    let (status, invalid) = mgn
        .call(
            "UpdateConnector",
            &json!({
                "connectorID": keeper_id,
                "name": SECOND_NAME,
                "ssmCommandConfig": {"s3OutputEnabled": true, "cloudWatchOutputEnabled": false},
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&invalid)),
        (400, "ValidationException"),
        "an unservable ssmCommandConfig must be 400 ValidationException, got {status} with \
         {invalid:?}"
    );
    let unchanged = listed(&mgn, "a refused configuration", &keeper_id).await;
    assert_eq!(
        unchanged["name"].as_str(),
        Some("retired-name"),
        "a refused update must leave the stored name alone, got {unchanged:?}"
    );
}
