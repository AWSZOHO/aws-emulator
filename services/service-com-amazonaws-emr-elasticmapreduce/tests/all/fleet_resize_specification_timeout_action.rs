// SPDX-License-Identifier: CC0-1.0

//! The action a fleet's Spot resize takes when its timeout passes, end to end over the
//! wire, and the overlay model the member is declared from.
//!
//! THE RULE: an instance fleet Amazon EMR can resize reports the WHOLE Spot resize policy it
//! runs under — the timeout, the allocation strategy and the action the resize takes once
//! that timeout has passed — with the configuration's own values where it named them and the
//! service's own where it did not, on every read of the fleet and for however the fleet came
//! to exist; the fleet running the cluster's primary nodes is never resized, so it reports
//! only the policy its configuration named.
//!
//! `SpotResizingSpecification$TimeoutAction` is not in this crate's model snapshot — the live
//! API is ahead of it — so the shape is declared from the overlay beside it (see
//! `smithy-model/LOCAL-ADDITIONS.md`). The last test pins that overlay against the snapshot
//! it restates, so a refresh that declares the member itself, drops one the overlay restates
//! or changes a target, value set or constraint fails here rather than silently narrowing
//! what this service reports.
//!
//! Every case drives the real HTTP path through the harness `tests/all/job_flow_lifecycle.rs`
//! owns; a fleet is only ever read back through `ListInstanceFleets`.

use serde_json::{json, Map, Value};

use crate::job_flow_lifecycle::{at, Emr, INSTANCE_PROFILE, SERVICE_ROLE};

/// The action a fleet that named none runs its Spot resizes under
/// (`crate::state::DEFAULT_SPOT_RESIZE_TIMEOUT_ACTION`): the timeout's documented effect is
/// that "the resize workflow will stop provisioning of Spot instances"
/// (`SpotResizingSpecification$TimeoutDurationMinutes` doc).
const DEFAULT_TIMEOUT_ACTION: &str = "STOP_RESIZING";

/// An action that is NOT the one the service supplies, so a row naming it tells an echo
/// apart from the default.
///
/// The value set of the member is published nowhere this crate can read — the snapshot does
/// not declare the member at all — so the overlay types it as an open string and the rows
/// pin that a configured action is CARRIED, not that one token is the only one admitted.
/// The token is the one the model publishes for the sibling provisioning timeout
/// (`smithy_query(query="shape", shape="SpotProvisioningTimeoutAction")`).
const OTHER_TIMEOUT_ACTION: &str = "SWITCH_TO_ON_DEMAND";

/// The shape whose member list the overlay restates, and the one member it adds.
const SPOT_RESIZING_SHAPE: &str = "com.amazonaws.emr#SpotResizingSpecification";
const LOCAL_MEMBER: &str = "TimeoutAction";

/// One instance fleet of `role`, carrying `resize` as its `ResizeSpecifications` when there
/// is one.
fn fleet(name: &str, role: &str, resize: Option<Value>) -> Value {
    let mut fleet = json!({
        "Name": name,
        "InstanceFleetType": role,
        "TargetOnDemandCapacity": 1,
        "InstanceTypeConfigs": [{ "InstanceType": "m5.xlarge", "WeightedCapacity": 1 }],
    });
    if let Some(resize) = resize {
        fleet["ResizeSpecifications"] = resize;
    }
    fleet
}

/// A Spot resize specification naming `action` as its timeout action, and nothing else.
fn spot_resize_with_action(action: &str) -> Value {
    json!({ "SpotResizeSpecification": { "TimeoutAction": action } })
}

/// A `RunJobFlow` launching `fleets`.
fn launch(name: &str, fleets: Value) -> Value {
    json!({
        "Name": name,
        "ReleaseLabel": "emr-6.15.0",
        "JobFlowRole": INSTANCE_PROFILE,
        "ServiceRole": SERVICE_ROLE,
        "Instances": {
            "KeepJobFlowAliveWhenNoSteps": true,
            "InstanceFleets": fleets,
        },
    })
}

