// SPDX-License-Identifier: CC0-1.0

//! What the DB CLUSTER calls answer for a CloudWatch log type the engine the cluster runs does
//! not export.
//!
//! The rule: the cluster log-export members publish WHICH log types each cluster engine
//! exports — "the following values are valid for each DB engine"
//! (`smithy_query(query="doc",shape="CreateDBClusterMessage",member="EnableCloudwatchLogsExports")`,
//! and the identical list on
//! `smithy_query(query="doc",shape="ModifyDBClusterMessage",member="CloudwatchLogsExportConfiguration")`)
//! — so every entry is held to the list of the engine the cluster RUNS, and an entry outside it
//! is refused `InvalidParameterCombination` (HTTP 400) with nothing stored. The published lists
//! are:
//!
//! * Aurora MySQL — `audit | error | general | instance | slowquery | iam-db-auth-error`
//! * Aurora PostgreSQL — `instance | postgresql | iam-db-auth-error`
//! * RDS for MySQL — `error | general | slowquery | iam-db-auth-error`
//! * RDS for PostgreSQL — `postgresql | upgrade | iam-db-auth-error`
//!
//! The refusal names the types the engine does not export and the engine VERSION the cluster
//! would run, so the version is read off the catalogue this service itself publishes
//! (`DescribeDBEngineVersions(Engine=…, DefaultOnly=true)`) rather than written out here.
//!
//! The table spans what the rule generalises over: all four engines the members publish a list
//! for, both cluster TYPES (Aurora DB clusters and Multi-AZ DB clusters), a request that names
//! its `EngineVersion` and one that leaves the default to be resolved, and a list carrying one
//! entry outside the engine's list beside one inside it — whose refusal names only the entry
//! outside, in the order the request carried them. `ModifyDBCluster` is asserted against the
//! same lists, and a refused modification is asserted to leave `EnabledCloudwatchLogsExports`
//! exactly as it was.
//!
//! Every call goes over the wire through the harness in `db_instances.rs`, so the assertions
//! read the XML the emulator itself answered with.

use crate::db_engine_versions::list_members;
use crate::db_instances::{call, emulator, expect_error, expect_ok, subtrees, text, texts};
use crate::lifecycle_poll_loops::poll_until;
use smithy_server_runtime::MultiServiceRouter;

/// The `awsQueryError` code of the service-common `InvalidParameterCombination` sender error.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// The status a cluster reports once the transition the create owes has come due, which is the
/// state a modification can be performed in.
const AVAILABLE: &str = "available";

/// The settings a Multi-AZ DB cluster requires, as `CreateDBCluster` documents them for that
/// cluster type ("This setting is required to create a Multi-AZ DB cluster").
const MULTI_AZ_SETTINGS: &[(&str, &str)] = &[
    ("AllocatedStorage", "100"),
    ("DBClusterInstanceClass", "db.m6gd.xlarge"),
    ("StorageType", "io1"),
    ("Iops", "1000"),
];

/// The sentence Amazon RDS answers for log types an engine version does not export, spelled out
/// here so the wording is pinned by the test rather than by the code under test.
fn cannot_use_log_types(types: &[&str], engine: &str, engine_version: &str) -> String {
    format!(
        "You cannot use the log types '{}' with engine version {engine} {engine_version}. \
         For supported log types, see the documentation.",
        types.join("', '")
    )
}

/// One row: a cluster engine, a log type its own published list carries, and one it does not.
struct Row {
    engine: &'static str,
    /// Whether the engine creates a Multi-AZ DB cluster, which carries four required settings
    /// of its own.
    multi_az: bool,
    published: &'static str,
    /// A log type ANOTHER engine on this table exports and this one does not, so the refusal is
    /// the per-engine list's doing rather than a global vocabulary.
    outside: &'static str,
}

/// One row per engine the cluster log-export members publish a list for.
const ROWS: &[Row] = &[
    Row {
        engine: "aurora-mysql",
        multi_az: false,
        published: "slowquery",
        outside: "postgresql",
    },
    Row {
        engine: "aurora-postgresql",
        multi_az: false,
        published: "postgresql",
        outside: "slowquery",
    },
    Row {
        engine: "mysql",
        multi_az: true,
        published: "slowquery",
        outside: "upgrade",
    },
    Row {
        engine: "postgres",
        multi_az: true,
        published: "upgrade",
        outside: "general",
    },
];

