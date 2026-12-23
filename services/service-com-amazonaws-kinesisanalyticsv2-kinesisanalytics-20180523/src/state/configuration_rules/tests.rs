// SPDX-License-Identifier: CC0-1.0

//! The rules a configuration a request would put an application on has to satisfy, driven end
//! to end over the wire this service speaks — with Amazon S3 mounted on the SAME engine where a
//! rule resolves an object through it, so every answer the decision reads is one S3's own
//! handlers gave.
//!
//! THE RULES, one test each:
//!
//! 1. a `MonitoringConfigurationUpdate` that asks for the DEFAULT configuration type cannot
//!    carry custom values as well: it is refused HTTP 400 `InvalidArgumentException`, and the
//!    application's version and monitoring configuration are exactly what they were.
//! 2. an application's configuration cannot have snapshots enabled while checkpointing is
//!    disabled: whichever request would leave it that way — the create, or an update, in one
//!    request or across several — is refused HTTP 400 `InvalidArgumentException`.
//! 3. the Amazon S3 object an application's code is read from has to be one the object store
//!    can serve at the bucket, key and object version the request names: a create or an update
//!    naming any other is refused HTTP 400 `InvalidArgumentException`, and the application
//!    keeps the code location it had.
//!
//! The rows of each table differ along what its rule generalises over: which custom member the
//! update carried and which configuration type it asked for; which of the two values is off and
//! which request wrote them; and whether the object, the key or the named version is the part
//! the store holds nothing for.
//!
//! The last test is the complement every one of them needs: where NOTHING is known — no Amazon
//! S3 is mounted to ask about the object — the request is SERVED, so what the rows above assert
//! is the store's own answer and not a blanket refusal.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::super::test_wire::{
    bucket_arn, call, create_application, create_body, create_bucket, describe_application,
    error_code, error_message, router, router_with_s3, stage_object, FLINK,
};

/// The bucket every object these suites stage lives in.
const BUCKET: &str = "kda-code-objects";

/// The key the staged code artifact is held under.
const CODE_KEY: &str = "artifacts/application.jar";

/// A version id of the form Amazon S3 answers for, that no upload of these suites ever
/// produced — the shape a client that remembers a version the key never had sends.
const UNHELD_VERSION: &str = "d41d8cd98f00b204e9800998ecf8427e";

/// The `FlinkApplicationConfigurationUpdate` carrying `monitoring`.
fn monitoring_update(monitoring: Value) -> Value {
    json!({
        "ApplicationConfigurationUpdate": {
            "FlinkApplicationConfigurationUpdate": {
                "MonitoringConfigurationUpdate": monitoring,
            },
        },
    })
}

/// An `UpdateApplication` body for `name` addressed to version `version`, carrying `update`.
fn update_body(name: &str, version: i64, update: &Value) -> Value {
    let mut body = json!({
        "ApplicationName": name,
        "CurrentApplicationVersionId": version,
    });
    for (member, value) in update
        .as_object()
        .expect("each row's update is a JSON object")
    {
        body[member] = value.clone();
    }
    body
}

/// What `DescribeApplication` reports for the monitoring configuration in force.
async fn reported_monitoring(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    describe_application(router, case, name).await["ApplicationConfigurationDescription"]
        ["FlinkApplicationConfigurationDescription"]["MonitoringConfigurationDescription"]
        .clone()
}

/// What `DescribeApplication` reports for the checkpoint configuration in force.
async fn checkpoint_description(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    describe_application(router, case, name).await["ApplicationConfigurationDescription"]
        ["FlinkApplicationConfigurationDescription"]["CheckpointConfigurationDescription"]
        .clone()
}

