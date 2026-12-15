// SPDX-License-Identifier: CC0-1.0

//! The enumerated value sets this service judges a request by, held to the model this crate
//! is rendered from.
//!
//! # The rule
//!
//! An enumerated member of this service's inputs is judged against exactly the set its shape
//! declares in the model: every value that shape declares is TAKEN at the boundary and left
//! to the operation to decide on, and a value it does not declare is REFUSED there, naming
//! the member's position. The catalogs the handlers and [`super::STATED_BY_THE_SERVICE`] key
//! on (`crate::ops::types::<SHAPE>_VALUES`) are rendered from that same model, so each of
//! them states exactly the values its shape declares.
//!
//! # Why this module is tests only
//!
//! Nothing here runs in a served request: the boundary already judges each member against the
//! rendered schema, and the catalogs are already rendered beside it. What this module holds
//! is the check that the two halves and the model agree — the half a model refresh moves. The
//! crate's own catalogs and its behaviour are compared against the model file that ships in
//! `smithy-model/`, so a refresh that adds, drops or renames an enumerated value either shows
//! up as a failing case here or is carried through to the wire.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ops::types::{
    APPLICATION_MODE_VALUES, APPLICATION_RESTORE_TYPE_VALUES, APPLICATION_STATUS_VALUES,
    ARTIFACT_TYPE_VALUES, CODE_CONTENT_TYPE_VALUES, CONFIGURATION_TYPE_VALUES,
    INPUT_STARTING_POSITION_VALUES, KEY_TYPE_VALUES, LOG_LEVEL_VALUES, METRICS_LEVEL_VALUES,
    OPERATION_STATUS_VALUES, RECORD_FORMAT_TYPE_VALUES, RUNTIME_ENVIRONMENT_VALUES,
    SNAPSHOT_FORMAT_VALUES, SNAPSHOT_INITIATOR_OPERATION_VALUES, SNAPSHOT_INITIATOR_VALUES,
    SNAPSHOT_MODE_VALUES, SNAPSHOT_OPERATION_STATUS_VALUES, SNAPSHOT_OPERATION_VALUES,
    SNAPSHOT_STATUS_VALUES, STORAGE_LOCATION_TYPE_VALUES, URL_TYPE_VALUES,
};

/// This service's Smithy model, as it ships beside this crate. Read at test time rather than
/// embedded: it is megabytes of JSON that no served request needs.
const MODEL_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-kinesisanalyticsv2-kinesisanalytics-20180523.json"
);

/// The namespace every shape of this service's model is declared in, the prefix a shape id
/// carries before its name (`smithy_query(query="service_info")`).
const NAMESPACE: &str = "com.amazonaws.kinesisanalyticsv2#";

/// An IAM role ARN of the shape `ServiceExecutionRole` takes, so a request a case drives is
/// turned away — when it is turned away at all — by what the case is about rather than by
/// this member.
const ROLE: &str = "arn:aws:iam::000000000000:role/kda-service-role";

/// A KMS key of the caller's own, one of the forms `ApplicationEncryptionConfiguration$KeyId`
/// takes ("The key ARN, key ID, alias ARN, or alias name of the KMS key used for encryption
/// at rest").
const CUSTOMER_KEY: &str =
    "arn:aws:kms:us-east-1:000000000000:key/11111111-2222-3333-4444-555555555555";

/// An S3 bucket ARN of the shape `BucketARN` takes.
const BUCKET: &str = "arn:aws:s3:::an-emulator-bucket";

/// The application every case names, stored or not: what each case is about is the VALUE a
/// member carries, so the resource around it never varies.
const APPLICATION: &str = "enum-probe";

/// The runtime a case that is not about `RuntimeEnvironment` names: one this API creates
/// applications on, so nothing about the runtime decides the case.
const RUNTIME: &str = "FLINK-1_20";

