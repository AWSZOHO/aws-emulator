// SPDX-License-Identifier: CC0-1.0

//! What a backup-capable cache reports as its daily snapshot window.
//!
//! The rule under test: `SnapshotWindow` is a member ElastiCache RESOLVES when it
//! creates a cache that takes backups — "The daily time range (in UTC) during which
//! ElastiCache begins taking a daily snapshot of your node group (shard) … If you do
//! not specify this parameter, ElastiCache automatically chooses an appropriate time
//! range" — so a replication group, and a cluster of an engine that takes backups,
//! carries one for the rest of its life: the window a create or a modify named, else the
//! service's own, reported on the create's own answer, on every read, and on the delete's
//! final view. The member is "only valid if the `Engine` parameter is `redis`", so a
//! Memcached cluster carries none.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts, so a response that is not computed from persisted state cannot pass. The
//! table's axis is what the rule generalises over: the engine, whether the request named
//! a window, where in the 24-hour clock that window sits, and whether a later modify
//! replaced it — one `CreateReplicationGroup` is only one row.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::harness::{
    params, poll_until, release_pending_changes, Emulator, Reply, REGION, TEST_NODE_TYPE,
};

/// One row: how the group is created, what it must report, and the window a
/// later `ModifyReplicationGroup` sets on it.
#[derive(Debug, Clone, Copy)]
struct WindowCase {
    /// Names the row in every assertion, and the group it creates.
    id: &'static str,
    /// The form pairs sent beside the id and the description.
    extra: &'static [(&'static str, &'static str)],
    /// The window the create must report, or `None` where the request named none
    /// and the SERVICE chooses it.
    created_window: Option<&'static str>,
    /// The window a following `ModifyReplicationGroup` names, if any.
    modify_to: Option<&'static str>,
}

/// The axis: the engine, whether the create named a window, where that window
/// sits on the 24-hour clock (the day's first minute, the documented example's
/// own range, its last hour), and whether a modify replaced it afterwards.
const CASES: &[WindowCase] = &[
    WindowCase {
        id: "sw-redis-default",
        extra: &[("Engine", "redis")],
        created_window: None,
        modify_to: None,
    },
    WindowCase {
        id: "sw-valkey-default",
        // A Valkey group must state whether it encrypts in transit, so every
        // Valkey row carries that statement beside what it is testing.
        extra: &[("Engine", "valkey"), ("TransitEncryptionEnabled", "false")],
        created_window: None,
        modify_to: None,
    },
    WindowCase {
        id: "sw-redis-named",
        extra: &[("Engine", "redis"), ("SnapshotWindow", "12:00-13:00")],
        created_window: Some("12:00-13:00"),
        modify_to: None,
    },
    WindowCase {
        // The first minute of the day, and a retention limit beside it: the two
        // backup settings travel together.
        id: "sw-valkey-midnight",
        extra: &[
            ("Engine", "valkey"),
            ("TransitEncryptionEnabled", "false"),
            ("SnapshotWindow", "00:00-01:00"),
            ("SnapshotRetentionLimit", "7"),
        ],
        created_window: Some("00:00-01:00"),
        modify_to: None,
    },
    WindowCase {
        // The last hour of the day, on a group of two member clusters.
        id: "sw-redis-last-hour",
        extra: &[
            ("Engine", "redis"),
            ("NumCacheClusters", "2"),
            ("SnapshotWindow", "23:00-23:59"),
        ],
        created_window: Some("23:00-23:59"),
        modify_to: None,
    },
    WindowCase {
        // A group created without a window, whose window a modify then sets:
        // the read must report what was configured, not nothing.
        id: "sw-redis-modified",
        extra: &[("Engine", "redis")],
        created_window: None,
        modify_to: Some("07:30-08:30"),
    },
    WindowCase {
        // A window named at create and replaced by a modify.
        id: "sw-valkey-replaced",
        extra: &[
            ("Engine", "valkey"),
            ("TransitEncryptionEnabled", "false"),
            ("SnapshotWindow", "04:00-05:00"),
        ],
        created_window: Some("04:00-05:00"),
        modify_to: Some("21:15-22:15"),
    },
];

