// SPDX-License-Identifier: CC0-1.0

//! The SEQUENCE of observations a client collects while it polls one export task to its
//! terminal status — the shape of loop every SDK waiter and runbook writes around
//! `DescribeExportTasks`.
//!
//! The rule under test: **a staged resource this service reports progress for is recorded in a
//! NON-TERMINAL status and advances through the status walk its model publishes, monotonically
//! and without regression, to the terminal status the client polls for — so a client that polls
//! the reporting operation from the moment the task was accepted collects MORE THAN ONE
//! observation, every pre-terminal one of which reports less than full progress, and only the
//! last of which reports a terminal status with the work it stands for really done.**
//!
//! Grounded in the model: `smithy_query(query="shape", shape="ExportTask")` documents `Status`
//! as "The progress status of the export task. The status can be one of the following:
//! CANCELED, CANCELING, COMPLETE, FAILED, IN_PROGRESS, STARTING", `PercentProgress` as "The
//! progress of the snapshot or cluster export task as a percentage", and `TaskStartTime` and
//! `TaskEndTime` as the instants the task started and ended — a task therefore has a start
//! distinct from its end and a progress value that is not a constant, and
//! `smithy_query(query="operation", operation="DescribeExportTasks")` is the report a client
//! reads all three from.
//!
//! The sibling suites pin the span itself
//! ([`crate::export_progression_is_observable`]) and the walk read off the instants the task
//! reports over every class of source ([`crate::export_progression_a_client_can_finish_reading`]);
//! this one pins the OBSERVATION LIST a polling client ends up with — how many entries it holds,
//! that its statuses never go backwards, and what each entry reports — which is what code that
//! distinguishes "export submitted" from "export finished" branches on.
//!
//! The rows differ along what the rule generalises over: the destination form (`S3Prefix` given
//! and omitted), how much of the source is exported (the whole of it and one database named by
//! `ExportOnly`), and WHICH published walk is polled (the export's own `STARTING` →
//! `IN_PROGRESS` → `COMPLETE`, and the `CANCELING` → `CANCELED` a cancellation starts).
//!
//! Nothing here sleeps outside its poll loop and no assertion is on how fast the host runs:
//! every wait is a loop over reporting calls with a generous deadline, and what is asserted is
//! the content and the order of what those calls answered.
//!
//! Amazon S3, IAM and KMS are mounted beside this service on ONE engine, exactly as the
//! assembled router mounts them, so each export resolves its destination, role and key against
//! the services that own them and the objects it wrote are counted through Amazon S3's own
//! `ListObjectsV2`.

use std::time::{Duration, Instant};

use service_com_amazonaws_rds_amazonrdsv19::state as st;
use smithy_server_runtime::MultiServiceRouter;
use tokio::time::sleep;

use crate::db_instances::{call, expect_ok, optional_text, text, REGION};
use crate::lifecycle_poll_loops::poll_until;
use crate::rds_s3_integration::{create_bucket, emulator, export_role_policy, kms, role, s3};

/// The master user the source instance is created with, and its password — test credentials,
/// and the only place in this suite they appear.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-99";

/// How long the collecting loop is given before this suite calls the task unsettleable.
/// Generous next to any span this service owes a transition, so a loaded host cannot fail it.
const POLL_DEADLINE: Duration = Duration::from_secs(20);

/// The gap between two reads of the collecting loop.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The statuses an export task has STOPPED in, as `ExportTask$Status` publishes them ("CANCELED
/// CANCELING COMPLETE FAILED IN_PROGRESS STARTING"): the three a client's poll loop ends on.
/// AWS publishes these values, so they are written out here rather than read from the crate
/// under test.
const STOPPED: [&str; 3] = ["CANCELED", "COMPLETE", "FAILED"];