/// Every enumerated shape of this model, paired with the catalog this crate renders for it.
///
/// SOURCE of a row: the shape, read with
/// `smithy_query(query="shape", shape="<Shape>")`, and the generated
/// `crate::ops::types::<SHAPE>_VALUES` beside it. The MODEL's declaration is the authority —
/// a row states no values of its own, so nothing here can drift from the model and every row
/// is checked against the shipped model file rather than against a list written out here.
const CATALOGS: &[(&str, &[&str])] = &[
    ("ApplicationMode", APPLICATION_MODE_VALUES),
    ("ApplicationRestoreType", APPLICATION_RESTORE_TYPE_VALUES),
    ("ApplicationStatus", APPLICATION_STATUS_VALUES),
    ("ArtifactType", ARTIFACT_TYPE_VALUES),
    ("CodeContentType", CODE_CONTENT_TYPE_VALUES),
    ("ConfigurationType", CONFIGURATION_TYPE_VALUES),
    ("InputStartingPosition", INPUT_STARTING_POSITION_VALUES),
    ("KeyType", KEY_TYPE_VALUES),
    ("LogLevel", LOG_LEVEL_VALUES),
    ("MetricsLevel", METRICS_LEVEL_VALUES),
    ("OperationStatus", OPERATION_STATUS_VALUES),
    ("RecordFormatType", RECORD_FORMAT_TYPE_VALUES),
    ("RuntimeEnvironment", RUNTIME_ENVIRONMENT_VALUES),
    ("SnapshotFormat", SNAPSHOT_FORMAT_VALUES),
    ("SnapshotInitiator", SNAPSHOT_INITIATOR_VALUES),
    (
        "SnapshotInitiatorOperation",
        SNAPSHOT_INITIATOR_OPERATION_VALUES,
    ),
    ("SnapshotMode", SNAPSHOT_MODE_VALUES),
    ("SnapshotOperation", SNAPSHOT_OPERATION_VALUES),
    ("SnapshotOperationStatus", SNAPSHOT_OPERATION_STATUS_VALUES),
    ("SnapshotStatus", SNAPSHOT_STATUS_VALUES),
    ("StorageLocationType", STORAGE_LOCATION_TYPE_VALUES),
    ("UrlType", URL_TYPE_VALUES),
];

/// The enumerated shapes no input member of this model reaches, so no request can carry a
/// value of them and there is nothing for the boundary to judge: `ApplicationStatus` is
/// REPORTED — it is the status this service puts an application in, read off
/// `ApplicationDetail` and `ApplicationSummary` and never taken from a request.
const REPORTED_ONLY: &[&str] = &["ApplicationStatus"];

/// One enumerated member of an input: the shape it targets, the operation and the member
/// POSITION a refusal of it states, and the request that carries `value` there.
struct Row {
    /// The enumerated shape the member targets, as [`CATALOGS`] names it.
    shape: &'static str,
    /// The operation whose input carries the member.
    operation: &'static str,
    /// The position the boundary states the member at, as the refusal spells it — the
    /// member path a clause quotes after `at '`. A member inside a list is stated at that
    /// position with the element's index after it, so a case matches the position as a
    /// PREFIX.
    path: &'static str,
    /// The request carrying `value` at [`Row::path`], with every other member of the request
    /// a value the boundary takes.
    body: fn(&str) -> Value,
}

/// A `CreateApplication` request carrying `configuration` as its `ApplicationConfiguration`.
fn configured(configuration: Value) -> Value {
    json!({
        "ApplicationName": APPLICATION,
        "RuntimeEnvironment": RUNTIME,
        "ApplicationMode": "STREAMING",
        "ServiceExecutionRole": ROLE,
        "ApplicationConfiguration": configuration,
    })
}

/// An `ImportSnapshot` request carrying `source_type` as the kind of location it reads from
/// and `format` as the format of the data there.
fn import(source_type: &str, format: &str) -> Value {
    json!({
        "SnapshotName": "imported-snapshot",
        "SnapshotFormat": format,
        "ImportSourceConfiguration": {
            "SourceType": source_type,
            "ImportRoleArn": ROLE,
            "SourceS3PrefixLocation": {"BucketARN": BUCKET, "KeyPrefix": "savepoints/"},
        },
    })
}

