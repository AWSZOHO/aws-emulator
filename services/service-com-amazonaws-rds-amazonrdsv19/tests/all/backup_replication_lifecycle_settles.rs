// SPDX-License-Identifier: CC0-1.0

//! End-to-end test for the WHOLE cross-Region automated-backups replication lifecycle a client
//! drives with poll loops: `CreateDBInstance` in one Region,
//! `StartDBInstanceAutomatedBackupsReplication` in a second one, the destination's report of the
//! replicated backups, the source DB instance's own report of the replication,
//! `StopDBInstanceAutomatedBackupsReplication`, the refusal of a second stop, and
//! `DeleteDBInstanceAutomatedBackup`.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper this
//! test target has, as a real awsQuery form POST carrying the SigV4 credential scope the router
//! keys on — each call signed for the Region it belongs to, which is what makes the source and the
//! destination two different Regions of one emulator. The assertions read the XML the emulator
//! answers with, so a handler that computed nothing could not pass them.
//!
//! The rules under test:
//!
//! * a REPLICATED automated backup reports the statuses of its replication rather than those of a
//!   Region's own automated backup — `pending` from the instant replication is enabled until it is
//!   in force, `replicating` for as long as it is, and `retained` once it has been stopped — so a
//!   client polling for the state the backups settle in reaches it in bounded time;
//! * a DB instance reports the replications of its automated backups in its own
//!   `DBInstanceAutomatedBackupsReplications`, "the list of replicated automated backups associated
//!   with the DB instance", read off the destination Regions' records — EMPTY for an instance
//!   replicating its backups nowhere, one entry per replication in force, and empty again once the
//!   last one is stopped.
//!
//! The rows span what the rules generalise over: the engine families an instance runs, the Region
//! pairs a replication runs between (including a source addressed from a Region on another
//! continent), and a retention period the request asks for as well as one inherited from the
//! source.
//!
//! Nothing here waits out a span: every state a transition this service owes leads to is reached by
//! polling a REPORTING call through `lifecycle_poll_loops::poll_until`.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instance_automated_backup_replication::{
    available_instance, describe_backups_of, start_replication, stop_replication, the_backup,
};
use crate::db_instances::{
    call_in, emulator, expect_error, expect_ok, optional_text, subtrees, text, texts,
};
use crate::lifecycle_poll_loops::poll_until;

/// The status a replicated automated backup reports while its replication is being established.
const PENDING: &str = "pending";

/// The status it reports while that replication is in force.
const REPLICATING: &str = "replicating";

/// The status it reports "after backup replication is stopped".
const RETAINED: &str = "retained";

/// The `awsQueryError` code of `InvalidDBInstanceStateFault`, which a stop answers when the Region
/// of the call holds no replication from the source the request names.
const INVALID_STATE: &str = "InvalidDBInstanceState";

/// The `awsQueryError` code of `DBInstanceAutomatedBackupNotFoundFault`, which the report answers
/// for backups it no longer holds.
const NOT_FOUND_BACKUP: &str = "DBInstanceAutomatedBackupNotFound";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// One row of the lifecycle table: a source DB instance in one Region whose automated backups are
/// replicated into another, taken through the whole start/list/stop/delete flow.
struct LifecycleCase {
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
    /// The Region the source DB instance is created in.
    source_region: &'static str,
    /// The Region its automated backups are replicated into — the Region the start is made to.
    destination_region: &'static str,
    /// The `BackupRetentionPeriod` the source instance keeps its own backups for.
    source_retention: i32,
    /// The `BackupRetentionPeriod` the start asks for, where it asks for one.
    requested_retention: Option<i32>,
}

impl LifecycleCase {
    /// The period the replicated backups are kept for: the one the request asked for, else the
    /// source instance's own.
    fn expected_retention(&self) -> i32 {
        self.requested_retention.unwrap_or(self.source_retention)
    }
}

/// The automated-backups ARN this service publishes for the backups of the instance whose resource
/// id is `resource_id`, held in `region`, read through the one derivation of that form this service
/// has.
fn backups_arn(region: &str, resource_id: &str) -> String {
    service_com_amazonaws_rds_amazonrdsv19::state::instance_automated_backups_arn(
        region,
        resource_id,
    )
}

/// `DescribeDBInstances` for one instance in `region`.
async fn describe_instance(
    router: &MultiServiceRouter,
    region: &str,
    identifier: &str,
) -> (u16, String) {
    call_in(
        router,
        region,
        "DescribeDBInstances",
        &params!["DBInstanceIdentifier" => identifier],
    )
    .await
}

