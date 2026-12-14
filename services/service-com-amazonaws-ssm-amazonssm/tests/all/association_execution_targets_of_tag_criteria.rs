// SPDX-License-Identifier: CC0-1.0

//! WHICH managed nodes one execution of a State Manager association resolved, when the
//! association selects them by TAG: `DescribeAssociationExecutionTargets` and the aggregate the
//! same execution reports through `DescribeAssociationExecutions`.
//!
//! RULE under test: the targets of an execution are the managed nodes the association's criteria
//! selected when that run was dispatched, so the report carries ONE element per such node, each
//! naming that node — `AssociationExecutionTarget$ResourceId`, "the resource ID, for example, the
//! managed node ID where the association ran" (`smithy_query(query="shape",
//! shape="AssociationExecutionTarget")`) — with the kind the node store holds for it
//! (`ResourceType`), the identity of the execution it belongs to (`AssociationId`,
//! `AssociationVersion`, `ExecutionId`) and that execution's own `Status`/`DetailedStatus`; and
//! the empty list is the answer only for an execution that resolved no node at all. The record
//! that same execution reports carries `ResourceCountByStatus`, "an aggregate status of the
//! resources in the execution based on the status type" (same query, shape
//! `AssociationExecution`), brace-wrapped over exactly those nodes — which is what lets a client
//! tell "the association reached my fleet" from "the association matched nothing" instead of
//! reading one answer for both.
//!
//! The sibling suites hold the counts an execution aggregates
//! (`association_execution_resource_aggregate.rs`) and the whole execution surface of this
//! service — filters, pages, refusals, a run that reached nothing
//! (`association_executions.rs`). What this one adds is the IDENTITY of the resolved set under
//! tag criteria: which node ids come back, not merely how many.
//!
//! The rows differ along what the rule generalises over: the form of the criteria (a tag key and
//! value, several values at once, a tag key alone, a key whose spelling carries a space) and how
//! many of the Region's nodes it holds of — none, one, two, three, every tagged node — over an
//! inventory spanning node KIND, so a hybrid node in a tag group is resolved as itself.
//!
//! The node inventory is seeded through the service's own state
//! (`state::ComAmazonawsSsmAmazonssmState::insert_managed_node`, the one node store every
//! dispatch resolves against), because a node enters it only by REGISTERING and no public API of
//! this service registers one. The instant each run is owed to have finished at is driven back
//! through the store, so nothing here sleeps or rests on how fast the host runs.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::{
    ComAmazonawsSsmAmazonssmState, ManagedNodeRecord, RESOURCE_TYPE_EC2_INSTANCE,
    RESOURCE_TYPE_MANAGED_INSTANCE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::state_manager_associations::{
    call, created, finish_run_history_of, service, AGENT, REGION,
};

/// The tag key the fleets below are grouped by.
const GROUP_TAG: &str = "Group";

/// A second tag key, spelled with a SPACE the way the key Patch Manager groups nodes by is, so a
/// row spans a `tag:` target whose key is not a single word.
const SPACED_TAG: &str = "Patch Group";

/// The EMPTY aggregate, which is what an execution that resolved no node reports.
const EMPTY_AGGREGATE: &str = "{}";

/// The status a run whose work is over reports.
const SUCCESS: &str = "Success";

/// One EC2 node of the fleet `alpha`, carrying the spaced key too.
const ALPHA_NODE: &str = "i-0aaaaaaaaaaaaaaa1";

/// The first EC2 node of the fleet `beta`.
const BETA_NODE: &str = "i-0bbbbbbbbbbbbbbb1";

/// The second EC2 node of the fleet `beta`, so one selection holds of two nodes.
const BETA_NODE_TWO: &str = "i-0bbbbbbbbbbbbbbb2";

/// A HYBRID node of the fleet `delta` (`mi-` and 17 characters, as the modelled `InstanceId`
/// pattern spells an on-premises node), so a tag selection spans node kind.
const DELTA_NODE: &str = "mi-01234567890123456";

