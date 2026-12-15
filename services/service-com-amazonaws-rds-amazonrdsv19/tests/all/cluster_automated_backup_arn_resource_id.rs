// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ARN a DB CLUSTER AUTOMATED BACKUP is named by:
//! `DBClusterAutomatedBackup$DBClusterAutomatedBackupsArn`, on every surface that publishes one
//! and as the input spelling the operations accept it back in.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper this
//! test target has, as a real awsQuery form POST carrying the SigV4 credential scope the router
//! keys on, and every assertion reads the XML the emulator answered with.
//!
//! The rule under test: a DB cluster automated backup is named by an `rds` ARN of the resource
//! type `cluster-auto-backup` whose resource-id segment is the SOURCE CLUSTER's own resource id
//! — the very value the same envelope reports as `DbClusterResourceId` — so the ARN and that
//! member cross-reference, the ARN is a function of the Region and that immutable id alone (one
//! value on every read, before and after the source cluster is deleted), and the ARN resolves
//! back to the backup it names wherever the API accepts "the Amazon Resource Name (ARN) of the
//! automated backups" in place of the id. The member carries no length, pattern or format
//! constraint in the model (`smithy_query` shape=DBClusterAutomatedBackup, member
//! `DBClusterAutomatedBackupsArn`, target String, documented only as "The Amazon Resource Name
//! (ARN) for the automated backups"), so the FORM is recorded behavior; the Region and the
//! account id in it are per-environment values, which is why the rows assert the ARN against the
//! envelope's own members rather than against a literal.
//!
//! The rows span what the rule generalises over: the ENGINE the source cluster runs, the
//! retention period it keeps backups for (the floor, a middle value and the published ceiling),
//! and the REGION the cluster was created in — and each row crosses all four surfaces that
//! publish or read the ARN: the `active` backup of a cluster that is still here, the `retained`
//! backup of one that has been deleted, the `db-cluster-resource-id` filter that "accepts DB
//! resource identifiers and Amazon Resource Names (ARNs)", and the envelope
//! `DeleteDBClusterAutomatedBackup` answers with when the ARN is what named the backup to it.
//!
//! Nothing here waits on the clock: every transition this service owes is waited for by polling
//! a REPORTING call through the one poll loop this test target has
//! (`crate::lifecycle_poll_loops::poll_until`), so what ends a wait is the CONDITION.

use std::collections::BTreeSet;

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{
    call_in, emulator, expect_ok, optional_text, subtrees, text, texts, REGION,
};
use crate::lifecycle_poll_loops::poll_until;

/// The account id every generated emulator presents, which the ARNs below are read against.
const ACCOUNT: &str = "000000000000";

/// The resource type an `rds` ARN carries for a DB cluster's automated backup, which
/// `RestoreDBClusterToPointInTime$TagSpecifications` documents as a value of its own
/// (`smithy_query` operation=RestoreDBClusterToPointInTime: "Valid Values: cluster-auto-backup -
/// The DB cluster's automated backup").
const BACKUP_RESOURCE_TYPE: &str = "cluster-auto-backup";

/// The prefix a DB cluster's resource id carries (`smithy_query` shape=DBClusterAutomatedBackup,
/// member `DbClusterResourceId`: "The resource ID for the source DB cluster"), which the ARN's
/// resource-id segment therefore carries as well.
const CLUSTER_RESOURCE_ID_PREFIX: &str = "cluster-";

/// The master user the clusters below are created with, and its password: test credentials, and
/// the only place in this suite they appear.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-99";

/// One row: a cluster to create, read the backup ARN of, delete, and then reclaim the retained
/// backup of by that ARN.
struct Row {
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
    /// `BackupRetentionPeriod` the cluster keeps its automated backups for.
    retention: i32,
    /// The Region the request is signed for, which is the Region the ARN is scoped to.
    region: &'static str,
}

