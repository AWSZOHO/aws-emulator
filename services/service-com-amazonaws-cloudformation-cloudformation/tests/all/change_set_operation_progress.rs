// SPDX-License-Identifier: CC0-1.0

//! How a CHANGE SET's own creation is reported as a stack OPERATION, end to end over the
//! awsQuery wire.
//!
//! The rule under test: **creating a change set is an operation of the stack whatever state
//! that stack was in — "an operation is any action performed on a stack, including stack
//! lifecycle actions (Create, Update, Delete, Rollback), change set creation, nested stack
//! creation, and automatic rollbacks triggered by failures. Each operation has a unique
//! identifier (Operation ID) and represents a discrete change attempt on the stack"
//! (`DescribeEvents`) — and because that operation acts on no resource and moves no status of
//! the stack, the records a client follows it by are the operation's OWN progress: one as the
//! creation is opened and one as it settles. Each of them names no resource and reports no
//! `ResourceStatus`, carries `EventType` `STACK_EVENT` and `OperationType` `CREATE_CHANGESET`,
//! and reports the operation AS IT STOOD when the record was made — the status it settled
//! under with the span's `EndTime` for the one it settled under, and `IN_PROGRESS` with no
//! `EndTime` for the one it ran under.** `DescribeEvents` scoped to the change set reports
//! exactly those records, newest first; `DescribeStackEvents`, which reports the stack's
//! resource-transition stream, reports none of them.
//!
//! Without that, a client that drives a change-set workflow and then follows the change set
//! through `DescribeEvents` — the only per-operation event view — sees nothing at all: it can
//! neither watch the creation progress nor attribute a creation that failed.
//!
//! The rows span what the rule generalises over: the stack a change set plans changes for
//! (one that already exists, and one the change set brings into existence) and how the
//! creation ended (a plan that was created, and one that failed because the revision it
//! submitted changed nothing).

use serde_json::json;

use service_com_amazonaws_cloudformation_cloudformation::state::{
    operation_status, operation_type, status,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{create_change_set, create_creating_change_set};
use crate::harness::{
    call, create_stack, member, router, wait_for_the_transition, xml_blocks, xml_text,
};
use crate::stack_resources::element;

/// A template declaring one topic, which Amazon SNS really creates.
fn one_topic(name: &str) -> String {
    json!({"Resources": {"Topic": {
        "Type": "AWS::SNS::Topic",
        "Properties": {"TopicName": name}
    }}})
    .to_string()
}

/// One `OperationEvent` of a change-set creation, reduced to what these cases read.
#[derive(Debug, Clone)]
struct Reported {
    event_id: String,
    operation_id: String,
    operation_type: String,
    operation_status: String,
    event_type: String,
    logical_id: String,
    resource_type: String,
    resource_status: String,
    end_time: Option<String>,
}

/// The `OperationEvents` one `DescribeEvents` answer carries, in wire order.
fn reported_events(case: &str, body: &str) -> Vec<Reported> {
    let block = xml_blocks(body, "OperationEvents")
        .into_iter()
        .next()
        .unwrap_or_default();
    xml_blocks(&block, "member")
        .iter()
        .map(|entry| Reported {
            event_id: element(entry, "EventId").unwrap_or_else(|| {
                panic!("case {case:?}: every operation event carries an EventId, got {entry}")
            }),
            operation_id: element(entry, "OperationId").unwrap_or_else(|| {
                panic!("case {case:?}: every operation event names its operation, got {entry}")
            }),
            operation_type: element(entry, "OperationType").unwrap_or_default(),
            operation_status: element(entry, "OperationStatus").unwrap_or_default(),
            event_type: element(entry, "EventType").unwrap_or_default(),
            logical_id: element(entry, "LogicalResourceId").unwrap_or_default(),
            resource_type: element(entry, "ResourceType").unwrap_or_default(),
            resource_status: element(entry, "ResourceStatus").unwrap_or_default(),
            end_time: element(entry, "EndTime"),
        })
        .collect()
}

/// `DescribeEvents` scoped to one change set of one stack.
async fn describe_change_set_events(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    change_set: &str,
) -> Vec<Reported> {
    let (status_code, body) = call(
        router,
        "DescribeEvents",
        &[
            member("ChangeSetName", change_set),
            member("StackName", stack),
        ],
    )
    .await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: DescribeEvents must answer 200, got {status_code} {body}"
    );
    reported_events(case, &body)
}

