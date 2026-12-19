// SPDX-License-Identifier: CC0-1.0

//! How LONG a launched cluster spends coming up, read off its own timeline, end to end over
//! the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs` owns, so these are the same
//! bytes an SDK client sends. Nothing reaches into the service's state struct: the whole
//! progression is read back through `DescribeCluster` and `ListClusters`.
//!
//! THE RULE: becoming usable is ONE clock-owed transition of the cluster, so a cluster
//! `RunJobFlow` accepted reports itself ready at most one bring-up span after the launch —
//! `Status.Timeline.ReadyDateTime` is at most [`CLUSTER_BRING_UP_SPAN`] after
//! `CreationDateTime`, and strictly after it, with BOTH states the model names for the way up
//! (`STARTING`, then `BOOTSTRAPPING`) observable inside that one span. The two phases are the
//! halves of that transition, not a span each: a client polling a cluster inside its own window
//! has to see it leave provisioning, and a cluster that spent a whole span in each phase in
//! turn would take twice the transition it owes.
//!
//! The assertion is on the cluster's OWN timeline rather than on this case's clock: both
//! instants are facts the record stamps from stored due instants, so a loaded host delays the
//! waits below without moving the span they measure.
//!
//! The rows span what the rule generalises over: how the launch asked for its capacity (an
//! explicit `InstanceGroups` list, a uniform instance count, an `InstanceFleets` list), the
//! release it names, whether it carries a step to run (which decides WHICH ready state it
//! settles in) and whether it asked for a cluster that stays up.
//!
//! Nothing here waits a fixed time and nothing asserts on a clock: each wait LOOKS AGAIN until
//! the condition holds or a generous deadline passes.

use serde_json::{json, Value};
use service_com_amazonaws_emr_elasticmapreduce::state::{
    CLUSTER_BRING_UP_SPAN, CLUSTER_PHASE_SPAN,
};

use crate::job_flow_lifecycle::{at, await_cluster_where, Emr, INSTANCE_PROFILE, SERVICE_ROLE};

/// The states a cluster that is no longer coming up reports
/// (`com.amazonaws.emr#ClusterState` less the two phases of coming up).
const SETTLED: [&str; 5] = [
    "RUNNING",
    "WAITING",
    "TERMINATING",
    "TERMINATED",
    "TERMINATED_WITH_ERRORS",
];

/// The two phases of coming up, in the order a cluster passes through them.
const COMING_UP: [&str; 2] = ["STARTING", "BOOTSTRAPPING"];

/// How the launch asks for its capacity.
#[derive(Debug, Clone, Copy)]
enum Capacity {
    /// An explicit `InstanceGroups` list.
    Groups,
    /// A uniform instance count and primary instance type.
    Uniform,
    /// An `InstanceFleets` list.
    Fleets,
}

/// One row: the launch's shape, and the ready state the rule says its cluster settles in.
struct Row {
    case: &'static str,
    release_label: &'static str,
    capacity: Capacity,
    /// Whether the launch carries a step for the cluster to run once it is up.
    carries_a_step: bool,
    /// Whether the launch asked for a cluster that stays up with no steps left.
    keeps_alive: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "instance groups, no steps, staying up",
            release_label: "emr-7.10.0",
            capacity: Capacity::Groups,
            carries_a_step: false,
            keeps_alive: true,
        },
        Row {
            case: "instance groups, one step to run, staying up",
            release_label: "emr-6.15.0",
            capacity: Capacity::Groups,
            carries_a_step: true,
            keeps_alive: true,
        },
        Row {
            case: "a uniform instance count, no steps, staying up",
            release_label: "emr-6.15.0",
            capacity: Capacity::Uniform,
            carries_a_step: false,
            keeps_alive: true,
        },
        Row {
            case: "instance fleets, no steps, staying up",
            release_label: "emr-7.10.0",
            capacity: Capacity::Fleets,
            carries_a_step: false,
            keeps_alive: true,
        },
        Row {
            case: "instance groups, one step to run, not staying up",
            release_label: "emr-7.10.0",
            capacity: Capacity::Groups,
            carries_a_step: true,
            keeps_alive: false,
        },
    ]
}

/// The step a row's launch carries: a command line that WAITS, so the cluster is still
/// running it while this case reads the timeline it came up on.
fn holding_step(name: &str) -> Value {
    json!({
        "Name": name,
        "ActionOnFailure": "CONTINUE",
        "HadoopJarStep": { "Jar": "command-runner.jar", "Args": ["bash", "-c", "sleep 1500"] },
    })
}