/// `DescribeDBInstanceAutomatedBackups` in `region`, narrowed to the backups their own ARN names —
/// the member a client holds after a start answered it.
async fn describe_backups_by_arn(
    router: &MultiServiceRouter,
    region: &str,
    arn: &str,
) -> (u16, String) {
    call_in(
        router,
        region,
        "DescribeDBInstanceAutomatedBackups",
        &params!["DBInstanceAutomatedBackupsArn" => arn],
    )
    .await
}

/// The ARNs a DB instance's own `DBInstanceAutomatedBackupsReplications` names.
fn instance_replication_arns(body: &str) -> Vec<String> {
    subtrees(body, "DBInstanceAutomatedBackupsReplications")
        .iter()
        .flat_map(|list| texts(list, "DBInstanceAutomatedBackupsArn"))
        .collect()
}

/// RULE: every stage of the cross-Region automated-backups replication lifecycle settles in
/// bounded time — the replicated backups go `pending` -> `replicating` and are reported by the
/// destination Region, the source instance lists exactly that replication until a stop empties the
/// list, a second stop is refused the state fault, and only the delete makes the backups read
/// not-found.
#[tokio::test]
async fn the_cross_region_backup_replication_lifecycle_settles_at_every_stage() {
    let router = emulator();
    let table = [
        LifecycleCase {
            case: "a postgres source replicated west to east, retention asked for",
            identifier: "emu-abrl-postgres",
            engine: "postgres",
            source_region: "us-west-2",
            destination_region: "us-east-1",
            source_retention: 1,
            requested_retention: Some(3),
        },
        LifecycleCase {
            case: "a mysql source replicated across continents, retention inherited",
            identifier: "emu-abrl-mysql",
            engine: "mysql",
            source_region: "eu-west-2",
            destination_region: "ap-southeast-1",
            source_retention: 7,
            requested_retention: None,
        },
        LifecycleCase {
            case: "a mariadb source replicated south, retention asked for",
            identifier: "emu-abrl-mariadb",
            engine: "mariadb",
            source_region: "us-east-2",
            destination_region: "sa-east-1",
            source_retention: 2,
            requested_retention: Some(35),
        },
    ];

    for row in table {
        let case = row.case;
        let (resource_id, source_arn) = available_instance(
            &router,
            case,
            row.source_region,
            row.identifier,
            row.engine,
            row.source_retention,
        )
        .await;
        let destination_arn = backups_arn(row.destination_region, &resource_id);

        // A source instance replicating its backups nowhere reports the list EMPTY, which is what
        // says it has no replication.
        let described = expect_ok(
            case,
            describe_instance(&router, row.source_region, row.identifier).await,
        );
        assert!(
            instance_replication_arns(&described).is_empty(),
            "case {case:?}: an instance replicating nowhere must list no replication, got \
             {described}"
        );

        // The start answers the backups it began replicating: `pending`, under their own ARN in
        // the destination Region, carrying the SOURCE instance's identity and Region.
        let extra: Vec<(&str, String)> = row
            .requested_retention
            .map(|period| params!["BackupRetentionPeriod" => period].to_vec())
            .unwrap_or_default();
        let started = expect_ok(
            case,
            start_replication(&router, row.destination_region, &source_arn, &extra).await,
        );
        let backup = the_backup(case, &started);
        assert_eq!(
            text(&backup, "Status"),
            PENDING,
            "case {case:?}: a replication just enabled is not in force yet, got {backup}"
        );
        assert_eq!(
            text(&backup, "DBInstanceAutomatedBackupsArn"),
            destination_arn,
            "case {case:?}: the replicated backups' ARN is in the destination Region, got {backup}"
        );
        assert_eq!(
            text(&backup, "Region"),
            row.source_region,
            "case {case:?}: Region is the source instance's, got {backup}"
        );
        assert_eq!(
            text(&backup, "DBInstanceArn"),
            source_arn,
            "case {case:?}: DBInstanceArn is the source instance's, got {backup}"
        );
        assert_eq!(
            text(&backup, "DbiResourceId"),
            resource_id,
            "case {case:?}: DbiResourceId is the source instance's, got {backup}"
        );
        assert_eq!(
            text(&backup, "BackupRetentionPeriod"),
            row.expected_retention().to_string(),
            "case {case:?}: expected the replicated backups to be kept for {} days, got {backup}",
            row.expected_retention()
        );

        // The destination Region takes them to `replicating`, which is the state a client polls
        // the report for — and only a transition this service's clock owes can end the loop.
        let (reported, _) = poll_until(
            case,
            "the replicated backups reaching replicating",
            || describe_backups_by_arn(&router, row.destination_region, &destination_arn),
            |status, body| {
                status == 200 && optional_text(body, "Status").as_deref() == Some(REPLICATING)
            },
        )
        .await;
        assert_eq!(
            text(&the_backup(case, &reported), "DBInstanceAutomatedBackupsArn"),
            destination_arn,
            "case {case:?}: the destination reports them under their own ARN, got {reported}"
        );
        // And they are reported ONCE in that Region's unfiltered listing.
        let no_narrowing: [(&str, String); 0] = [];
        let listed = expect_ok(
            case,
            call_in(
                &router,
                row.destination_region,
                "DescribeDBInstanceAutomatedBackups",
                &no_narrowing,
            )
            .await,
        );
        let listed_arns = texts(&listed, "DBInstanceAutomatedBackupsArn");
        assert_eq!(
            listed_arns
                .iter()
                .filter(|arn| *arn == &destination_arn)
                .count(),
            1,
            "case {case:?}: the destination lists the replicated backups exactly once, got \
             {listed_arns:?}"
        );

        // The SOURCE instance lists that replication, which is the other half of the same
        // relationship: a client waits for it on `DescribeDBInstances`.
        let (described, _) = poll_until(
            case,
            "the source instance listing the replication",
            || describe_instance(&router, row.source_region, row.identifier),
            |status, body| {
                status == 200 && !instance_replication_arns(body).is_empty()
            },
        )
        .await;
        assert_eq!(
            instance_replication_arns(&described),
            vec![destination_arn.clone()],
            "case {case:?}: the source instance must list the one replication of its backups, \
             got {described}"
        );

        // The stop answers the backups as they now stand — retained by the destination Region —
        // and the source's list empties.
        let stopped = expect_ok(
            case,
            stop_replication(&router, row.destination_region, &source_arn).await,
        );
        assert_eq!(
            text(&the_backup(case, &stopped), "Status"),
            RETAINED,
            "case {case:?}: a stop retains the backups it had replicated, got {stopped}"
        );
        let (described, _) = poll_until(
            case,
            "the source instance listing no replication",
            || describe_instance(&router, row.source_region, row.identifier),
            |status, body| status == 200 && instance_replication_arns(body).is_empty(),
        )
        .await;
        assert!(
            instance_replication_arns(&described).is_empty(),
            "case {case:?}: a stopped replication is no longer one the instance lists, got \
             {described}"
        );

        // A second stop has nothing to stop in this Region, which is the one state the operation
        // refuses, worded over the ARN the request carried.
        let refused = expect_error(
            case,
            stop_replication(&router, row.destination_region, &source_arn).await,
            400,
            INVALID_STATE,
        );
        assert_eq!(
            text(&refused, "Message"),
            format!("DB Instance {source_arn} is not replicating to the current region."),
            "case {case:?}: the refusal must name the ARN the request carried, got {refused}"
        );

        // The backups SURVIVE the stop: the destination Region still reports them, retained.
        let surviving = expect_ok(
            case,
            describe_backups_by_arn(&router, row.destination_region, &destination_arn).await,
        );
        assert_eq!(
            text(&the_backup(case, &surviving), "Status"),
            RETAINED,
            "case {case:?}: the stopped replication's backups are still reported, got {surviving}"
        );

        // Only the delete removes them, after which that Region reports them no more.
        expect_ok(
            case,
            call_in(
                &router,
                row.destination_region,
                "DeleteDBInstanceAutomatedBackup",
                &params!["DBInstanceAutomatedBackupsArn" => &destination_arn],
            )
            .await,
        );
        let (gone, _) = poll_until(
            case,
            "the deleted backups reading not found",
            || describe_backups_by_arn(&router, row.destination_region, &destination_arn),
            |status, body| {
                status == 404
                    && optional_text(body, "Code").as_deref() == Some(NOT_FOUND_BACKUP)
            },
        )
        .await;
        assert_eq!(
            optional_text(&gone, "Code").as_deref(),
            Some(NOT_FOUND_BACKUP),
            "case {case:?}: the deleted backups must read not-found, got {gone}"
        );

        // The SOURCE instance's own automated backup is untouched by all of it.
        let at_source = expect_ok(
            case,
            describe_backups_of(&router, row.source_region, &resource_id).await,
        );
        assert_eq!(
            text(&the_backup(case, &at_source), "Status"),
            "active",
            "case {case:?}: the source instance keeps its own active backup, got {at_source}"
        );
    }
}
