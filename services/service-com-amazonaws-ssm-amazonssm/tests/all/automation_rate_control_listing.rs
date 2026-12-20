// SPDX-License-Identifier: CC0-1.0

//! What a RATE-CONTROLLED automation's own execution listing reports: which executions it
//! holds, and which members each of them carries.
//!
//! RULE under test: **a start that names `Targets` fans its target parameter out over the
//! values those targets RESOLVE to — a target that names its resources resolves to the values
//! the request carried, one that describes them resolves to what this Region holds, and
//! criteria that describe nothing resolve to no value at all, which is a start that is served
//! rather than refused. So `DescribeAutomationExecutions` over that runbook reports exactly the
//! parent plus one child per resolved value: the parent carrying the fan-out it ran under
//! (`MaxConcurrency`, `MaxErrors`, `TargetParameterName`, the `Targets` the start named) and
//! each child carrying its `ParentAutomationExecutionId`, its own `Target` and no targets of
//! its own, with the parent's `TargetsSummary` counting the children it started.**
//!
//! The rows differ along what the rule generalises over: how many values the targets resolve
//! to (none, one, several), how they resolve (a value list, criteria over the Region's managed
//! nodes, a node named by id), and which spelling of the node-id key the start used.
//!
//! Every call goes through the front door a client uses, through this crate's shared automation
//! helpers ([`crate::automation_step_actions`]); the pickup the service owes each execution is
//! reached by moving the clock through the store, never by sleeping for it.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::{
    ComAmazonawsSsmAmazonssmState, ManagedNodeRecord, RESOURCE_TYPE_EC2_INSTANCE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::automation_step_actions::{
    listed_executions, pick_up, read, runbook, started, text, TERMINAL_STATUSES,
};
use crate::parameter_store::{router_with_engine, REGION};

/// The runbook parameter every start below binds its targets to.
const TARGET_PARAMETER: &str = "Node";

/// A managed node a case registers, so a target that NAMES or DESCRIBES nodes resolves to one
/// (the modelled `InstanceId` pattern admits an eight-character suffix).
const EC2_NODE: &str = "i-0abc1234";

/// How many reads a case gives the walk to settle: each read materialises what the clock owes
/// at that instant and the parent releases its children in batches, so a case reads until the
/// parent is terminal rather than waiting for a span.
const READS_UNTIL_SETTLED: usize = 24;

/// One row: the start's targets, the rate it runs at, and the values those targets resolve to.
struct Row {
    case: &'static str,
    targets: Value,
    concurrency: &'static str,
    resolved: Vec<&'static str>,
}

/// A runbook of one step that waits out nothing, declaring the parameter the targets bind to.
fn runbook_content() -> Value {
    json!({
        "schemaVersion": "0.3",
        "description": "one step, walked once per target",
        "parameters": {TARGET_PARAMETER: {"type": "String"}},
        "mainSteps": [{
            "name": "only",
            "action": "aws:sleep",
            "inputs": {"Duration": "PT0S"},
        }],
    })
}

/// Read `execution_id` until the walk has settled, moving the clock to every pickup the
/// service owes between reads.
async fn settled(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    execution_id: &str,
) -> Value {
    let mut last = Value::Null;
    for _ in 0..READS_UNTIL_SETTLED {
        pick_up(engine);
        last = read(router, case, execution_id).await;
        if TERMINAL_STATUSES.contains(&text(&last, "AutomationExecutionStatus").as_str()) {
            return last;
        }
    }
    panic!("case {case:?}: the automation never settled, last read {last}")
}