/// Every enumerated member of this model's inputs, one row each.
///
/// The rows span the FORMS such a member takes: a top-level member of a create, a member
/// nested in a configuration block, a member of a structure inside a list, a member of a
/// request that starts an application, and the filters a listing narrows its page by —
/// including filters of operations this crate still answers `501` for, which the boundary
/// judges before any handler runs.
fn rows() -> Vec<Row> {
    vec![
        Row {
            shape: "ApplicationMode",
            operation: "CreateApplication",
            path: "applicationMode",
            body: |value| {
                json!({
                    "ApplicationName": APPLICATION,
                    "RuntimeEnvironment": RUNTIME,
                    "ApplicationMode": value,
                    "ServiceExecutionRole": ROLE,
                })
            },
        },
        Row {
            shape: "RuntimeEnvironment",
            operation: "CreateApplication",
            path: "runtimeEnvironment",
            body: |value| {
                json!({
                    "ApplicationName": APPLICATION,
                    "RuntimeEnvironment": value,
                    "ServiceExecutionRole": ROLE,
                })
            },
        },
        Row {
            shape: "CodeContentType",
            operation: "CreateApplication",
            path: "applicationConfiguration.applicationCodeConfiguration.codeContentType",
            body: |value| {
                configured(json!({
                    "ApplicationCodeConfiguration": {
                        "CodeContentType": value,
                        "CodeContent": {"TextContent": "-- the application's code"},
                    }
                }))
            },
        },
        Row {
            shape: "ConfigurationType",
            operation: "CreateApplication",
            path: "applicationConfiguration.flinkApplicationConfiguration.monitoringConfiguration\
                   .configurationType",
            body: |value| {
                configured(json!({
                    "FlinkApplicationConfiguration": {
                        "MonitoringConfiguration": {"ConfigurationType": value}
                    }
                }))
            },
        },
        Row {
            shape: "MetricsLevel",
            operation: "CreateApplication",
            path: "applicationConfiguration.flinkApplicationConfiguration.monitoringConfiguration\
                   .metricsLevel",
            body: |value| {
                configured(json!({
                    "FlinkApplicationConfiguration": {
                        "MonitoringConfiguration": {
                            "ConfigurationType": "CUSTOM",
                            "MetricsLevel": value,
                        }
                    }
                }))
            },
        },
        Row {
            shape: "LogLevel",
            operation: "CreateApplication",
            path: "applicationConfiguration.flinkApplicationConfiguration.monitoringConfiguration\
                   .logLevel",
            body: |value| {
                configured(json!({
                    "FlinkApplicationConfiguration": {
                        "MonitoringConfiguration": {
                            "ConfigurationType": "CUSTOM",
                            "LogLevel": value,
                        }
                    }
                }))
            },
        },
        Row {
            shape: "KeyType",
            operation: "CreateApplication",
            path: "applicationConfiguration.applicationEncryptionConfiguration.keyType",
            body: |value| {
                configured(json!({
                    "ApplicationEncryptionConfiguration": {
                        "KeyType": value,
                        "KeyId": CUSTOMER_KEY,
                    }
                }))
            },
        },
        Row {
            shape: "SnapshotMode",
            operation: "CreateApplication",
            path: "applicationConfiguration.applicationSnapshotConfiguration.snapshotMode",
            body: |value| {
                configured(json!({
                    "ApplicationSnapshotConfiguration": {
                        "SnapshotsEnabled": true,
                        "SnapshotMode": value,
                    }
                }))
            },
        },
        Row {
            shape: "ArtifactType",
            operation: "CreateApplication",
            path: "applicationConfiguration.zeppelinApplicationConfiguration\
                   .customArtifactsConfiguration",
            body: |value| {
                configured(json!({
                    "ZeppelinApplicationConfiguration": {
                        "CustomArtifactsConfiguration": [{
                            "ArtifactType": value,
                            "S3ContentLocation": {"BucketARN": BUCKET, "FileKey": "udf.jar"},
                        }]
                    }
                }))
            },
        },
        Row {
            shape: "RecordFormatType",
            operation: "CreateApplication",
            path: "applicationConfiguration.sqlApplicationConfiguration.inputs",
            body: |value| {
                configured(json!({
                    "SqlApplicationConfiguration": {
                        "Inputs": [{
                            "NamePrefix": "SOURCE_SQL_STREAM",
                            "KinesisStreamsInput": {
                                "ResourceARN":
                                    "arn:aws:kinesis:us-east-1:000000000000:stream/a-stream"
                            },
                            "InputSchema": {
                                "RecordFormat": {"RecordFormatType": value},
                                "RecordColumns": [{"Name": "COLUMN", "SqlType": "VARCHAR(16)"}],
                            },
                        }]
                    }
                }))
            },
        },
        Row {
            shape: "InputStartingPosition",
            operation: "DiscoverInputSchema",
            path: "inputStartingPositionConfiguration.inputStartingPosition",
            body: |value| {
                json!({
                    "ServiceExecutionRole": ROLE,
                    "ResourceARN": "arn:aws:kinesis:us-east-1:000000000000:stream/a-stream",
                    "InputStartingPositionConfiguration": {"InputStartingPosition": value},
                })
            },
        },
        Row {
            shape: "ApplicationRestoreType",
            operation: "StartApplication",
            path: "runConfiguration.applicationRestoreConfiguration.applicationRestoreType",
            body: |value| {
                json!({
                    "ApplicationName": APPLICATION,
                    "RunConfiguration": {
                        "ApplicationRestoreConfiguration": {"ApplicationRestoreType": value}
                    },
                })
            },
        },
        Row {
            shape: "UrlType",
            operation: "CreateApplicationPresignedUrl",
            path: "urlType",
            body: |value| json!({"ApplicationName": APPLICATION, "UrlType": value}),
        },
        Row {
            shape: "SnapshotFormat",
            operation: "ImportSnapshot",
            path: "snapshotFormat",
            body: |value| import("S3", value),
        },
        Row {
            shape: "StorageLocationType",
            operation: "ImportSnapshot",
            path: "importSourceConfiguration.sourceType",
            body: |value| import(value, "CANONICAL"),
        },
        Row {
            shape: "SnapshotInitiator",
            operation: "ListSnapshots",
            path: "snapshotInitiator",
            body: |value| json!({"SnapshotInitiator": value}),
        },
        Row {
            shape: "SnapshotInitiatorOperation",
            operation: "ListSnapshots",
            path: "snapshotInitiatorOperation",
            body: |value| json!({"SnapshotInitiatorOperation": value}),
        },
        Row {
            shape: "SnapshotStatus",
            operation: "ListSnapshots",
            path: "snapshotStatus",
            body: |value| json!({"SnapshotStatus": value}),
        },
        Row {
            shape: "SnapshotOperation",
            operation: "ListSnapshotOperations",
            path: "snapshotOperation",
            body: |value| json!({"SnapshotName": "a-snapshot", "SnapshotOperation": value}),
        },
        Row {
            shape: "SnapshotOperationStatus",
            operation: "ListSnapshotOperations",
            path: "snapshotOperationStatus",
            body: |value| {
                json!({"SnapshotName": "a-snapshot", "SnapshotOperationStatus": value})
            },
        },
        Row {
            shape: "OperationStatus",
            operation: "ListApplicationOperations",
            path: "operationStatus",
            body: |value| json!({"ApplicationName": APPLICATION, "OperationStatus": value}),
        },
    ]
}