/// `ExportTask$PercentProgress` of an export that finished: "the progress of the snapshot or
/// cluster export task as a percentage", all of it.
const FULL_PROGRESS: i32 = 100;

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// Where one status sits in the walk `ExportTask$Status` publishes: a task is set up, then
/// writes, then stops — and a cancellation accepted mid-walk winds the task down before it
/// stops. Two statuses of equal rank are the same stage; a LOWER rank after a higher one is a
/// regression, which no progression makes.
fn stage_of(case: &str, status: &str) -> u8 {
    match status {
        "STARTING" => 0,
        "IN_PROGRESS" => 1,
        "CANCELING" => 2,
        "CANCELED" | "COMPLETE" | "FAILED" => 3,
        other => panic!("case {case:?}: {other:?} is no status ExportTask$Status publishes"),
    }
}

/// One entry of the list a polling client collects: what one read of `DescribeExportTasks`
/// answered, beside how many objects the destination held under the task's prefix at that
/// moment.
#[derive(Debug)]
struct Observation {
    status: String,
    percent_progress: i32,
    objects: usize,
    /// Whether that read reported an end time for the task.
    ended: bool,
}

/// One row: the request's shape and which published walk the client polls.
struct Row {
    case: &'static str,
    /// `ExportTaskIdentifier`, distinct per row so no row can observe another's task.
    task: &'static str,
    /// `S3Prefix`, given or omitted.
    prefix: Option<&'static str>,
    /// `ExportOnly`, naming one database, or omitted for the whole source.
    export_only: Option<&'static str>,
    /// Whether the client CANCELS the task once it has seen it under way, which is the other
    /// walk this family publishes.
    cancel: bool,
    /// The status the walk this row polls ends in.
    stops_in: &'static str,
}

/// The rows: the destination form, how much of the source is exported, and the walk polled.
const ROWS: &[Row] = &[
    Row {
        case: "an export of the whole source at the root of the bucket",
        task: "emu-observed-export-plain",
        prefix: None,
        export_only: None,
        cancel: false,
        stops_in: "COMPLETE",
    },
    Row {
        case: "an export written under a prefix",
        task: "emu-observed-export-prefixed",
        prefix: Some("exports/nightly"),
        export_only: None,
        cancel: false,
        stops_in: "COMPLETE",
    },
    Row {
        case: "an export narrowed to one database",
        task: "emu-observed-export-narrowed",
        prefix: Some("exports"),
        export_only: Some("appdb"),
        cancel: false,
        stops_in: "COMPLETE",
    },
    Row {
        case: "an export a client cancels once it has seen it under way",
        task: "emu-observed-export-cancelled",
        prefix: None,
        export_only: None,
        cancel: true,
        stops_in: "CANCELED",
    },
];

/// The destination, the role and the key one export needs, each held by the service that owns
/// it, plus the snapshot ARN the exports below read.
struct Fixture {
    router: MultiServiceRouter,
    source_arn: String,
    bucket: &'static str,
    role_arn: String,
    key_id: String,
}

