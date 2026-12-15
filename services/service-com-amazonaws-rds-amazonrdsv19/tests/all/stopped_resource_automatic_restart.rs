// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `DBCluster$AutomaticRestartTime` and `DBInstance$AutomaticRestartTime`.
//!
//! RULE: a resource this service has STOPPED reports when it is restarted automatically —
//! `DBCluster$AutomaticRestartTime` is "the time when a stopped DB cluster is restarted
//! automatically" and `DBInstance$AutomaticRestartTime` the same for an instance
//! (`smithy_query(query="doc",shape="DBCluster",member="AutomaticRestartTime")`) — and that
//! instant is the longest a resource may stay stopped after the moment it stopped
//! (`state::AUTOMATIC_RESTART_AFTER_STOP`, the seven days Amazon RDS documents). A resource
//! that is not waiting for such a restart reports no member at all: one still stopping has not
//! begun that period, and one that is in service again has left it.
//!
//! A client that schedules around the forced restart of a stopped resource reads exactly this
//! member, so a stopped resource without it offers no restart time to schedule against, and a
//! value recomputed per read would move under a client that stored it.
//!
//! The rows span what the rule generalises over: both Aurora engines a cluster-level stop
//! applies to, both engine families an instance-level stop applies to, and the two envelopes
//! each rule is read on (the call that was accepted and the report that follows it). The
//! contrast row is a cluster MEMBER, which is stopped by its cluster rather than on its own.
//!
//! Every call goes over the wire through `db_instances::emulator`, and every wait is a poll
//! loop on a REPORTING call (`lifecycle_poll_loops::poll_until`), so nothing here sleeps for a
//! transition.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_rds_amazonrdsv19::state::AUTOMATIC_RESTART_AFTER_STOP;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_clusters::the_cluster;
use crate::db_instances::{call, emulator, expect_ok, optional_text, text, the_instance};
use crate::lifecycle_poll_loops::{poll_until, read_instance};

/// The member under test, on both envelopes.
const MEMBER: &str = "AutomaticRestartTime";

/// The master user every resource of this suite is created with; the subject here is a status
/// member, which no credential changes.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-99";

/// How far the reported restart instant may sit from the one this suite computes for the same
/// stop: the stop lands a bounded span after the call that asked for it and the reading of the
/// clock here is a moment later again, so the two differ by that much and nothing else. An hour
/// is generous beside both and tiny beside the period itself, so a loaded machine cannot fail
/// the assertion and a wrong period cannot pass it.
const RESTART_INSTANT_TOLERANCE: Duration = Duration::from_secs(60 * 60);

/// One stopped-resource row.
struct Row {
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
}

/// The Aurora clusters a cluster-level stop applies to: "This operation only applies to Aurora
/// DB clusters", whose two engines are the rows.
const CLUSTER_ROWS: &[Row] = &[
    Row {
        case: "an Aurora PostgreSQL cluster",
        identifier: "emu-autorestart-apg",
        engine: "aurora-postgresql",
    },
    Row {
        case: "an Aurora MySQL cluster",
        identifier: "emu-autorestart-amy",
        engine: "aurora-mysql",
    },
];

/// The DB instances an instance-level stop applies to, one per engine family this emulator
/// serves a wire for.
const INSTANCE_ROWS: &[Row] = &[
    Row {
        case: "a PostgreSQL DB instance",
        identifier: "emu-autorestart-pg",
        engine: "postgres",
    },
    Row {
        case: "a MySQL DB instance",
        identifier: "emu-autorestart-my",
        engine: "mysql",
    },
];

/// The instant `value` carries, as seconds since the epoch.
fn instant_of(case: &str, which: &str, value: &str) -> f64 {
    ::aws_smithy_types::DateTime::from_str(value, ::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|error| {
            panic!("case {case:?}: {which} must be a modelled timestamp, got {value:?}: {error}")
        })
        .as_secs_f64()
}

/// Assert that `envelope` reports no restart instant at all, which is what a resource waiting
/// for no automatic restart says.
fn assert_no_restart_instant(case: &str, which: &str, envelope: &str) {
    let reported = optional_text(envelope, MEMBER);
    assert!(
        reported.is_none(),
        "case {case:?}: {which} must report no {MEMBER}, got {reported:?}"
    );
}