/// Every enumerated shape this model declares, as (shape name, the values it declares).
///
/// Both spellings are read: a Smithy 2.0 `enum` shape, whose members carry
/// `smithy.api#enumValue`, and the older `smithy.api#enum` trait on a string shape.
fn modelled_enums() -> BTreeMap<String, BTreeSet<String>> {
    let model = std::fs::read_to_string(MODEL_PATH)
        .expect("the model this crate is rendered from ships beside it");
    let model: Value =
        serde_json::from_str(&model).expect("the model this crate is rendered from is JSON");
    let shapes = model["shapes"]
        .as_object()
        .expect("a Smithy model declares shapes")
        .clone();
    shapes
        .into_iter()
        .filter_map(|(id, shape)| {
            let declared: BTreeSet<String> = if let Some(values) =
                shape["traits"]["smithy.api#enum"].as_array()
            {
                values
                    .iter()
                    .filter_map(|entry| entry["value"].as_str().map(str::to_string))
                    .collect()
            } else if shape["type"].as_str() == Some("enum") {
                shape["members"]
                    .as_object()?
                    .values()
                    .filter_map(|member| {
                        member["traits"]["smithy.api#enumValue"]
                            .as_str()
                            .map(str::to_string)
                    })
                    .collect()
            } else {
                return None;
            };
            let name = id.strip_prefix(NAMESPACE)?.to_string();
            (!declared.is_empty()).then_some((name, declared))
        })
        .collect()
}

