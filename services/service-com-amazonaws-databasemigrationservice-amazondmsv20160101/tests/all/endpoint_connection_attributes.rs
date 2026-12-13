// SPDX-License-Identifier: CC0-1.0

//! `ExtraConnectionAttributes`: the name-value bag an endpoint carries, and the names DMS
//! accepts in it.
//!
//! The rule under test: every attribute of the bag names a SETTING of the endpoint's
//! engine — the settings that engine's own settings structure models, which is the set
//! `DescribeEndpointSettings` publishes for it — so a name that engine publishes no setting
//! under is refused with HTTP 400 `InvalidParameterValueException` and DMS's
//! unsupported-value sentence, on the create and on the modify alike, and nothing is
//! persisted. A setting is matched whichever of its two spellings the caller used: the
//! leading-capital one the model and the settings report carry, or the lower-camel one the
//! member docs write as a connection attribute.
//!
//! The rows span what the rule generalises over: which engine the endpoint runs (one per
//! settings family), which spelling the attribute uses, how many attributes the bag
//! carries and where in it the unsupported one sits, and whether the bag reaches DMS
//! through `CreateEndpoint` or `ModifyEndpoint`.
//!
//! Every case drives the real wire path through the router, so what is asserted is what a
//! client sees. The endpoint a refused create would have made is then looked for through
//! `DescribeEndpoints`, which answers for a filter selecting nothing the way DMS does: the
//! one error it models, not an empty page.

use serde_json::{json, Value};

use crate::migration_task_slice::{error_code, text, Emulator};

/// The error code DMS answers an attribute name the engine publishes no setting under.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The error code `DescribeEndpoints` answers a `Filters` selection that matches no
/// endpoint of the account.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundFault";

/// What `DescribeEndpoints` says when the `Filters` a request carried match no endpoint:
/// wholly fixed text for that error class.
const NO_ENDPOINT_MATCH: &str = "No Endpoints found matching provided filters";

/// The sentence DMS refuses an unsupported attribute name with. Fixed text around the one
/// variable part: the attribute NAME the request carried.
fn unsupported(name: &str) -> String {
    format!("Unsupported value '{name}' for extra connection attributes")
}

/// One bag a create carries, and what DMS must do with it.
struct Row {
    /// What this row varies.
    case: &'static str,
    /// The `EngineName` the endpoint runs.
    engine_name: &'static str,
    /// The `EndpointType` the request carries.
    endpoint_type: &'static str,
    /// The `ExtraConnectionAttributes` string the request carries.
    attributes: &'static str,
    /// The attribute name DMS must refuse the bag for, or `None` where the bag names only
    /// settings the engine publishes and the create must be served.
    refused: Option<&'static str>,
}

