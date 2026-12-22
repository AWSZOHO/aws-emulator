// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the DB CLUSTER `DescribeDBClusters` resolves its `DBClusterIdentifier`
//! against, from the create that stored the cluster to the status the clock settles it on.
//!
//! The rule under test: **`DescribeDBClusters` narrowed to a `DBClusterIdentifier` reports the
//! DB cluster this service holds under that identifier in the Region the request was signed
//! for — from the moment the create stored it, through the `creating` status it is born in and
//! on to the `available` status the clock owes it — and answers the operation's one modelled
//! error, `DBClusterNotFoundFault` (HTTP 404), only for an identifier no cluster of that Region
//! is held under ("`DBClusterIdentifier` doesn't refer to an existing DB cluster"). Neither the
//! cluster's engine, nor the build its create named, nor whether any DB instance has joined it
//! decides that lookup: a cluster with no member instance is a cluster.**
//!
//! WHY it matters: the create-then-wait pattern every SDK waiter and every IaC provider uses
//! polls this report for `available` straight after the create. A not-found fault on that poll
//! is indistinguishable from a resource that was never made, so the client abandons the
//! provisioning flow, creates again, or reports a resource that does not exist — having first
//! burned its whole waiter budget.
//!
//! The rows span what the rule generalises over: the engine (both Aurora engines and the RDS
//! engine a Multi-AZ DB cluster runs), the build the create names (two published builds of one
//! engine, a build of the other, and a create that names no `EngineVersion` at all) and the
//! cluster type (`CreateDBCluster` documents Aurora DB clusters and Multi-AZ DB clusters).
//! None of them is given a member instance, which is the shape this rule is easiest to get
//! wrong for.
//!
//! The ENVELOPE each row is read back as is asserted beside the lookup, since what a waiter
//! reads is the cluster and not only the status: the identifier it asked for, the engine and
//! build it was created on, the default DB cluster parameter group of that build's family, the
//! master user it named, the ARN template a DB cluster carries, the two documented creation
//! defaults it named nothing for, the tag it carried and an empty member list.
//!
//! Every call goes over the wire through the harness in `db_instances.rs`, so each assertion
//! reads the XML the emulator itself answered with, and every wait is for the CONDITION through
//! the poll loop this test target shares (`lifecycle_poll_loops::poll_until`) rather than for a
//! span.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_cluster_subject_operations::{cluster_arn, reported_not_found};
use crate::db_clusters::the_cluster;
use crate::db_instances::{call, emulator, expect_error, expect_ok, subtrees, text, texts};
use crate::lifecycle_poll_loops::poll_until;

/// The status a DB cluster is born in while the transition its create owes is still due, and
/// the one the clock settles it on.
const CREATING: &str = "creating";
const AVAILABLE: &str = "available";

/// The engine mode a cluster of a provisioned build runs in, which is the one
/// `CreateDBCluster` leaves a request that names no `EngineMode` on.
const PROVISIONED: &str = "provisioned";

/// `DBClusterNotFoundFault`'s `awsQueryError` code
/// (`smithy_query(query="operation", operation="DescribeDBClusters")`).
const DB_CLUSTER_NOT_FOUND: &str = "DBClusterNotFoundFault";

/// The master user password every create below carries.
const MASTER_PASSWORD: &str = "Emu-Cluster-1";

/// The tag every create below carries, so each row reads its own `TagList` back.
const TAG: (&str, &str) = ("owner", "platform");

/// One cluster of the table: how it is created, and what the report must answer for it.
struct ClusterCase {
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
    /// The `EngineVersion` the create names, or `None` for a create that names none and so
    /// provisions the engine's own default build — whose version this row then asserts
    /// nothing about, the catalogue's default being the subject of its own suite.
    engine_version: Option<&'static str>,
    /// The default DB cluster parameter group of the build's own family, for a row that names
    /// a build.
    parameter_group: Option<&'static str>,
    /// The `MasterUsername` the create names, which the envelope reports back.
    master_username: &'static str,
    /// The members the create carries beyond the identifier, engine, master user and tag every
    /// row carries.
    extra: &'static [(&'static str, &'static str)],
}

