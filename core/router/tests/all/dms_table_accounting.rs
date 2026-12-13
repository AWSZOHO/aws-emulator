// SPDX-License-Identifier: CC0-1.0

//! The per-table accounting a run of a DMS replication task reports, across two services on
//! one engine: Database Migration Service holds the task and its endpoints, and Amazon S3
//! holds the buckets those endpoints name.
//!
//! RULE: `DescribeTableStatistics` reports the WHOLE accounting of every table a task's run
//! covers — the change rows the run applied to the target table, what its resynchronisation
//! of validation mismatches attempted, fixed and failed together with the progress over
//! them, and the documented state of validation and of resync for the table, each derived
//! from the run and from the settings document the task runs with — so a member whose count
//! is zero or whose feature the task does not enable is REPORTED with that value rather than
//! left out of the entry. A caller reading the accounting can then tell "no change applied"
//! and "not enabled" from "not reported".
//!
//! Only a cross-service suite can pin this: the task, its endpoints and its statistics are
//! DMS's, and the objects its full load reads and writes are Amazon S3's, so a run that has
//! anything to account for is observable only with both mounted on one engine.
//!
//! The rows vary what the rule generalises over: whether the task's settings enable data
//! validation (the service defaults, a document that enables it, and a partial document that
//! names another section only), the migration type, how many tables the mappings select and
//! how many rows each holds, and a table the mappings select that the source does not hold at
//! all.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The router carrying both services, the two wires' request writers, the setup every run
// starts from and the poll loops that wait for what the clock owes — written once for the
// suites of this rule rather than copied into each.
use crate::dms_s3_full_load_harness::*;

/// The `ValidationState` and `ResyncState` of a table whose task enables neither feature, as
/// both members' docs publish it.
const NOT_ENABLED: &str = "Not enabled";

/// The `ValidationState` of a table whose records a validating task still owes validation.
const PENDING_RECORDS: &str = "Pending records";

/// The `ValidationState` of a table a validating task holds no record waiting validation
/// for.
const PENDING_VALIDATION: &str = "Pending validation";

