// SPDX-License-Identifier: CC0-1.0

//! What the EVENT STREAM of a rollback a client asked for with `RollbackStack` says.
//!
//! RULE, in two halves that one row drives together:
//!
//! 1. **A rollback records the removal of EVERY resource it takes off the stack as that
//!    resource's own `DELETE_IN_PROGRESS` and then `DELETE_COMPLETE` event, under the
//!    template's own `LogicalResourceId` and with no `ResourceStatusReason`** — whether or not
//!    a service of this emulator holds a physical resource for the type. Whether there was
//!    anything to call about is not something a stack's event stream says: a client reading
//!    `DescribeStackEvents` to learn what a rollback undid has to see one pair per resource it
//!    undid.
//! 2. **The stack event that OPENS such a rollback carries the fixed
//!    `ResourceStatusReason` `"User Initiated Rollback"`** — the sentence CloudFormation words
//!    for a rollback a client asked for BY ITSELF, as against the `"User Initiated"` of a
//!    create, an update or a delete a client started. A consumer that tells a rollback from an
//!    ordinary operation by that text reads it off this event.
//!
//! Every row of the rollback carries the `ClientRequestToken` the `RollbackStack` call ran
//! under: "all events triggered by a given stack operation are assigned the same client
//! request token, which you can use to track operations"
//! (`StackEvent$ClientRequestToken`), and `StackEvent$ResourceStatusReason` is the
//! "success/failure message associated with the resource" — a removal that went through has
//! none.
//!
//! Each row drives the whole sequence over CloudFormation's own awsQuery wire: a create, an
//! update that adds resources and is failed by a wait condition nothing signals while
//! `DisableRollback` keeps the failed state, and then the `RollbackStack` that clears it up.
//!
//! The rows differ along what the rule generalises over: HOW MANY resources the failed update
//! added for the rollback to remove (one, two, three), whether their types are ones this
//! emulator provisions in an owning service (`AWS::SSM::Parameter`) or ones it provisions
//! nowhere (`AWS::CloudFormation::WaitCondition`, `AWS::CloudFormation::WaitConditionHandle`),
//! and whether the `RollbackStack` call named a `ClientRequestToken` of its own or left it to
//! the service.
//!
//! Every wait is a poll for the CONDITION — the status the clock owes — under a generous
//! deadline; nothing sleeps for a span and nothing asserts on elapsed time.

use serde_json::{json, Map, Value};
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, settled_stack_status, xml_blocks, xml_text, REGION,
};

/// The sentence this suite holds the service to, spelled out HERE rather than imported from
/// the crate, because the sentence IS the requirement: a reworded message must fail this suite
/// rather than travel into it from the implementation.
const USER_INITIATED_ROLLBACK: &str = "User Initiated Rollback";

/// The logical id of the resource in force before the failed update — the handle the added
/// wait condition is signalled through, which the rollback leaves exactly as it found it.
const KEPT: &str = "Kept";

/// The logical id of the wait condition every row's update adds: nothing signals it, so it
/// runs out and fails the update.
const GATE: &str = "Gate";

/// One event row of the stack, as a client reads it off `DescribeStackEvents`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Event {
    logical_id: String,
    resource_status: String,
    reason: Option<String>,
    client_request_token: Option<String>,
}

/// One row of the table: the resources the failed update ADDS, in declaration order, and
/// whether the rollback names a token of its own.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// `(logical id, declaration)` for every resource only the failed update declares — the
    /// set the rollback has to remove, and report the removal of.
    added: Vec<(&'static str, Value)>,
    /// The `ClientRequestToken` the `RollbackStack` call presents, or `None` to leave it to
    /// the service.
    token: Option<&'static str>,
}

/// An `AWS::SSM::Parameter` declaration — a type this emulator DOES provision, so the record
/// the rollback removes stands for a resource Parameter Store really holds.
fn parameter(name: &str, value: &str) -> Value {
    json!({
        "Type": "AWS::SSM::Parameter",
        "Properties": {"Name": name, "Type": "String", "Value": value},
    })
}

/// The wait condition every row's update adds, signalled through `handle` and depending on
/// `needs` so the walk creates those resources BEFORE it reaches the wait.
///
/// `Timeout` is the shortest span the attribute admits, so the row's update fails on the clock
/// with no call of the client's; `Count` is the one signal nothing sends.
fn gate(handle: &str, needs: &[&str]) -> Value {
    let mut declaration = json!({
        "Type": "AWS::CloudFormation::WaitCondition",
        "Properties": {"Handle": {"Ref": handle}, "Timeout": "1", "Count": "1"},
    });
    if !needs.is_empty() {
        declaration["DependsOn"] = json!(needs);
    }
    declaration
}