/// The clusters the rule is asserted over.
///
/// The engines and builds are read from the catalogue this service publishes through
/// `DescribeDBEngineVersions` — the per-engine release list AWS publishes for Aurora
/// PostgreSQL and Aurora MySQL — so each row is a build a client can discover and create on;
/// `aurora_postgresql_catalog_lifecycle.rs` holds that catalogue to its own membership. Two of
/// the rows are builds no issue cited.
const CLUSTER_CASES: &[ClusterCase] = &[
    ClusterCase {
        case: "an Aurora PostgreSQL cluster on a published 17 build, no member instance",
        identifier: "emu-report-apg-17",
        engine: "aurora-postgresql",
        engine_version: Some("17.7"),
        parameter_group: Some("default.aurora-postgresql17"),
        master_username: "clusteradmin",
        extra: &[],
    },
    ClusterCase {
        case: "an Aurora PostgreSQL cluster on a published 16 build, another family",
        identifier: "emu-report-apg-16",
        engine: "aurora-postgresql",
        engine_version: Some("16.6"),
        parameter_group: Some("default.aurora-postgresql16"),
        master_username: "emuadmin",
        extra: &[],
    },
    ClusterCase {
        case: "an Aurora MySQL cluster, the other Aurora engine",
        identifier: "emu-report-amysql",
        engine: "aurora-mysql",
        engine_version: Some("8.0.mysql_aurora.3.08.0"),
        parameter_group: Some("default.aurora-mysql8.0"),
        master_username: "emuadmin",
        extra: &[],
    },
    ClusterCase {
        case: "an Aurora PostgreSQL cluster whose create names no EngineVersion",
        identifier: "emu-report-apg-default",
        engine: "aurora-postgresql",
        engine_version: None,
        parameter_group: None,
        master_username: "clusterowner",
        extra: &[],
    },
    ClusterCase {
        case: "a Multi-AZ DB cluster of RDS for PostgreSQL, the other cluster type",
        identifier: "emu-report-multiaz",
        engine: "postgres",
        engine_version: None,
        parameter_group: None,
        master_username: "emuadmin",
        extra: &[
            ("AllocatedStorage", "100"),
            ("DBClusterInstanceClass", "db.m6gd.xlarge"),
            ("StorageType", "io1"),
            ("Iops", "1000"),
        ],
    },
];

/// `CreateDBCluster` for one row.
async fn create_cluster(router: &MultiServiceRouter, row: &ClusterCase) -> (u16, String) {
    let mut request: Vec<(&str, String)> = vec![
        ("DBClusterIdentifier", row.identifier.to_string()),
        ("Engine", row.engine.to_string()),
        ("MasterUsername", row.master_username.to_string()),
        ("MasterUserPassword", MASTER_PASSWORD.to_string()),
        ("Tags.Tag.1.Key", TAG.0.to_string()),
        ("Tags.Tag.1.Value", TAG.1.to_string()),
    ];
    if let Some(version) = row.engine_version {
        request.push(("EngineVersion", version.to_string()));
    }
    request.extend(
        row.extra
            .iter()
            .map(|(name, value)| (*name, (*value).to_string())),
    );
    call(router, "CreateDBCluster", &request).await
}

/// `DescribeDBClusters` narrowed to one identifier.
async fn describe_cluster(router: &MultiServiceRouter, identifier: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBClusters",
        &[("DBClusterIdentifier", identifier.to_string())],
    )
    .await
}

/// Assert the envelope members the rule pins for the settled cluster of `row`.
fn assert_settled_envelope(row: &ClusterCase, cluster: &str) {
    let case = row.case;
    let mut expected: Vec<(&str, String)> = vec![
        ("DBClusterIdentifier", row.identifier.to_string()),
        ("Engine", row.engine.to_string()),
        ("EngineMode", PROVISIONED.to_string()),
        ("Status", AVAILABLE.to_string()),
        ("MasterUsername", row.master_username.to_string()),
        ("DBClusterArn", cluster_arn(row.identifier)),
        // The two creation defaults this row names nothing for: `DeletionProtection` ("The
        // default is false") and `BackupRetentionPeriod` ("Default: 1").
        ("DeletionProtection", "false".to_string()),
        ("BackupRetentionPeriod", "1".to_string()),
        // The tag the create carried, read back off the cluster itself.
        ("Key", TAG.0.to_string()),
        ("Value", TAG.1.to_string()),
    ];
    if let Some(version) = row.engine_version {
        expected.push(("EngineVersion", version.to_string()));
    }
    if let Some(group) = row.parameter_group {
        expected.push(("DBClusterParameterGroup", group.to_string()));
    }
    for (member, wanted) in expected {
        let actual = text(cluster, member);
        assert_eq!(
            actual, wanted,
            "case {case:?}: expected <{member}> {wanted:?}, got {actual:?} in {cluster}"
        );
    }

    // No DB instance joined any of these clusters, so the membership list the envelope carries
    // holds no member — which is what a cluster without instances reports.
    let members = subtrees(cluster, "DBClusterMember");
    assert!(
        members.is_empty(),
        "case {case:?}: a cluster no instance joined must report no DBClusterMember, got \
         {members:?} in {cluster}"
    );

    // The immutable id the create minted for the cluster, reported beside the identifier a
    // rename can move: `cluster-` plus the server-assigned token.
    let resource_id = text(cluster, "DbClusterResourceId");
    assert!(
        resource_id.starts_with("cluster-") && resource_id.len() > "cluster-".len(),
        "case {case:?}: expected a minted DbClusterResourceId, got {resource_id:?} in {cluster}"
    );
}

