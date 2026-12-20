// SPDX-License-Identifier: CC0-1.0

//! What a stack refactor's EXECUTION leaves behind, end to end over the awsQuery wire: the
//! resource-level status a moved resource reports afterwards, and the refusal a refactor that
//! has nothing left to execute answers.
//!
//! **Rule 1: a refactor neither creates, changes, deletes nor imports the resource it moves —
//! the physical instance is untouched and only the logical id it is known by and the stack
//! that records it change — so the resource reports the status the last action AGAINST THE
//! RESOURCE left it in ("current status of the resource"), whatever stack now holds it.** A
//! resource its stack created still reports `CREATE_COMPLETE` and one an update last changed
//! still reports `UPDATE_COMPLETE`; the `IMPORT_*` statuses stay what they are for, a resource
//! an import brought under a stack's management.
//!
//! **Rule 2: `ExecuteStackRefactor` carries no modelled error, so a refactor whose execution
//! status is not the one an execution starts from is refused with the awsQuery common
//! `ValidationError` at HTTP 400, worded `Cannot execute stack refactor [<StackRefactorId>] as
//! its execution status is [<ExecutionStatus>]` — the id taken from the request and the status
//! from the record the request addresses.** A client re-driving a refactor tells "already
//! applied, nothing to do" from the operation's other refusals by that text.
//!
//! The rows span the class each rule generalises over rather than one recorded case: a move
//! between two stacks that swap a resource each, a move of a resource an update last changed, a
//! rename inside one stack — and a refusal for each execution status a refactor can be refused
//! in.

use std::time::Instant;

use service_com_amazonaws_cloudformation_cloudformation::state::resource_status;
use service_com_amazonaws_cloudformation_cloudformation::state::stack_refactors as refactors;
use smithy_server_runtime::MultiServiceRouter;

use crate::generated_templates::{deploy, error_code};
use crate::harness::{SETTLE_DEADLINE, SETTLE_POLL_INTERVAL};
use crate::stack_lifecycle::{call, member, router, settled_stack, xml_text};
use crate::stack_refactors::{
    create_stack_refactor, reportable, Definition, Mapping, NO_RESOURCES, ONE_TOPIC,
};

/// Two resources, one of which a refactor moves out: the stack keeps the other, so the move is
/// a move rather than a stack handing over everything it has.
const TOPIC_A_AND_KEEP: &str = r#"{"Resources":{
    "TopicA":{"Type":"AWS::SNS::Topic"},
    "Keep1":{"Type":"AWS::CloudFormation::WaitConditionHandle"}
}}"#;

/// The same for the other stack of the swap.
const TOPIC_C_AND_KEEP: &str = r#"{"Resources":{
    "TopicC":{"Type":"AWS::SNS::Topic"},
    "Keep2":{"Type":"AWS::CloudFormation::WaitConditionHandle"}
}}"#;

/// What the first stack of the swap ends up with: its own resource, plus the one the other
/// stack hands it.
const KEEP1_AND_TOPIC_C: &str = r#"{"Resources":{
    "Keep1":{"Type":"AWS::CloudFormation::WaitConditionHandle"},
    "TopicC":{"Type":"AWS::SNS::Topic"}
}}"#;

/// ...and what the second ends up with.
const KEEP2_AND_TOPIC_A: &str = r#"{"Resources":{
    "Keep2":{"Type":"AWS::CloudFormation::WaitConditionHandle"},
    "TopicA":{"Type":"AWS::SNS::Topic"}
}}"#;

/// A named topic, and the same topic under another name: the update between them is an action
/// against the RESOURCE, so it is what the resource's status reports before the refactor.
const NAMED_TOPIC_BEFORE: &str =
    r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic","Properties":{"TopicName":"refactor-status-before"}}}}"#;
const NAMED_TOPIC_AFTER: &str =
    r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic","Properties":{"TopicName":"refactor-status-after"}}}}"#;

/// The one resource [`ONE_TOPIC`] declares under another logical id: a rename is a move whose
/// two ends are the same stack.
const RENAMED_TOPIC: &str = r#"{"Resources":{"Renamed":{"Type":"AWS::SNS::Topic"}}}"#;

/// `ExecuteStackRefactor` for one refactor, by the id its create answered.
async fn execute_stack_refactor(
    router: &MultiServiceRouter,
    stack_refactor_id: &str,
) -> (u16, String) {
    call(
        router,
        "ExecuteStackRefactor",
        &[member("StackRefactorId", stack_refactor_id)],
    )
    .await
}

/// `DescribeStackRefactor` for one refactor, by the id its create answered.
async fn describe_stack_refactor(
    router: &MultiServiceRouter,
    stack_refactor_id: &str,
) -> (u16, String) {
    call(
        router,
        "DescribeStackRefactor",
        &[member("StackRefactorId", stack_refactor_id)],
    )
    .await
}

