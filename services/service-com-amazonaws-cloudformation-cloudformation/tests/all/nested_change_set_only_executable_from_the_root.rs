// SPDX-License-Identifier: CC0-1.0

//! What a change set CloudFormation expanded out of a hierarchy says about its own
//! executability, end to end over the awsQuery wire.
//!
//! RULE: a change set a nested-stack expansion created is never executable on its own — "to
//! execute a change set for the entire stack hierarchy, you must execute the root change set"
//! — so once its creation has COMPLETED it reports `ExecutionStatus` `UNAVAILABLE` together
//! with the `StatusReason` that says which of the two things that status means ("a description
//! of the change set's status", where `ExecutionStatus` is documented "if you can't execute the
//! change set, the status indicates why"), and a request to execute it is refused on that
//! execution status. The change set the REQUEST named is the one the hierarchy is executed
//! from, so it is `AVAILABLE`, carries no such reason and is accepted.
//!
//! The reason is a member of the stored record, so every read of that record reports it:
//! `DescribeChangeSet` in full and the `ChangeSetSummary` `ListChangeSets` projects from the
//! same record.
//!
//! The rows differ along what the rule generalises over: how DEEP in the hierarchy the change
//! set sits — the first level below the root, whose parent IS the root, and the second, two
//! levels down — and which READ reports it. A nested change set whose creation did not complete
//! is not one of these rows: its reason is its creation's own outcome (an unprocessable
//! template, a plan that would change nothing), which is what `ChangeSetStatus` `FAILED` is
//! asserted with elsewhere.
//!
//! Nothing is waited out: the statuses this emulator makes due at an instant are settled and
//! polled for until they hold.

use std::time::Duration;

use serde_json::json;

use crate::change_set_lifecycle::{
    create_change_set, describe_change_set, execute_change_set, settle_the_store,
    stack_once_settled,
};
use crate::harness::{call, create_stack, member, refusal, router_with_engine, xml_blocks, xml_text};
use crate::nested_stacks::{physical_resource_id, staged_url, STACK_RESOURCE_TYPE};
use crate::template_by_reference::{create_staging_bucket, stage};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    change_set_status, execution_status, nested_change_set::ONLY_FROM_THE_ROOT_REASON,
    change_set_not_executable_in_execution_status, status,
};
use smithy_server_runtime::MultiServiceRouter;

/// The objects every level's template is staged under: the middle level, and the two revisions
/// of the deepest one, so the hierarchy's plan reaches the bottom.
const CHILD_KEY: &str = "cs-root-only/child.json";
const GRAND_V1_KEY: &str = "cs-root-only/grand-v1.json";
const GRAND_V2_KEY: &str = "cs-root-only/grand-v2.json";

/// The stack the hierarchy is rooted at, and the name its change set is created under.
const ROOT_STACK: &str = "cs-root-only-root";
const ROOT_CHANGE_SET: &str = "cs-root-only-set";

/// The logical ids the hierarchy is declared with.
const CHILD: &str = "Child";
const GRAND: &str = "Grand";
const FIRST_HANDLE: &str = "G1";
const ADDED_HANDLE: &str = "G2";

/// The parameter the deepest template is addressed through, which lets the change set repoint
/// the bottom of the hierarchy with no template text changing.
const GRAND_URL: &str = "GrandUrl";

/// The type the deepest level declares its resources as: it publishes no property at all, so a
/// revision that adds one adds a resource and nothing else.
const HANDLE_TYPE: &str = "AWS::CloudFormation::WaitConditionHandle";

/// How long the hierarchy's own transitions are given to conclude: a generous ceiling on a wait
/// for a CONDITION, never a span this suite expects to pass.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// The root: one nested stack, which it passes the deepest level's location down to.
fn root_template() -> String {
    json!({
        "Parameters": {GRAND_URL: {"Type": "String"}},
        "Resources": {
            CHILD: {
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {
                    "TemplateURL": staged_url(CHILD_KEY),
                    "Parameters": {GRAND_URL: {"Ref": GRAND_URL}}
                }
            }
        }
    })
    .to_string()
}

/// The middle level: a nested stack of its own, addressed by the value passed down.
fn child_template() -> String {
    json!({
        "Parameters": {GRAND_URL: {"Type": "String"}},
        "Resources": {
            GRAND: {
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {"TemplateURL": {"Ref": GRAND_URL}}
            }
        }
    })
    .to_string()
}