/// The fleets `ListInstanceFleets` reports for `cluster_id`.
async fn listed(emr: &Emr, case: &str, cluster_id: &str) -> Vec<Value> {
    let out = emr
        .ok("ListInstanceFleets", json!({ "ClusterId": cluster_id }))
        .await;
    out["InstanceFleets"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: ListInstanceFleets must answer InstanceFleets, got {out}")
        })
        .clone()
}

/// The fleet named `name`, as `ListInstanceFleets` reports it.
async fn listed_fleet(emr: &Emr, case: &str, cluster_id: &str, name: &str) -> Value {
    listed(emr, case, cluster_id)
        .await
        .into_iter()
        .find(|fleet| fleet["Name"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("case {case:?}: the {name:?} fleet must be listed"))
}

/// The timeout action one reported fleet carries, `None` when it reports none.
fn reported_action(fleet: &Value) -> Option<String> {
    at(
        fleet,
        &["ResizeSpecifications", "SpotResizeSpecification", "TimeoutAction"],
    )
    .as_str()
    .map(str::to_string)
}

/// THE RULE on the launch path, over the node types a fleet hosts and over whether its
/// configuration named a timeout action: a fleet that can be resized reports one either way —
/// the configured value, or the service's — and the primary fleet reports only what it was
/// configured with.
#[tokio::test]
async fn a_resizable_fleet_reports_the_spot_resize_timeout_action_it_runs_under() {
    /// `(case, the launched fleet, the action the fleet must report)`.
    struct Case {
        label: &'static str,
        role: &'static str,
        resize: Option<Value>,
        expected: Option<&'static str>,
    }

    let cases = vec![
        Case {
            label: "CORE, no resize specification at all",
            role: "CORE",
            resize: None,
            expected: Some(DEFAULT_TIMEOUT_ACTION),
        },
        Case {
            label: "TASK, no resize specification at all",
            role: "TASK",
            resize: None,
            expected: Some(DEFAULT_TIMEOUT_ACTION),
        },
        Case {
            label: "CORE, a resize specification naming only the timeout",
            role: "CORE",
            resize: Some(json!({ "SpotResizeSpecification": { "TimeoutDurationMinutes": 5 } })),
            expected: Some(DEFAULT_TIMEOUT_ACTION),
        },
        Case {
            label: "TASK, the service's own action named explicitly",
            role: "TASK",
            resize: Some(spot_resize_with_action(DEFAULT_TIMEOUT_ACTION)),
            expected: Some(DEFAULT_TIMEOUT_ACTION),
        },
        Case {
            label: "CORE, another action named",
            role: "CORE",
            resize: Some(spot_resize_with_action(OTHER_TIMEOUT_ACTION)),
            expected: Some(OTHER_TIMEOUT_ACTION),
        },
        Case {
            label: "TASK, an action named beside the timeout and the allocation strategy",
            role: "TASK",
            resize: Some(json!({
                "SpotResizeSpecification": {
                    "TimeoutDurationMinutes": 10_080,
                    // One value of `SpotProvisioningAllocationStrategy`
                    // (`smithy_query(query="shape", shape="SpotProvisioningAllocationStrategy")`),
                    // restated in the overlay this shape is declared from.
                    "AllocationStrategy": "capacity-optimized",
                    "TimeoutAction": OTHER_TIMEOUT_ACTION,
                },
            })),
            expected: Some(OTHER_TIMEOUT_ACTION),
        },
        // The primary fleet is never resized, so there is no policy for the service to
        // supply for it — and the one its configuration named is still reported.
        Case {
            label: "MASTER, no resize specification at all",
            role: "MASTER",
            resize: None,
            expected: None,
        },
        Case {
            label: "MASTER, an action named",
            role: "MASTER",
            resize: Some(spot_resize_with_action(OTHER_TIMEOUT_ACTION)),
            expected: Some(OTHER_TIMEOUT_ACTION),
        },
    ];

    let emr = Emr::new();
    for case in &cases {
        let subject = fleet("subject", case.role, case.resize.clone());
        // Every launch needs a primary fleet; a row about another node type gets a plain
        // one beside the fleet it is about.
        let fleets = if case.role == "MASTER" {
            json!([subject])
        } else {
            json!([fleet("primary", "MASTER", None), subject])
        };
        let cluster_id = emr.run_job_flow(launch(case.label, fleets)).await;
        let reported = listed_fleet(&emr, case.label, &cluster_id, "subject").await;
        assert_eq!(
            reported_action(&reported).as_deref(),
            case.expected,
            "case {:?}: wrong Spot resize timeout action, got {reported}",
            case.label
        );
        if case.expected.is_none() {
            assert!(
                reported["ResizeSpecifications"].is_null(),
                "case {:?}: a fleet with no resize policy reports none, got {reported}",
                case.label
            );
        }
    }
}

/// THE SAME RULE for a fleet ADDED to a running cluster and for one whose resize
/// specification a modification replaced: the member is a durable property of the fleet's
/// resize specification, so it survives every later read and follows whatever the fleet
/// holds — the modification's own action where it named one, the service's where the
/// replacement named none, and the action already held where the modification carried no
/// resize specification at all.
#[tokio::test]
async fn an_added_or_modified_fleet_reports_the_timeout_action_it_holds() {
    let emr = Emr::new();
    let case = "added fleet";
    let cluster_id = emr
        .run_job_flow(launch(case, json!([fleet("primary", "MASTER", None)])))
        .await;

    emr.ok(
        "AddInstanceFleet",
        json!({
            "ClusterId": &cluster_id,
            "InstanceFleet": fleet("added", "TASK", None),
        }),
    )
    .await;

    let added = listed_fleet(&emr, case, &cluster_id, "added").await;
    assert_eq!(
        reported_action(&added).as_deref(),
        Some(DEFAULT_TIMEOUT_ACTION),
        "case {case:?}: an added fleet runs under the service's own action, got {added}"
    );
    let fleet_id = added["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a listed fleet carries an Id, got {added}"))
        .to_string();

    // `(case, the modification beside the fleet id, the action the fleet must then report)`.
    // Each row starts from what the row before it left.
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a modification naming another action",
            json!({ "ResizeSpecifications": spot_resize_with_action(OTHER_TIMEOUT_ACTION) }),
            OTHER_TIMEOUT_ACTION,
        ),
        (
            // `ResizeSpecifications` is ONE member, so a submitted value replaces the whole
            // of it and the fleet falls back to the action the service supplies.
            "a modification whose resize specification names no action",
            json!({
                "ResizeSpecifications": {
                    "SpotResizeSpecification": { "TimeoutDurationMinutes": 30 },
                },
            }),
            DEFAULT_TIMEOUT_ACTION,
        ),
        (
            "a modification naming another action again",
            json!({ "ResizeSpecifications": spot_resize_with_action(OTHER_TIMEOUT_ACTION) }),
            OTHER_TIMEOUT_ACTION,
        ),
        (
            // A resize states both capacities (one that states a single capacity is
            // refused), and it carries no resize specification at all.
            "a resize carrying no resize specification",
            json!({ "TargetOnDemandCapacity": 3, "TargetSpotCapacity": 0 }),
            OTHER_TIMEOUT_ACTION,
        ),
    ];

    for (row, modification, expected) in rows {
        let mut configuration = modification;
        configuration["InstanceFleetId"] = json!(&fleet_id);
        emr.ok(
            "ModifyInstanceFleet",
            json!({ "ClusterId": &cluster_id, "InstanceFleet": configuration }),
        )
        .await;
        let reported = listed_fleet(&emr, row, &cluster_id, "added").await;
        assert_eq!(
            reported_action(&reported).as_deref(),
            Some(expected),
            "case {row:?}: wrong Spot resize timeout action, got {reported}"
        );
    }
}