/// RULE 1: `ConfigurationTypeUpdate` `DEFAULT` forbids every custom monitoring value, and a
/// refused update leaves the version and the monitoring configuration as they were.
///
/// The rows differ along WHICH custom member the update carries beside the type, and along the
/// type itself: the same members under `CUSTOM`, and the type alone with no custom member, are
/// both served — so what the rule refuses is the COMBINATION and not either part of it.
#[tokio::test]
async fn custom_monitoring_values_are_refused_under_the_default_configuration_type() {
    // (case, the monitoring update, the error code expected, "" when served)
    let rows: [(&str, Value, &str); 6] = [
        (
            "DEFAULT with a metrics level",
            json!({"ConfigurationTypeUpdate": "DEFAULT", "MetricsLevelUpdate": "TASK"}),
            "InvalidArgumentException",
        ),
        (
            "DEFAULT with a log level",
            json!({"ConfigurationTypeUpdate": "DEFAULT", "LogLevelUpdate": "DEBUG"}),
            "InvalidArgumentException",
        ),
        (
            "DEFAULT with both custom values",
            json!({
                "ConfigurationTypeUpdate": "DEFAULT",
                "MetricsLevelUpdate": "OPERATOR",
                "LogLevelUpdate": "ERROR",
            }),
            "InvalidArgumentException",
        ),
        (
            "DEFAULT alone",
            json!({"ConfigurationTypeUpdate": "DEFAULT"}),
            "",
        ),
        (
            "CUSTOM with both custom values",
            json!({
                "ConfigurationTypeUpdate": "CUSTOM",
                "MetricsLevelUpdate": "TASK",
                "LogLevelUpdate": "DEBUG",
            }),
            "",
        ),
        (
            "custom values with no configuration type at all",
            json!({"MetricsLevelUpdate": "PARALLELISM"}),
            "",
        ),
    ];

    let refusal = "You are trying to provide custom values for the monitoring configuration. \
                   Please update using ConfigurationTypeUpdate as CUSTOM if you intend to use \
                   custom values for monitoring configuration.";
    for (index, (case, monitoring, expected)) in rows.into_iter().enumerate() {
        let router = router();
        let name = format!("monitoring-rule-{index}");
        let detail = create_application(&router, case, &create_body(&name, None)).await;
        let version = detail["ApplicationVersionId"]
            .as_i64()
            .unwrap_or_else(|| panic!("case {case:?}: expected a version, got {detail}"));
        let before = reported_monitoring(&router, case, &name).await;

        let (status, answered) = call(
            &router,
            "UpdateApplication",
            &update_body(&name, version, &monitoring_update(monitoring)),
        )
        .await;

        if expected.is_empty() {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be served, got {status} {answered}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, expected),
            "case {case:?}: expected 400 {expected}, got {status} {answered}"
        );
        assert_eq!(
            error_message(&answered),
            refusal,
            "case {case:?}: expected the custom-values refusal, got {answered}"
        );
        // A refused update changes nothing a later caller can see.
        let detail = describe_application(&router, case, &name).await;
        assert_eq!(
            (
                detail["ApplicationVersionId"].as_i64(),
                reported_monitoring(&router, case, &name).await,
            ),
            (Some(version), before),
            "case {case:?}: a refused update must leave the version and the monitoring \
             configuration as they were, got {detail}"
        );
    }
}