/// The template in force before the update: one handle, of a type this emulator provisions
/// nowhere, which every row's wait condition is signalled through.
fn created() -> String {
    json!({
        "Resources": {KEPT: {"Type": "AWS::CloudFormation::WaitConditionHandle"}},
    })
    .to_string()
}

/// The template the row's update submits: what is in force, plus the row's added resources.
fn updated(added: &[(&'static str, Value)]) -> String {
    let mut resources = Map::new();
    resources.insert(
        KEPT.to_string(),
        json!({"Type": "AWS::CloudFormation::WaitConditionHandle"}),
    );
    for (logical_id, declaration) in added {
        resources.insert((*logical_id).to_string(), declaration.clone());
    }
    json!({"Resources": Value::Object(resources)}).to_string()
}

/// The class the rule covers: any rollback a client asks for on a failed update that added
/// resources, whatever their number and whichever services own their types.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one added resource, of a type this emulator provisions nowhere",
            stack: "rbd-one",
            added: vec![(GATE, gate(KEPT, &[]))],
            token: Some("rbd-one-rollback"),
        },
        Row {
            case: "two added resources, both of types this emulator provisions nowhere",
            stack: "rbd-two",
            added: vec![
                ("Handle", json!({"Type": "AWS::CloudFormation::WaitConditionHandle"})),
                (GATE, gate("Handle", &["Handle"])),
            ],
            token: Some("rbd-two-rollback"),
        },
        Row {
            case: "three added resources, one of them owned by Systems Manager, under a token \
                   the service assigns",
            stack: "rbd-three",
            added: vec![
                ("Added", parameter("/rbd-three/added", "by-the-failed-update")),
                ("Handle", json!({"Type": "AWS::CloudFormation::WaitConditionHandle"})),
                (GATE, gate("Handle", &["Added", "Handle"])),
            ],
            token: None,
        },
    ]
}

/// Every event the stack recorded, OLDEST FIRST: `DescribeStackEvents` "returns all stack
/// related events for a specified stack in reverse chronological order", so the whole page is
/// read and then un-reversed.
async fn events(case: &str, router: &MultiServiceRouter, stack: &str) -> Vec<Event> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents({stack}) must answer 200, got {code} {body}"
    );
    let mut oldest_first: Vec<Event> = xml_blocks(&body, "member")
        .iter()
        .filter_map(|event| {
            Some(Event {
                logical_id: xml_text(event, "LogicalResourceId")?,
                resource_status: xml_text(event, "ResourceStatus")?,
                reason: xml_text(event, "ResourceStatusReason"),
                client_request_token: xml_text(event, "ClientRequestToken"),
            })
        })
        .collect();
    oldest_first.reverse();
    oldest_first
}