/// One node of the seeded inventory: the id it registered under, the kind the node store holds
/// for it and the tags it carries.
struct SeededNode {
    id: &'static str,
    kind: &'static str,
    tags: &'static [(&'static str, &'static str)],
}

/// The nodes seeded in [`REGION`], spanning node kind and tag group.
const INVENTORY: &[SeededNode] = &[
    SeededNode {
        id: ALPHA_NODE,
        kind: RESOURCE_TYPE_EC2_INSTANCE,
        tags: &[(GROUP_TAG, "alpha"), (SPACED_TAG, "production")],
    },
    SeededNode {
        id: BETA_NODE,
        kind: RESOURCE_TYPE_EC2_INSTANCE,
        tags: &[(GROUP_TAG, "beta")],
    },
    SeededNode {
        id: BETA_NODE_TWO,
        kind: RESOURCE_TYPE_EC2_INSTANCE,
        tags: &[(GROUP_TAG, "beta"), (SPACED_TAG, "production")],
    },
    SeededNode {
        id: DELTA_NODE,
        kind: RESOURCE_TYPE_MANAGED_INSTANCE,
        tags: &[(GROUP_TAG, "delta")],
    },
];

/// The kind the node store holds for `instance_id`, read from the same inventory the nodes were
/// seeded from.
fn kind_of(instance_id: &str) -> &'static str {
    INVENTORY
        .iter()
        .find(|node| node.id == instance_id)
        .map(|node| node.kind)
        .unwrap_or_else(|| panic!("{instance_id} is one of the seeded nodes"))
}

/// A router with this service mounted and every node of [`inventory`] registered in [`REGION`],
/// the way its own registration would have — long enough ago that nothing about it is settling.
fn service_with_nodes() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = service();
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    for node in INVENTORY {
        let mut record = ManagedNodeRecord::registering(node.id, node.kind, at);
        record.tags = node
            .tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect::<BTreeMap<String, String>>();
        assert!(
            engine
                .state::<ComAmazonawsSsmAmazonssmState>()
                .lock()
                .insert_managed_node(REGION, record),
            "a seeded node must carry the node id it is stored under"
        );
    }
    (router, engine)
}

/// One targeting form and the nodes of [`inventory`] it holds of.
struct Row {
    case: &'static str,
    /// The `Targets` the create carries.
    targets: Value,
    /// The node ids the criteria select, ASCENDING — the order a run holds its nodes in.
    resolves: Vec<&'static str>,
}

/// One row per targeting form, spanning how many of the Region's nodes the criteria hold of and
/// how the criteria are spelled.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a tag target naming the fleet of one node",
            targets: json!([{"Key": format!("tag:{GROUP_TAG}"), "Values": ["alpha"]}]),
            resolves: vec![ALPHA_NODE],
        },
        Row {
            case: "a tag target naming the fleet of two nodes",
            targets: json!([{"Key": format!("tag:{GROUP_TAG}"), "Values": ["beta"]}]),
            resolves: vec![BETA_NODE, BETA_NODE_TWO],
        },
        Row {
            case: "a tag target naming two fleets at once",
            targets: json!([{"Key": format!("tag:{GROUP_TAG}"), "Values": ["alpha", "beta"]}]),
            resolves: vec![ALPHA_NODE, BETA_NODE, BETA_NODE_TWO],
        },
        Row {
            case: "a tag target naming the fleet of a hybrid node",
            targets: json!([{"Key": format!("tag:{GROUP_TAG}"), "Values": ["delta"]}]),
            resolves: vec![DELTA_NODE],
        },
        Row {
            case: "a tag target whose key carries a space",
            targets: json!([{"Key": format!("tag:{SPACED_TAG}"), "Values": ["production"]}]),
            resolves: vec![ALPHA_NODE, BETA_NODE_TWO],
        },
        Row {
            case: "a target on the tag key alone",
            targets: json!([{"Key": "tag-key", "Values": [GROUP_TAG]}]),
            resolves: vec![ALPHA_NODE, BETA_NODE, BETA_NODE_TWO, DELTA_NODE],
        },
        Row {
            case: "a tag target naming a fleet no node carries",
            targets: json!([{"Key": format!("tag:{GROUP_TAG}"), "Values": ["omega"]}]),
            resolves: Vec::new(),
        },
        Row {
            case: "a tag target on a key no node carries",
            targets: json!([{"Key": "tag:Unheard", "Values": ["alpha"]}]),
            resolves: Vec::new(),
        },
    ]
}