/// Assert that `envelope` reports the restart instant a stop that landed just now earns — the
/// documented period after that stop — and answer the instant it reported, so a later read can
/// be held to the SAME value.
fn assert_restart_instant_is_the_documented_period(
    case: &str,
    which: &str,
    envelope: &str,
) -> f64 {
    let reported = optional_text(envelope, MEMBER).unwrap_or_else(|| {
        panic!("case {case:?}: {which} of a stopped resource must report {MEMBER}, got {envelope}")
    });
    let restart_at = instant_of(case, which, &reported);
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    let expected = now + AUTOMATIC_RESTART_AFTER_STOP.as_secs_f64();
    assert!(
        (restart_at - expected).abs() <= RESTART_INSTANT_TOLERANCE.as_secs_f64(),
        "case {case:?}: {which} must report the restart due {:?} after the stop (about \
         {expected}), got {restart_at} from {reported:?}",
        AUTOMATIC_RESTART_AFTER_STOP
    );
    restart_at
}

/// `DescribeDBClusters` for one cluster, as the HTTP status and the body a poll loop reads.
async fn read_cluster(router: &MultiServiceRouter, identifier: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBClusters",
        &[("DBClusterIdentifier", identifier.to_string())],
    )
    .await
}

/// Poll `DescribeDBClusters` until the cluster reports `status`, as the reported `<DBCluster>`.
async fn poll_cluster_until(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    status: &str,
) -> String {
    let (body, _polls) = poll_until(
        case,
        &format!("{identifier} reaching {status}"),
        || read_cluster(router, identifier),
        |http_status, body| {
            http_status == 200 && text(&the_cluster(case, body), "Status") == status
        },
    )
    .await;
    the_cluster(case, &body)
}

/// Poll `DescribeDBInstances` until the instance reports `status`, as the reported
/// `<DBInstance>`.
async fn poll_instance_until(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    status: &str,
) -> String {
    let (body, _polls) = poll_until(
        case,
        &format!("{identifier} reaching {status}"),
        || read_instance(router, identifier),
        |http_status, body| {
            http_status == 200 && text(&the_instance(case, body), "DBInstanceStatus") == status
        },
    )
    .await;
    the_instance(case, &body)
}

/// Create the row's Aurora cluster.
async fn create_cluster(router: &MultiServiceRouter, row: &Row) {
    expect_ok(
        row.case,
        call(
            router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", row.identifier.to_string()),
                ("Engine", row.engine.to_string()),
                ("MasterUsername", MASTER_USER.to_string()),
                ("MasterUserPassword", MASTER_PASSWORD.to_string()),
            ],
        )
        .await,
    );
}

/// Create the row's DB instance.
async fn create_instance(router: &MultiServiceRouter, row: &Row) {
    expect_ok(
        row.case,
        call(
            router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", row.identifier.to_string()),
                ("Engine", row.engine.to_string()),
                ("DBInstanceClass", "db.t3.micro".to_string()),
                ("AllocatedStorage", "20".to_string()),
                ("MasterUsername", MASTER_USER.to_string()),
                ("MasterUserPassword", MASTER_PASSWORD.to_string()),
            ],
        )
        .await,
    );
}

/// RULE, on the cluster envelope: a cluster reports the instant it is restarted automatically
/// exactly while it is stopped, the documented period after the stop landed, and the start that
/// takes it out of that state reports the same instant.
#[tokio::test]
async fn a_stopped_cluster_reports_when_it_is_restarted_automatically() {
    let router = emulator();
    for row in CLUSTER_ROWS {
        create_cluster(&router, row).await;
        let available = poll_cluster_until(&router, row.case, row.identifier, "available").await;
        // A cluster that is up waits for no restart.
        assert_no_restart_instant(row.case, "the available cluster", &available);

        let stopping = the_cluster(
            row.case,
            &expect_ok(
                row.case,
                call(
                    &router,
                    "StopDBCluster",
                    &[("DBClusterIdentifier", row.identifier.to_string())],
                )
                .await,
            ),
        );
        // The stop is accepted and the cluster is on its way down: the period a stopped
        // cluster may stay stopped for has not begun, so there is no restart instant yet.
        assert_eq!(
            text(&stopping, "Status"),
            "stopping",
            "case {:?}: the stop must be accepted, got {stopping}",
            row.case
        );
        assert_no_restart_instant(row.case, "the stop envelope", &stopping);

        let stopped = poll_cluster_until(&router, row.case, row.identifier, "stopped").await;
        let restart_at = assert_restart_instant_is_the_documented_period(
            row.case,
            "the stopped cluster",
            &stopped,
        );
        // The instant is a fact the cluster KEEPS, not one computed per read: a client that
        // stored it reads the same value again.
        let read_again = poll_cluster_until(&router, row.case, row.identifier, "stopped").await;
        let again = assert_restart_instant_is_the_documented_period(
            row.case,
            "the stopped cluster read again",
            &read_again,
        );
        assert!(
            (again - restart_at).abs() < 1.0,
            "case {:?}: the restart instant must not move between two reads, got {restart_at} \
             then {again}",
            row.case
        );

        // The start answers with the cluster as it LEAVES the stopped state, so it still
        // reports the restart that state earned.
        let starting = the_cluster(
            row.case,
            &expect_ok(
                row.case,
                call(
                    &router,
                    "StartDBCluster",
                    &[("DBClusterIdentifier", row.identifier.to_string())],
                )
                .await,
            ),
        );
        let on_start = optional_text(&starting, MEMBER).unwrap_or_else(|| {
            panic!(
                "case {:?}: the start envelope of a stopped cluster must report {MEMBER}, got \
                 {starting}",
                row.case
            )
        });
        assert!(
            (instant_of(row.case, "the start envelope", &on_start) - restart_at).abs() < 1.0,
            "case {:?}: the start must report the instant the stop earned ({restart_at}), got \
             {on_start:?}",
            row.case
        );

        // And once it is in service again it is waiting for no restart at all.
        let running = poll_cluster_until(&router, row.case, row.identifier, "available").await;
        assert_no_restart_instant(row.case, "the restarted cluster", &running);
    }
}

