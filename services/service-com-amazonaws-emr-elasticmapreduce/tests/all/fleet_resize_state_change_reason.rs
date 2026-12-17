// SPDX-License-Identifier: CC0-1.0

//! Why an instance fleet's state moved, as `ListInstanceFleets` reports it after a resize.
//!
//! THE RULE: a call that resizes an instance fleet — one whose configuration names a target
//! capacity — records Amazon EMR's own explanation of that transition on the fleet, so every
//! later read of the fleet reports it as the state-change reason's message; a call that
//! resizes nothing records none and leaves the reason exactly as it was, and a fleet nothing
//! named keeps its own. `InstanceFleetStateChangeReasonCode` names the internal, validation,
//! instance-failure and cluster-termination classes only
//! (`smithy_query(query="shape", shape="InstanceFleetStateChangeReasonCode")`), none of which
//! a resize is, so the resize is reported by its message alone and the reason carries no
//! code.
//!
//! The rows span which subset of the configuration a call carries — each target alone, both
//! at once, the resize specification alone, the reserved context alone, nothing but the fleet
//! id — and the fleets of the cluster: the one the call names, the sibling it does not, and
//! the primary fleet.
//!
//! Every case drives the real HTTP path through the harness `tests/all/job_flow_lifecycle.rs`
//! owns; a fleet is only ever read back through `ListInstanceFleets`.

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{at, Emr, INSTANCE_PROFILE, SERVICE_ROLE};

/// The explanation Amazon EMR records once a fleet has been resized
/// (`crate::state::FLEET_RESIZED_REASON_MESSAGE`): fixed text carrying nothing of the request
/// or of the fleet.
const RESIZED_MESSAGE: &str = "Instance fleet is resized";

/// What a fleet nothing has moved reports as its explanation: the member is present with the
/// EMPTY string rather than left out, so a client reading why a fleet is in its state always
/// has it to read.
const NO_EXPLANATION: &str = "";

/// A `RunJobFlow` launching a primary fleet and two resizable ones, so a modification has to
/// pick one of them by id and the others serve as the control nothing names.
fn fleet_launch(name: &str) -> Value {
    json!({
        "Name": name,
        "ReleaseLabel": "emr-6.15.0",
        "JobFlowRole": INSTANCE_PROFILE,
        "ServiceRole": SERVICE_ROLE,
        "Instances": {
            "KeepJobFlowAliveWhenNoSteps": true,
            "InstanceFleets": [
                {
                    "Name": "primary",
                    "InstanceFleetType": "MASTER",
                    "TargetOnDemandCapacity": 1,
                    "InstanceTypeConfigs": [{ "InstanceType": "m5.xlarge", "WeightedCapacity": 1 }],
                },
                {
                    "Name": "core",
                    "InstanceFleetType": "CORE",
                    "TargetOnDemandCapacity": 2,
                    "TargetSpotCapacity": 1,
                    "InstanceTypeConfigs": [{ "InstanceType": "m5.xlarge", "WeightedCapacity": 1 }],
                },
                {
                    "Name": "workers",
                    "InstanceFleetType": "TASK",
                    "TargetSpotCapacity": 1,
                    "InstanceTypeConfigs": [{ "InstanceType": "c5.xlarge", "WeightedCapacity": 1 }],
                },
            ],
        },
    })
}

/// The fleets `ListInstanceFleets` reports for `cluster_id`, by the name they were launched
/// with.
async fn fleets_by_name(emr: &Emr, case: &str, cluster_id: &str) -> Vec<(String, Value)> {
    let out = emr
        .ok("ListInstanceFleets", json!({ "ClusterId": cluster_id }))
        .await;
    out["InstanceFleets"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: ListInstanceFleets must answer InstanceFleets, got {out}")
        })
        .iter()
        .map(|fleet| {
            (
                fleet["Name"].as_str().unwrap_or_default().to_string(),
                fleet.clone(),
            )
        })
        .collect()
}

/// The `(Code, Message)` of one reported fleet's state-change reason.
fn reason(fleet: &Value) -> (Option<String>, Option<String>) {
    let read = |member: &str| {
        at(fleet, &["Status", "StateChangeReason", member])
            .as_str()
            .map(str::to_string)
    };
    (read("Code"), read("Message"))
}

/// The explanation every fleet of `cluster_id` reports, by fleet name.
async fn explanations(emr: &Emr, case: &str, cluster_id: &str) -> Vec<(String, Option<String>)> {
    fleets_by_name(emr, case, cluster_id)
        .await
        .into_iter()
        .map(|(name, fleet)| {
            let (code, message) = reason(&fleet);
            assert_eq!(
                code, None,
                "case {case:?}: the {name:?} fleet reports a reason code the service publishes \
                 none of, got {code:?}"
            );
            (name, message)
        })
        .collect()
}