/// The rows differ along what the rule generalises over: the engine, the retention period and
/// the Region.
const ROWS: &[Row] = &[
    Row {
        case: "an aurora-mysql cluster at the retention floor",
        identifier: "emu-cabarn-mysql",
        engine: "aurora-mysql",
        // `BackupRetentionPeriod`'s floor for a cluster that keeps backups at all.
        retention: 1,
        region: REGION,
    },
    Row {
        case: "an aurora-postgresql cluster in another Region",
        identifier: "emu-cabarn-pg",
        engine: "aurora-postgresql",
        retention: 7,
        region: "eu-central-1",
    },
    Row {
        case: "a cluster at the published retention ceiling",
        identifier: "emu-cabarn-ceiling",
        engine: "aurora-mysql",
        // The ceiling `BackupRetentionPeriod` publishes ("a value from 0 to 35").
        retention: 35,
        region: "ap-southeast-2",
    },
];

/// `DescribeDBClusters` for one cluster of one Region, as the HTTP status and the body.
async fn read_cluster(
    router: &MultiServiceRouter,
    region: &str,
    identifier: &str,
) -> (u16, String) {
    call_in(
        router,
        region,
        "DescribeDBClusters",
        &[("DBClusterIdentifier", identifier)],
    )
    .await
}

/// `DescribeDBClusterAutomatedBackups` narrowed to one source cluster's resource id, as the HTTP
/// status and the body.
async fn read_backup(
    router: &MultiServiceRouter,
    region: &str,
    resource_id: &str,
) -> (u16, String) {
    call_in(
        router,
        region,
        "DescribeDBClusterAutomatedBackups",
        &[("DbClusterResourceId", resource_id)],
    )
    .await
}

/// The ARN the rule says a backup of the cluster whose resource id is `resource_id` publishes in
/// `region`: the `rds` ARN of the `cluster-auto-backup` resource type whose resource-id segment
/// is that very id.
fn expected_arn(region: &str, resource_id: &str) -> String {
    format!("arn:aws:rds:{region}:{ACCOUNT}:{BACKUP_RESOURCE_TYPE}:{resource_id}")
}

/// Assert one published ARN against the envelope it came in: it is the ARN the rule composes
/// from the Region and the `DbClusterResourceId` that envelope reports beside it.
fn assert_arn_form(case: &str, surface: &str, region: &str, backup: &str) -> String {
    let arn = text(backup, "DBClusterAutomatedBackupsArn");
    let resource_id = text(backup, "DbClusterResourceId");
    assert!(
        resource_id.starts_with(CLUSTER_RESOURCE_ID_PREFIX),
        "case {case:?} on {surface}: the envelope reports a cluster resource id, got \
         {resource_id:?}"
    );
    assert_eq!(
        arn,
        expected_arn(region, &resource_id),
        "case {case:?} on {surface}: the ARN names the backup by the source cluster's resource \
         id {resource_id:?}, got {arn:?}"
    );
    arn
}

/// Create the row's cluster and poll it to `available`, answering its `DbClusterResourceId`.
async fn available_cluster(router: &MultiServiceRouter, row: &Row) -> String {
    let retention = row.retention.to_string();
    expect_ok(
        row.case,
        call_in(
            router,
            row.region,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", row.identifier),
                ("Engine", row.engine),
                ("MasterUsername", MASTER_USER),
                ("MasterUserPassword", MASTER_PASSWORD),
                ("BackupRetentionPeriod", retention.as_str()),
            ],
        )
        .await,
    );
    let (body, _polls) = poll_until(
        row.case,
        &format!("{} reaching available", row.identifier),
        || read_cluster(router, row.region, row.identifier),
        |status, body| status == 200 && optional_text(body, "Status").as_deref() == Some("available"),
    )
    .await;
    text(&body, "DbClusterResourceId")
}