/// RULE: the listing of a rate-controlled run holds the parent and one child per resolved
/// target value, each carrying its own half of the fan-out.
#[tokio::test]
async fn the_listing_of_a_rate_controlled_run_holds_the_parent_and_one_child_per_target() {
    let (router, engine) = router_with_engine();
    assert!(
        engine
            .state::<ComAmazonawsSsmAmazonssmState>()
            .lock()
            .insert_managed_node(
                REGION,
                ManagedNodeRecord::registering(
                    EC2_NODE,
                    RESOURCE_TYPE_EC2_INSTANCE,
                    SystemTime::UNIX_EPOCH,
                ),
            ),
        "a seeded node must carry the node id it is stored under"
    );

    let rows: Vec<Row> = vec![
        Row {
            case: "RateListed-one-value",
            targets: json!([{"Key": "ParameterValues", "Values": ["alpha"]}]),
            concurrency: "1",
            resolved: vec!["alpha"],
        },
        Row {
            case: "RateListed-three-values",
            targets: json!([{"Key": "ParameterValues", "Values": ["a", "b", "c"]}]),
            concurrency: "2",
            resolved: vec!["a", "b", "c"],
        },
        Row {
            case: "RateListed-named-node",
            targets: json!([{"Key": "InstanceIds", "Values": [EC2_NODE]}]),
            concurrency: "1",
            resolved: vec![EC2_NODE],
        },
        Row {
            case: "RateListed-lowercase-key",
            targets: json!([{"Key": "instanceids", "Values": [EC2_NODE]}]),
            concurrency: "1",
            resolved: vec![EC2_NODE],
        },
        Row {
            case: "RateListed-criteria-matching-nothing",
            targets: json!([{"Key": "tag:env", "Values": ["nothing-carries-this"]}]),
            concurrency: "1",
            resolved: vec![],
        },
    ];

    for Row {
        case,
        targets,
        concurrency,
        resolved,
    } in rows
    {
        runbook(&router, case, &runbook_content()).await;
        let parent_id = started(
            &router,
            case,
            &json!({
                "DocumentName": case,
                "TargetParameterName": TARGET_PARAMETER,
                "MaxConcurrency": concurrency,
                "MaxErrors": "0",
                "Targets": targets,
            }),
        )
        .await;
        let parent = settled(&router, &engine, case, &parent_id).await;
        assert_eq!(
            text(&parent, "AutomationExecutionStatus"),
            "Success",
            "case {case:?}: expected the run to reach Success, got {parent}"
        );

        // The listing of THIS runbook's executions: one row per child, then the parent.
        let listed = listed_executions(&router, case, "DocumentNamePrefix", case).await;
        assert_eq!(
            listed.len(),
            1 + resolved.len(),
            "case {case:?}: expected the parent and one child per resolved value, got {listed:?}"
        );
        let (children, parents): (Vec<&Value>, Vec<&Value>) = listed
            .iter()
            .partition(|row| row["ParentAutomationExecutionId"].is_string());
        assert_eq!(
            parents.len(),
            1,
            "case {case:?}: expected exactly one execution that no other released, got {listed:?}"
        );
        let reported_parent = parents[0];
        assert_eq!(
            text(reported_parent, "AutomationExecutionId"),
            parent_id,
            "case {case:?}: expected the start's own execution to be the parent, got {listed:?}"
        );

        // The parent carries the fan-out it ran under, and no target of its own.
        for (member, value) in [
            ("MaxConcurrency", json!(concurrency)),
            ("MaxErrors", json!("0")),
            ("TargetParameterName", json!(TARGET_PARAMETER)),
            ("Targets", targets.clone()),
            ("Target", Value::Null),
            ("ParentAutomationExecutionId", Value::Null),
        ] {
            assert_eq!(
                reported_parent[member], value,
                "case {case:?}: expected the parent's {member} to be {value}, got \
                 {reported_parent}"
            );
        }

        // Each child carries the one value it ran for and none of the fan-out members.
        let mut targeted: Vec<String> = Vec::new();
        for child in &children {
            targeted.push(text(child, "Target"));
            assert_eq!(
                text(child, "ParentAutomationExecutionId"),
                parent_id,
                "case {case:?}: expected the child to name its parent, got {child}"
            );
            for member in ["MaxConcurrency", "MaxErrors", "TargetParameterName"] {
                assert_eq!(
                    child[member],
                    Value::Null,
                    "case {case:?}: expected the child to report no {member}, got {child}"
                );
            }
            assert_eq!(
                child["Targets"],
                json!([]),
                "case {case:?}: expected the child to report no targets of its own, got {child}"
            );
        }
        targeted.sort();
        let mut expected: Vec<String> = resolved.iter().map(|value| (*value).to_string()).collect();
        expected.sort();
        assert_eq!(
            targeted, expected,
            "case {case:?}: expected one child per resolved value, got {targeted:?}"
        );

        // The execution READ of the parent reports what its targets resolved to and how its
        // children fared; the listing summarises the resolution as empty.
        assert_eq!(
            parent["ResolvedTargets"],
            json!({"ParameterValues": resolved, "Truncated": false}),
            "case {case:?}: expected the read to report the resolved values, got {parent}"
        );
        assert_eq!(
            reported_parent["ResolvedTargets"],
            json!({"ParameterValues": [], "Truncated": false}),
            "case {case:?}: expected the listing to summarise the resolution, got \
             {reported_parent}"
        );
        let count = i64::try_from(resolved.len()).expect("a row holds few values");
        assert_eq!(
            parent["TargetsSummary"],
            json!({
                "TotalCount": count,
                "StartedCount": count,
                "CompletedCount": count,
                "SuccessfulCount": count,
                "FailedCount": 0,
            }),
            "case {case:?}: expected the summary of the children it started, got {parent}"
        );
    }
}
