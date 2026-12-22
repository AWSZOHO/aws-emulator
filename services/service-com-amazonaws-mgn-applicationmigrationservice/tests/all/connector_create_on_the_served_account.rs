// SPDX-License-Identifier: CC0-1.0

//! What `CreateConnector` answers a well-formed create on the account this emulator serves,
//! end to end over HTTP.
//!
//! THE RULE UNDER TEST: on an account this store holds the onboarding of, a well-formed
//! `CreateConnector` naming a `name` no connector
//! of that account currently holds is answered 201 with the stored record — the minted
//! `connectorID` and `arn`, the requested `name` and `ssmInstanceID`, the request's tag
//! container and the connector's effective `ssmCommandConfig` — whatever else the caller
//! has or has not called first. A name another of the account's connectors holds is the
//! modelled `ConflictException` (409, code `ConnectorNameAlreadyExists`) instead, and a name
//! a rename has freed is a name the account does not hold, so a create under it mints a
//! connector again.
//!
//! The rows differ along what the rule generalises over: the `name`'s alphabet and length
//! within the modelled `ConnectorName` (`@length` 1..256, `@pattern` `^[A-Za-z0-9_-]+$`),
//! the form of the `ssmInstanceID` (both `i-` and `mi-` branches of its `@pattern`), whether
//! the request carries tags, and whether it names an `ssmCommandConfig` at all
//! (`smithy_query(query="operation",operation="CreateConnector")`).
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → serialize path a client drives, and every created connector is
//! read back through `ListConnectors`. The harness (`Mgn`, `error_code`, the account
//! constant) is the one `application_lifecycle.rs` defines; what the gate answers an account
//! this service holds no onboarding of is `onboarding_is_recorded_not_assumed.rs`, and the
//! whole one-name-one-connector rule is `connector_name_uniqueness.rs`.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, REGION};

/// The status the model states for a successful create
/// (`smithy_query(query="operation",operation="CreateConnector")`: `http.code` 201).
const CREATED: u16 = 201;

/// The modelled refusal of a create under a name the account already holds, the status the
/// model states for that shape (`smithy_query(query="shape",shape="ConflictException")`:
/// `httpError` 409), the discriminator it carries and the fixed sentence it words — the
/// sentence names nothing the request carried.
const CONFLICT: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;
const NAME_ALREADY_EXISTS: &str = "ConnectorNameAlreadyExists";
const NAME_IN_USE_MESSAGE: &str = "Connector with the same name already exists.";

/// The `ssmCommandConfig` a connector whose create named none runs commands under: both of
/// the structure's `@required` flags off, and neither optional destination named.
fn defaulted_command_config() -> Value {
    json!({"s3OutputEnabled": false, "cloudWatchOutputEnabled": false})
}

/// `^connector-[0-9a-zA-Z]{17}$` — the model's `ConnectorID` pattern (`@length` 27..27).
fn is_connector_id(value: &str) -> bool {
    value.len() == 27
        && value.starts_with("connector-")
        && value["connector-".len()..]
            .chars()
            .all(|c| c.is_ascii_alphanumeric())
}

/// One create this suite drives: the case, the request body, and the `ssmCommandConfig` the
/// created connector must report.
struct Create {
    case: &'static str,
    body: Value,
    command_config: Value,
}

/// The creates the rule is stated over, each well formed and each naming a name and an SSM
/// instance no connector holds, so the only thing that can decide the answer is the
/// operation's own contract.
fn creates() -> Vec<Create> {
    vec![
        Create {
            case: "a managed instance, no tags and no command configuration",
            body: json!({
                "name": "migration-connector",
                "ssmInstanceID": "mi-00000000000000001",
            }),
            command_config: defaulted_command_config(),
        },
        Create {
            case: "an EC2 instance and a tag map",
            body: json!({
                "name": "Connector_2-EC2",
                "ssmInstanceID": "i-0abc123def456789a",
                "tags": {"env": "prod", "owner": "migration"},
            }),
            command_config: defaulted_command_config(),
        },
        Create {
            case: "the shortest name the model allows",
            body: json!({
                "name": "a",
                "ssmInstanceID": "mi-0000000000000000b",
                "tags": {},
            }),
            command_config: defaulted_command_config(),
        },
        Create {
            case: "the longest name the model allows",
            body: json!({
                "name": "N".repeat(256),
                "ssmInstanceID": "i-0000000000000000c",
            }),
            command_config: defaulted_command_config(),
        },
        Create {
            case: "a command configuration naming both destinations",
            body: json!({
                "name": "connector-with-outputs",
                "ssmInstanceID": "mi-0000000000000000d",
                "ssmCommandConfig": {
                    "s3OutputEnabled": true,
                    "outputS3BucketName": "command-output",
                    "cloudWatchOutputEnabled": true,
                    "cloudWatchLogGroupName": "/aws/mgn/commands",
                },
            }),
            command_config: json!({
                "s3OutputEnabled": true,
                "outputS3BucketName": "command-output",
                "cloudWatchOutputEnabled": true,
                "cloudWatchLogGroupName": "/aws/mgn/commands",
            }),
        },
        Create {
            case: "a command configuration with both outputs off",
            body: json!({
                "name": "connector-without-outputs",
                "ssmInstanceID": "i-0000000000000000e",
                "ssmCommandConfig": {"s3OutputEnabled": false, "cloudWatchOutputEnabled": false},
            }),
            command_config: defaulted_command_config(),
        },
    ]
}

