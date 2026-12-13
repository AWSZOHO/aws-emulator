// SPDX-License-Identifier: CC0-1.0

//! What a stack reports for a REMOVAL it accepted and that then did not happen.
//!
//! RULE under test: **a removal CloudFormation accepted and held a wait for — the `Delete` a
//! custom resource's provider was sent, the delete an owning service takes its own time over —
//! is reported on the resource ITSELF when it does not happen: a `DELETE_FAILED` event of that
//! resource's own carrying the reason the removal ended with, which is the status that
//! resource's record then keeps.** It holds however the removal ended (the one asked answered
//! that it could not carry it out, or nothing ever answered and the wait ran out) and whichever
//! operation owed it (the rollback of a failed create, and the stack's own deletion), because
//! the rule is about a removal that did not happen rather than about who was asked or why.
//!
//! Why it matters: a stack left in a failed rollback or a failed deletion is cleaned up from its
//! EVENT STREAM — `DescribeStackEvents` is the only per-resource account of what happened — so a
//! client polling it cannot see which resource is still there, and the stream disagrees with the
//! resource's own status, if the failure is recorded on the record alone.
//!
//! Every observation is one a client makes, over CloudFormation's own awsQuery wire: the stack
//! operations, the provider's answer as the plain unsigned `PUT` to the published `ResponseURL` a
//! provider really makes, and the events and resource views read back through
//! `DescribeStackEvents` and `DescribeStackResources`.
//!
//! The rows differ along what the rule generalises over: HOW the removal ended (the provider
//! answered `FAILED` with a reason of its own, and nothing answered at all until the wait ran
//! out, which carries CloudFormation's own sentence for it), WHICH operation owed the removal
//! (the rollback of a create the provider failed, and the stack's own `DeleteStack`), and how the
//! custom resource's type is spelled (the author's own `Custom::<Name>` namespace and the generic
//! `AWS::CloudFormation::CustomResource`).

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use service_com_amazonaws_cloudformation_cloudformation::state::provisioning::custom_resource;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};
use smithy_server_runtime::MultiServiceRouter;

use crate::custom_resource_providers::{
    awaited_request_of_type, emulator, put_response, template, POLL_ATTEMPTS, POLL_INTERVAL,
};
use crate::harness::{call, create_stack, member, xml_blocks, xml_text};
use crate::uncreated_custom_resource_rollback::{aged_provider_waits, past_the_window};

/// The logical id the shared template declares its custom resource under.
const THING: &str = "Thing";

/// The suffix every status a stack operation in flight carries ends in.
const IN_PROGRESS: &str = "_IN_PROGRESS";

/// The request types a provider is sent, as the request document spells them.
const CREATE_REQUEST: &str = "Create";
const DELETE_REQUEST: &str = "Delete";

/// The `PhysicalResourceId` the provider of a row whose create SUCCEEDS mints.
const MINTED: &str = "thing-instance-1";

/// The reason a provider of one of these rows states for a request it could not carry out — the
/// provider's own words, which the resource's event then carries.
const PROVIDER_REFUSED_THE_CREATE: &str = "the provisioner could not reach its backend";
const PROVIDER_REFUSED_THE_DELETE: &str = "the provisioner could not release what it holds";

/// What the provider of one row does with a request of one type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// It answers `SUCCESS`, minting [`MINTED`] for a `Create`.
    Succeeds,
    /// It answers `FAILED`, stating the reason carried here.
    Fails(&'static str),
    /// It answers nothing at all, so the wait for it runs out — reached by moving the wait past
    /// its own window rather than by sleeping it out.
    Silent,
}

/// One row: how the provider answers each half of the lifecycle, which operation therefore owes
/// the removal, and what the stack and the resource must then report.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The custom resource's `Type`: the author's own namespace or the generic spelling.
    resource_type: &'static str,
    /// What the provider does with the `Create`: a `FAILED` answer is what makes the ROLLBACK
    /// owe the removal, and a `SUCCESS` leaves the stack up for its own `DeleteStack` to.
    create: Answer,
    /// What it does with the `Delete` the removal sends it.
    delete: Answer,
    /// Whether the row asks for the stack's own deletion after the create.
    deletes_the_stack: bool,
    /// The status the stack settles in, which is the failed status of the operation that owed
    /// the removal.
    settles: &'static str,
    /// Whether the stack still REPORTS the resource once the operation settled, which is what
    /// decides whether the resource's own record can be read back beside its event: a stack
    /// whose deletion failed keeps the records it could not delete, while the rollback of a
    /// failed create leaves the stack with none of the records that create was bringing in.
    reports_the_resource: bool,
}

