// SPDX-License-Identifier: CC0-1.0

//! A cluster this service provisions settles for a client that does nothing but
//! READ it back.
//!
//! The RULE under test: `CreateCluster` answers with the cluster in the
//! transient `creating` status — Amazon Redshift brings the cluster up by itself
//! and the only way a client learns it is up is by reading it again — and the
//! `creating` -> `available` transition this service owes its own clock
//! ([`state::PROVISIONING_SPAN`]) is crossed by the time that client's next call
//! is served, so the reads it takes converge on `available` whatever wall-clock
//! budget its session has left and however little it is willing to wait. Once
//! they have converged the cluster publishes its connection endpoint, and the
//! cluster-scoped surface Amazon Redshift gates on `ClusterStatus` — the usage
//! limits set on the cluster's features — is served rather than refused with
//! `InvalidClusterState`.
//!
//! The table spans what the rule generalises over: the shape of the cluster the
//! client provisioned (single node or several, which node type, how many nodes,
//! encrypted or not, public or not), none of which the settlement looks at. Each
//! row is one client session, and the recorded single-node `ra3.large` create is
//! one row of it.
//!
//! Nothing here stops, advances or waits on the emulator's clock: that is the
//! whole point — a client of the SERVED emulator can do none of those things.
//! The wait is on the CONDITION (the harness's [`Emulator::poll_until`], under
//! its generous deadline), so a slow or loaded host only costs a row more polls.
//!
//! The harness is shared with [`crate::cluster_lifecycle`], which owns it.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{all_text, Emulator, HARNESS_MASTER_PASSWORD};

/// One row: a client session that provisions one cluster of its own shape.
struct Session {
    /// What the row is, for every assertion message.
    case: &'static str,
    /// The cluster the session provisions.
    identifier: &'static str,
    /// What its `CreateCluster` carries beyond the identifier and the admin
    /// credentials every create needs.
    shape: Vec<(&'static str, &'static str)>,
}

/// The rows, each a cluster shape a create admits.
///
/// The node types are the published catalogue's
/// (`state::SINGLE_NODE_NODE_TYPES` for the single-node rows, and the
/// multi-node rows name types from the same catalogue), so a row names a
/// cluster this service can really provision.
fn sessions() -> Vec<Session> {
    vec![
        Session {
            case: "a single-node ra3.large cluster, encrypted and private",
            identifier: "reads-alone-single",
            shape: vec![
                ("NodeType", "ra3.large"),
                ("ClusterType", "single-node"),
                ("DBName", "dev"),
                ("Encrypted", "true"),
                ("PubliclyAccessible", "false"),
                ("AutomatedSnapshotRetentionPeriod", "1"),
            ],
        },
        Session {
            case: "a two-node dc2.large cluster",
            identifier: "reads-alone-two-nodes",
            shape: vec![
                ("NodeType", "dc2.large"),
                ("ClusterType", "multi-node"),
                ("NumberOfNodes", "2"),
            ],
        },
        Session {
            case: "a four-node ra3.4xlarge cluster, public and unencrypted",
            identifier: "reads-alone-four-nodes",
            shape: vec![
                ("NodeType", "ra3.4xlarge"),
                ("ClusterType", "multi-node"),
                ("NumberOfNodes", "4"),
                ("Encrypted", "false"),
                ("PubliclyAccessible", "true"),
            ],
        },
        Session {
            case: "a single-node rg.large cluster left on every default",
            identifier: "reads-alone-defaults",
            shape: vec![("NodeType", "rg.large"), ("ClusterType", "single-node")],
        },
    ]
}

/// The whole `CreateCluster` request of one row.
fn create_params(row: &Session) -> Vec<(&str, &str)> {
    let mut params: Vec<(&str, &str)> = vec![
        ("ClusterIdentifier", row.identifier),
        ("MasterUsername", "adminuser"),
        ("MasterUserPassword", HARNESS_MASTER_PASSWORD),
    ];
    params.extend_from_slice(&row.shape);
    params
}