/// RULE 2: an UPDATE cannot leave an application taking snapshots with checkpointing off.
///
/// The rows differ along WHICH half of the pair the update writes — the checkpoint half of an
/// application whose snapshots are on, the snapshot half of one whose checkpointing is off —
/// along the configuration TYPE the update asks for, and along the runtime generation, which is
/// what the rule is bounded by. What the CREATE does with the same pair is pinned by
/// `tests/all/runtime_configuration_defaults.rs`, which is why no row here creates one.
#[tokio::test]
async fn an_update_cannot_leave_snapshots_enabled_while_checkpointing_is_off() {
    let refusal = "Checkpoints must be enabled if snapshots are enabled (starting from Flink \
                   1.15)";
    let checkpoints_off = json!({
        "ApplicationConfigurationUpdate": {
            "FlinkApplicationConfigurationUpdate": {
                "CheckpointConfigurationUpdate": {
                    "ConfigurationTypeUpdate": "CUSTOM",
                    "CheckpointingEnabledUpdate": false,
                },
            },
        },
    });
    let snapshots_on = json!({
        "ApplicationConfigurationUpdate": {
            "ApplicationSnapshotConfigurationUpdate": {"SnapshotsEnabledUpdate": true},
        },
    });
    let snapshots_enabled = json!({"ApplicationSnapshotConfiguration": {"SnapshotsEnabled": true}});
    let snapshots_enabled_without_checkpoints = json!({
        "ApplicationSnapshotConfiguration": {"SnapshotsEnabled": false},
        "FlinkApplicationConfiguration": {
            "CheckpointConfiguration": {
                "ConfigurationType": "CUSTOM",
                "CheckpointingEnabled": false,
            },
        },
    });

    // (case, the runtime, the create's configuration, the update, the code expected)
    let rows: [(&str, &str, Option<Value>, Value, &str); 5] = [
        (
            "an update turning checkpointing off while snapshots stay on",
            FLINK,
            Some(snapshots_enabled.clone()),
            checkpoints_off.clone(),
            "InvalidArgumentException",
        ),
        (
            "an update turning snapshots on while checkpointing stays off",
            FLINK,
            Some(snapshots_enabled_without_checkpoints),
            snapshots_on,
            "InvalidArgumentException",
        ),
        (
            "an update turning checkpointing off where snapshots are off",
            FLINK,
            Some(json!({
                "ApplicationSnapshotConfiguration": {"SnapshotsEnabled": false},
            })),
            checkpoints_off.clone(),
            "",
        ),
        (
            // Back to the DEFAULT type is back to checkpointing running, whatever the caller
            // set while the configuration was CUSTOM.
            "an update putting the checkpoint configuration back at DEFAULT",
            FLINK,
            Some(snapshots_enabled.clone()),
            json!({
                "ApplicationConfigurationUpdate": {
                    "FlinkApplicationConfigurationUpdate": {
                        "CheckpointConfigurationUpdate": {"ConfigurationTypeUpdate": "DEFAULT"},
                    },
                },
            }),
            "",
        ),
        (
            // A generation before the one the requirement starts at keeps its own rule.
            "the same update on Flink 1.13",
            "FLINK-1_13",
            Some(snapshots_enabled),
            checkpoints_off,
            "",
        ),
    ];

    for (index, (case, runtime, configuration, update, expected)) in rows.into_iter().enumerate() {
        let router = router();
        let name = format!("checkpoint-rule-{index}");
        let mut body = create_body(&name, configuration);
        body["RuntimeEnvironment"] = json!(runtime);
        let created = create_application(&router, case, &body).await;
        let version = created["ApplicationVersionId"]
            .as_i64()
            .unwrap_or_else(|| panic!("case {case:?}: expected a version, got {created}"));
        let before = checkpoint_description(&router, case, &name).await;
        let (status, answered) =
            call(&router, "UpdateApplication", &update_body(&name, version, &update)).await;

        if expected.is_empty() {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be served, got {status} {answered}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, expected),
            "case {case:?}: expected 400 {expected}, got {status} {answered}"
        );
        assert_eq!(
            error_message(&answered),
            refusal,
            "case {case:?}: expected the checkpoint refusal, got {answered}"
        );
        // A refused update leaves the version and the checkpoint configuration as they were.
        let detail = describe_application(&router, case, &name).await;
        assert_eq!(
            (
                detail["ApplicationVersionId"].as_i64(),
                checkpoint_description(&router, case, &name).await,
            ),
            (Some(version), before),
            "case {case:?}: a refused update must leave the version and the checkpoint \
             configuration as they were, got {detail}"
        );
    }
}