/// The attribute names below are settings of the engine's own settings structure
/// (`MySQLSettings`, `PostgreSQLSettings`, `OracleSettings`, `S3Settings`,
/// `KafkaSettings`, `RedshiftSettings`, `MongoDbSettings`), in both the spelling the model
/// carries and the lower-camel spelling those members' docs write as a connection
/// attribute ("Example: `eventsPollInterval=5;`"). The refused names are settings of
/// ANOTHER engine, or of none at all.
const ROWS: &[Row] = &[
    Row {
        case: "one attribute in the spelling the settings report carries",
        engine_name: "mysql",
        endpoint_type: "source",
        attributes: "EventsPollInterval=5",
        refused: None,
    },
    Row {
        case: "the lower-camel spelling the member doc writes, with a trailing semicolon",
        engine_name: "mysql",
        endpoint_type: "source",
        attributes: "eventsPollInterval=5;",
        refused: None,
    },
    Row {
        case: "several attributes of one engine in one bag",
        engine_name: "postgres",
        endpoint_type: "source",
        attributes: "pluginName=pglogical;slotName=dms_slot;heartbeatEnable=true",
        refused: None,
    },
    Row {
        case: "an attribute whose value carries its own equal sign",
        engine_name: "oracle",
        endpoint_type: "source",
        attributes: "addSupplementalLogging=Y;numberDataTypeScale=-2",
        refused: None,
    },
    Row {
        case: "an engine whose data store is not a database",
        engine_name: "s3",
        endpoint_type: "target",
        attributes: "bucketFolder=cdc;csvDelimiter=|",
        refused: None,
    },
    Row {
        case: "a streaming target's own settings",
        engine_name: "kafka",
        endpoint_type: "target",
        attributes: "includeControlDetails=true;messageMaxBytes=1000000",
        refused: None,
    },
    Row {
        case: "a name no engine publishes a setting under",
        engine_name: "mysql",
        endpoint_type: "source",
        attributes: "noSuchSettingName=whatever",
        refused: Some("noSuchSettingName"),
    },
    Row {
        case: "the unsupported name after a supported one",
        engine_name: "mysql",
        endpoint_type: "source",
        attributes: "afterConnectScript=SELECT 1;noSuchSettingName=whatever",
        refused: Some("noSuchSettingName"),
    },
    Row {
        case: "the first unsupported name of two",
        engine_name: "postgres",
        endpoint_type: "target",
        attributes: "firstUnknown=1;secondUnknown=2",
        refused: Some("firstUnknown"),
    },
    Row {
        case: "a setting another engine publishes but this one does not",
        engine_name: "mysql",
        endpoint_type: "source",
        attributes: "bucketFolder=cdc",
        refused: Some("bucketFolder"),
    },
    Row {
        case: "a database setting on an object-store endpoint",
        engine_name: "s3",
        endpoint_type: "target",
        attributes: "serverTimezone=UTC",
        refused: Some("serverTimezone"),
    },
    Row {
        case: "a MySQL setting on a Redshift endpoint",
        engine_name: "redshift",
        endpoint_type: "target",
        attributes: "serverTimezone=UTC",
        refused: Some("serverTimezone"),
    },
    Row {
        case: "an entry carrying no value at all",
        engine_name: "mongodb",
        endpoint_type: "source",
        attributes: "noSuchSettingName",
        refused: Some("noSuchSettingName"),
    },
];

#[tokio::test]
async fn an_attribute_the_engine_publishes_no_setting_under_is_refused_and_persists_nothing() {
    let emulator = Emulator::new();

    for (index, row) in ROWS.iter().enumerate() {
        let identifier = format!("eca-{index}");
        let request = json!({
            "EndpointIdentifier": identifier,
            "EndpointType": row.endpoint_type,
            "EngineName": row.engine_name,
            "ExtraConnectionAttributes": row.attributes,
        });
        let (status, response) = emulator.call("CreateEndpoint", &request).await;

        match row.refused {
            Some(name) => {
                assert_eq!(
                    (status, error_code(&response).as_str()),
                    (400, INVALID_PARAMETER_VALUE),
                    "case {:?}: expected the unsupported attribute to refuse the create, got \
                     {status} {response}",
                    row.case
                );
                assert_eq!(
                    text(&response, "/message"),
                    unsupported(name),
                    "case {:?}: expected DMS's unsupported-value sentence, got {response}",
                    row.case
                );

                // A refused create persists nothing, so the account holds no endpoint under
                // that identifier — and a `Filters` selection that matches nothing is the
                // one error the report models, not an empty page.
                let (status, report) = emulator
                    .call(
                        "DescribeEndpoints",
                        &json!({
                            "Filters": [{ "Name": "endpoint-id", "Values": [identifier] }],
                        }),
                    )
                    .await;
                assert_eq!(
                    (status, error_code(&report).as_str()),
                    (400, RESOURCE_NOT_FOUND),
                    "case {:?}: expected the refused endpoint to be held by nothing, got \
                     {status} {report}",
                    row.case
                );
                assert_eq!(
                    text(&report, "/message"),
                    NO_ENDPOINT_MATCH,
                    "case {:?}: expected the report's own sentence, got {report}",
                    row.case
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected the bag to be accepted, got {status} {response}",
                    row.case
                );
                assert_eq!(
                    text(&response, "/Endpoint/ExtraConnectionAttributes"),
                    row.attributes,
                    "case {:?}: expected the endpoint to carry the bag the request sent, got \
                     {response}",
                    row.case
                );

                // Read the accepted bag back through the report, so what is asserted is
                // what the account HOLDS rather than what the create echoed.
                let report = emulator
                    .ok(
                        row.case,
                        "DescribeEndpoints",
                        &json!({
                            "Filters": [{ "Name": "endpoint-id", "Values": [identifier] }],
                        }),
                    )
                    .await;
                assert_eq!(
                    text(&report, "/Endpoints/0/ExtraConnectionAttributes"),
                    row.attributes,
                    "case {:?}: expected the report to carry the stored bag, got {report}",
                    row.case
                );
            }
        }
    }
}