/// The deepest level, in the revision in force and in the one the change set plans.
fn grand_template(handles: &[&str]) -> String {
    let resources: serde_json::Map<String, serde_json::Value> = handles
        .iter()
        .map(|handle| ((*handle).to_string(), json!({"Type": HANDLE_TYPE})))
        .collect();
    json!({"Resources": resources}).to_string()
}

/// The `Parameters` members an SDK sends for the deepest level's location.
fn grand_url_parameter(key: &str) -> Vec<(String, String)> {
    vec![
        member("Parameters.member.1.ParameterKey", GRAND_URL),
        member("Parameters.member.1.ParameterValue", &staged_url(key)),
    ]
}

/// The `ResourceChange` block one change set reports for `logical_id`.
fn resource_change(xml: &str, logical_id: &str) -> String {
    xml_blocks(xml, "ResourceChange")
        .into_iter()
        .find(|change| xml_text(change, "LogicalResourceId").as_deref() == Some(logical_id))
        .unwrap_or_default()
}

/// The `ChangeSetSummary` `ListChangeSets` reports for `change_set_id` on `stack`, as the three
/// members this rule is about.
async fn listed_statuses(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    change_set_id: &str,
) -> (String, String, Option<String>) {
    let (code, body) = call(router, "ListChangeSets", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: ListChangeSets({stack}) must answer 200, got {code} {body}"
    );
    let summary = xml_blocks(&body, "member")
        .into_iter()
        .find(|entry| xml_text(entry, "ChangeSetId").as_deref() == Some(change_set_id))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected {stack} to list {change_set_id}, got {body}")
        });
    (
        xml_text(&summary, "Status").unwrap_or_default(),
        xml_text(&summary, "ExecutionStatus").unwrap_or_default(),
        xml_text(&summary, "StatusReason"),
    )
}

/// One row: a change set of the hierarchy, the stack that holds it, and what both reads of it
/// must report about executing it.
struct Row {
    case: &'static str,
    stack_id: String,
    change_set_id: String,
    /// The `ExecutionStatus` the change set reports.
    execution_status: &'static str,
    /// The `StatusReason` both reads carry, or `None` for the change set the hierarchy is
    /// executed FROM.
    status_reason: Option<&'static str>,
}