/// RULE 3: the code object has to be one the object store can serve, and a request naming any
/// other is refused with the key, the bucket and the version it named.
///
/// The rows differ along WHICH part of the address the store holds nothing for — the object
/// itself, a key beside it, or a version of an object that is there — and along which request
/// names it, the create or the update. The served rows are the complement: the staged object,
/// addressed with no version at all, is accepted by both.
#[tokio::test]
async fn an_application_reads_its_code_from_an_object_the_store_serves() {
    let router = router_with_s3();
    create_bucket(&router, BUCKET).await;
    stage_object(&router, BUCKET, CODE_KEY).await;

    // (case, the file key, the object version, refused)
    let rows: [(&str, &str, Option<&str>, bool); 4] = [
        ("the staged object, unpinned", CODE_KEY, None, false),
        (
            "a key the store holds nothing at",
            "artifacts/never-uploaded.jar",
            None,
            true,
        ),
        (
            "the staged object at a version it never had",
            CODE_KEY,
            Some(UNHELD_VERSION),
            true,
        ),
        (
            // A version id of all zeros is not one Amazon S3 ever issued, so the store answers
            // about the ADDRESS rather than serving the object: either way this service could
            // not get the object it was pointed at.
            "the staged object at an all-zero version id",
            CODE_KEY,
            Some("00000000000000000000000000000000"),
            true,
        ),
    ];

    for (index, (case, file_key, object_version, refused)) in rows.into_iter().enumerate() {
        let mut location = json!({"BucketARN": bucket_arn(BUCKET), "FileKey": file_key});
        if let Some(version) = object_version {
            location["ObjectVersion"] = json!(version);
        }
        let configuration = json!({
            "ApplicationCodeConfiguration": {
                "CodeContentType": "ZIPFILE",
                "CodeContent": {"S3ContentLocation": location},
            },
        });
        let expected_message = {
            let version = object_version
                .map(|version| format!(" with version id: {version}"))
                .unwrap_or_default();
            format!(
                "Please check the role provided or validity of S3 location you provided. We are \
                 unable to get the specified fileKey: {file_key} in the specified bucket: \
                 {BUCKET}{version}"
            )
        };

        // The CREATE half: it names the whole location.
        let created_name = format!("code-object-create-{index}");
        let (status, created) = call(
            &router,
            "CreateApplication",
            &create_body(&created_name, Some(configuration.clone())),
        )
        .await;
        if refused {
            assert_eq!(
                (status, error_code(&created).as_str()),
                (400, "InvalidArgumentException"),
                "case {case:?}: expected the create to be refused, got {status} {created}"
            );
            assert_eq!(
                error_message(&created),
                expected_message,
                "case {case:?}: expected the unreachable-code refusal, got {created}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} {created}"
            );
        }

        // The UPDATE half: the same address, written onto an application created on the staged
        // object, so what differs between the rows is only the address and not the request.
        let updated_name = format!("code-object-update-{index}");
        let staged = json!({
            "ApplicationCodeConfiguration": {
                "CodeContentType": "ZIPFILE",
                "CodeContent": {
                    "S3ContentLocation": {
                        "BucketARN": bucket_arn(BUCKET),
                        "FileKey": CODE_KEY,
                    },
                },
            },
        });
        let detail =
            create_application(&router, case, &create_body(&updated_name, Some(staged))).await;
        let version = detail["ApplicationVersionId"]
            .as_i64()
            .unwrap_or_else(|| panic!("case {case:?}: expected a version, got {detail}"));
        let mut code_update = json!({"FileKeyUpdate": file_key, "BucketARNUpdate": bucket_arn(BUCKET)});
        if let Some(object_version) = object_version {
            code_update["ObjectVersionUpdate"] = json!(object_version);
        }
        let (status, answered) = call(
            &router,
            "UpdateApplication",
            &update_body(
                &updated_name,
                version,
                &json!({
                    "ApplicationConfigurationUpdate": {
                        "ApplicationCodeConfigurationUpdate": {
                            "CodeContentUpdate": {"S3ContentLocationUpdate": code_update},
                        },
                    },
                }),
            ),
        )
        .await;
        if !refused {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be served, got {status} {answered}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "InvalidArgumentException"),
            "case {case:?}: expected the update to be refused, got {status} {answered}"
        );
        assert_eq!(
            error_message(&answered),
            expected_message,
            "case {case:?}: expected the unreachable-code refusal, got {answered}"
        );
        // A refused update leaves the application reading the object it was created on.
        let detail = describe_application(&router, case, &updated_name).await;
        let stored = &detail["ApplicationConfigurationDescription"]
            ["ApplicationCodeConfigurationDescription"]["CodeContentDescription"]
            ["S3ApplicationCodeLocationDescription"];
        assert_eq!(
            (
                detail["ApplicationVersionId"].as_i64(),
                stored["FileKey"].as_str(),
            ),
            (Some(version), Some(CODE_KEY)),
            "case {case:?}: a refused update must leave the code location as it was, got {detail}"
        );
    }
}