/// A router with this one service mounted on a fresh shared engine, the way the emulator
/// mounts it.
fn router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    // In-process tests sign with a placeholder key; signature verification is a front-door
    // setting, not part of what this module is about.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(Arc::new(
        engine::InMemoryEngine::new(),
    )));
    router
}

/// Call one operation over the wire this service speaks and return `(http status, body)`.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header(
            "x-amz-target",
            format!("KinesisAnalytics_20180523.{operation}"),
        )
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/us-east-1/kinesisanalytics/\
             aws4_request, SignedHeaders=host;x-amz-date, Signature=deadbeef",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, parsed)
}

/// The wire error code of an error body (`__type` on `awsJson1_1`), as a bare shape name.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The message of an error body, wherever this service's envelope carries it: a MODELLED
/// exception declares `Message`, the boundary's own refusal `message`.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The clause a boundary refusal of `value` at `path` states, as far as the position: the
/// element index of a member inside a list follows it, so this is matched as a prefix.
fn quoted_at(value: &str, path: &str) -> String {
    format!("Value '{value}' at '{path}")
}

/// The statuses an answer that REACHED the operation carries beside `200`: a modelled client
/// error (`400`), the one modelled conflict this service declares (`409`,
/// `ConcurrentModificationException`) and the `501` an operation still scaffolded answers
/// with. A boundary refusal is a `400` as well, which is why a case also reads the error code.
const SERVED_REFUSAL_STATUSES: &[u16] = &[400, 409, 501];

/// Whether `(status, body)` is the BOUNDARY turning the value at `path` away — HTTP 400
/// `ValidationException` quoting that position — rather than an operation deciding about a
/// value the boundary took.
fn refused_at_the_boundary(status: u16, body: &Value, value: &str, path: &str) -> bool {
    status == 400
        && error_code(body) == "ValidationException"
        && error_message(body).contains(&quoted_at(value, path))
}