/// The member `member` of `entry`, which the report must carry as text.
fn text(entry: &Value, member: &str, case: &str) -> String {
    entry[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected {member} on {entry}"))
        .to_string()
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
        .unwrap_or_default()
}

/// The `AssociationExecutionTargets` this service resolves for one execution.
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

/// How many resources the brace-wrapped `aggregate` counts, and the status it counts them under.
///
/// The empty aggregate counts none; any other names one status and the count in it.
fn counted(aggregate: &str, case: &str) -> (String, usize) {
    assert!(
        aggregate.starts_with('{') && aggregate.ends_with('}'),
        "case {case:?}: expected a brace-wrapped aggregate, got {aggregate:?}"
    );
    let inside = aggregate
        .trim_start_matches('{')
        .trim_end_matches('}')
        .to_string();
    if inside.is_empty() {
        return (String::new(), 0);
    }
    let (status, count) = inside.split_once('=').unwrap_or_else(|| {
        panic!("case {case:?}: expected a <Status>=<count> entry, got {aggregate:?}")
    });
    let count = count.parse::<usize>().unwrap_or_else(|_| {
        panic!("case {case:?}: expected a counted aggregate, got {aggregate:?}")
    });
    (status.to_string(), count)
}

/// RULE: an execution of a tag-targeted association resolves one target per managed node its
/// criteria hold of, each naming that node and the kind the node store holds for it, carrying the
/// execution's own identity and status — and nothing at all only where the criteria hold of no
/// node.
#[tokio::test]
async fn an_execution_resolves_one_target_per_node_its_criteria_select() {
    for row in rows() {
        let case = row.case;
        let (router, engine) = service_with_nodes();
        let description = created(&router, case, &json!({"Name": AGENT, "Targets": row.targets})).await;
        let association_id = text(&description, "AssociationId", case);

        // The run the create dispatched is brought to its end through the store, so every case
        // reads a finished execution without waiting the span out.
        finish_run_history_of(&engine, &association_id);
        let reported = executions(&router, case, &association_id).await;
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: expected the one run the create dispatched, got {reported:?}"
        );
        let execution = &reported[0];
        let execution_id = text(execution, "ExecutionId", case);
        let status = text(execution, "Status", case);
        assert_eq!(
            status, SUCCESS,
            "case {case:?}: expected the finished run's own status, got {execution}"
        );

        let targets = resolved_targets(&router, case, &association_id, &execution_id).await;
        let resolved: Vec<String> = targets
            .iter()
            .map(|target| text(target, "ResourceId", case))
            .collect();
        assert_eq!(
            resolved, row.resolves,
            "case {case:?}: expected the execution to resolve {:?}, got {targets:?}",
            row.resolves
        );

        // Every resolved target names the execution it belongs to and the node it ran on, so a
        // client joining the two reads cannot be handed a target of another run or of a kind the
        // node store does not hold.
        for target in &targets {
            let resource_id = text(target, "ResourceId", case);
            assert_eq!(
                (
                    text(target, "AssociationId", case),
                    text(target, "ExecutionId", case),
                    text(target, "AssociationVersion", case),
                ),
                (
                    association_id.clone(),
                    execution_id.clone(),
                    text(execution, "AssociationVersion", case),
                ),
                "case {case:?}: expected the target to name its own execution, got {target}"
            );
            assert_eq!(
                target["ResourceType"].as_str(),
                Some(kind_of(&resource_id)),
                "case {case:?}: expected the kind the node store holds for {resource_id}, got \
                 {target}"
            );
            assert_eq!(
                (
                    text(target, "Status", case),
                    text(target, "DetailedStatus", case),
                ),
                (status.clone(), text(execution, "DetailedStatus", case)),
                "case {case:?}: expected the execution's own status on its target, got {target}"
            );
            assert!(
                target.get("LastExecutionDate").is_some(),
                "case {case:?}: expected a finished run's target to report when it ran, got \
                 {target}"
            );
        }

        // And the aggregate that same execution reports counts exactly those nodes, under the
        // status it reports them in — the empty aggregate only where it resolved none.
        let aggregate = text(execution, "ResourceCountByStatus", case);
        let (counted_status, count) = counted(&aggregate, case);
        assert_eq!(
            count,
            row.resolves.len(),
            "case {case:?}: expected the aggregate to count the {} resolved node(s), got \
             {aggregate:?}",
            row.resolves.len()
        );
        if row.resolves.is_empty() {
            assert_eq!(
                aggregate, EMPTY_AGGREGATE,
                "case {case:?}: expected the empty aggregate where nothing was resolved, got \
                 {aggregate:?}"
            );
        } else {
            assert_eq!(
                counted_status, status,
                "case {case:?}: expected the aggregate keyed by the execution's own status, got \
                 {aggregate:?}"
            );
        }
    }
}