#[tokio::test]
async fn a_modify_holds_the_bag_to_the_engine_the_endpoint_runs_after_the_call() {
    let emulator = Emulator::new();

    // The engine the endpoint runs decides which names its bag may carry, and a modify may
    // change that engine in the same call: each row names the bag, the engine the call
    // supplies (when it supplies one) and what DMS must do with the pair.
    let rows: Vec<(&str, &str, Option<&str>, Option<&str>)> = vec![
        (
            "a setting of the engine the endpoint already runs",
            "afterConnectScript=SELECT 1",
            None,
            None,
        ),
        (
            "a name that engine publishes no setting under",
            "noSuchSettingName=1",
            None,
            Some("noSuchSettingName"),
        ),
        (
            "a setting of the engine the call switches to",
            "bucketFolder=cdc",
            Some("s3"),
            None,
        ),
        (
            "a setting of the engine the endpoint held, after switching engine",
            "afterConnectScript=SELECT 1",
            Some("s3"),
            Some("afterConnectScript"),
        ),
    ];

    for (index, (case, attributes, engine_name, refused)) in rows.into_iter().enumerate() {
        let identifier = format!("eca-modify-{index}");
        let created = emulator
            .ok(
                case,
                "CreateEndpoint",
                &json!({
                    "EndpointIdentifier": identifier,
                    "EndpointType": "source",
                    "EngineName": "mysql",
                }),
            )
            .await;
        let arn = text(&created, "/Endpoint/EndpointArn");

        let mut request = json!({
            "EndpointArn": arn,
            "ExtraConnectionAttributes": attributes,
        });
        if let Some(engine_name) = engine_name {
            request["EngineName"] = json!(engine_name);
        }
        let (status, response) = emulator.call("ModifyEndpoint", &request).await;

        match refused {
            Some(name) => {
                assert_eq!(
                    (status, error_code(&response).as_str()),
                    (400, INVALID_PARAMETER_VALUE),
                    "case {case:?}: expected the unsupported attribute to refuse the modify, \
                     got {status} {response}"
                );
                assert_eq!(
                    text(&response, "/message"),
                    unsupported(name),
                    "case {case:?}: expected DMS's unsupported-value sentence, got {response}"
                );

                // A refused modify leaves the endpoint as it was, bag included.
                let report = emulator
                    .ok(
                        case,
                        "DescribeEndpoints",
                        &json!({
                            "Filters": [{ "Name": "endpoint-arn", "Values": [arn] }],
                        }),
                    )
                    .await;
                assert_eq!(
                    report
                        .pointer("/Endpoints/0/ExtraConnectionAttributes")
                        .unwrap_or(&Value::Null),
                    &Value::Null,
                    "case {case:?}: expected the endpoint to carry no bag at all, got {report}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the bag to be accepted, got {status} {response}"
                );
                assert_eq!(
                    text(&response, "/Endpoint/ExtraConnectionAttributes"),
                    attributes,
                    "case {case:?}: expected the modified endpoint to carry the bag, got \
                     {response}"
                );
            }
        }
    }
}
