// SPDX-License-Identifier: CC0-1.0

//! Which members a CONNECTED cluster's answers carry, and which they do not.
//!
//! Two rules, each asserted over a table whose rows differ along what the rule
//! generalises over (the provider named, whether optional members are supplied, and —
//! for the contrast — the kind of cluster the answer is about):
//!
//! * a cluster `RegisterCluster` connected runs outside Amazon Web Services, so it
//!   has no Amazon EKS control plane and reports none of the settings OF one: the
//!   deletion-protection setting ("This setting only applies to clusters in an active
//!   state", `Cluster$deletionProtection`) and the vended-log-delivery setting are
//!   ABSENT from every answer that returns such a cluster, rather than reported as
//!   switched off. A cluster `CreateCluster` provisioned reports both — that is the
//!   contrast the first suite also asserts, so the rule cannot be satisfied by
//!   dropping the members everywhere;
//! * `connectorConfig.activationCode` is "A unique code associated with the cluster
//!   for registration purposes" — the one-time secret the registration mints for the
//!   caller to put into the connector manifest — so only the registration's own
//!   answer carries it, and no later read of the cluster does, while the rest of the
//!   connector configuration (`activationId`, `activationExpiry`, `provider`,
//!   `roleArn`) is reported by every one of them.
//!
//! The wire harness is the crate's own (`wire.rs`); the cluster calls are the
//! `cluster_lifecycle` helpers and the registration calls the `connected_clusters`
//! ones. Nothing is re-implemented here.

use crate::cluster_lifecycle::{create, delete, describe, minimal_request};
use crate::connected_clusters::{deregister, minimal_registration, register, PASSABLE_ROLE};
use crate::wire::emulator;

/// The members an Amazon EKS control plane has and a connected cluster does not.
const CONTROL_PLANE_SETTINGS: [&str; 2] = ["deletionProtection", "vendedLogs"];

/// Every connected-cluster answer reports none of [`CONTROL_PLANE_SETTINGS`].
fn assert_no_control_plane_settings(case: &str, answered_by: &str, cluster: &serde_json::Value) {
    for member in CONTROL_PLANE_SETTINGS {
        let reported = cluster.get(member);
        assert!(
            reported.is_none_or(serde_json::Value::is_null),
            "case {case:?} answered by {answered_by}: a connected cluster reports no \
             {member}, got {reported:?} on {cluster:?}"
        );
    }
}

#[tokio::test]
async fn a_connected_cluster_reports_no_amazon_eks_control_plane_settings() {
    let router = emulator();

    // The rows differ in the provider named and in which optional members the
    // registration supplies. The providers are members of `ConnectorConfigProvider`
    // (`smithy_query(query="shape", shape="ConnectorConfigProvider")`), and
    // `GKE` is one no case of this slice cited before.
    let cases: Vec<(&str, serde_json::Value)> = vec![
        (
            "only the required members",
            minimal_registration("cm-connected-minimal", "OTHER"),
        ),
        (
            "another provider",
            minimal_registration("cm-connected-gke", "GKE"),
        ),
        (
            "every optional member a registration takes",
            serde_json::json!({
                "name": "cm-connected-tagged",
                "connectorConfig": { "roleArn": PASSABLE_ROLE, "provider": "EKS_ANYWHERE" },
                "clientRequestToken": "token-cm-connected-tagged",
                "tags": { "env": "dev", "team": "platform" },
            }),
        ),
    ];

    for (case, request) in &cases {
        let name = request["name"].as_str().expect("the case names its cluster");

        let registered = register(&router, request).await;
        assert_eq!(
            registered.status, 200,
            "case {case:?}: expected 200 from RegisterCluster, got {registered:?}"
        );
        assert_no_control_plane_settings(case, "RegisterCluster", registered.cluster());

        let described = describe(&router, name).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected 200 from DescribeCluster, got {described:?}"
        );
        assert_no_control_plane_settings(case, "DescribeCluster", described.cluster());

        let deregistered = deregister(&router, name).await;
        assert_eq!(
            deregistered.status, 200,
            "case {case:?}: expected 200 from DeregisterCluster, got {deregistered:?}"
        );
        assert_no_control_plane_settings(case, "DeregisterCluster", deregistered.cluster());
    }

    // THE CONTRAST: a cluster Amazon EKS runs the control plane of reports both
    // settings, so the rule above is about the kind of cluster and not about the
    // members being unreportable.
    let created = create(&router, &minimal_request("cm-managed")).await;
    assert_eq!(
        created.status, 200,
        "the contrast cluster must be created, got {created:?}"
    );
    for (answered_by, cluster) in [
        ("CreateCluster", created.cluster().clone()),
        (
            "DescribeCluster",
            describe(&router, "cm-managed").await.cluster().clone(),
        ),
        (
            "DeleteCluster",
            delete(&router, "cm-managed").await.cluster().clone(),
        ),
    ] {
        for member in CONTROL_PLANE_SETTINGS {
            assert_eq!(
                cluster.get(member),
                Some(&serde_json::Value::Bool(false)),
                "answered by {answered_by}: an Amazon EKS cluster reports {member} as a \
                 boolean, got {:?} on {cluster:?}",
                cluster.get(member)
            );
        }
    }
}

#[tokio::test]
async fn the_activation_code_is_reported_only_by_the_registration() {
    let router = emulator();

    // The rows differ in the provider named and in whether the registration supplies
    // its optional members — the code is minted the same way either way.
    let cases: Vec<(&str, serde_json::Value)> = vec![
        (
            "only the required members",
            minimal_registration("ac-connected-minimal", "OTHER"),
        ),
        (
            "another provider, with tags",
            serde_json::json!({
                "name": "ac-connected-tagged",
                "connectorConfig": { "roleArn": PASSABLE_ROLE, "provider": "RANCHER" },
                "tags": { "env": "dev" },
            }),
        ),
    ];

    for (case, request) in &cases {
        let name = request["name"].as_str().expect("the case names its cluster");

        let registered = register(&router, request).await;
        assert_eq!(
            registered.status, 200,
            "case {case:?}: expected 200 from RegisterCluster, got {registered:?}"
        );
        let minted = registered.cluster()["connectorConfig"]["activationCode"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        assert!(
            !minted.is_empty(),
            "case {case:?}: RegisterCluster mints the activation code, got {:?}",
            registered.cluster()["connectorConfig"]
        );

        // Every later answer carries the rest of the registration and no code.
        let described = describe(&router, name).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected 200 from DescribeCluster, got {described:?}"
        );
        let deregistered = deregister(&router, name).await;
        assert_eq!(
            deregistered.status, 200,
            "case {case:?}: expected 200 from DeregisterCluster, got {deregistered:?}"
        );
        for (answered_by, answer) in [
            ("DescribeCluster", &described),
            ("DeregisterCluster", &deregistered),
        ] {
            let connector = &answer.cluster()["connectorConfig"];
            let reported = connector.get("activationCode");
            assert!(
                reported.is_none_or(serde_json::Value::is_null),
                "case {case:?} answered by {answered_by}: the activation code is the \
                 registration's own, got {reported:?} on {connector:?}"
            );
            for member in ["activationId", "activationExpiry", "provider", "roleArn"] {
                assert_eq!(
                    connector.get(member),
                    registered.cluster()["connectorConfig"].get(member),
                    "case {case:?} answered by {answered_by}: expected the registered \
                     {member}, got {:?}",
                    connector.get(member)
                );
            }
        }
    }
}