/// Whether `id` has the form of a UUID: five hyphen-separated groups of
/// lowercase hexadecimal of the published lengths.
fn is_uuid(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .map(|group| group.len())
            .eq([8, 4, 4, 4, 12])
        && groups
            .iter()
            .all(|group| group.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Every row: the create announces `creating`, reads alone reach `available`,
/// the settled cluster publishes its endpoint, and the usage-limit surface the
/// cluster's status gates is then served.
#[tokio::test]
async fn a_cluster_settles_on_the_reads_a_client_takes_and_then_serves_its_usage_limits() {
    let emulator = Emulator::new();

    for row in sessions() {
        let created = emulator.call("CreateCluster", &create_params(&row)).await;
        assert_eq!(
            created.status, 200,
            "case {}: expected CreateCluster 200, got {} with body {}",
            row.case, created.status, created.body
        );
        // The transient side of the transition is on the wire of the call that
        // starts the work, which is where a client reads it.
        assert_eq!(
            created.text("ClusterStatus").as_deref(),
            Some(state::STATUS_CREATING),
            "case {}: expected CreateCluster to answer ClusterStatus={}, got {:?} with body {}",
            row.case,
            state::STATUS_CREATING,
            created.text("ClusterStatus"),
            created.body
        );

        // Reads, and nothing else: no clock is stopped, advanced or waited on.
        let read = vec![("ClusterIdentifier", row.identifier)];
        let (settled, _polls) = emulator
            .poll_until(row.case, "DescribeClusters", &read, |answer| {
                answer.text("ClusterStatus").as_deref() == Some(state::STATUS_AVAILABLE)
            })
            .await;
        assert_eq!(
            settled.text("ClusterAvailabilityStatus").as_deref(),
            Some(state::AVAILABILITY_STATUS_AVAILABLE),
            "case {}: expected the settled cluster to report ClusterAvailabilityStatus={}, got \
             {:?} with body {}",
            row.case,
            state::AVAILABILITY_STATUS_AVAILABLE,
            settled.text("ClusterAvailabilityStatus"),
            settled.body
        );
        // A cluster that is serving publishes the address a client connects to,
        // which it did not while it was being provisioned.
        let address = settled.text("Address").unwrap_or_default();
        assert!(
            !address.is_empty(),
            "case {}: expected the settled cluster to publish its endpoint address, got {:?} with \
             body {}",
            row.case,
            settled.text("Address"),
            settled.body
        );
        let port = settled.text("Port").unwrap_or_default();
        assert!(
            port.parse::<u16>().is_ok(),
            "case {}: expected the settled cluster to publish a port, got {port:?} with body {}",
            row.case,
            settled.body
        );

        // The surface Amazon Redshift gates on the cluster's status: a client
        // that has only read the cluster back may now configure it, so the
        // create is served and the limit it minted is reachable on its own id.
        let limit = emulator
            .call(
                "CreateUsageLimit",
                &[
                    ("ClusterIdentifier", row.identifier),
                    ("FeatureType", "spectrum"),
                    ("LimitType", "data-scanned"),
                    ("Amount", "100"),
                ],
            )
            .await;
        assert_eq!(
            limit.status, 200,
            "case {}: expected CreateUsageLimit on the settled cluster to be served, got {} with \
             body {}",
            row.case, limit.status, limit.body
        );
        let usage_limit_id = limit.text("UsageLimitId").unwrap_or_default();
        assert!(
            is_uuid(&usage_limit_id),
            "case {}: expected a minted UUID UsageLimitId, got {usage_limit_id:?} with body {}",
            row.case,
            limit.body
        );
        let listed = emulator.call("DescribeUsageLimits", &read).await;
        assert_eq!(
            listed.status, 200,
            "case {}: expected DescribeUsageLimits 200, got {} with body {}",
            row.case, listed.status, listed.body
        );
        assert_eq!(
            all_text(&listed.body, "UsageLimitId"),
            vec![usage_limit_id.clone()],
            "case {}: expected the cluster's limits to be exactly the one just minted \
             ({usage_limit_id}), got {:?} with body {}",
            row.case,
            all_text(&listed.body, "UsageLimitId"),
            listed.body
        );
    }
}