/// Create one replication group.
async fn create_group(emulator: &Emulator, id: &str, extra: &[(&str, &str)]) -> Reply {
    let mut pairs = params(&[
        ("ReplicationGroupId", id),
        (
            "ReplicationGroupDescription",
            "a group this suite reads the backup window of",
        ),
        ("CacheNodeType", TEST_NODE_TYPE),
    ]);
    pairs.extend(params(extra));
    emulator.call("CreateReplicationGroup", &pairs).await
}

/// The window `reply` reports for the ONE replication group it carries.
fn group_window(reply: &Reply) -> Option<&str> {
    reply.text("ReplicationGroup/SnapshotWindow")
}

/// Assert `reported` is the window `expected` names, or — where the service
/// chose it — that a window of the documented form was reported at all.
fn assert_window(case: &str, where_from: &str, expected: Option<&str>, reported: Option<&str>) {
    match expected {
        Some(window) => assert_eq!(
            reported,
            Some(window),
            "case {case:?} ({where_from}): expected SnapshotWindow {window:?}, got {reported:?}"
        ),
        // The value is the SERVICE's own choice, so the row asserts what makes it
        // one rather than a literal: it is reported at all, and it is a daily UTC
        // time range of the form the member documents.
        None => assert!(
            reported.is_some_and(state::is_snapshot_window),
            "case {case:?} ({where_from}): expected a daily snapshot window of the service's own, \
             got {reported:?}"
        ),
    }
}

#[tokio::test]
async fn every_replication_group_reports_its_daily_snapshot_window() {
    for case in CASES {
        let emulator = Emulator::new();
        let created = create_group(&emulator, case.id, case.extra).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: the create must answer 200, got {} {}",
            case.id, created.status, created.body
        );
        // Cause 3's path: the create's OWN answer carries the window.
        assert_window(case.id, "create", case.created_window, group_window(&created));
        let window_at_create = group_window(&created)
            .map(str::to_string)
            .unwrap_or_default();

        // The group settles on the clock; the read is taken once it is
        // `available`, by looking again rather than by waiting a fixed time.
        release_pending_changes(&emulator);
        let described = poll_until(
            &emulator,
            REGION,
            case.id,
            "the group reaching available",
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", case.id)]),
            |reply| reply.text("ReplicationGroup/Status") == Some(state::STATUS_AVAILABLE),
        )
        .await;
        // The round trip: the read reports the window out of the store, which is
        // the one the create answered with.
        assert_eq!(
            group_window(&described),
            Some(window_at_create.as_str()),
            "case {:?} (describe): expected the stored window {window_at_create:?}, got {}",
            case.id,
            described.body
        );

        // Every member cluster of the group carries the group's window as its
        // own: a member's daily snapshot is the group's.
        let members: Vec<String> = described
            .all("MemberClusters/ClusterId")
            .into_iter()
            .map(str::to_string)
            .collect();
        assert!(
            !members.is_empty(),
            "case {:?}: the group must report the member clusters it is made of, got {}",
            case.id,
            described.body
        );
        for member in &members {
            let cluster = emulator
                .call(
                    "DescribeCacheClusters",
                    &params(&[("CacheClusterId", member)]),
                )
                .await;
            assert_eq!(
                cluster.text("CacheCluster/SnapshotWindow"),
                Some(window_at_create.as_str()),
                "case {:?} (member {member}): expected the group's window \
                 {window_at_create:?}, got {}",
                case.id,
                cluster.body
            );
        }

        // Cause 1's path: a window the modify sets is what the next read reports.
        let expected_window = match case.modify_to {
            Some(window) => {
                let modified = emulator
                    .call(
                        "ModifyReplicationGroup",
                        &params(&[
                            ("ReplicationGroupId", case.id),
                            ("SnapshotWindow", window),
                            ("ApplyImmediately", "true"),
                        ]),
                    )
                    .await;
                assert_eq!(
                    modified.status, 200,
                    "case {:?}: the modify must answer 200, got {} {}",
                    case.id, modified.status, modified.body
                );
                assert_window(case.id, "modify", Some(window), group_window(&modified));
                release_pending_changes(&emulator);
                let reread = poll_until(
                    &emulator,
                    REGION,
                    case.id,
                    "the group reaching available after the modify",
                    "DescribeReplicationGroups",
                    &params(&[("ReplicationGroupId", case.id)]),
                    |reply| reply.text("ReplicationGroup/Status") == Some(state::STATUS_AVAILABLE),
                )
                .await;
                assert_window(
                    case.id,
                    "describe after the modify",
                    Some(window),
                    group_window(&reread),
                );
                window.to_string()
            }
            None => window_at_create.clone(),
        };

        // Cause 4's path: the delete's final view of the group carries it too.
        let deleted = emulator
            .call(
                "DeleteReplicationGroup",
                &params(&[("ReplicationGroupId", case.id)]),
            )
            .await;
        assert_eq!(
            deleted.status, 200,
            "case {:?}: the delete must answer 200, got {} {}",
            case.id, deleted.status, deleted.body
        );
        assert_window(
            case.id,
            "delete",
            Some(expected_window.as_str()),
            group_window(&deleted),
        );
    }
}