/// Drive one row up to the stack resting in `UPDATE_FAILED` with what the update provisioned
/// preserved, and answer how many events were recorded by then.
async fn parked_in_update_failed(router: &MultiServiceRouter, row: &Row) -> usize {
    let (code, body) = create_stack(router, row.stack, &created(), &[]).await;
    assert_eq!(
        code, 200,
        "case {:?}: CreateStack must answer 200, got {code} {body}",
        row.case
    );
    let settled = settled_stack_status(row.case, router, REGION, row.stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {:?}: expected the create to complete before the update, got {settled:?}",
        row.case
    );

    let (code, body) = call(
        router,
        "UpdateStack",
        &[
            member("StackName", row.stack),
            member("TemplateBody", &updated(&row.added)),
            // "Preserve the state of previously provisioned resources when an operation
            // fails": this is the state `RollbackStack` is called on.
            member("DisableRollback", "true"),
            member("ClientRequestToken", &format!("{}-update", row.stack)),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {:?}: UpdateStack must answer 200, got {code} {body}",
        row.case
    );
    let settled = settled_stack_status(row.case, router, REGION, row.stack).await;
    assert_eq!(
        settled,
        status::UPDATE_FAILED,
        "case {:?}: expected the unsignalled wait condition to fail the update, got \
         {settled:?}",
        row.case
    );
    events(row.case, router, row.stack).await.len()
}

#[tokio::test]
async fn a_requested_rollback_reports_one_delete_pair_per_resource_it_removes() {
    for row in rows() {
        let router = crate::harness::router();
        let already = parked_in_update_failed(&router, &row).await;

        let mut members = vec![member("StackName", row.stack)];
        if let Some(token) = row.token {
            members.push(member("ClientRequestToken", token));
        }
        let (code, body) = call(&router, "RollbackStack", &members).await;
        assert_eq!(
            code, 200,
            "case {:?}: RollbackStack must answer 200, got {code} {body}",
            row.case
        );
        let settled = settled_stack_status(row.case, &router, REGION, row.stack).await;
        assert_eq!(
            settled,
            status::UPDATE_ROLLBACK_COMPLETE,
            "case {:?}: expected the rollback to settle the stack, got {settled:?}",
            row.case
        );

        // The rows the rollback added: the ones recorded after the failed update's own.
        let recorded = events(row.case, &router, row.stack).await;
        let rolled: Vec<Event> = recorded.into_iter().skip(already).collect();

        // ONE token for the whole operation, which is the caller's where the call named one.
        let token = rolled
            .first()
            .and_then(|event| event.client_request_token.clone());
        assert!(
            token.is_some(),
            "case {:?}: expected the rollback's events to carry a client request token, got \
             {rolled:?}",
            row.case
        );
        if let Some(asked_for) = row.token {
            assert_eq!(
                token.as_deref(),
                Some(asked_for),
                "case {:?}: expected the rollback's events to carry the token the call \
                 presented, got {token:?}",
                row.case
            );
        }
        for event in &rolled {
            assert_eq!(
                event.client_request_token, token,
                "case {:?}: expected every row of one operation to carry one token, got \
                 {event:?}",
                row.case
            );
        }

        // HALF 2: the opening row is the stack's own, under the rollback's status, worded as
        // a rollback a client asked for.
        let opening = rolled.first().cloned().unwrap_or_else(|| {
            panic!("case {:?}: the rollback recorded no events at all", row.case)
        });
        assert_eq!(
            (
                opening.logical_id.as_str(),
                opening.resource_status.as_str(),
                opening.reason.as_deref(),
            ),
            (
                row.stack,
                status::UPDATE_ROLLBACK_IN_PROGRESS,
                Some(USER_INITIATED_ROLLBACK),
            ),
            "case {:?}: expected the rollback to open with the stack's own \
             {USER_INITIATED_ROLLBACK:?} event, got {opening:?}",
            row.case
        );

        // The documented cleanup phase comes next, and the stack's terminal row last, neither
        // carrying a reason of its own.
        let stack_rows: Vec<&Event> = rolled
            .iter()
            .filter(|event| event.logical_id == row.stack)
            .collect();
        let stack_sequence: Vec<(&str, Option<&str>)> = stack_rows
            .iter()
            .map(|event| (event.resource_status.as_str(), event.reason.as_deref()))
            .collect();
        assert_eq!(
            stack_sequence,
            vec![
                (status::UPDATE_ROLLBACK_IN_PROGRESS, Some(USER_INITIATED_ROLLBACK)),
                (status::UPDATE_ROLLBACK_COMPLETE_CLEANUP_IN_PROGRESS, None),
                (status::UPDATE_ROLLBACK_COMPLETE, None),
            ],
            "case {:?}: expected the stack's own rows of the rollback, got {stack_rows:?}",
            row.case
        );
        assert_eq!(
            rolled.last().map(|event| event.resource_status.as_str()),
            Some(status::UPDATE_ROLLBACK_COMPLETE),
            "case {:?}: expected the stack's terminal row to close the rollback, got \
             {rolled:?}",
            row.case
        );

        // HALF 1: one DELETE_IN_PROGRESS/DELETE_COMPLETE pair per resource the rollback
        // removed, under the template's own logical id and carrying no reason.
        for (logical_id, _) in &row.added {
            let reported: Vec<(&str, Option<&str>)> = rolled
                .iter()
                .filter(|event| event.logical_id == *logical_id)
                .map(|event| (event.resource_status.as_str(), event.reason.as_deref()))
                .collect();
            assert_eq!(
                reported,
                vec![
                    (resource_status::DELETE_IN_PROGRESS, None),
                    (resource_status::DELETE_COMPLETE, None),
                ],
                "case {:?}: expected the rollback to report the removal of {logical_id} as the \
                 delete pair, got {reported:?} out of {rolled:?}",
                row.case
            );
        }
        // ...and nothing else: the resource the rollback left exactly as it found it
        // transitions through nothing, so the whole stream is the three stack rows and one
        // pair per removal.
        assert_eq!(
            rolled.len(),
            3 + 2 * row.added.len(),
            "case {:?}: expected {} rows of the rollback, got {rolled:?}",
            row.case,
            3 + 2 * row.added.len()
        );
        assert!(
            !rolled.iter().any(|event| event.logical_id == KEPT),
            "case {:?}: the resource the rollback left alone must report nothing, got \
             {rolled:?}",
            row.case
        );
    }
}