/// What `DescribeDBEngineVersions(DefaultOnly)` publishes as `engine`'s default version — the
/// version a create that names none resolves to, which is what the refusal names.
async fn default_version(router: &MultiServiceRouter, engine: &str) -> String {
    let body = expect_ok(
        engine,
        call(
            router,
            "DescribeDBEngineVersions",
            &[
                ("Engine", engine.to_string()),
                ("DefaultOnly", "true".to_string()),
            ],
        )
        .await,
    );
    let found = subtrees(&body, "DBEngineVersion");
    assert_eq!(
        found.len(),
        1,
        "case {engine:?}: DefaultOnly must report exactly one version, got {found:?} in {body}"
    );
    let version = text(&found[0], "EngineVersion");
    assert!(
        !version.is_empty(),
        "case {engine:?}: the default version must be reported, got {body}"
    );
    version
}

/// `CreateDBCluster` for one row, naming `log_types` as the log exports and `engine_version`
/// when the row's case gives one.
async fn create(
    router: &MultiServiceRouter,
    row: &Row,
    identifier: &str,
    engine_version: Option<&str>,
    log_types: &[&str],
) -> (u16, String) {
    let mut params: Vec<(String, String)> = vec![
        ("DBClusterIdentifier".to_string(), identifier.to_string()),
        ("Engine".to_string(), row.engine.to_string()),
    ];
    if let Some(version) = engine_version {
        params.push(("EngineVersion".to_string(), version.to_string()));
    }
    if row.multi_az {
        for (member, value) in MULTI_AZ_SETTINGS {
            params.push(((*member).to_string(), (*value).to_string()));
        }
    }
    for (index, log_type) in log_types.iter().enumerate() {
        params.push((
            // One entry of `EnableCloudwatchLogsExports`, which is a list of strings and so
            // goes on the wire as `<member>.<n>`.
            format!("EnableCloudwatchLogsExports.member.{}", index + 1),
            (*log_type).to_string(),
        ));
    }
    call(router, "CreateDBCluster", &params).await
}

/// Whether this region holds a DB cluster under `identifier` at all.
async fn is_recorded(router: &MultiServiceRouter, identifier: &str) -> bool {
    let no_params: [(&str, &str); 0] = [];
    let body = expect_ok(
        "describe every cluster",
        call(router, "DescribeDBClusters", &no_params).await,
    );
    texts(&body, "DBClusterIdentifier")
        .iter()
        .any(|held| held == identifier)
}

/// The one `<DBCluster>` subtree `DescribeDBClusters` reports for `identifier`.
async fn described(router: &MultiServiceRouter, case: &str, identifier: &str) -> String {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeDBClusters",
            &[("DBClusterIdentifier", identifier)],
        )
        .await,
    );
    subtrees(&body, "DBCluster")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the cluster must be reported, got {body}"))
}

/// Assert the refusal's exact `<Message>` and its sender class.
fn assert_refusal(case: &str, body: &str, expected: &str) {
    let message = text(body, "Message");
    assert_eq!(
        message, expected,
        "case {case:?}: expected the message {expected:?}, got {message:?} in {body}"
    );
    let kind = text(body, "Type");
    assert_eq!(
        kind, "Sender",
        "case {case:?}: expected a Sender fault, got {kind:?} in {body}"
    );
}

#[tokio::test]
async fn a_log_type_the_cluster_engine_does_not_export_is_refused() {
    let router = emulator();
    for (index, row) in ROWS.iter().enumerate() {
        let resolved = default_version(&router, row.engine).await;
        // Half the rows name the version they resolve to and half leave it to be resolved:
        // either way the refusal names the version the cluster would have run.
        let named_version = index % 2 == 0;
        let case = format!(
            "{} asked to export {}{}",
            row.engine,
            row.outside,
            if named_version {
                " with the version named"
            } else {
                " with no version named"
            }
        );
        let identifier = format!("emu-clusterlogexport-bad-{index}");
        let body = expect_error(
            &case,
            create(
                &router,
                row,
                &identifier,
                named_version.then_some(resolved.as_str()),
                // One entry the engine exports beside one it does not: the refusal names only
                // the one it does not.
                &[row.published, row.outside],
            )
            .await,
            400,
            INVALID_PARAMETER_COMBINATION,
        );
        assert_refusal(
            &case,
            &body,
            &cannot_use_log_types(&[row.outside], row.engine, &resolved),
        );
        assert!(
            !is_recorded(&router, &identifier).await,
            "case {case:?}: a refused create must leave no cluster in the store"
        );
    }
}