/// The `shapes` object of one model file this crate ships, keyed by shape id.
///
/// Read from the crate's own directory rather than embedded with `include_str!`, so the
/// published snapshot's megabytes do not travel in this test binary.
fn shapes_of(path: &str) -> Map<String, Value> {
    let text = std::fs::read_to_string(format!("{}/{path}", env!("CARGO_MANIFEST_DIR")))
        .unwrap_or_else(|error| panic!("case {path:?}: the model file reads back: {error}"));
    let parsed: Value = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("case {path:?}: the model file parses: {error}"));
    parsed["shapes"]
        .as_object()
        .unwrap_or_else(|| panic!("case {path:?}: a Smithy model declares shapes"))
        .clone()
}

/// `declaration` with every documentation trait dropped, recursively — and a traits object
/// left empty by that dropped too, so a shape the snapshot documents compares equal to the
/// same shape restated with no prose.
fn without_docs(declaration: &Value) -> Value {
    match declaration {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .filter(|(key, _)| key.as_str() != "smithy.api#documentation")
                .map(|(key, value)| (key.clone(), without_docs(value)))
                .filter(|(key, value)| {
                    key.as_str() != "traits" || !value.as_object().is_some_and(Map::is_empty)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(without_docs).collect()),
        other => other.clone(),
    }
}

/// RULE for the DECLARATION: the overlay restates the snapshot — every shape it declares is
/// a shape of the snapshot, restated with the snapshot's own type, members, targets and
/// constraint traits — and the only thing it states beyond it is the one member AWS answers
/// with and the snapshot does not declare.
#[test]
fn the_overlay_restates_the_snapshot_and_adds_only_the_timeout_action() {
    let snapshot = shapes_of("smithy-model/com-amazonaws-emr-elasticmapreduce.json");
    let overlay = shapes_of("smithy-model/local-additions.json");
    assert!(
        !overlay.is_empty(),
        "expected the overlay to declare at least one shape"
    );

    for (id, declared) in &overlay {
        let shadowed = snapshot.get(id).unwrap_or_else(|| {
            panic!(
                "case {id:?}: the overlay restates shapes of the snapshot, which declares no \
                 {id:?} any more"
            )
        });
        if id == SPOT_RESIZING_SHAPE {
            // The one shape the overlay states MORE than the snapshot: the member list has
            // to carry every member the snapshot declares, restated exactly, plus the one
            // this crate documents and nothing else.
            let restated = declared["members"]
                .as_object()
                .unwrap_or_else(|| panic!("case {id:?}: the overlay states a member list"));
            let published = shadowed["members"]
                .as_object()
                .unwrap_or_else(|| panic!("case {id:?}: the snapshot states a member list"));
            for (name, member) in published {
                assert_eq!(
                    restated.get(name).map(without_docs),
                    Some(without_docs(member)),
                    "case {id:?}: expected {name:?} restated as the snapshot declares it, got \
                     {:?}",
                    restated.get(name)
                );
            }
            let added: Vec<&str> = restated
                .keys()
                .filter(|name| !published.contains_key(*name))
                .map(String::as_str)
                .collect();
            assert_eq!(
                added,
                vec![LOCAL_MEMBER],
                "case {id:?}: expected the overlay to add only what this crate documents (see \
                 smithy-model/LOCAL-ADDITIONS.md), got {added:?}"
            );
            continue;
        }
        // Every other shape is one those members TARGET, carried so codegen reads one closed
        // model: it is restated whole, constraint traits and enum values included.
        assert_eq!(
            without_docs(declared),
            without_docs(shadowed),
            "case {id:?}: expected the overlay to restate the snapshot's declaration, got \
             {declared}"
        );
    }

    // The member exists only because the snapshot does not declare it: once a refresh does,
    // the local declaration should give way to the modelled shape.
    assert!(
        !snapshot[SPOT_RESIZING_SHAPE]["members"]
            .as_object()
            .is_some_and(|members| members.contains_key(LOCAL_MEMBER)),
        "the snapshot now declares {LOCAL_MEMBER:?} itself, so the overlay should give way to \
         it (see smithy-model/LOCAL-ADDITIONS.md)"
    );
}