/// RULE, on the instance envelope: the same reading for a DB instance a client stopped on its
/// own.
#[tokio::test]
async fn a_stopped_db_instance_reports_when_it_is_restarted_automatically() {
    let router = emulator();
    for row in INSTANCE_ROWS {
        create_instance(&router, row).await;
        let available = poll_instance_until(&router, row.case, row.identifier, "available").await;
        assert_no_restart_instant(row.case, "the available instance", &available);

        let stopping = the_instance(
            row.case,
            &expect_ok(
                row.case,
                call(
                    &router,
                    "StopDBInstance",
                    &[("DBInstanceIdentifier", row.identifier.to_string())],
                )
                .await,
            ),
        );
        assert_no_restart_instant(row.case, "the stop envelope", &stopping);

        let stopped = poll_instance_until(&router, row.case, row.identifier, "stopped").await;
        let restart_at = assert_restart_instant_is_the_documented_period(
            row.case,
            "the stopped instance",
            &stopped,
        );

        expect_ok(
            row.case,
            call(
                &router,
                "StartDBInstance",
                &[("DBInstanceIdentifier", row.identifier.to_string())],
            )
            .await,
        );
        let running = poll_instance_until(&router, row.case, row.identifier, "available").await;
        assert_no_restart_instant(row.case, "the restarted instance", &running);
        assert!(
            restart_at > 0.0,
            "case {:?}: the stopped instance must have reported an instant, got {restart_at}",
            row.case
        );
    }
}

/// RULE, the contrast: a MEMBER of a stopped cluster is stopped BY that cluster, so the restart
/// is owed to the CLUSTER and the member reports no instant of its own.
#[tokio::test]
async fn a_member_of_a_stopped_cluster_reports_no_restart_instant_of_its_own() {
    let router = emulator();
    let case = "a member of a stopped Aurora PostgreSQL cluster";
    let cluster = "emu-autorestart-member-cl";
    let member = "emu-autorestart-member";
    create_cluster(
        &router,
        &Row {
            case,
            identifier: cluster,
            engine: "aurora-postgresql",
        },
    )
    .await;
    poll_cluster_until(&router, case, cluster, "available").await;
    expect_ok(
        case,
        call(
            &router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", member.to_string()),
                ("DBClusterIdentifier", cluster.to_string()),
                ("Engine", "aurora-postgresql".to_string()),
                ("DBInstanceClass", "db.r6g.large".to_string()),
            ],
        )
        .await,
    );
    poll_instance_until(&router, case, member, "available").await;

    expect_ok(
        case,
        call(
            &router,
            "StopDBCluster",
            &[("DBClusterIdentifier", cluster.to_string())],
        )
        .await,
    );
    let stopped_cluster = poll_cluster_until(&router, case, cluster, "stopped").await;
    assert_restart_instant_is_the_documented_period(case, "the stopped cluster", &stopped_cluster);
    let stopped_member = poll_instance_until(&router, case, member, "stopped").await;
    assert_no_restart_instant(case, "the stopped member instance", &stopped_member);
}