/// The `(EventId, ResourceStatus)` of every event `DescribeStackEvents` reports for a stack.
async fn stack_events(case: &str, router: &MultiServiceRouter, stack: &str) -> Vec<(String, String)> {
    let (status_code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: DescribeStackEvents must answer 200, got {status_code} {body}"
    );
    let block = xml_blocks(&body, "StackEvents")
        .into_iter()
        .next()
        .unwrap_or_default();
    xml_blocks(&block, "member")
        .iter()
        .map(|entry| {
            (
                element(entry, "EventId").unwrap_or_default(),
                element(entry, "ResourceStatus").unwrap_or_default(),
            )
        })
        .collect()
}

/// One row: the stack a change set is created for, and how that creation ends.
struct Row {
    case: &'static str,
    stack: &'static str,
    change_set: &'static str,
    /// Whether the change set is the one that brings the stack into existence.
    creates_the_stack: bool,
    /// Whether the revision the change set submits differs from the one in force, which is
    /// what decides whether the creation is carried through or failed for submitting no
    /// change.
    submits_a_change: bool,
    /// The `OperationStatus` the creation settled under.
    settled: &'static str,
}

#[tokio::test]
async fn a_change_set_creation_reports_its_own_progress_as_operation_events() {
    let rows = [
        Row {
            case: "a change set on a stack that already exists",
            stack: "cs-progress-existing",
            change_set: "cs-progress-existing-set",
            creates_the_stack: false,
            submits_a_change: true,
            settled: operation_status::SUCCEEDED,
        },
        Row {
            case: "a change set that submits no change at all",
            stack: "cs-progress-no-change",
            change_set: "cs-progress-no-change-set",
            creates_the_stack: false,
            submits_a_change: false,
            settled: operation_status::FAILED,
        },
        Row {
            case: "a CREATE change set that brings the stack into existence",
            stack: "cs-progress-review",
            change_set: "cs-progress-review-set",
            creates_the_stack: true,
            submits_a_change: true,
            settled: operation_status::SUCCEEDED,
        },
    ];

    for row in rows {
        let case = row.case;
        let router = router();
        let in_force = one_topic(&format!("{}-a", row.stack));

        // The events the stack had BEFORE the change set was created: creating a change set
        // moves no status of the stack, so this stream must not gain a record from it.
        let before = if row.creates_the_stack {
            let (status_code, body) =
                create_creating_change_set(&router, row.stack, row.change_set, &in_force).await;
            assert_eq!(
                status_code, 200,
                "case {case:?}: CreateChangeSet must answer 200, got {status_code} {body}"
            );
            Vec::new()
        } else {
            let (status_code, body) = create_stack(&router, row.stack, &in_force, &[]).await;
            assert_eq!(
                status_code, 200,
                "case {case:?}: CreateStack must answer 200, got {status_code} {body}"
            );
            wait_for_the_transition().await;
            let before = stack_events(case, &router, row.stack).await;
            let submitted = match row.submits_a_change {
                true => one_topic(&format!("{}-b", row.stack)),
                false => in_force.clone(),
            };
            let (status_code, body) = create_change_set(
                &router,
                row.stack,
                row.change_set,
                &[
                    member("ChangeSetType", "UPDATE"),
                    member("TemplateBody", &submitted),
                ],
            )
            .await;
            assert_eq!(
                status_code, 200,
                "case {case:?}: CreateChangeSet must answer 200, got {status_code} {body}"
            );
            before
        };
        wait_for_the_transition().await;

        // The creation's OWN progress: the record it settled under first, then the one it
        // ran under — each about the operation and about no resource.
        let reported = describe_change_set_events(case, &router, row.stack, row.change_set).await;
        let progress: Vec<&Reported> = reported
            .iter()
            .filter(|event| event.resource_status.is_empty())
            .collect();
        let read: Vec<(&str, &str, &str, bool)> = progress
            .iter()
            .map(|event| {
                (
                    event.operation_type.as_str(),
                    event.operation_status.as_str(),
                    event.event_type.as_str(),
                    event.end_time.is_some(),
                )
            })
            .collect();
        assert_eq!(
            read,
            vec![
                (
                    operation_type::CREATE_CHANGESET,
                    row.settled,
                    "STACK_EVENT",
                    true
                ),
                (
                    operation_type::CREATE_CHANGESET,
                    operation_status::IN_PROGRESS,
                    "STACK_EVENT",
                    false
                ),
            ],
            "case {case:?}: expected the creation's settled record and then the one it ran \
             under, got {reported:?}"
        );
        for event in &progress {
            assert!(
                event.logical_id.is_empty() && event.resource_type.is_empty(),
                "case {case:?}: a record of the operation's own progress names no resource, \
                 got {event:?}"
            );
        }
        // Both records are the SAME operation's, and the change set names no other.
        let operations: Vec<&str> = reported
            .iter()
            .map(|event| event.operation_id.as_str())
            .collect();
        assert!(
            operations
                .iter()
                .all(|operation_id| Some(operation_id) == operations.first()),
            "case {case:?}: the change set's records all belong to its creation, got \
             {reported:?}"
        );
        assert!(
            !progress[0].event_id.is_empty() && progress[0].event_id != progress[1].event_id,
            "case {case:?}: each record of the operation names itself, got {progress:?}"
        );

        // ...and the resource-transition stream carries none of them: the only event a
        // CREATE change set adds to it is the stack it brought into existence going into
        // review.
        let after = stack_events(case, &router, row.stack).await;
        match row.creates_the_stack {
            true => assert_eq!(
                after
                    .iter()
                    .map(|(_, resource_status)| resource_status.as_str())
                    .collect::<Vec<&str>>(),
                vec![status::REVIEW_IN_PROGRESS],
                "case {case:?}: the stack a CREATE change set made reports going into \
                 review, got {after:?}"
            ),
            false => assert_eq!(
                after, before,
                "case {case:?}: creating a change set records no transition of the stack, \
                 got {after:?} against {before:?}"
            ),
        }
        assert!(
            after
                .iter()
                .all(|(_, resource_status)| !resource_status.is_empty()),
            "case {case:?}: every event of the resource-transition stream reports a status, \
             got {after:?}"
        );
        // The records of the operation's progress are not part of that stream at all.
        let transitions: Vec<&String> = after.iter().map(|(event_id, _)| event_id).collect();
        for event in &progress {
            assert!(
                !transitions.contains(&&event.event_id),
                "case {case:?}: a record of the operation's own progress is no stack event, \
                 got {event:?} among {transitions:?}"
            );
        }
    }
}