/// RULE (the same rule, read through the filters the report narrows by): a `ResourceId` filter
/// admits the one target naming that node and a `ResourceType` filter the targets of that kind,
/// so the per-node view of a run is addressable rather than all-or-nothing.
#[tokio::test]
async fn the_resolved_targets_are_addressable_one_node_at_a_time() {
    let case = "an association over every node carrying the group tag";
    let (router, engine) = service_with_nodes();
    let description = created(
        &router,
        case,
        &json!({"Name": AGENT, "Targets": [{"Key": "tag-key", "Values": [GROUP_TAG]}]}),
    )
    .await;
    let association_id = text(&description, "AssociationId", case);
    finish_run_history_of(&engine, &association_id);
    let reported = executions(&router, case, &association_id).await;
    let execution_id = text(&reported[0], "ExecutionId", case);

    // One row per filter the report narrows by: each node by its own id, and each kind the
    // inventory holds.
    let mut rows: Vec<(Value, Vec<&'static str>)> = INVENTORY
        .iter()
        .map(|node| {
            (
                json!({"Key": "ResourceId", "Value": node.id}),
                vec![node.id],
            )
        })
        .collect();
    rows.push((
        json!({"Key": "ResourceType", "Value": RESOURCE_TYPE_EC2_INSTANCE}),
        vec![ALPHA_NODE, BETA_NODE, BETA_NODE_TWO],
    ));
    rows.push((
        json!({"Key": "ResourceType", "Value": RESOURCE_TYPE_MANAGED_INSTANCE}),
        vec![DELTA_NODE],
    ));

    for (filter, expected) in rows {
        let (status, parsed) = call(
            &router,
            "DescribeAssociationExecutionTargets",
            &json!({
                "AssociationId": association_id,
                "ExecutionId": execution_id,
                "Filters": [filter.clone()],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?} under {filter}: expected HTTP 200, got {status} with {parsed}"
        );
        let resolved: Vec<String> = parsed["AssociationExecutionTargets"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|target| text(target, "ResourceId", case))
            .collect();
        assert_eq!(
            resolved, expected,
            "case {case:?} under {filter}: expected {expected:?}, got {resolved:?}"
        );
    }
}