/// Provision the source DB instance, snapshot it, and create the destination bucket, the export
/// role and the encryption key — every wait a poll loop over reporting calls.
async fn fixture() -> Fixture {
    const INSTANCE: &str = "emu-observed-export-source";
    const SNAPSHOT: &str = "emu-observed-export-snapshot";
    const BUCKET: &str = "emu-observed-export-bucket";
    let case = "the export fixture";

    let (router, _engine) = emulator();
    expect_ok(
        case,
        call(
            &router,
            "CreateDBInstance",
            &params![
                "DBInstanceIdentifier" => INSTANCE,
                "Engine" => "mysql",
                "DBInstanceClass" => "db.t3.micro",
                "AllocatedStorage" => 20,
                "DBName" => "appdb",
                "MasterUsername" => MASTER_USER,
                "MasterUserPassword" => MASTER_PASSWORD,
            ],
        )
        .await,
    );
    let read_instance = params!["DBInstanceIdentifier" => INSTANCE];
    poll_until(
        case,
        "the source DB instance becoming available",
        || call(&router, "DescribeDBInstances", &read_instance),
        |status, body| {
            status == 200 && text(body, "DBInstanceStatus") == st::DB_INSTANCE_STATUS_AVAILABLE
        },
    )
    .await;
    expect_ok(
        case,
        call(
            &router,
            "CreateDBSnapshot",
            &params![
                "DBInstanceIdentifier" => INSTANCE,
                "DBSnapshotIdentifier" => SNAPSHOT,
            ],
        )
        .await,
    );
    let read_snapshot = params!["DBSnapshotIdentifier" => SNAPSHOT];
    let (settled, _polls) = poll_until(
        case,
        "the exported DB snapshot becoming available",
        || call(&router, "DescribeDBSnapshots", &read_snapshot),
        |status, body| status == 200 && text(body, "Status") == st::SNAPSHOT_STATUS_AVAILABLE,
    )
    .await;

    create_bucket(&router, BUCKET, REGION).await;
    let key_id = kms(&router)
        .create_key()
        .description("the export's encryption key")
        .send()
        .await
        .expect("the emulated KMS creates the export key")
        .key_metadata()
        .map(|metadata| metadata.key_id().to_string())
        .expect("the created key reports its id");
    let role_arn = role(
        &router,
        "emu-observed-export-role",
        st::EXPORT_SERVICE_PRINCIPAL,
        Some(export_role_policy(BUCKET)),
    )
    .await;

    Fixture {
        source_arn: text(&settled, "DBSnapshotArn"),
        bucket: BUCKET,
        role_arn,
        key_id,
        router,
    }
}

/// How many objects the destination holds under `prefix` right now, counted through Amazon S3's
/// own `ListObjectsV2` — the very call the client's loop makes beside each read.
async fn objects_under(router: &MultiServiceRouter, bucket: &str, prefix: &str) -> usize {
    s3(router)
        .list_objects_v2()
        .bucket(bucket)
        .prefix(prefix)
        .send()
        .await
        .expect("the emulated Amazon S3 lists the destination bucket")
        .contents()
        .len()
}

