// SPDX-License-Identifier: CC0-1.0

//! Which NODE TYPE an instance fleet added to a running cluster may host, end to end over
//! the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.AddInstanceFleet` and an `awsJson1_1` body — through the
//! router's `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs` owns, so these
//! are the same bytes an SDK client sends. The cluster's fleets are only ever read back
//! through `ListInstanceFleets`.
//!
//! THE RULE: a cluster's primary and core fleets are provisioned WITH the cluster, so
//! `AddInstanceFleet` adds a fleet of the task node type and no other: a request naming any
//! other node type is refused with HTTP 400 `InvalidRequestException` and Amazon EMR's fixed
//! sentence for the class, and the cluster's fleet set is left exactly as it was.
//!
//! The rows span what the rule generalises over: every node type
//! `InstanceFleetConfig$InstanceFleetType` declares ("valid values are MASTER, CORE, and
//! TASK"), the fleets the cluster already carries (a cluster launched with a primary fleet
//! alone, and one launched with a primary and a core fleet), and the capacities the
//! submitted fleet asks for — the identical configuration is accepted as a task fleet.

use serde_json::{json, Value};
use service_com_amazonaws_emr_elasticmapreduce::state::non_task_instance_fleet_message;

use crate::job_flow_lifecycle::{
    at, await_cluster_state, Emr, INSTANCE_PROFILE, SERVICE_ROLE,
};
use crate::refusal_messages::message;

/// The state a kept-alive cluster settles in, where a fleet is added to it at runtime.
const WAITING: &str = "WAITING";

/// Every node type the model declares for an instance fleet
/// (`smithy_query(query="shape", shape="InstanceFleetType")`), with whether a fleet added at
/// job flow runtime may host it.
const NODE_TYPES: &[(&str, bool)] = &[("MASTER", false), ("CORE", false), ("TASK", true)];

/// One fleet configuration, as a launch and an addition both state it.
fn fleet(name: &str, node_type: &str) -> Value {
    json!({
        "Name": name,
        "InstanceFleetType": node_type,
        "TargetOnDemandCapacity": 1,
        "InstanceTypeConfigs": [{ "InstanceType": "m5.xlarge" }],
    })
}

/// A `RunJobFlow` request whose instances are the instance FLEETS `fleets` names, kept alive
/// so the cluster settles in `WAITING` with nothing to run.
fn launch(name: &str, fleets: Value) -> Value {
    json!({
        "Name": name,
        "ReleaseLabel": "emr-7.1.0",
        "JobFlowRole": INSTANCE_PROFILE,
        "ServiceRole": SERVICE_ROLE,
        "Instances": { "KeepJobFlowAliveWhenNoSteps": true, "InstanceFleets": fleets },
    })
}

/// The `(Name, InstanceFleetType)` pairs `ListInstanceFleets` reports for `cluster_id`.
async fn listed_fleets(emr: &Emr, case: &str, cluster_id: &str) -> Vec<(String, String)> {
    let listed = emr
        .ok("ListInstanceFleets", json!({ "ClusterId": cluster_id }))
        .await;
    at(&listed, &["InstanceFleets"])
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected an InstanceFleets list, got {listed}"))
        .iter()
        .map(|fleet| {
            (
                at(fleet, &["Name"]).as_str().unwrap_or_default().to_string(),
                at(fleet, &["InstanceFleetType"])
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// THE RULE: only a task fleet is added at job flow runtime, whatever the cluster already
/// carries — and a refused addition changes nothing.
#[tokio::test]
async fn only_a_task_fleet_is_added_at_job_flow_runtime() {
    let emr = Emr::new();
    // (case, the fleets the cluster is launched with)
    let launches: Vec<(&str, Value)> = vec![
        ("a primary fleet alone", json!([fleet("primary", "MASTER")])),
        (
            "a primary and a core fleet",
            json!([fleet("primary", "MASTER"), fleet("core", "CORE")]),
        ),
    ];

    for (launched, fleets) in launches {
        let cluster_id = emr.run_job_flow(launch(launched, fleets)).await;
        await_cluster_state(&emr, &cluster_id, launched, WAITING).await;
        let at_launch = listed_fleets(&emr, launched, &cluster_id).await;

        for (node_type, admitted) in NODE_TYPES {
            let case = format!("{launched}, adding a {node_type} fleet");
            let added = format!("added-{node_type}");
            let (status, payload) = emr
                .call(
                    "AddInstanceFleet",
                    json!({
                        "ClusterId": &cluster_id,
                        "InstanceFleet": fleet(&added, node_type),
                    }),
                )
                .await;

            if *admitted {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the task fleet must be added, got {status} with {payload}"
                );
                let fleet_id = at(&payload, &["InstanceFleetId"]).as_str().unwrap_or_default();
                crate::job_flow_lifecycle::assert_minted_id(&case, "if-", fleet_id);
                let listed = listed_fleets(&emr, &case, &cluster_id).await;
                assert!(
                    listed.contains(&(added.clone(), (*node_type).to_string())),
                    "case {case:?}: the added fleet must be listed as {node_type}, got {listed:?}"
                );
                continue;
            }

            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {payload}"
            );
            let code = at(&payload, &["__type"]).as_str().unwrap_or_default();
            assert!(
                code.contains("InvalidRequestException"),
                "case {case:?}: expected InvalidRequestException, got {code:?} in {payload}"
            );
            assert_eq!(
                message(&case, &payload),
                non_task_instance_fleet_message(),
                "case {case:?}: unexpected refusal sentence in {payload}"
            );
            assert!(
                at(&payload, &["ErrorCode"]).is_null(),
                "case {case:?}: Amazon EMR publishes no discriminator for this class, got \
                 {payload}"
            );
            let listed = listed_fleets(&emr, &case, &cluster_id).await;
            assert_eq!(
                listed, at_launch,
                "case {case:?}: a refused addition leaves the cluster's fleets untouched, got \
                 {listed:?}"
            );
        }
    }
}
