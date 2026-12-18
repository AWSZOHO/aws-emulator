// SPDX-License-Identifier: CC0-1.0

//! What an Amazon EKS cluster's control plane logging does NOT export, across the two
//! services that have to agree for a client to see it.
//!
//! RULE: `LogSetup$enabled` is "If a log type is enabled, that log type exports its
//! control plane logs to CloudWatch Logs. If a log type isn't enabled, that log type
//! doesn't export its control plane logs. Each individual log type can be enabled or
//! disabled independently" — so a type nobody enabled exports NOTHING, and a cluster whose
//! configuration enables no type at all has no log group of its own
//! (`/aws/eks/<cluster name>/cluster`) and no stream under it. That is what makes an
//! enabled type observably different from a disabled one, and it holds whichever call set
//! the configuration — `CreateCluster` or `UpdateClusterConfig` — and whatever else an
//! update changes.
//!
//! The other half of the rule — what an ENABLED type exports — is pinned by
//! `eks_control_plane_logs.rs` beside this file, which also owns the ONE copy of the
//! EKS-and-CloudWatch-Logs harness both halves drive ([`crate::eks_control_plane_logs`]):
//! this suite calls it rather than compiling a second copy, because this crate's one
//! integration-test target links every service crate of the workspace and its compiled
//! code has to stay inside the link budget. This suite pins the negative half, which a
//! client can only observe as an absence, so every row that asserts an absence is read
//! BESIDE a cluster of the same account that does export: a log group missing because the
//! service exported nothing is only meaningful when the service's export is working.
//!
//! The rows differ along what the rule generalises over: the FORM of a configuration that
//! enables nothing (every type named and switched off, a subset switched off, an enabling
//! entry naming no type, no entry at all, no `logging` member), WHICH call carries it
//! (create or update), and WHAT ELSE an update changes (a logging-free update changes no
//! export at all).

use serde_json::{json, Value};

use crate::eks_control_plane_logs::{cluster_log_group, disabling, enabling, Emulator};

/// Every member of `LogType`, as the EKS model declares them.
const EVERY_LOG_TYPE: &[&str] = &[
    "api",
    "audit",
    "authenticator",
    "controllerManager",
    "scheduler",
];