/// THE RULE, over the subsets of `InstanceFleetModifyConfig` a caller sends: a configuration
/// naming a target capacity resizes the fleet and leaves the resize as its explanation, one
/// naming no capacity leaves the explanation exactly as it was, and the explanation survives
/// every later read.
#[tokio::test]
async fn a_resize_records_why_the_fleet_moved_and_a_call_that_resizes_nothing_does_not() {
    let emr = Emr::new();
    let cluster_id = emr.run_job_flow(fleet_launch("resize reason")).await;

    let launched = explanations(&emr, "launched", &cluster_id).await;
    for (name, message) in &launched {
        assert_eq!(
            message.as_deref(),
            Some(NO_EXPLANATION),
            "case \"launched\": nothing has moved the {name:?} fleet, so it explains nothing, \
             got {message:?}"
        );
    }

    let ids: Vec<(String, String)> = fleets_by_name(&emr, "launched", &cluster_id)
        .await
        .into_iter()
        .map(|(name, fleet)| {
            let id = fleet["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("case \"launched\": a listed fleet carries an Id"))
                .to_string();
            (name, id)
        })
        .collect();
    let id_of = |name: &str| {
        ids.iter()
            .find(|(reported, _)| reported == name)
            .map(|(_, id)| id.clone())
            .unwrap_or_else(|| panic!("the {name:?} fleet must be listed"))
    };

    // `(case, the fleet the call names, the modification beside the fleet id, what the named
    // fleet must then explain)`. Each row starts from what the row before it left, so a row
    // that resizes nothing is asserted to have kept whatever the fleet already carried.
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "nothing but the fleet id",
            "core",
            json!({}),
            NO_EXPLANATION,
        ),
        (
            "the reserved context alone",
            "core",
            json!({ "Context": "no-resize" }),
            NO_EXPLANATION,
        ),
        (
            "a resize specification alone",
            "core",
            json!({
                "ResizeSpecifications": {
                    "SpotResizeSpecification": { "TimeoutDurationMinutes": 30 },
                },
            }),
            NO_EXPLANATION,
        ),
        (
            // A resize states the capacity the fleet is to hold in BOTH markets: one that
            // states a single capacity is refused, so the market this row is not moving is
            // restated at the value the fleet holds.
            "the On-Demand target moved",
            "core",
            json!({ "TargetOnDemandCapacity": 4, "TargetSpotCapacity": 1 }),
            RESIZED_MESSAGE,
        ),
        (
            "the Spot target moved",
            "workers",
            json!({ "TargetOnDemandCapacity": 0, "TargetSpotCapacity": 3 }),
            RESIZED_MESSAGE,
        ),
        (
            "both targets at once",
            "core",
            json!({ "TargetOnDemandCapacity": 2, "TargetSpotCapacity": 2 }),
            RESIZED_MESSAGE,
        ),
        (
            // Capacities the fleet already holds are still a resize the caller asked for.
            "targets the fleet already holds",
            "core",
            json!({ "TargetOnDemandCapacity": 2, "TargetSpotCapacity": 2 }),
            RESIZED_MESSAGE,
        ),
        (
            // Once recorded, the explanation is what the fleet reports until something else
            // moves it: a later call that resizes nothing does not clear it.
            "a context alone after a resize",
            "core",
            json!({ "Context": "after-resize" }),
            RESIZED_MESSAGE,
        ),
    ];

    // What each fleet must explain, carried forward row by row.
    let mut expected: Vec<(String, &str)> = launched
        .iter()
        .map(|(name, _)| (name.clone(), NO_EXPLANATION))
        .collect();

    for (case, named, modification, explains) in rows {
        let mut configuration = modification;
        configuration["InstanceFleetId"] = json!(id_of(named));
        emr.ok(
            "ModifyInstanceFleet",
            json!({ "ClusterId": &cluster_id, "InstanceFleet": configuration }),
        )
        .await;
        for (name, holds) in &mut expected {
            if name == named {
                *holds = explains;
            }
        }
        let reported = explanations(&emr, case, &cluster_id).await;
        for (name, holds) in &expected {
            let message = reported
                .iter()
                .find(|(reported, _)| reported == name)
                .map(|(_, message)| message.clone())
                .unwrap_or_else(|| panic!("case {case:?}: the {name:?} fleet must be listed"));
            assert_eq!(
                message.as_deref(),
                Some(*holds),
                "case {case:?}: wrong explanation on the {name:?} fleet, got {message:?}"
            );
        }
    }

    // The resize explanation outlives the call that recorded it: a second read reports it
    // unchanged, so it is state and not something built per response.
    let reread = explanations(&emr, "re-read", &cluster_id).await;
    assert_eq!(
        reread,
        explanations(&emr, "re-read", &cluster_id).await,
        "case \"re-read\": two reads of the same fleets must explain the same, got {reread:?}"
    );
}