#[tokio::test]
async fn every_type_outside_the_cluster_engines_list_is_named() {
    let router = emulator();
    // A list mixing a type the engine exports with two it does not: the refusal names the two
    // it does not, in the order the request carried them, so one answer covers the whole list.
    let case = "aurora-mysql asked to export one supported and two unsupported types";
    let resolved = default_version(&router, "aurora-mysql").await;
    let body = expect_error(
        case,
        create(
            &router,
            &ROWS[0],
            "emu-clusterlogexport-many",
            None,
            &["error", "postgresql", "upgrade"],
        )
        .await,
        400,
        INVALID_PARAMETER_COMBINATION,
    );
    assert_refusal(
        case,
        &body,
        &cannot_use_log_types(&["postgresql", "upgrade"], "aurora-mysql", &resolved),
    );
}

#[tokio::test]
async fn a_published_log_type_is_accepted_and_stored() {
    let router = emulator();
    for (index, row) in ROWS.iter().enumerate() {
        let identifier = format!("emu-clusterlogexport-good-{index}");
        let case = format!("{} asked to export {}", row.engine, row.published);
        let body = expect_ok(
            &case,
            create(&router, row, &identifier, None, &[row.published]).await,
        );
        let reported = list_members(&body, "EnabledCloudwatchLogsExports");
        assert!(
            reported.iter().any(|value| value == row.published),
            "case {case:?}: expected the cluster to export {:?}, got {reported:?} in {body}",
            row.published
        );
        // And the stored record is what a later read answers from.
        let held = list_members(
            &described(&router, &case, &identifier).await,
            "EnabledCloudwatchLogsExports",
        );
        assert_eq!(
            held,
            vec![row.published.to_string()],
            "case {case:?}: expected the stored cluster to export exactly {:?}, got {held:?}",
            row.published
        );
    }
}

#[tokio::test]
async fn a_modification_is_held_to_the_same_published_list() {
    let router = emulator();
    // One Aurora cluster of each engine family, created exporting a type its own list carries,
    // so a refused modification has an export list to leave unchanged.
    for (index, row) in ROWS.iter().enumerate().filter(|(_, row)| !row.multi_az) {
        let identifier = format!("emu-clusterlogexport-modify-{index}");
        let case = format!("{} modified to export {}", row.engine, row.outside);
        expect_ok(
            &case,
            create(&router, row, &identifier, None, &[row.published]).await,
        );
        // A modification is performed on an `available` cluster, which the clock makes due:
        // looked for again until it holds rather than waited out.
        poll_until(
            &case,
            "the created cluster reaches available",
            || {
                let identifier = identifier.clone();
                let router = &router;
                async move {
                    call(
                        router,
                        "DescribeDBClusters",
                        &[("DBClusterIdentifier", identifier.as_str())],
                    )
                    .await
                }
            },
            |status, body| status == 200 && text(body, "Status") == AVAILABLE,
        )
        .await;

        let resolved = default_version(&router, row.engine).await;
        let body = expect_error(
            &case,
            call(
                &router,
                "ModifyDBCluster",
                &[
                    ("DBClusterIdentifier", identifier.as_str()),
                    ("ApplyImmediately", "true"),
                    (
                        "CloudwatchLogsExportConfiguration.EnableLogTypes.member.1",
                        row.outside,
                    ),
                ],
            )
            .await,
            400,
            INVALID_PARAMETER_COMBINATION,
        );
        assert_refusal(
            &case,
            &body,
            &cannot_use_log_types(&[row.outside], row.engine, &resolved),
        );
        // A refused modification changes nothing: the cluster exports exactly what it did.
        let held = list_members(
            &described(&router, &case, &identifier).await,
            "EnabledCloudwatchLogsExports",
        );
        assert_eq!(
            held,
            vec![row.published.to_string()],
            "case {case:?}: a refused modification must leave the export list unchanged, got \
             {held:?}"
        );

        // And a type the engine DOES export is accepted and joins the list.
        let accepted = expect_ok(
            &case,
            call(
                &router,
                "ModifyDBCluster",
                &[
                    ("DBClusterIdentifier", identifier.as_str()),
                    ("ApplyImmediately", "true"),
                    (
                        "CloudwatchLogsExportConfiguration.EnableLogTypes.member.1",
                        "iam-db-auth-error",
                    ),
                ],
            )
            .await,
        );
        let reported = list_members(&accepted, "EnabledCloudwatchLogsExports");
        assert_eq!(
            reported,
            vec![row.published.to_string(), "iam-db-auth-error".to_string()],
            "case {case:?}: an enabled published log type joins the list, got {reported:?} in \
             {accepted}"
        );
        let held = list_members(
            &described(&router, &case, &identifier).await,
            "EnabledCloudwatchLogsExports",
        );
        assert_eq!(
            held,
            vec![row.published.to_string(), "iam-db-auth-error".to_string()],
            "case {case:?}: the stored cluster carries the enabled log type, got {held:?}"
        );
    }
}