const ROWS: &[Row] = &[
    // The rollback of a create the provider failed: CloudFormation asks that provider to delete
    // the resource it could not create — it does not know what the failed create left behind —
    // and the provider cannot carry that out either.
    Row {
        case: "the rollback of a failed create, whose Delete the provider answers FAILED",
        stack: "failed-removal-rollback-answered",
        resource_type: "Custom::Provisioner",
        create: Answer::Fails(PROVIDER_REFUSED_THE_CREATE),
        delete: Answer::Fails(PROVIDER_REFUSED_THE_DELETE),
        deletes_the_stack: false,
        settles: status::ROLLBACK_FAILED,
        reports_the_resource: false,
    },
    // The same rollback, with nothing answering its `Delete` at all.
    Row {
        case: "the rollback of a failed create, whose Delete goes unanswered",
        stack: "failed-removal-rollback-unanswered",
        resource_type: "AWS::CloudFormation::CustomResource",
        create: Answer::Fails(PROVIDER_REFUSED_THE_CREATE),
        delete: Answer::Silent,
        deletes_the_stack: false,
        settles: status::ROLLBACK_FAILED,
        reports_the_resource: false,
    },
    // The stack's OWN deletion of a resource that really exists: the provider minted it and now
    // answers that it cannot release it.
    Row {
        case: "a stack deletion whose Delete the provider answers FAILED",
        stack: "failed-removal-deletion-answered",
        resource_type: "AWS::CloudFormation::CustomResource",
        create: Answer::Succeeds,
        delete: Answer::Fails(PROVIDER_REFUSED_THE_DELETE),
        deletes_the_stack: true,
        settles: status::DELETE_FAILED,
        reports_the_resource: true,
    },
    // ...and the same deletion with nothing answering it.
    Row {
        case: "a stack deletion whose Delete goes unanswered",
        stack: "failed-removal-deletion-unanswered",
        resource_type: "Custom::Provisioner",
        create: Answer::Succeeds,
        delete: Answer::Silent,
        deletes_the_stack: true,
        settles: status::DELETE_FAILED,
        reports_the_resource: true,
    },
];

/// The reason the resource's failed removal must report for one row: the provider's own words
/// where it answered, and CloudFormation's own sentence for a request that went unanswered —
/// whose one variable part is the `RequestId` the answer was owed for, so it is read off the
/// request this emulator published.
fn expected_reason(row: &Row, delete_request_id: &str) -> String {
    match row.delete {
        Answer::Fails(reason) => reason.to_string(),
        Answer::Silent => custom_resource::unanswered_request_reason(delete_request_id),
        Answer::Succeeds => unreachable!("every row's Delete is one that does not happen"),
    }
}

/// Answer every provider request the stack is waiting for that no answer has landed on, as
/// `answer` says — and, for a provider that answers nothing, move the wait for it past its own
/// window so the operation reaches the instant that wait had run out.
///
/// `request_type` is which half of the lifecycle is being answered, so a row whose `Create`
/// succeeds and whose `Delete` does not is answered one way for each.
async fn answer_requests(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    stack: &str,
    request_type: &str,
    answer: Answer,
) {
    let Some((stack_id, request, _)) =
        awaited_request_of_type(engine, stack, THING, request_type)
    else {
        return;
    };
    match answer {
        Answer::Silent => {
            aged_provider_waits(engine, stack, past_the_window());
        }
        Answer::Succeeds => {
            let id = request
                .physical_resource_id
                .clone()
                .unwrap_or_else(|| MINTED.to_string());
            put_response(
                router,
                engine,
                &stack_id,
                THING,
                &request.request_id,
                &json!({"Status": "SUCCESS", "PhysicalResourceId": id}),
            )
            .await;
        }
        Answer::Fails(reason) => {
            let id = request
                .physical_resource_id
                .clone()
                .unwrap_or_else(|| MINTED.to_string());
            put_response(
                router,
                engine,
                &stack_id,
                THING,
                &request.request_id,
                &json!({"Status": "FAILED", "PhysicalResourceId": id, "Reason": reason}),
            )
            .await;
        }
    }
}

/// The `RequestId` of the `Delete` the operation is waiting for an answer to, or the empty string
/// while no such request is outstanding.
fn outstanding_delete_request(engine: &Arc<engine::InMemoryEngine>, stack: &str) -> String {
    awaited_request_of_type(engine, stack, THING, DELETE_REQUEST)
        .map(|(_, request, _)| request.request_id)
        .unwrap_or_default()
}

