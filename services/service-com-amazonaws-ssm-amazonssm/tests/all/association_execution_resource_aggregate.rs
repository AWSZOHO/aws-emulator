// SPDX-License-Identifier: CC0-1.0

//! The AGGREGATE every execution of a State Manager association reports over the resources it
//! reached: `AssociationExecution$ResourceCountByStatus`, "an aggregate status of the resources
//! in the execution based on the status type" (`smithy_query` shape
//! `com.amazonaws.ssm#AssociationExecution`, member `ResourceCountByStatus`).
//!
//! RULE under test: every element of `DescribeAssociationExecutions`'s `AssociationExecutions`
//! carries that member — it is never absent — as the brace-wrapped count of the resources THAT
//! execution resolved, keyed by the status the execution itself reports, and the EMPTY aggregate
//! `{}` exactly when it resolved none. So a client reading the member off any record of any
//! report gets a string rather than nothing, and tells "this run matched the fleet" from "this
//! run matched nothing" by that string alone; and the count a record reports agrees with the
//! resources `DescribeAssociationExecutionTargets` resolves for the very same execution.
//!
//! The rows differ along what the rule generalises over: how many resources one run resolved
//! (none, one, two, three, every tagged node) and which targeting form selected them (a tag
//! value, several tag values at once, a tag key) — and, in the second suite, which of SEVERAL
//! records in one report is being read, after an update has retargeted the association from one
//! tag group onto another, so two records of one report carry different aggregates.
//!
//! The node inventory is seeded through the service's own state
//! (`state::ComAmazonawsSsmAmazonssmState::insert_managed_node`, the one node store every
//! dispatch resolves against), because a node enters it only by REGISTERING and no public API of
//! this service registers one.
//!
//! Every instant a case needs to have passed is DRIVEN through the store — the one place the due
//! instants are read from — so nothing here sleeps, waits on the wall clock or rests on how fast
//! the host runs.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::{
    ComAmazonawsSsmAmazonssmState, ManagedNodeRecord, RESOURCE_TYPE_EC2_INSTANCE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::state_manager_associations::{
    call, created, dispatch_owed_runs, finish_run_history_of, service, AGENT, REGION,
};

/// The tag key every seeded node carries, the one a fleet is grouped by here.
const TAG_KEY: &str = "Group";

/// A tag value no seeded node carries, so a target naming it resolves no resource at all.
const NO_FLEET: &str = "fleet-none";

/// The EMPTY aggregate, which is what an execution that resolved no resource reports.
const EMPTY_AGGREGATE: &str = "{}";

/// The `n`th node id of the Region, spelled the way the modelled `InstanceId` pattern requires
/// (`i-` and 17 word characters).
fn node_id(n: u64) -> String {
    format!("i-0{n:016x}")
}

/// The tag groups the seeded nodes fall into: one node, two nodes and three nodes, so a row can
/// span how many resources one tag group holds.
fn fleets() -> Vec<(&'static str, Vec<String>)> {
    vec![
        ("fleet-solo", vec![node_id(1)]),
        ("fleet-pair", vec![node_id(2), node_id(3)]),
        ("fleet-trio", vec![node_id(4), node_id(5), node_id(6)]),
    ]
}

/// How many nodes the seeded fleets hold between them, which is what a target on the tag KEY
/// alone resolves.
fn every_tagged_node() -> usize {
    fleets().iter().map(|(_, nodes)| nodes.len()).sum()
}

/// Register one node of [`REGION`] carrying `TAG_KEY=fleet`, the way its own registration would
/// — long enough ago that nothing about the registration is still settling.
fn register(engine: &Arc<engine::InMemoryEngine>, instance_id: &str, fleet: &str) {
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let mut record = ManagedNodeRecord::registering(instance_id, RESOURCE_TYPE_EC2_INSTANCE, at);
    record.tags = BTreeMap::from([(TAG_KEY.to_string(), fleet.to_string())]);
    assert!(
        engine
            .state::<ComAmazonawsSsmAmazonssmState>()
            .lock()
            .insert_managed_node(REGION, record),
        "a seeded node must carry the node id it is stored under"
    );
}

/// A router with this service mounted and every fleet's nodes registered in [`REGION`].
fn service_with_fleets() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = service();
    for (fleet, nodes) in fleets() {
        for node in &nodes {
            register(&engine, node, fleet);
        }
    }
    (router, engine)
}