/// RULE: see the module docs — whatever the export's destination form, however much of the
/// source it covers and whichever published walk the client polls, the client collects more
/// than one observation, their statuses never go backwards, every pre-terminal one reports less
/// than full progress and no end time, and the last one reports the status that walk stops in.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_polling_client_collects_a_monotonic_progression_of_more_than_one_observation() {
    let fixture = fixture().await;

    for row in ROWS {
        let case = row.case;
        let mut request: Vec<(&str, String)> = params![
            "ExportTaskIdentifier" => row.task,
            "SourceArn" => fixture.source_arn,
            "S3BucketName" => fixture.bucket,
            "IamRoleArn" => fixture.role_arn,
            "KmsKeyId" => fixture.key_id,
        ]
        .to_vec();
        if let Some(prefix) = row.prefix {
            request.push(("S3Prefix", prefix.to_string()));
        }
        if let Some(only) = row.export_only {
            request.push(("ExportOnly.member.1", only.to_string()));
        }
        // The prefix the task's objects are written under, as `S3Prefix` documents it ("the
        // Amazon S3 bucket prefix to use as the file name and path of the exported data") and
        // the task's own identifier names them.
        let under = match row.prefix {
            Some(prefix) => format!("{prefix}/{}/", row.task),
            None => format!("{}/", row.task),
        };

        let started = expect_ok(case, call(&fixture.router, "StartExportTask", &request).await);
        let accepted = text(&started, "Status");
        assert!(
            !STOPPED.contains(&accepted.as_str()),
            "case {case:?}: an accepted export answers a status it has not stopped in, got \
             {accepted:?} in {started}"
        );

        // The loop a client writes: read the task, count what the destination holds under its
        // prefix, and stop as soon as the task reports a status it has stopped in.
        let describe = params!["ExportTaskIdentifier" => row.task];
        let deadline = Instant::now() + POLL_DEADLINE;
        let mut observations: Vec<Observation> = Vec::new();
        // Whether the row that cancels got its cancellation in: a client can only cancel a
        // task it still finds under way, which is itself what the rule promises it.
        let mut cancellation_accepted = false;
        loop {
            let reported = expect_ok(
                case,
                call(&fixture.router, "DescribeExportTasks", &describe).await,
            );
            let status = text(&reported, "Status");
            let percent_progress = text(&reported, "PercentProgress")
                .parse::<i32>()
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: PercentProgress must be a number, got {error} in {reported}")
                });
            observations.push(Observation {
                status: status.clone(),
                percent_progress,
                objects: objects_under(&fixture.router, fixture.bucket, &under).await,
                ended: optional_text(&reported, "TaskEndTime").is_some(),
            });
            if STOPPED.contains(&status.as_str()) {
                break;
            }
            if row.cancel && observations.len() == 1 {
                // The other walk this family publishes, asked for exactly as a client asks for
                // it: once the client has seen the task under way.
                let cancelled = expect_ok(
                    case,
                    call(
                        &fixture.router,
                        "CancelExportTask",
                        &params!["ExportTaskIdentifier" => row.task],
                    )
                    .await,
                );
                let accepted = text(&cancelled, "Status");
                assert_eq!(
                    accepted, "CANCELING",
                    "case {case:?}: an accepted cancellation answers CANCELING, got {accepted:?} \
                     in {cancelled}"
                );
                cancellation_accepted = true;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the task reached no status it stops in within {POLL_DEADLINE:?}, \
                 collected {observations:?}"
            );
            sleep(POLL_INTERVAL).await;
        }

        // 1. The client collected a PROGRESSION: more than the terminal observation alone.
        assert!(
            observations.len() >= 2,
            "case {case:?}: a polling client observes the task on its way before it observes it \
             stopped, so it collects at least two observations, got {observations:?}"
        );
        // 2. ...whose statuses never go backwards.
        for pair in observations.windows(2) {
            let (before, after) = (&pair[0], &pair[1]);
            assert!(
                stage_of(case, &before.status) <= stage_of(case, &after.status),
                "case {case:?}: a progression never regresses, got {:?} after {:?} in \
                 {observations:?}",
                after.status,
                before.status
            );
        }
        // 3. ...where every observation BEFORE the last reports a task still on its way: less
        //    than full progress, and no end time, since it had not ended.
        let (last, earlier) = observations
            .split_last()
            .expect("the loop above collected at least one observation");
        for observation in earlier {
            assert!(
                !STOPPED.contains(&observation.status.as_str()),
                "case {case:?}: only the last observation reports a status the task stopped in, \
                 got {observation:?} in {observations:?}"
            );
            assert!(
                observation.percent_progress < FULL_PROGRESS,
                "case {case:?}: a task that has not finished reports less than {FULL_PROGRESS}% \
                 progress, got {observation:?}"
            );
            assert!(
                !observation.ended,
                "case {case:?}: a task that has not stopped reports no end time, got \
                 {observation:?}"
            );
        }
        // 4. ...and the last reports the status this walk stops in, with the progress and the
        //    end time that status carries.
        assert_eq!(
            last.status, row.stops_in,
            "case {case:?}: expected the walk to stop in {:?}, got {last:?} in {observations:?}",
            row.stops_in
        );
        assert!(
            last.ended,
            "case {case:?}: a task that has stopped reports when it ended, got {last:?}"
        );
        if row.cancel {
            assert!(
                cancellation_accepted,
                "case {case:?}: a client cancels a task it still finds under way, so the read \
                 after the start must have found one to cancel, got {observations:?}"
            );
            // "Any data that has already been written to the S3 bucket isn't removed": a
            // cancelled export never finished, so it reports less than full progress.
            assert!(
                last.percent_progress < FULL_PROGRESS,
                "case {case:?}: a cancelled export never reached full progress, got {last:?}"
            );
        } else {
            assert_eq!(
                last.percent_progress, FULL_PROGRESS,
                "case {case:?}: an export that finished reports all of its progress, got {last:?}"
            );
            assert!(
                last.objects > 0,
                "case {case:?}: an export reported as finished has written its objects under \
                 {under:?}, got {last:?}"
            );
        }
    }
}