/// Poll the task until it reports the `status` it is owed, and answer it.
async fn task_in_status(
    router: &MultiServiceRouter,
    case: &str,
    task_arn: &str,
    status: &str,
) -> Value {
    let deadline = tokio::time::Instant::now() + POLL_BUDGET;
    loop {
        let task = described_task(router, case, task_arn).await;
        if text(&task, "/Status") == status {
            return task;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the task never reached {status:?}, last {task}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One selection rule of a table-mappings document.
struct Rule {
    schema: &'static str,
    table: &'static str,
}

/// A table-mappings document carrying `rules` as its selection rules.
fn table_mappings(rules: &[Rule]) -> String {
    let rules: Vec<Value> = rules
        .iter()
        .enumerate()
        .map(|(index, rule)| {
            json!({
                "rule-type": "selection",
                "rule-id": (index + 1).to_string(),
                "rule-name": (index + 1).to_string(),
                "object-locator": { "schema-name": rule.schema, "table-name": rule.table },
                "rule-action": "include",
            })
        })
        .collect();
    json!({ "rules": rules }).to_string()
}

/// One source object a row stages: the table it belongs to and its rows.
struct Staged {
    schema: &'static str,
    table: &'static str,
    body: &'static str,
}

/// What a row expects of ONE table's accounting once the load has run.
struct Expected {
    schema: &'static str,
    table: &'static str,
    /// The rows the table's full load moved.
    rows: i64,
    /// The `ValidationState` the entry reports.
    validation_state: &'static str,
    /// The `ValidationPendingRecords` it reports.
    validation_pending: i64,
}

/// One row of the rule: a task of one migration type, carrying one settings document, over
/// one pair of Amazon S3 endpoints.
struct Row {
    case: &'static str,
    migration_type: &'static str,
    /// The `ReplicationTaskSettings` the create carries, or `None` for a task created with
    /// none at all.
    settings: Option<&'static str>,
    staged: &'static [Staged],
    rules: &'static [Rule],
    expected: &'static [Expected],
    /// The status the task reports once its load has finished, which the migration type
    /// decides.
    status_after_load: &'static str,
}

/// The accounting members every entry of a run of this emulator carries, whatever the row:
/// the applied-change counters and the resync counters a run that applied and resynced
/// nothing accounted for.
const ZERO_COUNTERS: &[&str] = &[
    "AppliedInserts",
    "AppliedDeletes",
    "AppliedUpdates",
    "AppliedDdls",
    "ResyncRowsAttempted",
    "ResyncRowsSucceeded",
    "ResyncRowsFailed",
];

/// RULE: every table a run covers is reported with its WHOLE accounting — the applied-change
/// counters, the resync counters and progress, and the validation and resync states the
/// task's own settings decide — rather than with those members left out.
#[tokio::test]
async fn a_runs_per_table_accounting_reports_every_member() {
    let rows: &[Row] = &[
        Row {
            case: "a full load created with no settings of its own",
            migration_type: "full-load",
            settings: None,
            staged: &[Staged {
                schema: "sales",
                table: "orders",
                body: "1,alice\n2,bob\n3,cleo\n",
            }],
            rules: &[
                Rule {
                    schema: "sales",
                    table: "orders",
                },
                Rule {
                    schema: "sales",
                    table: "archive",
                },
            ],
            expected: &[
                // A table the mappings select and the source holds nothing for is accounted
                // for too: the member set is reported, with nothing loaded.
                Expected {
                    schema: "sales",
                    table: "archive",
                    rows: 0,
                    validation_state: NOT_ENABLED,
                    validation_pending: 0,
                },
                Expected {
                    schema: "sales",
                    table: "orders",
                    rows: 3,
                    validation_state: NOT_ENABLED,
                    validation_pending: 0,
                },
            ],
            status_after_load: "stopped",
        },
        Row {
            case: "a full load whose settings enable data validation",
            migration_type: "full-load",
            settings: Some(r#"{"ValidationSettings":{"EnableValidation":true}}"#),
            staged: &[Staged {
                schema: "stock",
                table: "items",
                body: "a,1\nb,2\n",
            }],
            rules: &[
                Rule {
                    schema: "stock",
                    table: "items",
                },
                Rule {
                    schema: "stock",
                    table: "ledger",
                },
            ],
            expected: &[
                // Nothing of a table the source does not hold is waiting validation, so the
                // table itself is what waits.
                Expected {
                    schema: "stock",
                    table: "ledger",
                    rows: 0,
                    validation_state: PENDING_VALIDATION,
                    validation_pending: 0,
                },
                Expected {
                    schema: "stock",
                    table: "items",
                    rows: 2,
                    validation_state: PENDING_RECORDS,
                    validation_pending: 2,
                },
            ],
            status_after_load: "stopped",
        },
        Row {
            case: "a task that captures changes after its load, with a partial settings \
                   document naming another section",
            migration_type: "full-load-and-cdc",
            settings: Some(r#"{"Logging":{"EnableLogging":true}}"#),
            staged: &[Staged {
                schema: "web",
                table: "sessions",
                body: "s1\n",
            }],
            rules: &[Rule {
                schema: "web",
                table: "sessions",
            }],
            expected: &[Expected {
                schema: "web",
                table: "sessions",
                rows: 1,
                // The partial document named no validation setting, so the task keeps the
                // default: validation off.
                validation_state: NOT_ENABLED,
                validation_pending: 0,
            }],
            status_after_load: "running",
        },
        Row {
            case: "two tables selected by a pattern, validated",
            migration_type: "full-load",
            settings: Some(
                r#"{"ValidationSettings":{"EnableValidation":true,"ThreadCount":9}}"#,
            ),
            staged: &[
                Staged {
                    schema: "hr",
                    table: "people",
                    body: "1,ada\n2,ben\n3,cyd\n4,dee\n",
                },
                Staged {
                    schema: "hr",
                    table: "roles",
                    body: "admin\n",
                },
            ],
            rules: &[Rule {
                schema: "hr",
                table: "%",
            }],
            expected: &[
                Expected {
                    schema: "hr",
                    table: "people",
                    rows: 4,
                    validation_state: PENDING_RECORDS,
                    validation_pending: 4,
                },
                Expected {
                    schema: "hr",
                    table: "roles",
                    rows: 1,
                    validation_state: PENDING_RECORDS,
                    validation_pending: 1,
                },
            ],
            status_after_load: "stopped",
        },
    ];

    let router = emulator();
    let instance_arn = available_instance(&router, "the shared instance", "accounting-ri").await;

    // Every row's task is created and started before any of them is polled, so the spans the
    // clock owes them run side by side rather than one row's after another's.
    let mut started: Vec<(&Row, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let source_bucket = format!("dms-accounting-source-{index}");
        let target_bucket = format!("dms-accounting-target-{index}");
        bucket(&router, case, &source_bucket).await;
        bucket(&router, case, &target_bucket).await;
        for object in row.staged {
            let key = format!("{}/{}/LOAD00000001.csv", object.schema, object.table);
            stage(&router, case, &source_bucket, &key, Some("text/csv"), object.body).await;
        }

        let source_arn = s3_endpoint(
            &router,
            case,
            &format!("accounting-src-{index}"),
            "source",
            &source_bucket,
            None,
        )
        .await;
        let target_arn = s3_endpoint(
            &router,
            case,
            &format!("accounting-tgt-{index}"),
            "target",
            &target_bucket,
            None,
        )
        .await;

        let mut create = json!({
            "ReplicationTaskIdentifier": format!("accounting-task-{index}"),
            "SourceEndpointArn": source_arn,
            "TargetEndpointArn": target_arn,
            "ReplicationInstanceArn": instance_arn,
            "MigrationType": row.migration_type,
            "TableMappings": table_mappings(row.rules),
        });
        if let Some(settings) = row.settings {
            create["ReplicationTaskSettings"] = json!(settings);
        }
        let created = dms_ok(&router, case, "CreateReplicationTask", &create).await;
        let task_arn = text(&created, "/ReplicationTask/ReplicationTaskArn");
        started.push((row, task_arn));
    }

    for (row, task_arn) in &started {
        let case = row.case;
        task_in_status(&router, case, task_arn, "ready").await;
        dms_ok(
            &router,
            case,
            "StartReplicationTask",
            &json!({
                "ReplicationTaskArn": task_arn,
                "StartReplicationTaskType": "start-replication",
            }),
        )
        .await;
    }

    for (row, task_arn) in &started {
        let case = row.case;
        loaded_task(&router, case, task_arn).await;
        let task = task_in_status(&router, case, task_arn, row.status_after_load).await;
        assert_eq!(
            text(&task, "/Status"),
            row.status_after_load,
            "case {case:?}: expected the task to report {:?} once its load finished, got {task}",
            row.status_after_load
        );

        let statistics = dms_ok(
            &router,
            case,
            "DescribeTableStatistics",
            &json!({ "ReplicationTaskArn": task_arn }),
        )
        .await;
        let entries = statistics
            .pointer("/TableStatistics")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            entries.len(),
            row.expected.len(),
            "case {case:?}: expected one entry per selected table, got {statistics}"
        );

        for expected in row.expected {
            let entry = entries
                .iter()
                .find(|entry| {
                    text(entry, "/SchemaName") == expected.schema
                        && text(entry, "/TableName") == expected.table
                })
                .cloned()
                .unwrap_or(Value::Null);
            assert!(
                !entry.is_null(),
                "case {case:?}: expected an entry for {}.{}, got {statistics}",
                expected.schema,
                expected.table
            );
            assert_eq!(
                number(&entry, "/FullLoadRows"),
                Some(expected.rows),
                "case {case:?}: expected {}.{} to report {} loaded rows, got {entry}",
                expected.schema,
                expected.table,
                expected.rows
            );

            // Every counter the run accounted nothing for is REPORTED as that nothing.
            for member in ZERO_COUNTERS {
                assert_eq!(
                    number(&entry, &format!("/{member}")),
                    Some(0),
                    "case {case:?}: expected {}.{} to report {member} as 0, got {entry}",
                    expected.schema,
                    expected.table
                );
            }
            assert_eq!(
                entry.pointer("/ResyncProgress").and_then(Value::as_f64),
                Some(0.0),
                "case {case:?}: expected {}.{} to report ResyncProgress as 0.0, got {entry}",
                expected.schema,
                expected.table
            );
            assert_eq!(
                text(&entry, "/ResyncState"),
                NOT_ENABLED,
                "case {case:?}: expected {}.{} to report the documented resync state of a \
                 table no resync covers, got {entry}",
                expected.schema,
                expected.table
            );
            assert_eq!(
                (
                    text(&entry, "/ValidationState"),
                    number(&entry, "/ValidationPendingRecords"),
                ),
                (
                    expected.validation_state.to_string(),
                    Some(expected.validation_pending),
                ),
                "case {case:?}: expected {}.{} to report validation state {:?} with {} \
                 records pending, got {entry}",
                expected.schema,
                expected.table,
                expected.validation_state,
                expected.validation_pending
            );
        }
    }
}

/// RULE: a task that has not run has no per-table accounting at all, so the reporting
/// operation answers with no entry rather than with an entry carrying zeroed members.
#[tokio::test]
async fn a_task_that_has_never_run_reports_no_entry() {
    let case = "a task that was never started";
    let router = emulator();
    let instance_arn = available_instance(&router, case, "accounting-idle-ri").await;
    bucket(&router, case, "dms-accounting-idle-source").await;
    bucket(&router, case, "dms-accounting-idle-target").await;
    stage(
        &router,
        case,
        "dms-accounting-idle-source",
        "sales/orders/LOAD00000001.csv",
        Some("text/csv"),
        "1,alice\n",
    )
    .await;
    let source_arn = s3_endpoint(
        &router,
        case,
        "accounting-idle-src",
        "source",
        "dms-accounting-idle-source",
        None,
    )
    .await;
    let target_arn = s3_endpoint(
        &router,
        case,
        "accounting-idle-tgt",
        "target",
        "dms-accounting-idle-target",
        None,
    )
    .await;
    let created = dms_ok(
        &router,
        case,
        "CreateReplicationTask",
        &json!({
            "ReplicationTaskIdentifier": "accounting-idle-task",
            "SourceEndpointArn": source_arn,
            "TargetEndpointArn": target_arn,
            "ReplicationInstanceArn": instance_arn,
            "MigrationType": "full-load",
            "TableMappings": table_mappings(&[Rule {
                schema: "sales",
                table: "orders",
            }]),
        }),
    )
    .await;
    let task_arn = text(&created, "/ReplicationTask/ReplicationTaskArn");
    task_in_status(&router, case, &task_arn, "ready").await;

    let statistics = dms_ok(
        &router,
        case,
        "DescribeTableStatistics",
        &json!({ "ReplicationTaskArn": task_arn }),
    )
    .await;
    assert_eq!(
        statistics
            .pointer("/TableStatistics")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(0),
        "case {case:?}: expected no per-table accounting for a task that never ran, got \
         {statistics}"
    );
}