/// The connector record a create must have stored: every member of the output shape, read
/// off the request.
fn assert_connector(case: &str, answered_by: &str, request: &Value, record: &Value) {
    let connector_id = record["connectorID"].as_str().unwrap_or_default();
    assert!(
        is_connector_id(connector_id),
        "case {case:?} ({answered_by}): connectorID must match the modelled ConnectorID \
         pattern, got {:?}",
        record["connectorID"]
    );
    assert_eq!(
        record["arn"].as_str(),
        Some(format!("arn:aws:mgn:{REGION}:{EMULATOR_ACCOUNT}:connector/{connector_id}").as_str()),
        "case {case:?} ({answered_by}): the ARN must address the minted connector, got {:?}",
        record["arn"]
    );
    assert_eq!(
        record["name"], request["name"],
        "case {case:?} ({answered_by}): the record must carry the requested name, got {:?}",
        record["name"]
    );
    assert_eq!(
        record["ssmInstanceID"], request["ssmInstanceID"],
        "case {case:?} ({answered_by}): the record must carry the requested instance, got {:?}",
        record["ssmInstanceID"]
    );
    let requested_tags = request
        .get("tags")
        .cloned()
        .unwrap_or_else(|| json!({}));
    assert_eq!(
        record["tags"], requested_tags,
        "case {case:?} ({answered_by}): the tag container must hold the request's tags, got {:?}",
        record["tags"]
    );
}

/// The connector of `connector_id` as `ListConnectors` reports it, or `None`.
async fn listed(mgn: &Mgn, case: &str, connector_id: &str) -> Option<Value> {
    let (status, body) = mgn.call("ListConnectors", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListConnectors expected 200, got {status} with {body:?}"
    );
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items array in {body:?}"))
        .iter()
        .find(|item| item["connectorID"].as_str() == Some(connector_id))
        .cloned()
}

/// RULE: a well-formed create of a name the account does not hold is answered 201 with
/// the stored record — with nothing but the client's own onboarding call ahead of it — and
/// that record is what `ListConnectors` reports afterwards.
#[tokio::test]
async fn a_well_formed_create_is_answered_with_the_stored_connector() {
    for create in creates() {
        let case = create.case;
        // A fresh emulator per row, with nothing but the onboarding call on it: the account
        // the request is signed for is the one that call recorded.
        let mgn = Mgn::new();
        mgn.initialize().await;
        let (status, created) = mgn.call("CreateConnector", &create.body).await;
        assert_eq!(
            status, CREATED,
            "case {case:?}: a well-formed create must be answered {CREATED}, got {status} with \
             {created:?}"
        );
        assert_connector(case, "the create", &create.body, &created);
        assert_eq!(
            created["ssmCommandConfig"], create.command_config,
            "case {case:?}: the create must report the configuration the connector runs \
             commands under, got {:?}",
            created["ssmCommandConfig"]
        );

        let connector_id = created["connectorID"].as_str().unwrap_or_default();
        let item = listed(&mgn, case, connector_id)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the created connector is not listed"));
        assert_connector(case, "the listing", &create.body, &item);
        assert_eq!(
            item["ssmCommandConfig"], create.command_config,
            "case {case:?}: the listing must report the stored configuration, got {:?}",
            item["ssmCommandConfig"]
        );
    }
}

/// RULE: a create under a name another of the account's connectors holds is the modelled
/// conflict; a name a rename has freed is a name the account does not hold, so a create
/// under it mints a connector again.
#[tokio::test]
async fn a_name_a_rename_freed_is_creatable_again() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    let held = "shared-connector-name";

    let case = "the first create of the name";
    let (status, first) = mgn
        .call(
            "CreateConnector",
            &json!({"name": held, "ssmInstanceID": "mi-00000000000000011"}),
        )
        .await;
    assert_eq!(
        status, CREATED,
        "case {case:?}: expected {CREATED}, got {status} with {first:?}"
    );
    let first_id = first["connectorID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no connectorID in {first:?}"))
        .to_string();

    let case = "a second create under the held name";
    let (status, refused) = mgn
        .call(
            "CreateConnector",
            &json!({"name": held, "ssmInstanceID": "mi-00000000000000012"}),
        )
        .await;
    assert_eq!(
        (status, error_code(&refused)),
        (CONFLICT_STATUS, CONFLICT),
        "case {case:?}: expected {CONFLICT_STATUS} {CONFLICT}, got {status} with {refused:?}"
    );
    assert_eq!(
        (refused["code"].as_str(), refused["message"].as_str()),
        (Some(NAME_ALREADY_EXISTS), Some(NAME_IN_USE_MESSAGE)),
        "case {case:?}: the refusal must carry the condition's code and sentence, got {refused:?}"
    );

    let case = "a create under a name a rename freed";
    let (status, renamed) = mgn
        .call(
            "UpdateConnector",
            &json!({"connectorID": first_id, "name": "renamed-connector"}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateConnector expected 200, got {status} with {renamed:?}"
    );
    let (status, third) = mgn
        .call(
            "CreateConnector",
            &json!({"name": held, "ssmInstanceID": "mi-00000000000000014"}),
        )
        .await;
    assert_eq!(
        status, CREATED,
        "case {case:?}: a name the account no longer holds must be creatable, got {status} with \
         {third:?}"
    );
    let third_id = third["connectorID"].as_str().unwrap_or_default();
    let item = listed(&mgn, case, third_id)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the created connector is not listed"));
    assert_eq!(
        item["name"].as_str(),
        Some(held),
        "case {case:?}: the listing must report the freed name on the new connector, got {item:?}"
    );
}