/// RULE (above): a nested change set says it is executable only from the root, on every read,
/// and refuses an execution of its own; the root change set does neither.
#[tokio::test]
async fn a_nested_change_set_is_executable_only_from_the_root() {
    let (router, engine) = router_with_engine();
    create_staging_bucket(&router).await;
    stage(&router, CHILD_KEY, &child_template()).await;
    stage(&router, GRAND_V1_KEY, &grand_template(&[FIRST_HANDLE])).await;
    stage(
        &router,
        GRAND_V2_KEY,
        &grand_template(&[FIRST_HANDLE, ADDED_HANDLE]),
    )
    .await;

    const CASE: &str = "a root, a child and a grandchild deployed from the staged templates";
    let (code, body) = create_stack(
        &router,
        ROOT_STACK,
        &root_template(),
        &grand_url_parameter(GRAND_V1_KEY),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {CASE:?}: CreateStack must answer 200, got {code} {body}"
    );
    let deployed = stack_once_settled(CASE, &router, &engine, ROOT_STACK, SETTLE_DEADLINE).await;
    assert_eq!(
        xml_text(&deployed, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {CASE:?}: expected the whole hierarchy deployed, got {deployed}"
    );
    let child_stack = physical_resource_id(CASE, &router, ROOT_STACK, CHILD).await;
    let grand_stack = physical_resource_id(CASE, &router, &child_stack, GRAND).await;

    // The change set the hierarchy is expanded from: the revision in force, with the deepest
    // level repointed at its second revision.
    let members = [
        vec![
            member("ChangeSetType", "UPDATE"),
            member("IncludeNestedStacks", "true"),
            member("UsePreviousTemplate", "true"),
        ],
        grand_url_parameter(GRAND_V2_KEY),
    ]
    .concat();
    let (code, body) = create_change_set(&router, ROOT_STACK, ROOT_CHANGE_SET, &members).await;
    assert_eq!(
        code, 200,
        "case {CASE:?}: CreateChangeSet must answer 200, got {code} {body}"
    );
    let root_change_set_id = xml_text(&body, "Id").unwrap_or_default();
    let root_stack_id = xml_text(&body, "StackId").unwrap_or_default();
    settle_the_store(&router, &engine).await;

    let (code, root) = describe_change_set(&router, ROOT_CHANGE_SET, Some(ROOT_STACK)).await;
    assert_eq!(
        code, 200,
        "case {CASE:?}: DescribeChangeSet(root) must answer 200, got {code} {root}"
    );
    let child_change_set_id =
        xml_text(&resource_change(&root, CHILD), "ChangeSetId").unwrap_or_default();
    assert!(
        !child_change_set_id.is_empty(),
        "case {CASE:?}: expected the root's nested-stack change to name a change set, got {root}"
    );
    let (code, child) = describe_change_set(&router, &child_change_set_id, None).await;
    assert_eq!(
        code, 200,
        "case {CASE:?}: DescribeChangeSet(child) must answer 200, got {code} {child}"
    );
    let grand_change_set_id =
        xml_text(&resource_change(&child, GRAND), "ChangeSetId").unwrap_or_default();
    assert!(
        !grand_change_set_id.is_empty(),
        "case {CASE:?}: expected the child's nested-stack change to name a change set, got {child}"
    );

    let rows = vec![
        Row {
            case: "the change set the request named, which the hierarchy is executed from",
            stack_id: root_stack_id.clone(),
            change_set_id: root_change_set_id.clone(),
            execution_status: execution_status::AVAILABLE,
            status_reason: None,
        },
        Row {
            case: "the first level below the root",
            stack_id: child_stack.clone(),
            change_set_id: child_change_set_id.clone(),
            execution_status: execution_status::UNAVAILABLE,
            status_reason: Some(ONLY_FROM_THE_ROOT_REASON),
        },
        Row {
            case: "the second level, two levels below the root",
            stack_id: grand_stack.clone(),
            change_set_id: grand_change_set_id.clone(),
            execution_status: execution_status::UNAVAILABLE,
            status_reason: Some(ONLY_FROM_THE_ROOT_REASON),
        },
    ];

    for row in &rows {
        let case = row.case;
        // The full read: the plan completed, and what it says about executing it.
        let (code, described) = describe_change_set(&router, &row.change_set_id, None).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeChangeSet must answer 200, got {code} {described}"
        );
        let reported = (
            xml_text(&described, "Status").unwrap_or_default(),
            xml_text(&described, "ExecutionStatus").unwrap_or_default(),
            xml_text(&described, "StatusReason"),
        );
        assert_eq!(
            reported,
            (
                change_set_status::CREATE_COMPLETE.to_string(),
                row.execution_status.to_string(),
                row.status_reason.map(str::to_string),
            ),
            "case {case:?}: expected the described change set to report why it can be executed \
             or not, got {reported:?} in {described}"
        );

        // ...and the summary the stack's own listing projects from the SAME record.
        let listed = listed_statuses(case, &router, &row.stack_id, &row.change_set_id).await;
        assert_eq!(
            listed,
            (
                change_set_status::CREATE_COMPLETE.to_string(),
                row.execution_status.to_string(),
                row.status_reason.map(str::to_string),
            ),
            "case {case:?}: expected ListChangeSets({}) to repeat it, got {listed:?}",
            row.stack_id
        );
    }

    // A nested change set refuses an execution of its own, on the very execution status it
    // reports; the root change set is the one that is accepted.
    for row in rows.iter().filter(|row| row.status_reason.is_some()) {
        let case = row.case;
        let (code, body) = execute_change_set(&router, &row.change_set_id, None).await;
        assert_eq!(
            (code, refusal(&body)),
            (
                400,
                (
                    "InvalidChangeSetStatus".to_string(),
                    change_set_not_executable_in_execution_status(
                        &row.change_set_id,
                        row.execution_status,
                    ),
                ),
            ),
            "case {case:?}: expected the execution refused on its execution status, got {code} \
             {body}"
        );
    }
    let (code, body) = execute_change_set(&router, ROOT_CHANGE_SET, Some(ROOT_STACK)).await;
    assert_eq!(
        code, 200,
        "case {CASE:?}: executing the ROOT change set must be accepted, got {code} {body}"
    );
}