/// Poll the stack until it leaves every `*_IN_PROGRESS` status, answering each request the row's
/// provider answers and ageing the ones it does not, and answer the status it settled in beside
/// the `RequestId` of the `Delete` it was sent.
///
/// A read is what asks a wait about, so polling is what a client does. The request id is
/// collected on the way, because the barrier carrying it is gone once the operation concludes.
async fn settled(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    row: &Row,
    delete_request_id: &mut String,
) -> String {
    let mut last = String::new();
    for _ in 0..POLL_ATTEMPTS {
        let (http_status, body) =
            call(router, "DescribeStacks", &[member("StackName", row.stack)]).await;
        if http_status == 200 {
            last = xml_text(&body, "StackStatus").unwrap_or_default();
        }
        let outstanding = outstanding_delete_request(engine, row.stack);
        if !outstanding.is_empty() {
            *delete_request_id = outstanding;
        }
        // A deletion that went through stops reporting the stack by NAME at all, which is the
        // one terminal answer that is not a status.
        if http_status != 200 {
            return String::new();
        }
        if !last.is_empty() && !last.ends_with(IN_PROGRESS) {
            return last;
        }
        answer_requests(router, engine, row.stack, CREATE_REQUEST, row.create).await;
        answer_requests(router, engine, row.stack, DELETE_REQUEST, row.delete).await;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case {:?}: {:?} never left an in-progress status; last was {last:?}",
        row.case, row.stack
    );
}