#[tokio::test]
async fn a_cluster_automated_backup_arn_carries_the_source_clusters_resource_id() {
    let router = emulator();
    // Every ARN this suite reads: one cluster's backup is named by one ARN, and no two clusters
    // by the same one.
    let mut published: BTreeSet<String> = BTreeSet::new();

    for row in ROWS {
        let resource_id = available_cluster(&router, row).await;

        // Surface 1: the `active` backup of a cluster that is still here.
        let reported = expect_ok(row.case, read_backup(&router, row.region, &resource_id).await);
        let live_arn = assert_arn_form(row.case, "the active backup", row.region, &reported);
        assert_eq!(
            live_arn,
            expected_arn(row.region, &resource_id),
            "case {:?}: the ARN is scoped to the Region the cluster was created in, got \
             {live_arn:?}",
            row.case
        );
        // Read twice: the ARN is a function of the Region and the immutable resource id, so it
        // does not change between reads.
        let again = expect_ok(row.case, read_backup(&router, row.region, &resource_id).await);
        assert_eq!(
            text(&again, "DBClusterAutomatedBackupsArn"),
            live_arn,
            "case {:?}: the ARN is the same on every read, got {again}",
            row.case
        );

        expect_ok(
            row.case,
            call_in(
                &router,
                row.region,
                "DeleteDBCluster",
                &[
                    ("DBClusterIdentifier", row.identifier),
                    ("SkipFinalSnapshot", "true"),
                    ("DeleteAutomatedBackups", "false"),
                ],
            )
            .await,
        );
        // The cluster's removal is the transition the accepted delete OWES, and the backup it
        // kept is what outlives it — waited for by polling a report, never by sleeping.
        poll_until(
            row.case,
            &format!("{} leaving the store", row.identifier),
            || read_cluster(&router, row.region, row.identifier),
            |status, _| status == 404,
        )
        .await;
        let (retained_body, _polls) = poll_until(
            row.case,
            &format!("the retained backup of {}", row.identifier),
            || read_backup(&router, row.region, &resource_id),
            |status, body| {
                status == 200 && optional_text(body, "Status").as_deref() == Some("retained")
            },
        )
        .await;

        // Surface 2: the `retained` backup of a cluster that is gone publishes the SAME ARN,
        // because the id it is a function of outlives the cluster.
        let retained = subtrees(&retained_body, "DBClusterAutomatedBackup");
        assert_eq!(
            retained.len(),
            1,
            "case {:?}: one source cluster has one automated backup, got {retained_body}",
            row.case
        );
        let retained_arn =
            assert_arn_form(row.case, "the retained backup", row.region, &retained[0]);
        assert_eq!(
            retained_arn, live_arn,
            "case {:?}: the ARN read before the delete still names the backup after it",
            row.case
        );

        // Surface 3: the report's own `db-cluster-resource-id` filter "accepts DB resource
        // identifiers and Amazon Resource Names (ARNs)", so the ARN the mint published selects
        // the backup it was published for.
        let filtered = expect_ok(
            row.case,
            call_in(
                &router,
                row.region,
                "DescribeDBClusterAutomatedBackups",
                &[
                    ("Filters.Filter.1.Name", "db-cluster-resource-id"),
                    ("Filters.Filter.1.Values.Value.1", retained_arn.as_str()),
                ],
            )
            .await,
        );
        assert!(
            texts(&filtered, "DbClusterResourceId").contains(&resource_id),
            "case {:?}: the published ARN selects the backup it names: {filtered}",
            row.case
        );

        // Surface 4: "the DbClusterResourceId value of the source DB cluster or the Amazon
        // Resource Name (ARN) of the automated backups" — the ARN the mint published is the
        // value a caller sends back, so the delete resolves it and echoes it unchanged.
        let removed = expect_ok(
            row.case,
            call_in(
                &router,
                row.region,
                "DeleteDBClusterAutomatedBackup",
                &[("DbClusterResourceId", retained_arn.as_str())],
            )
            .await,
        );
        assert_eq!(
            text(&removed, "DbClusterResourceId"),
            resource_id,
            "case {:?}: the ARN resolved to the backup it names: {removed}",
            row.case
        );
        let removed_arn = assert_arn_form(row.case, "the delete envelope", row.region, &removed);
        assert_eq!(
            removed_arn, live_arn,
            "case {:?}: the delete names the backup by the ARN the report named it by",
            row.case
        );
        assert!(
            published.insert(live_arn.clone()),
            "case {:?}: no two clusters' backups share an ARN, got {live_arn:?}",
            row.case
        );
    }

    assert_eq!(
        published.len(),
        ROWS.len(),
        "every row's backup is named by an ARN of its own, got {published:?}"
    );
}