/// RULE: each catalog this crate renders states exactly the values its shape declares in the
/// model, and every enumerated shape the model declares has one — so a value the model gains,
/// loses or renames cannot leave the catalogs the handlers and the refusal table key on
/// behind.
#[test]
fn every_catalog_states_the_values_its_shape_declares() {
    let declared = modelled_enums();

    for (shape, catalog) in CATALOGS {
        let modelled = declared.get(*shape).unwrap_or_else(|| {
            panic!("case {shape:?}: the model declares no enumerated shape by that name")
        });
        let rendered: BTreeSet<String> = catalog.iter().map(|v| (*v).to_string()).collect();
        assert_eq!(
            &rendered, modelled,
            "case {shape:?}: expected the catalog to state the values the model declares \
             ({modelled:?}), got {rendered:?}"
        );
    }

    let uncatalogued: Vec<&str> = declared
        .keys()
        .map(String::as_str)
        .filter(|shape| !CATALOGS.iter().any(|(named, _)| named == shape))
        .collect();
    assert!(
        uncatalogued.is_empty(),
        "case \"the model's enumerated shapes\": expected a catalog for each, got none for \
         {uncatalogued:?}"
    );

    // And each shape is classified: either an input member drives it below, or it is one this
    // service only ever REPORTS, so a shape the model gains cannot be left unjudged.
    for (shape, _) in CATALOGS {
        let driven = rows().iter().any(|row| row.shape == *shape);
        let reported = REPORTED_ONLY.contains(shape);
        assert!(
            driven != reported,
            "case {shape:?}: expected the shape to be driven by a row or named reported-only, \
             got driven={driven} reported_only={reported}"
        );
    }
}

/// RULE: every value an enumerated shape declares is TAKEN at the boundary — whatever the
/// operation then decides about it — and a value the shape does not declare is REFUSED
/// there with HTTP 400 `ValidationException`, naming the member's position and quoting the
/// value as the request wrote it.
///
/// Each row drives the whole set the MODEL declares for its shape, so a value added to the
/// model is carried to the wire by the same case rather than needing one of its own. The
/// rejected probes are a token no family of any of these shapes publishes and a declared
/// value in the wrong case, so a shape whose values differ only in case is still refused for
/// the right reason.
#[tokio::test]
async fn every_declared_value_is_taken_and_anything_else_is_refused() {
    let declared = modelled_enums();

    for (index, row) in rows().into_iter().enumerate() {
        let modelled = declared
            .get(row.shape)
            .unwrap_or_else(|| panic!("case {:?}: the model declares the shape", row.shape));
        // One engine per row, so what a row's requests leave behind cannot decide another
        // row's answer.
        let router = router();

        for value in modelled {
            let body = (row.body)(value);
            let (status, answered) = call(&router, row.operation, &body).await;
            assert!(
                !refused_at_the_boundary(status, &answered, value, row.path),
                "case {}${} = {value:?}: expected the boundary to take a value the model \
                 declares, got {status} {answered}",
                row.shape,
                row.path
            );
            // Taken means the request reached the operation: either it was served, or the
            // OPERATION decided about it and said so in one of the errors its model declares
            // — never the boundary's own refusal, and never a server failure. Every other
            // member of the row's request is a value the boundary takes, so a validation
            // refusal of any position means this row carries a value the boundary turned away.
            assert!(
                status == 200
                    || (SERVED_REFUSAL_STATUSES.contains(&status)
                        && error_code(&answered) != "ValidationException"),
                "case {}${} = {value:?}: expected the request to reach the operation, got \
                 {status} {answered}",
                row.shape,
                row.path
            );
        }

        let lowercased = modelled
            .iter()
            .next()
            .expect("an enumerated shape declares at least one value")
            .to_lowercase();
        for rejected in [format!("not-a-member-{index}"), lowercased] {
            // A declared value that is already lower case would make the probe a value the
            // shape declares, which is the other half of this rule rather than this one.
            if modelled.contains(&rejected) {
                continue;
            }
            let body = (row.body)(&rejected);
            let (status, answered) = call(&router, row.operation, &body).await;
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "ValidationException"),
                "case {}${} = {rejected:?}: expected the boundary to refuse a value the model \
                 does not declare, got {status} {answered}",
                row.shape,
                row.path
            );
            let message = error_message(&answered);
            assert!(
                message.contains(&quoted_at(&rejected, row.path)),
                "case {}${} = {rejected:?}: expected the refusal to quote the value at the \
                 member's position, got {message:?}",
                row.shape,
                row.path
            );
            assert!(
                message.contains("Member must satisfy enum value set:"),
                "case {}${} = {rejected:?}: expected the enumerated-member clause, got \
                 {message:?}",
                row.shape,
                row.path
            );
        }
    }
}