/// The `AssociationExecutions` this service reports for `association_id`.
async fn executions(router: &MultiServiceRouter, case: &str, association_id: &str) -> Vec<Value> {
    let (status, parsed) = call(
        router,
        "DescribeAssociationExecutions",
        &json!({"AssociationId": association_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeAssociationExecutions, got {status} with \
         {parsed}"
    );
    parsed["AssociationExecutions"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: a report carries an array: {parsed}"))
}

/// The resources this service resolves for one execution of an association.
async fn resolved_targets(
    router: &MultiServiceRouter,
    case: &str,
    association_id: &str,
    execution_id: &str,
) -> Vec<Value> {
    let (status, parsed) = call(
        router,
        "DescribeAssociationExecutionTargets",
        &json!({"AssociationId": association_id, "ExecutionId": execution_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeAssociationExecutionTargets, got {status} \
         with {parsed}"
    );
    parsed["AssociationExecutionTargets"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The aggregate `entry` reports — the member every record of every report carries, read the way
/// a client reads it off the record.
fn aggregate(entry: &Value, case: &str) -> String {
    let member = entry.get("ResourceCountByStatus").unwrap_or_else(|| {
        panic!(
            "case {case:?}: every execution record carries ResourceCountByStatus, got {entry}"
        )
    });
    member
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: ResourceCountByStatus is an aggregate string, got {entry}")
        })
        .to_string()
}

/// Hold `entry` to the aggregate of `resources` resolved resources: brace-wrapped, keyed by the
/// status the record itself reports, and the empty aggregate exactly when it resolved none.
///
/// The status is taken from the record rather than assumed, so the reading holds at every instant
/// of a run — before its result is owed and after it — and no case here is decided by how fast
/// the host runs.
fn assert_aggregate_over(entry: &Value, case: &str, resources: usize) {
    let reported = aggregate(entry, case);
    let status = entry["Status"].as_str().unwrap_or_default();
    let expected = if resources == 0 {
        EMPTY_AGGREGATE.to_string()
    } else {
        format!("{{{status}={resources}}}")
    };
    assert_eq!(
        reported, expected,
        "case {case:?}: expected the {resources} resolved resources aggregated as {expected}, \
         got {reported:?} in {entry}"
    );
    assert!(
        reported.starts_with('{') && reported.ends_with('}'),
        "case {case:?}: expected a brace-wrapped aggregate, got {reported:?}"
    );
    assert_eq!(
        reported == EMPTY_AGGREGATE,
        resources == 0,
        "case {case:?}: expected the empty aggregate only where the execution resolved no \
         resource, got {reported:?} over {resources} resource(s)"
    );
}

/// The `AssociationId` a create reported.
fn association_id(description: &Value) -> String {
    description["AssociationId"]
        .as_str()
        .unwrap_or_else(|| panic!("a create reports an AssociationId: {description}"))
        .to_string()
}

/// The `ExecutionId` a record reports.
fn execution_id(entry: &Value, case: &str) -> String {
    entry["ExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: an execution reports its id, got {entry}"))
        .to_string()
}

/// One association's targeting and how many registered nodes it resolves.
struct Row {
    case: &'static str,
    /// The `Targets` the create carries.
    targets: Value,
    /// How many of the seeded nodes that targeting resolves.
    resolves: usize,
}

/// One row per targeting form, spanning how many resources one run resolves: none, one, two,
/// three, and every node carrying the tag key.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a tag target naming a fleet no node carries",
            targets: json!([{"Key": format!("tag:{TAG_KEY}"), "Values": [NO_FLEET]}]),
            resolves: 0,
        },
        Row {
            case: "a tag target naming the fleet of one node",
            targets: json!([{"Key": format!("tag:{TAG_KEY}"), "Values": ["fleet-solo"]}]),
            resolves: 1,
        },
        Row {
            case: "a tag target naming the fleet of two nodes",
            targets: json!([{"Key": format!("tag:{TAG_KEY}"), "Values": ["fleet-pair"]}]),
            resolves: 2,
        },
        Row {
            case: "a tag target naming the fleet of three nodes",
            targets: json!([{"Key": format!("tag:{TAG_KEY}"), "Values": ["fleet-trio"]}]),
            resolves: 3,
        },
        Row {
            case: "a tag target naming two fleets at once",
            targets: json!([{
                "Key": format!("tag:{TAG_KEY}"),
                "Values": ["fleet-solo", "fleet-trio"],
            }]),
            resolves: 4,
        },
        Row {
            case: "a target on the tag key alone",
            targets: json!([{"Key": "tag-key", "Values": [TAG_KEY]}]),
            resolves: every_tagged_node(),
        },
    ]
}

/// RULE: every execution record carries `ResourceCountByStatus` as the brace-wrapped count of the
/// resources that execution resolved, keyed by the status the execution reports, and the empty
/// aggregate `{}` exactly when it resolved none — and that count agrees with the resources the
/// same execution resolves through `DescribeAssociationExecutionTargets`.
#[tokio::test]
async fn every_execution_record_aggregates_the_resources_it_resolved() {
    for row in rows() {
        let case = row.case;
        let (router, engine) = service_with_fleets();
        let id = association_id(
            &created(&router, case, &json!({"Name": AGENT, "Targets": row.targets})).await,
        );

        // Read as a client reads: straight after the create, while the run may still be in
        // flight, the member is already there and already aggregates what the run resolved.
        let dispatched = executions(&router, case, &id).await;
        assert_eq!(
            dispatched.len(),
            1,
            "case {case:?}: expected the one run the create dispatched, got {dispatched:?}"
        );
        assert_aggregate_over(&dispatched[0], case, row.resolves);

        // And once the clock owes the run's result, the aggregate is that result over the same
        // resources — `Success` over the count, or the empty aggregate over none.
        finish_run_history_of(&engine, &id);
        let finished = executions(&router, case, &id).await;
        assert_aggregate_over(&finished[0], case, row.resolves);
        assert_eq!(
            finished[0]["Status"].as_str().unwrap_or_default(),
            "Success",
            "case {case:?}: expected the finished run's own status, got {:?}",
            finished[0]
        );

        // ROUND TRIP: the count a record aggregates is the resources that execution resolves.
        let targets = resolved_targets(&router, case, &id, &execution_id(&finished[0], case)).await;
        assert_eq!(
            targets.len(),
            row.resolves,
            "case {case:?}: expected the aggregate to count the resources the execution \
             resolves, got {targets:?}"
        );
    }
}

/// RULE (the same rule over a report of SEVERAL records): each record aggregates the resources
/// ITS OWN execution resolved, so after an update has retargeted the association from one tag
/// group onto another, every record of the one report carries the member and the two carry
/// different aggregates — which is what lets a client compare the aggregate before and after a
/// retarget.
#[tokio::test]
async fn each_record_of_a_report_aggregates_its_own_execution() {
    let case = "an association retargeted from the fleet of two nodes onto the fleet of one";
    let (router, engine) = service_with_fleets();
    let id = association_id(
        &created(
            &router,
            case,
            &json!({
                "Name": AGENT,
                "Targets": [{"Key": format!("tag:{TAG_KEY}"), "Values": ["fleet-pair"]}],
            }),
        )
        .await,
    );

    let (status, applied) = call(
        &router,
        "UpdateAssociation",
        &json!({
            "AssociationId": id,
            "Targets": [{"Key": format!("tag:{TAG_KEY}"), "Values": ["fleet-solo"]}],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateAssociation, got {status} with {applied}"
    );
    // The run the update asks State Manager for is dispatched when the clock makes it due, and
    // both runs are then brought to their end through the store.
    assert_eq!(
        dispatch_owed_runs(&engine),
        1,
        "case {case:?}: expected the update to owe State Manager one run"
    );
    finish_run_history_of(&engine, &id);

    let reported = executions(&router, case, &id).await;
    assert_eq!(
        reported.len(),
        2,
        "case {case:?}: expected one execution per dispatch, got {reported:?}"
    );
    // Each record is read by the version its run applied, so the case does not rest on which
    // order two dispatches a moment apart are reported in. The run of the version the create
    // applied resolved the fleet of two; the run of the version the update applied resolved the
    // fleet of one.
    for (version, resolves) in [("1", 2), ("2", 1)] {
        let entry = reported
            .iter()
            .find(|entry| entry["AssociationVersion"].as_str() == Some(version))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a record for the version {version} that ran, got \
                     {reported:?}"
                )
            });
        assert_aggregate_over(entry, case, resolves);
        let targets = resolved_targets(&router, case, &id, &execution_id(entry, case)).await;
        assert_eq!(
            targets.len(),
            resolves,
            "case {case:?}: expected the version {version} record to count the resources its own \
             execution resolves, got {targets:?}"
        );
    }
}