/// One standalone-cluster row: the engine the cluster runs and the window it
/// must report.
#[derive(Debug, Clone, Copy)]
struct ClusterCase {
    /// Names the row in every assertion.
    case: &'static str,
    id: &'static str,
    /// The form pairs sent beside `CacheClusterId` and the node type.
    extra: &'static [(&'static str, &'static str)],
    /// The window the cluster must report, or `None` where the request named
    /// none and the SERVICE chooses it.
    expected: Option<&'static str>,
}

#[tokio::test]
async fn a_cluster_reports_a_window_only_where_its_engine_takes_backups() {
    // The axis: the engine a standalone cluster runs — every token
    // `state::ENGINES` holds — and whether the create named a window.
    let cases: &[ClusterCase] = &[
        ClusterCase {
            case: "redis, no window named",
            id: "sw-cluster-redis",
            extra: &[("Engine", "redis")],
            expected: None,
        },
        ClusterCase {
            case: "valkey, no window named",
            id: "sw-cluster-valkey",
            extra: &[("Engine", "valkey")],
            expected: None,
        },
        ClusterCase {
            case: "redis, a window named",
            id: "sw-cluster-named",
            extra: &[("Engine", "redis"), ("SnapshotWindow", "02:30-03:30")],
            expected: Some("02:30-03:30"),
        },
    ];

    let emulator = Emulator::new();
    for ClusterCase {
        case,
        id,
        extra,
        expected,
    } in cases
    {
        let mut pairs = params(&[("CacheClusterId", id), ("CacheNodeType", TEST_NODE_TYPE)]);
        pairs.extend(params(extra));
        let created = emulator.call("CreateCacheCluster", &pairs).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must answer 200, got {} {}",
            created.status, created.body
        );
        assert_window(
            case,
            "create",
            *expected,
            created.text("CacheCluster/SnapshotWindow"),
        );
        let reported = created
            .text("CacheCluster/SnapshotWindow")
            .map(str::to_string)
            .unwrap_or_default();
        release_pending_changes(&emulator);
        let described = emulator
            .call("DescribeCacheClusters", &params(&[("CacheClusterId", id)]))
            .await;
        assert_eq!(
            described.text("CacheCluster/SnapshotWindow"),
            Some(reported.as_str()),
            "case {case:?} (describe): expected the stored window {reported:?}, got {}",
            described.body
        );
    }

    // "This parameter is only valid if the `Engine` parameter is `redis`": a
    // Memcached cluster takes no backups, so it reports no window at all.
    let memcached = emulator
        .call(
            "CreateCacheCluster",
            &params(&[
                ("CacheClusterId", "sw-cluster-memcached"),
                ("CacheNodeType", TEST_NODE_TYPE),
                ("Engine", "memcached"),
            ]),
        )
        .await;
    assert_eq!(
        memcached.status, 200,
        "case memcached: the create must answer 200, got {} {}",
        memcached.status, memcached.body
    );
    assert_eq!(
        memcached.text("CacheCluster/SnapshotWindow"),
        None,
        "case memcached: a cluster that takes no backups must report no SnapshotWindow, got {}",
        memcached.body
    );
}