/// Every event the stack recorded about `logical_id`, as the status and the reason each one
/// carries — the per-resource account a client cleaning up after a failed operation reads.
async fn resource_events(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> Vec<(String, String)> {
    let (http_status, body) = call(
        router,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: expected DescribeStackEvents to answer, got {http_status} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|entry| xml_text(entry, "LogicalResourceId").as_deref() == Some(logical_id))
        .map(|entry| {
            (
                xml_text(entry, "ResourceStatus").unwrap_or_default(),
                xml_text(entry, "ResourceStatusReason").unwrap_or_default(),
            )
        })
        .collect()
}

/// The status and reason `DescribeStackResources` reports for `logical_id`, or `None` where the
/// stack reports no such resource.
async fn resource_view(
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
) -> Option<(String, String)> {
    let (http_status, body) = call(
        router,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    if http_status != 200 {
        return None;
    }
    xml_blocks(&body, "member")
        .iter()
        .find(|entry| xml_text(entry, "LogicalResourceId").as_deref() == Some(logical_id))
        .map(|entry| {
            (
                xml_text(entry, "ResourceStatus").unwrap_or_default(),
                xml_text(entry, "ResourceStatusReason").unwrap_or_default(),
            )
        })
}

/// How long the resource's own failed-removal event is waited for, and how often it is looked for
/// again: the event is recorded at an instant the operation reaches, so what is waited for is the
/// event appearing. Generous on purpose — the wait ends as soon as it is readable.
const EVENT_DEADLINE: Duration = Duration::from_secs(60);
const EVENT_INTERVAL: Duration = Duration::from_millis(100);

/// Look again until the resource's events carry one in `wanted`, or the deadline passes.
async fn events_reporting(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    wanted: &str,
) -> Vec<(String, String)> {
    let deadline = tokio::time::Instant::now() + EVENT_DEADLINE;
    loop {
        let events = resource_events(router, case, stack, THING).await;
        if events.iter().any(|(reported, _)| reported == wanted) {
            return events;
        }
        if tokio::time::Instant::now() >= deadline {
            return events;
        }
        tokio::time::sleep(EVENT_INTERVAL).await;
    }
}

#[tokio::test]
async fn a_removal_that_did_not_happen_is_reported_on_the_resource_itself() {
    for row in ROWS {
        let case = row.case;
        let (router, engine) = emulator(case).await;
        let body = template(row.resource_type, "v1", &[]);
        let (http_status, created) = create_stack(&router, row.stack, &body, &[]).await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: expected CreateStack to be accepted, got {http_status} {created}"
        );

        let mut delete_request_id = String::new();
        let mut settled_status = settled(&router, &engine, row, &mut delete_request_id).await;
        if row.deletes_the_stack {
            assert_eq!(
                settled_status,
                status::CREATE_COMPLETE,
                "case {case:?}: expected the create its provider answered to complete, got \
                 {settled_status:?}"
            );
            let (deleted, deleted_body) =
                call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
            assert_eq!(
                deleted, 200,
                "case {case:?}: expected DeleteStack to be accepted, got {deleted} {deleted_body}"
            );
            settled_status = settled(&router, &engine, row, &mut delete_request_id).await;
        }
        assert_eq!(
            settled_status, row.settles,
            "case {case:?}: expected the operation that owed the removal to settle {}, got \
             {settled_status:?}",
            row.settles
        );
        assert!(
            !delete_request_id.is_empty(),
            "case {case:?}: expected the provider to have been sent a Delete about {THING}"
        );

        // The resource's OWN event reports the removal that did not happen, carrying the reason
        // it ended with: the provider's own words, or CloudFormation's sentence for a request
        // nothing answered.
        let reason = expected_reason(row, &delete_request_id);
        let events =
            events_reporting(&router, case, row.stack, resource_status::DELETE_FAILED).await;
        let reported = events
            .iter()
            .find(|(reported, _)| reported == resource_status::DELETE_FAILED);
        let Some((_, reported_reason)) = reported else {
            panic!(
                "case {case:?}: expected a {} event for {THING}, got {events:?}",
                resource_status::DELETE_FAILED
            );
        };
        assert!(
            reported_reason.contains(&reason),
            "case {case:?}: expected the failed removal to report {reason:?}, got \
             {reported_reason:?} among {events:?}"
        );

        // ...and the resource's own record agrees with it, where the stack still reports the
        // resource: one reading of what became of the removal, whichever surface a client asks.
        if row.reports_the_resource {
            let view = resource_view(&router, row.stack, THING).await;
            assert_eq!(
                view.as_ref().map(|(reported, _)| reported.as_str()),
                Some(resource_status::DELETE_FAILED),
                "case {case:?}: expected the resource view to report {}, got {view:?}",
                resource_status::DELETE_FAILED
            );
            let Some((_, view_reason)) = view.as_ref() else {
                unreachable!("the view is reported above");
            };
            assert!(
                view_reason.contains(&reason),
                "case {case:?}: expected the resource view to carry {reason:?}, got \
                 {view_reason:?}"
            );
        }
    }
}

/// The complement, which is what says the rule is about a removal that did NOT happen rather than
/// about every removal a provider was sent: a `Delete` the provider ANSWERS takes the resource
/// away, and nothing about it is reported as failed.
#[tokio::test]
async fn a_removal_the_provider_carried_out_reports_no_failure() {
    let case = "a stack deletion whose Delete the provider answers SUCCESS";
    let stack = "failed-removal-answered-deletion";
    let row = Row {
        case,
        stack,
        resource_type: "Custom::Provisioner",
        create: Answer::Succeeds,
        delete: Answer::Succeeds,
        deletes_the_stack: true,
        settles: status::DELETE_COMPLETE,
        reports_the_resource: false,
    };
    let (router, engine) = emulator(case).await;
    let body = template(row.resource_type, "v1", &[]);
    let (http_status, created) = create_stack(&router, stack, &body, &[]).await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: expected CreateStack to be accepted, got {http_status} {created}"
    );
    // The stack's own ID, which is the one spelling a stack answers to once it is gone ("Deleted
    // stacks: You must specify the unique stack ID"), and so what this row reads its events by.
    let stack_id = xml_text(&created, "StackId")
        .unwrap_or_else(|| panic!("case {case:?}: expected CreateStack to answer a StackId"));
    let mut delete_request_id = String::new();
    let settled_status = settled(&router, &engine, &row, &mut delete_request_id).await;
    assert_eq!(
        settled_status,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {settled_status:?}"
    );
    let (deleted, deleted_body) =
        call(&router, "DeleteStack", &[member("StackName", stack)]).await;
    assert_eq!(
        deleted, 200,
        "case {case:?}: expected DeleteStack to be accepted, got {deleted} {deleted_body}"
    );
    let settled_status = settled(&router, &engine, &row, &mut delete_request_id).await;
    assert!(
        settled_status.is_empty() || settled_status == status::DELETE_COMPLETE,
        "case {case:?}: expected the deletion the provider answered to complete, got \
         {settled_status:?}"
    );
    assert!(
        !delete_request_id.is_empty(),
        "case {case:?}: expected the provider to have been sent a Delete about {THING}"
    );
    let events = resource_events(&router, case, &stack_id, THING).await;
    assert!(
        !events
            .iter()
            .any(|(reported, _)| reported == resource_status::DELETE_FAILED),
        "case {case:?}: a removal that happened reports no failure, got {events:?}"
    );
    assert!(
        events
            .iter()
            .any(|(reported, _)| reported == resource_status::DELETE_COMPLETE),
        "case {case:?}: expected the removal the provider carried out to report {}, got \
         {events:?}",
        resource_status::DELETE_COMPLETE
    );
}