/// The `RunJobFlow` request one row launches with.
fn launch_request(row: &Row) -> Value {
    let mut instances = json!({
        "Ec2SubnetId": "subnet-0a1b2c3d4e5f60718",
        "KeepJobFlowAliveWhenNoSteps": row.keeps_alive,
        "TerminationProtected": false,
    });
    match row.capacity {
        Capacity::Groups => {
            instances["InstanceGroups"] = json!([{
                "Name": "primary",
                "InstanceRole": "MASTER",
                "InstanceType": "m5.xlarge",
                "InstanceCount": 1,
                "Market": "ON_DEMAND",
            }]);
        }
        Capacity::Uniform => {
            instances["InstanceCount"] = json!(1);
            instances["MasterInstanceType"] = json!("m5.xlarge");
        }
        Capacity::Fleets => {
            instances["InstanceFleets"] = json!([{
                "Name": "primary",
                "InstanceFleetType": "MASTER",
                "TargetOnDemandCapacity": 1,
                "InstanceTypeConfigs": [{ "InstanceType": "m5.xlarge" }],
            }]);
        }
    }
    let mut request = json!({
        "Name": row.case,
        "ReleaseLabel": row.release_label,
        "Applications": [{ "Name": "Hadoop" }],
        "ServiceRole": SERVICE_ROLE,
        "JobFlowRole": INSTANCE_PROFILE,
        "VisibleToAllUsers": true,
        "Instances": instances,
    });
    if row.carries_a_step {
        request["Steps"] = json!([holding_step(row.case)]);
    }
    request
}

/// The instant `member` of `cluster`'s timeline, in the epoch seconds the service serves a
/// `Date` in.
fn instant(case: &str, cluster: &Value, member: &str) -> f64 {
    at(cluster, &["Status", "Timeline", member])
        .as_f64()
        .unwrap_or_else(|| panic!("case {case:?}: the cluster reports {member}, got {cluster}"))
}

/// THE RULE over the whole table: whatever shape the launch took, the cluster is ready at most
/// one bring-up span after it was created, having been observable in both phases of coming up.
#[tokio::test]
async fn a_launched_cluster_is_ready_one_bring_up_span_after_its_creation() {
    let emr = Emr::new();
    let rows = rows();

    // Every row's cluster is launched FIRST, so the spans the clock owes them run together
    // rather than one row's waiting standing in front of the next row's launch. Each is read
    // ONCE straight after its own launch, which is the state a client acting immediately sees:
    // the first phase is never zero.
    let mut launched: Vec<String> = Vec::new();
    for row in &rows {
        let cluster_id = emr.run_job_flow(launch_request(row)).await;
        let first = emr.describe_cluster(&cluster_id).await;
        assert_eq!(
            at(&first, &["Status", "State"]).as_str(),
            Some(COMING_UP[0]),
            "case {:?}: a cluster a launch accepted is first reported {}, got {first}",
            row.case,
            COMING_UP[0]
        );
        launched.push(cluster_id);
    }

    for (row, cluster_id) in rows.iter().zip(&launched) {
        let case = row.case;

        // The SECOND phase is one the cluster leaves the first for: it is waited for here, and
        // a cluster the clock has already taken past provisioning answers the same wait, so a
        // loaded host does not turn the order into a race.
        await_cluster_where(&emr, cluster_id, case, COMING_UP[1], |cluster| {
            let state = at(cluster, &["Status", "State"]).as_str().unwrap_or_default();
            state == COMING_UP[1] || SETTLED.contains(&state)
        })
        .await;

        let up = await_cluster_where(&emr, cluster_id, case, "a ready state", |cluster| {
            let state = at(cluster, &["Status", "State"]).as_str().unwrap_or_default();
            SETTLED.contains(&state)
        })
        .await;
        assert!(
            matches!(
                at(&up, &["Status", "State"]).as_str(),
                Some("RUNNING" | "WAITING")
            ),
            "case {case:?}: a launch whose references nothing refused comes UP, got {up}"
        );

        // THE RULE, read off the cluster's own timeline: ready at most one bring-up span after
        // it was created, and strictly after it — the phases of coming up are never zero.
        let created = instant(case, &up, "CreationDateTime");
        let ready = instant(case, &up, "ReadyDateTime");
        let took = ready - created;
        assert!(
            took > 0.0,
            "case {case:?}: a cluster is ready strictly after it was created, got {took} s \
             between {created} and {ready}"
        );
        assert!(
            took <= CLUSTER_BRING_UP_SPAN.as_secs_f64(),
            "case {case:?}: a cluster is ready at most {} s after it was created, got {took} s",
            CLUSTER_BRING_UP_SPAN.as_secs_f64()
        );
        // And the halves of it: one phase stands between the launch and the second state, so
        // neither phase takes the whole span.
        assert!(
            took >= CLUSTER_PHASE_SPAN.as_secs_f64(),
            "case {case:?}: both phases of coming up are inside the bring-up, so it is at \
             least one phase long ({} s), got {took} s",
            CLUSTER_PHASE_SPAN.as_secs_f64()
        );

        // The state it reports is the one `ListClusters` names it under, so the readiness this
        // case timed is the readiness a client filtering by state sees.
        let state = at(&up, &["Status", "State"]).as_str().unwrap_or_default();
        let listed = emr
            .ok("ListClusters", json!({ "ClusterStates": [state] }))
            .await;
        let named: Vec<String> = at(&listed, &["Clusters"])
            .as_array()
            .map(|clusters| {
                clusters
                    .iter()
                    .filter_map(|cluster| cluster.get("Id")?.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            named.iter().any(|id| id == cluster_id),
            "case {case:?}: a cluster reporting {state} is named by \
             ListClusters(ClusterStates=[{state}]), got {named:?}"
        );
    }
}