/// The complement RULE 3 needs: with NO Amazon S3 mounted, nothing answers for the object, so
/// nothing is established about it and the request is SERVED — which is what makes the refusals
/// above the object store's own answer rather than a blanket refusal.
///
/// It also pins the round trip: the code location a served create stored is the one a reader
/// reports, and an update of the object version moves it.
#[tokio::test]
async fn a_code_object_no_object_store_answers_for_is_served() {
    let case = "no object store to ask";
    let router = router();
    let name = "code-object-unanswered";
    let detail = create_application(
        &router,
        case,
        &create_body(
            name,
            Some(json!({
                "ApplicationCodeConfiguration": {
                    "CodeContentType": "ZIPFILE",
                    "CodeContent": {
                        "S3ContentLocation": {
                            "BucketARN": bucket_arn(BUCKET),
                            "FileKey": CODE_KEY,
                            "ObjectVersion": UNHELD_VERSION,
                        },
                    },
                },
            })),
        ),
    )
    .await;
    let version = detail["ApplicationVersionId"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a version, got {detail}"));

    let (status, answered) = call(
        &router,
        "UpdateApplication",
        &update_body(
            name,
            version,
            &json!({
                "ApplicationConfigurationUpdate": {
                    "ApplicationCodeConfigurationUpdate": {
                        "CodeContentUpdate": {
                            "S3ContentLocationUpdate": {"FileKeyUpdate": CODE_KEY},
                        },
                    },
                },
            }),
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the update to be served, got {status} {answered}"
    );
    // The object VERSION is the pin on the object: an update of the location naming none leaves
    // the application reading the object's current version.
    let stored = &answered["ApplicationDetail"]["ApplicationConfigurationDescription"]
        ["ApplicationCodeConfigurationDescription"]["CodeContentDescription"]
        ["S3ApplicationCodeLocationDescription"];
    assert_eq!(
        (
            stored["FileKey"].as_str(),
            stored.get("ObjectVersion").map(Value::to_string),
        ),
        (Some(CODE_KEY), None),
        "case {case:?}: expected the location to carry no object version, got {answered}"
    );
}

/// The operation record every accepted update writes, read back through
/// `DescribeApplicationOperation`: the reader reports the operation from the record the update
/// wrote, including the versions it moved the application between.
#[tokio::test]
async fn an_accepted_update_records_the_operation_its_reader_reports() {
    let case = "an update of an application that is not running";
    let router = router();
    let name = "update-operation-record";
    let detail = create_application(&router, case, &create_body(name, None)).await;
    let version = detail["ApplicationVersionId"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a version, got {detail}"));

    let (status, answered) = call(
        &router,
        "UpdateApplication",
        &update_body(
            name,
            version,
            &monitoring_update(json!({"ConfigurationTypeUpdate": "CUSTOM", "LogLevelUpdate": "WARN"})),
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the update to be served, got {status} {answered}"
    );
    let operation_id = answered["OperationId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected an OperationId, got {answered}"))
        .to_string();

    let (status, reported) = call(
        &router,
        "DescribeApplicationOperation",
        &json!({"ApplicationName": name, "OperationId": operation_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeApplicationOperation got {status} {reported}"
    );
    let details = &reported["ApplicationOperationInfoDetails"];
    assert_eq!(
        (
            details["Operation"].as_str(),
            details["OperationStatus"].as_str(),
            details["ApplicationVersionChangeDetails"]["ApplicationVersionUpdatedFrom"].as_i64(),
            details["ApplicationVersionChangeDetails"]["ApplicationVersionUpdatedTo"].as_i64(),
            details["StartTime"].is_null(),
            details["EndTime"].is_null(),
        ),
        (
            Some("UpdateApplication"),
            // An application that is not running has no job to restart, so its update is
            // complete when the call answers.
            Some("SUCCESSFUL"),
            Some(version),
            Some(version + 1),
            false,
            false,
        ),
        "case {case:?}: expected the stored operation record to be reported, got {reported}"
    );
}