#[tokio::test]
async fn a_created_cluster_is_reported_by_its_identifier_until_it_is_available() {
    let router = emulator();

    // Every cluster is created FIRST, so the spans the clock owes them run together rather
    // than one after another; each is then read back on its own.
    for row in CLUSTER_CASES {
        let answered = expect_ok(row.case, create_cluster(&router, row).await);
        let created = the_cluster(row.case, &answered);
        let identifier = text(&created, "DBClusterIdentifier");
        assert_eq!(
            identifier, row.identifier,
            "case {:?}: the create must answer with the cluster it stored, got {identifier:?}",
            row.case
        );
        let status = text(&created, "Status");
        assert_eq!(
            status, CREATING,
            "case {:?}: a create answers the transient status it stored, got {status:?}",
            row.case
        );
    }

    // The read a waiter makes IMMEDIATELY after the create, before the transition the clock
    // owes has come due: the cluster is reported, carrying a status of the progression it is
    // in — never the fault the model declares for an identifier that names nothing.
    for row in CLUSTER_CASES {
        let body = expect_ok(row.case, describe_cluster(&router, row.identifier).await);
        let cluster = the_cluster(row.case, &body);
        let identifier = text(&cluster, "DBClusterIdentifier");
        assert_eq!(
            identifier, row.identifier,
            "case {:?}: expected the cluster the create stored, got {identifier:?} in {cluster}",
            row.case
        );
        let status = text(&cluster, "Status");
        assert!(
            status == CREATING || status == AVAILABLE,
            "case {:?}: expected a status of the create's own progression, got {status:?} in \
             {cluster}",
            row.case
        );
    }

    // And the poll the waiter keeps making: the CONDITION is the status, so an answer that is
    // not a 200 carrying the cluster fails the case rather than being waited out.
    for row in CLUSTER_CASES {
        let (body, _polls) = poll_until(
            row.case,
            "the cluster reaches `available`",
            || describe_cluster(&router, row.identifier),
            |status, body| status == 200 && text(body, "Status") == AVAILABLE,
        )
        .await;
        assert_settled_envelope(row, &the_cluster(row.case, &body));
    }

    // The unnarrowed report holds every one of them, so the narrowed answers above are a
    // lookup in the store rather than a shape this operation answers any identifier with.
    let all = expect_ok(
        "every cluster of the region",
        call(&router, "DescribeDBClusters", &[] as &[(&str, &str)]).await,
    );
    let reported = texts(&all, "DBClusterIdentifier");
    for row in CLUSTER_CASES {
        assert!(
            reported.iter().any(|held| held == row.identifier),
            "case {:?}: the report of every cluster must hold it, got {reported:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn an_identifier_no_cluster_is_held_under_is_the_modelled_fault() {
    let router = emulator();

    // One cluster is stored first, so a 404 below is a decision about the identifier the
    // request named and never "this service holds no cluster at all".
    let stored = &CLUSTER_CASES[0];
    expect_ok(stored.case, create_cluster(&router, stored).await);
    let held = the_cluster(
        stored.case,
        &expect_ok(stored.case, describe_cluster(&router, stored.identifier).await),
    );
    assert_eq!(
        text(&held, "DBClusterIdentifier"),
        stored.identifier,
        "case {:?}: the stored cluster must be reported, got {held}",
        stored.case
    );

    // The rows span the forms a WELL-FORMED identifier that names no cluster of this Region
    // takes: one no create ever used, the stored identifier with a suffix, and the stored one
    // in another case — "This parameter isn't case-sensitive", so the last of them IS the
    // stored cluster and is reported rather than refused.
    let absent = [
        ("an identifier no create ever used", "emu-report-absent"),
        (
            "the stored identifier with a suffix",
            "emu-report-apg-17-gone",
        ),
    ];
    for (case, identifier) in absent {
        let body = expect_error(
            case,
            describe_cluster(&router, identifier).await,
            404,
            DB_CLUSTER_NOT_FOUND,
        );
        let message = text(&body, "Message");
        assert_eq!(
            message,
            reported_not_found(identifier),
            "case {case:?}: expected the fault to name the identifier the request carried, got \
             {message:?}"
        );
        let kind = text(&body, "Type");
        assert_eq!(
            kind, "Sender",
            "case {case:?}: a client-side fault is the sender's, got {kind:?} in {body}"
        );
    }

    let folded = the_cluster(
        "the stored identifier in another case",
        &expect_ok(
            "the stored identifier in another case",
            describe_cluster(&router, &stored.identifier.to_ascii_uppercase()).await,
        ),
    );
    assert_eq!(
        text(&folded, "DBClusterArn"),
        cluster_arn(stored.identifier),
        "case \"the stored identifier in another case\": the member isn't case-sensitive, so it \
         must reach the stored cluster, got {folded}"
    );
}