/// The types a cluster REPORTS as exporting, read off the `LogSetup` groups
/// `Cluster$logging` carries.
fn reported_enabled_types(cluster: &Value) -> Vec<String> {
    cluster["logging"]["clusterLogging"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|setup| setup["enabled"] == json!(true))
        .flat_map(|setup| {
            setup["types"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect::<Vec<String>>()
        })
        .collect()
}

/// Assert that CloudWatch Logs holds nothing at all for this cluster: no group, so no
/// stream and no record either.
async fn assert_no_export(emulator: &Emulator, cluster: &str, case: &str) {
    assert!(
        !emulator.holds_log_group(cluster, case).await,
        "case {case:?}: a cluster that enables no log type must have no log group, got {}",
        cluster_log_group(cluster)
    );
}

/// Assert that the cluster's group holds exactly `expected` streams, by name.
async fn assert_streams(emulator: &Emulator, cluster: &str, expected: &[&str], case: &str) {
    assert!(
        emulator.holds_log_group(cluster, case).await,
        "case {case:?}: CloudWatch Logs must hold {}, got none",
        cluster_log_group(cluster)
    );
    let streams = emulator.log_streams(cluster, case).await;
    assert_eq!(
        streams.len(),
        expected.len(),
        "case {case:?}: expected exactly the streams {expected:?}, got {streams:?}"
    );
    for component in expected {
        let prefix = format!("{component}-");
        let found: Vec<&String> = streams
            .iter()
            .filter(|stream| {
                stream.strip_prefix(prefix.as_str()).is_some_and(|suffix| {
                    // `kube-apiserver-audit-<suffix>` also starts with `kube-apiserver-`,
                    // so a stream only belongs to this component when what follows the
                    // component's name is the suffix itself.
                    !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
                })
            })
            .collect();
        assert_eq!(
            found.len(),
            1,
            "case {case:?}: expected exactly one {component:?} stream, got {streams:?}"
        );
    }
}

/// One row of the create-time table: a `logging` a create carries, and whether the cluster
/// it creates exports anything at all.
struct CreateRow {
    case: &'static str,
    cluster: &'static str,
    /// The `logging` member the create carries, or `None` for a create that carries none.
    logging: Option<Value>,
    /// The types the configuration enables, in the order the model declares them — what
    /// the cluster must report as its enabled group.
    enabled: Vec<&'static str>,
    /// The streams the cluster's group must hold, named after the control plane component
    /// of each exporting type — EMPTY for a configuration that enables nothing, which has
    /// no group at all.
    streams: Vec<&'static str>,
}

#[tokio::test]
async fn a_configuration_that_enables_no_log_type_exports_nothing() {
    let emulator = Emulator::new();

    let rows = vec![
        CreateRow {
            case: "every type named and switched off",
            cluster: "cp-off-every-type",
            logging: Some(disabling(EVERY_LOG_TYPE)),
            enabled: vec![],
            streams: vec![],
        },
        CreateRow {
            case: "one type switched off, the rest not named at all",
            cluster: "cp-off-one-type",
            logging: Some(disabling(&["api"])),
            enabled: vec![],
            streams: vec![],
        },
        CreateRow {
            case: "two entries, each switching its own types off",
            cluster: "cp-off-two-entries",
            logging: Some(json!({
                "clusterLogging": [
                    { "types": ["scheduler"], "enabled": false },
                    { "types": ["audit", "authenticator"], "enabled": false },
                ],
            })),
            enabled: vec![],
            streams: vec![],
        },
        CreateRow {
            case: "an enabling entry that names no type",
            cluster: "cp-off-no-type-named",
            logging: Some(enabling(&[])),
            enabled: vec![],
            streams: vec![],
        },
        CreateRow {
            case: "a configuration with no entry at all",
            cluster: "cp-off-no-entry",
            logging: Some(json!({ "clusterLogging": [] })),
            enabled: vec![],
            streams: vec![],
        },
        CreateRow {
            case: "a logging member carrying nothing",
            cluster: "cp-off-empty-logging",
            logging: Some(json!({})),
            enabled: vec![],
            streams: vec![],
        },
        CreateRow {
            case: "no logging member at all",
            cluster: "cp-off-absent-logging",
            logging: None,
            enabled: vec![],
            streams: vec![],
        },
        // The control rows: the same account, the same call, one type switched ON — so
        // every absence above is read beside an export that works. They name types the
        // rows of `eks_control_plane_logs.rs` do not lead with.
        CreateRow {
            case: "one type switched on beside the types switched off",
            cluster: "cp-off-control-mixed",
            logging: Some(json!({
                "clusterLogging": [
                    { "types": ["controllerManager"], "enabled": true },
                    { "types": ["api", "audit", "authenticator", "scheduler"], "enabled": false },
                ],
            })),
            enabled: vec!["controllerManager"],
            streams: vec!["kube-controller-manager"],
        },
        CreateRow {
            case: "two types switched on, the rest never named",
            cluster: "cp-off-control-pair",
            logging: Some(enabling(&["authenticator", "scheduler"])),
            enabled: vec!["authenticator", "scheduler"],
            streams: vec!["authenticator", "kube-scheduler"],
        },
    ];

    for row in rows {
        emulator
            .create_cluster(row.cluster, row.logging.clone(), row.case)
            .await;
        if row.streams.is_empty() {
            assert_no_export(&emulator, row.cluster, row.case).await;
        } else {
            assert_streams(&emulator, row.cluster, &row.streams, row.case).await;
        }

        // What the cluster REPORTS agrees with what it exports: the types it reports as
        // enabled are exactly the types that have a stream.
        let reported =
            reported_enabled_types(&emulator.cluster_when_active(row.cluster, row.case).await);
        assert_eq!(
            reported, row.enabled,
            "case {:?}: the cluster must report {:?} as exporting, got {reported:?}",
            row.case, row.enabled
        );
        assert_eq!(
            reported.len(),
            row.streams.len(),
            "case {:?}: the cluster must report one enabled type per exporting stream \
             {:?}, got {reported:?}",
            row.case,
            row.streams
        );
    }
}

#[tokio::test]
async fn switching_every_type_off_exports_nothing_and_keeps_what_already_exported() {
    let emulator = Emulator::new();
    let case = "types switched off, then on, then off again";
    let cluster = "cp-off-update";

    // A cluster created without logging exports nothing...
    emulator.create_cluster(cluster, None, case).await;
    assert_no_export(&emulator, cluster, case).await;

    // ...and switching ONE type on is what creates the group, with that type's stream and
    // no other: the four types left off have none. The cluster had no group of its own
    // until this call, so turning a type on is what provisioned it.
    emulator.cluster_when_active(cluster, case).await;
    emulator
        .update_config(
            cluster,
            json!({ "logging": enabling(&["audit"]) }),
            "LoggingUpdate",
            case,
        )
        .await;
    assert_streams(&emulator, cluster, &["kube-apiserver-audit"], case).await;

    // Switching it off again changes the cluster's configuration and nothing in
    // CloudWatch Logs: the records already exported belong to the account, so the group
    // and that one stream stay, and no stream appears for a type that is now off.
    let active = emulator.cluster_when_active(cluster, case).await;
    assert_eq!(
        reported_enabled_types(&active),
        vec!["audit".to_string()],
        "case {case:?}: the cluster must report the type it exports, got {}",
        active["logging"]
    );
    emulator
        .update_config(
            cluster,
            json!({ "logging": disabling(EVERY_LOG_TYPE) }),
            "LoggingUpdate",
            case,
        )
        .await;
    assert_streams(&emulator, cluster, &["kube-apiserver-audit"], case).await;
    let active = emulator.cluster_when_active(cluster, case).await;
    assert!(
        reported_enabled_types(&active).is_empty(),
        "case {case:?}: the cluster must report no type as exporting, got {}",
        active["logging"]
    );

    // And an update that carries no `logging` at all exports nothing of its own: the
    // export follows the logging configuration, not any change to the cluster.
    emulator
        .update_config(
            cluster,
            json!({ "resourcesVpcConfig": { "endpointPrivateAccess": true } }),
            "EndpointAccessUpdate",
            case,
        )
        .await;
    assert_streams(&emulator, cluster, &["kube-apiserver-audit"], case).await;

    // The same logging-free update on a cluster that never enabled a type leaves it with
    // no group at all.
    let untouched = "cp-off-update-untouched";
    emulator.create_cluster(untouched, None, case).await;
    emulator.cluster_when_active(untouched, case).await;
    emulator
        .update_config(
            untouched,
            json!({ "resourcesVpcConfig": { "endpointPrivateAccess": true } }),
            "EndpointAccessUpdate",
            case,
        )
        .await;
    assert_no_export(&emulator, untouched, case).await;
}