/// Poll `DescribeStackRefactor` until the refactor reports a `Status` its creation CONCLUDED
/// in, and answer that status.
///
/// The conclusion is due at an instant this service records, so what a caller waits for is the
/// status appearing — never a span of time ([`SETTLE_DEADLINE`]).
async fn settled_refactor_status(
    router: &MultiServiceRouter,
    case: &str,
    stack_refactor_id: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, body) = describe_stack_refactor(router, stack_refactor_id).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStackRefactor must answer 200, got {code} {body}"
        );
        let reported = xml_text(&body, "Status").unwrap_or_default();
        if !reported.is_empty() && reported != refactors::status::CREATE_IN_PROGRESS {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the refactor's creation to conclude, it still reports \
             {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// Poll `DescribeStackRefactor` until the refactor reports an `ExecutionStatus` its execution
/// CONCLUDED in, and answer that status.
async fn settled_execution_status(
    router: &MultiServiceRouter,
    case: &str,
    stack_refactor_id: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, body) = describe_stack_refactor(router, stack_refactor_id).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStackRefactor must answer 200, got {code} {body}"
        );
        let reported = xml_text(&body, "ExecutionStatus").unwrap_or_default();
        if !reported.is_empty() && reported != refactors::execution_status::EXECUTE_IN_PROGRESS {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the execution to conclude, it still reports {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// What `DescribeStackResource` reports for one resource of one stack: the physical instance
/// and the resource-level status, as `StackResourceDetail` carries them.
///
/// A reader of its OWN two members: the suite's rule is about the instance travelling with its
/// status, so both are read from the one response rather than from two reads.
async fn resource_instance_and_status(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> (String, String) {
    let (code, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResource({stack}, {logical_id}) answered {code} with {body}"
    );
    (
        xml_text(&body, "PhysicalResourceId").unwrap_or_default(),
        xml_text(&body, "ResourceStatus").unwrap_or_default(),
    )
}

/// One resource a row's refactor moves: where it is now, where it ends up, and the status it
/// has to report once it has arrived — the status the last action against it left it in.
type MovedResource = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

/// One row of the moved-status table.
struct MoveCase {
    case: &'static str,
    /// The stacks deployed before the refactor, one `(name, template)` each.
    stacks: &'static [(&'static str, &'static str)],
    /// An update applied before the refactor, where the row drives a resource past its create.
    update: Option<(&'static str, &'static str)>,
    definitions: Vec<Definition>,
    mappings: Vec<Mapping>,
    moved: &'static [MovedResource],
}

/// The rows of the moved-status table: the shapes a move comes in, and the statuses a moved
/// resource can arrive carrying.
fn move_cases() -> Vec<MoveCase> {
    vec![
        MoveCase {
            // Two stacks that hand each other a resource: each destination ends up holding one
            // resource it created and one another stack created.
            case: "two stacks swap a resource each",
            stacks: &[
                ("refactor-swap-one", TOPIC_A_AND_KEEP),
                ("refactor-swap-two", TOPIC_C_AND_KEEP),
            ],
            update: None,
            definitions: vec![
                Definition::inline("refactor-swap-one", KEEP1_AND_TOPIC_C),
                Definition::inline("refactor-swap-two", KEEP2_AND_TOPIC_A),
            ],
            mappings: vec![
                Mapping {
                    source: ("refactor-swap-one", "TopicA"),
                    destination: ("refactor-swap-two", "TopicA"),
                },
                Mapping {
                    source: ("refactor-swap-two", "TopicC"),
                    destination: ("refactor-swap-one", "TopicC"),
                },
            ],
            moved: &[
                (
                    "refactor-swap-one",
                    "TopicA",
                    "refactor-swap-two",
                    "TopicA",
                    resource_status::CREATE_COMPLETE,
                ),
                (
                    "refactor-swap-two",
                    "TopicC",
                    "refactor-swap-one",
                    "TopicC",
                    resource_status::CREATE_COMPLETE,
                ),
            ],
        },
        MoveCase {
            // The status is what the last action against the RESOURCE left it in, and for this
            // one that action was an update rather than its create.
            case: "a resource an update last changed, moved to another stack",
            stacks: &[
                ("refactor-updated-source", NAMED_TOPIC_BEFORE),
                ("refactor-updated-target", NO_RESOURCES),
            ],
            update: Some(("refactor-updated-source", NAMED_TOPIC_AFTER)),
            definitions: vec![
                Definition::inline("refactor-updated-source", NO_RESOURCES),
                Definition::inline("refactor-updated-target", NAMED_TOPIC_AFTER),
            ],
            mappings: vec![Mapping {
                source: ("refactor-updated-source", "Topic"),
                destination: ("refactor-updated-target", "Topic"),
            }],
            moved: &[(
                "refactor-updated-source",
                "Topic",
                "refactor-updated-target",
                "Topic",
                resource_status::UPDATE_COMPLETE,
            )],
        },
        MoveCase {
            // A move whose two ends are the same stack: the resource keeps its stack and is
            // known by another logical id, which is what renaming a resource is.
            case: "a resource renamed inside one stack",
            stacks: &[("refactor-rename-status", ONE_TOPIC)],
            update: None,
            definitions: vec![Definition::inline("refactor-rename-status", RENAMED_TOPIC)],
            mappings: vec![Mapping {
                source: ("refactor-rename-status", "Topic"),
                destination: ("refactor-rename-status", "Renamed"),
            }],
            moved: &[(
                "refactor-rename-status",
                "Topic",
                "refactor-rename-status",
                "Renamed",
                resource_status::CREATE_COMPLETE,
            )],
        },
    ]
}

/// A moved resource reports the status the last action AGAINST IT left it in, as the same
/// physical instance it already was: a refactor is no action against the resource, so it is
/// never reported as one an import brought under a stack's management.
#[tokio::test]
async fn a_moved_resource_keeps_the_status_its_last_action_left_it_in() {
    for row in move_cases() {
        let case = row.case;
        let router = router();

        for (name, template) in row.stacks {
            deploy(&router, name, template).await;
        }
        if let Some((stack, template)) = row.update {
            let (code, body) = call(
                &router,
                "UpdateStack",
                &[
                    member("StackName", stack),
                    member("TemplateBody", template),
                ],
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected the update of {stack} to be accepted, got {code} {body}"
            );
            settled_stack(&router, case, stack).await;
        }

        // What each resource a move is to carry reported BEFORE the refactor: the instance and
        // the status it arrives with are the ones its own stack reported then.
        let mut before: Vec<(String, String)> = Vec::new();
        for (source, source_id, _, _, expected) in row.moved {
            let (physical_id, status) =
                resource_instance_and_status(&router, case, source, source_id).await;
            assert_eq!(
                status, *expected,
                "case {case:?}: expected {source}.{source_id} to report {expected} before the \
                 refactor, got {status:?}"
            );
            before.push((physical_id, status));
        }

        let (code, body) = create_stack_refactor(
            &router,
            Some(case),
            Some(false),
            &row.definitions,
            &row.mappings,
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateStackRefactor to succeed, got {code} {body}"
        );
        let stack_refactor_id = xml_text(&body, "StackRefactorId")
            .unwrap_or_else(|| panic!("case {case:?}: expected a StackRefactorId, got {body}"));
        let created = settled_refactor_status(&router, case, &stack_refactor_id).await;
        assert_eq!(
            created,
            refactors::status::CREATE_COMPLETE,
            "case {case:?}: expected the refactor's creation to conclude with a plan, got \
             {created:?}"
        );

        let (code, body) = execute_stack_refactor(&router, &stack_refactor_id).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected ExecuteStackRefactor to be accepted, got {code} {body}"
        );
        let executed = settled_execution_status(&router, case, &stack_refactor_id).await;
        assert_eq!(
            executed,
            refactors::execution_status::EXECUTE_COMPLETE,
            "case {case:?}: expected the execution to be carried out, got {executed:?}"
        );
        for (name, _) in row.stacks {
            settled_stack(&router, case, name).await;
        }

        for ((source, source_id, destination, destination_id, expected), (was, was_status)) in
            row.moved.iter().zip(before)
        {
            let (physical_id, status) =
                resource_instance_and_status(&router, case, destination, destination_id).await;
            assert_eq!(
                physical_id, was,
                "case {case:?}: expected {destination}.{destination_id} to be the instance \
                 {source}.{source_id} already was ({was:?}), got {physical_id:?}"
            );
            assert_eq!(
                status, was_status,
                "case {case:?}: expected {destination}.{destination_id} to keep the status it \
                 already reported ({was_status:?}), got {status:?}"
            );
            assert_eq!(
                status, *expected,
                "case {case:?}: expected {destination}.{destination_id} to report {expected}, \
                 got {status:?}"
            );
            assert!(
                !status.starts_with("IMPORT_"),
                "case {case:?}: a refactor adopts nothing, so {destination}.{destination_id} \
                 must not report an import status, got {status:?}"
            );
        }
    }
}

/// The refusal `ExecuteStackRefactor` answers for a refactor with no plan to execute, as AWS
/// words it: the operation declares no error shape, so the awsQuery common `ValidationError`
/// carries the sentence.
fn cannot_execute(stack_refactor_id: &str, execution_status: &str) -> String {
    format!(
        "Cannot execute stack refactor [{stack_refactor_id}] as its execution status is \
         [{execution_status}]"
    )
}

/// Executing a refactor whose execution status is not the one an execution starts from is
/// refused 400 `ValidationError`, in the sentence a client matches to tell an already-applied
/// refactor from the operation's other refusals — over each execution status a refactor can be
/// refused in.
#[tokio::test]
async fn re_executing_a_refactor_is_refused_naming_its_execution_status() {
    // (case, whether the row's stack is deployed, the definition's stack, how far the row
    // drives the execution before asking again)
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Drive {
        /// The creation FAILED, so there was never a plan: the status stays `UNAVAILABLE`.
        NotAtAll,
        /// The execution was started and asked again straight away, so the record is in one of
        /// the two statuses the clock allows at that instant.
        StartedOnly,
        /// The execution was carried out to its conclusion before the second call.
        ToCompletion,
    }

    let rows: Vec<(&str, bool, &'static str, Drive)> = vec![
        (
            "a refactor whose creation failed",
            false,
            "refactor-reexec-missing",
            Drive::NotAtAll,
        ),
        (
            "a refactor whose execution is still being carried out",
            true,
            "refactor-reexec-running",
            Drive::StartedOnly,
        ),
        (
            "a refactor that has already been executed",
            true,
            "refactor-reexec-complete",
            Drive::ToCompletion,
        ),
    ];

    for (case, deployed, stack, drive) in rows {
        let router = router();
        if deployed {
            deploy(&router, stack, ONE_TOPIC).await;
        }

        let (code, body) = create_stack_refactor(
            &router,
            Some(case),
            Some(false),
            &[Definition::named(stack)],
            &[],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateStackRefactor to succeed, got {code} {body}"
        );
        let stack_refactor_id = xml_text(&body, "StackRefactorId")
            .unwrap_or_else(|| panic!("case {case:?}: expected a StackRefactorId, got {body}"));
        settled_refactor_status(&router, case, &stack_refactor_id).await;

        // The statuses the refusal may name, and the one message each of them is worded in.
        let started = Instant::now();
        let mut refusable: Vec<&'static str> = vec![refactors::execution_status::UNAVAILABLE];
        if drive != Drive::NotAtAll {
            let (code, body) = execute_stack_refactor(&router, &stack_refactor_id).await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected the first execution to be accepted, got {code} {body}"
            );
        }
        if drive == Drive::ToCompletion {
            let concluded = settled_execution_status(&router, case, &stack_refactor_id).await;
            assert_eq!(
                concluded,
                refactors::execution_status::EXECUTE_COMPLETE,
                "case {case:?}: expected the execution to be carried out, got {concluded:?}"
            );
            refusable = vec![refactors::execution_status::EXECUTE_COMPLETE];
        }

        let sent_at = Instant::now();
        let (code, body) = execute_stack_refactor(&router, &stack_refactor_id).await;
        let answered_at = Instant::now();
        if drive == Drive::StartedOnly {
            // The conclusion the clock owes can fall due between the two calls, so the refusal
            // names whichever of the two statuses the record was really in — the case is held
            // to the CONDITION, not to how fast the host is.
            refusable = reportable(
                started,
                sent_at,
                answered_at,
                refactors::execution_status::EXECUTE_IN_PROGRESS,
                refactors::execution_status::EXECUTE_COMPLETE,
            );
        }
        assert_eq!(
            code, 400,
            "case {case:?}: expected the second execution to be refused, got {code} {body}"
        );
        assert_eq!(
            error_code(case, &body),
            "ValidationError",
            "case {case:?}: expected CloudFormation's own refusal code, got {body}"
        );
        let expected: Vec<String> = refusable
            .iter()
            .map(|status| cannot_execute(&stack_refactor_id, status))
            .collect();
        let message = xml_text(&body, "Message").unwrap_or_default();
        assert!(
            expected.contains(&message),
            "case {case:?}: expected one of {expected:?}, got {message:?}"
        );

        // ...and the refused call changed nothing: the record is still in the status the
        // refusal named it in — or, for a row whose execution was still running, in the
        // conclusion the clock owed that execution all along.
        let (code, body) = describe_stack_refactor(&router, &stack_refactor_id).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStackRefactor must answer 200, got {code} {body}"
        );
        let reported = xml_text(&body, "ExecutionStatus").unwrap_or_default();
        let still_allowed: Vec<&str> = match drive {
            Drive::StartedOnly => vec![
                refactors::execution_status::EXECUTE_IN_PROGRESS,
                refactors::execution_status::EXECUTE_COMPLETE,
            ],
            _ => refusable.clone(),
        };
        assert!(
            still_allowed.contains(&reported.as_str()),
            "case {case:?}: a refused execution advances nothing, expected one of \
             {still_allowed:?}, got {reported:?}"
        );
    }
}