/// The change set's creation is ALSO one of the stack's operations: a read scoped to the
/// stack reports it beside the operations that deployed the stack, and a read scoped to the
/// creation's own `OperationId` reports exactly its records.
#[tokio::test]
async fn the_creation_is_one_of_the_stacks_operations() {
    const CASE: &str = "a create, then a change set on the stack it made";
    let router = router();
    let stack = "cs-progress-among-operations";
    let (status_code, body) = create_stack(&router, stack, &one_topic("cs-progress-topic"), &[]).await;
    assert_eq!(
        status_code, 200,
        "case {CASE:?}: CreateStack must answer 200, got {status_code} {body}"
    );
    wait_for_the_transition().await;
    let created_operation = xml_text(&body, "OperationId")
        .unwrap_or_else(|| panic!("case {CASE:?}: CreateStack answers an OperationId, got {body}"));

    let (status_code, body) = create_change_set(
        &router,
        stack,
        "cs-progress-among-operations-set",
        &[
            member("ChangeSetType", "UPDATE"),
            member("TemplateBody", &one_topic("cs-progress-topic-two")),
        ],
    )
    .await;
    assert_eq!(
        status_code, 200,
        "case {CASE:?}: CreateChangeSet must answer 200, got {status_code} {body}"
    );
    wait_for_the_transition().await;

    let (status_code, body) = call(&router, "DescribeEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        status_code, 200,
        "case {CASE:?}: DescribeEvents must answer 200, got {status_code} {body}"
    );
    let reported = reported_events(CASE, &body);
    let mut types: Vec<&str> = reported
        .iter()
        .map(|event| event.operation_type.as_str())
        .collect();
    types.dedup();
    assert_eq!(
        types,
        vec![
            operation_type::CREATE_CHANGESET,
            operation_type::CREATE_STACK
        ],
        "case {CASE:?}: expected the change-set creation as the newer operation and the \
         create as the older, got {reported:?}"
    );

    // The creation's own OperationId selects its two records and nothing else.
    let creation = reported
        .iter()
        .find(|event| event.operation_type == operation_type::CREATE_CHANGESET)
        .map(|event| event.operation_id.clone())
        .unwrap_or_else(|| panic!("case {CASE:?}: the change-set creation is reported"));
    assert_ne!(
        creation, created_operation,
        "case {CASE:?}: the creation of a change set is an operation of its own"
    );
    let (status_code, body) =
        call(&router, "DescribeEvents", &[member("OperationId", &creation)]).await;
    assert_eq!(
        status_code, 200,
        "case {CASE:?}: DescribeEvents must answer 200, got {status_code} {body}"
    );
    let of_creation = reported_events(CASE, &body);
    assert_eq!(
        of_creation
            .iter()
            .map(|event| event.operation_status.as_str())
            .collect::<Vec<&str>>(),
        vec![operation_status::SUCCEEDED, operation_status::IN_PROGRESS],
        "case {CASE:?}: expected the creation's own two records, got {of_creation:?}"
    );
}
