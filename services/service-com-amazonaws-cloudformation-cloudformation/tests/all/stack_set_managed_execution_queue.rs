// SPDX-License-Identifier: CC0-1.0

//! What a StackSet's `ManagedExecution` does to a request that arrives while one of its
//! operations has not concluded, end to end over the awsQuery wire.
//!
//! The rule every case here holds the service to: **while an operation on a StackSet has not
//! concluded, a request that would start another is refused `409
//! OperationInProgressException` only when that StackSet's `ManagedExecution` is NOT active;
//! with it active the request is ACCEPTED and answered with its own `OperationId`, and the
//! operation it starts is QUEUED until the one it waits for ends and concludes after it**
//! (`smithy_query(query="doc", shape="ManagedExecution", member="Active")`: "When true,
//! CloudFormation performs non-conflicting operations concurrently and queues conflicting
//! operations. After conflicting operations finish, CloudFormation starts queued operations
//! in request order. [...] When false (default), StackSets performs one operation at a time
//! in request order.").
//!
//! The table spans what the rule generalises over rather than one recorded request: the
//! request that arrives second is taken over the stack-set operations that answer an
//! `OperationId` — an update of the StackSet, an update of its instances' overrides, a
//! deployment to a Region it does not hold yet, and a drift detection — and each of them is
//! taken under both settings of the one member the rule turns on.
//!
//! Every call goes through the real request path (form-encoded body in, XML envelope out), so
//! what is asserted is what a client sees.

use std::time::{Duration, Instant};

use service_com_amazonaws_cloudformation_cloudformation::state::stack_sets::operation_status;
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{call, member, router, xml_text, ACCOUNT_ID, REGION};

/// A second target Region beside the one the StackSet's own calls are signed for, which the
/// row that deploys a new instance targets.
///
/// SOURCE: an entry of `emulator_telemetry::policy::KNOWN_REGIONS`, the one catalog of Region
/// codes this emulator holds, which every `RegionList` entry is checked against.
const REGION_B: &str = "us-west-2";

/// The template a StackSet here is created from: one topic whose `DisplayName` is the
/// parameter in force, so an update of the StackSet has something to roll out.
const TEMPLATE: &str = r#"{"Parameters":{"Note":{"Type":"String","Default":"created-note"}},
     "Resources":{"Topic":{"Type":"AWS::SNS::Topic",
     "Properties":{"DisplayName":{"Ref":"Note"}}}}}"#;

/// How long a case waits for the operations it started to conclude before giving up.
///
/// Generous on purpose: what each case asserts is the ORDER two operations conclude in, never
/// how fast the host runs, so the deadline is far above the span the emulator owes a
/// transition and the condition is polled for rather than slept out.
const CONCLUSION_DEADLINE: Duration = Duration::from_secs(120);

/// How long one pass of that poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The `Accounts.member.N` / `Regions.member.N` members one selection states.
fn selection(accounts: &[&str], regions: &[&str]) -> Vec<(String, String)> {
    let mut members = Vec::new();
    for (index, account) in accounts.iter().enumerate() {
        members.push(member(&format!("Accounts.member.{}", index + 1), account));
    }
    for (index, region) in regions.iter().enumerate() {
        members.push(member(&format!("Regions.member.{}", index + 1), region));
    }
    members
}

/// The `OperationId` a call that starts a StackSet operation answered with.
fn operation_id_of(case: &str, http_status: u16, body: &str) -> String {
    assert_eq!(
        http_status, 200,
        "case {case:?}: expected the call to succeed, got {http_status} {body}"
    );
    xml_text(body, "OperationId")
        .unwrap_or_else(|| panic!("case {case:?}: no OperationId in {body}"))
}

/// The `Status` `DescribeStackSetOperation` reports for one operation of one StackSet.
async fn operation_status_of(
    case: &str,
    router: &MultiServiceRouter,
    stack_set_name: &str,
    operation_id: &str,
) -> String {
    let (http_status, body) = call(
        router,
        "DescribeStackSetOperation",
        &[
            member("StackSetName", stack_set_name),
            member("OperationId", operation_id),
        ],
    )
    .await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: expected DescribeStackSetOperation to succeed, got {http_status} {body}"
    );
    xml_text(&body, "Status")
        .unwrap_or_else(|| panic!("case {case:?}: no Status in {body}"))
}

/// Poll one operation until it reports a status it cannot leave, and answer that status.
///
/// Waits for the CONDITION rather than for a span: an operation is concluded when it reports
/// a terminal `StackSetOperationStatus`, which is what every assertion about the outcome
/// below is taken on.
async fn concluded_operation(
    case: &str,
    router: &MultiServiceRouter,
    stack_set_name: &str,
    operation_id: &str,
) -> String {
    let started = Instant::now();
    loop {
        let status = operation_status_of(case, router, stack_set_name, operation_id).await;
        if !operation_status::is_in_flight(&status) {
            return status;
        }
        assert!(
            started.elapsed() < CONCLUSION_DEADLINE,
            "case {case:?}: the operation {operation_id} never concluded; it still reports \
             {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// ONE row: the request that arrives while an operation has not concluded, and whether the
/// StackSet it is addressed at has managed execution active.
struct Row {
    /// What the row is, named in every assertion it drives.
    case: &'static str,
    /// The action the second request calls.
    action: &'static str,
    /// Whether the StackSet's `ManagedExecution` is active.
    managed: bool,
}

/// The rows: every stack-set operation that answers an `OperationId`, under both settings of
/// `ManagedExecution$Active`.
const ROWS: &[Row] = &[
    Row {
        case: "a second UpdateStackSet, managed execution inactive",
        action: "UpdateStackSet",
        managed: false,
    },
    Row {
        case: "a second UpdateStackSet, managed execution active",
        action: "UpdateStackSet",
        managed: true,
    },
    Row {
        case: "UpdateStackInstances, managed execution inactive",
        action: "UpdateStackInstances",
        managed: false,
    },
    Row {
        case: "UpdateStackInstances, managed execution active",
        action: "UpdateStackInstances",
        managed: true,
    },
    Row {
        case: "CreateStackInstances, managed execution inactive",
        action: "CreateStackInstances",
        managed: false,
    },
    Row {
        case: "CreateStackInstances, managed execution active",
        action: "CreateStackInstances",
        managed: true,
    },
    Row {
        case: "DetectStackSetDrift, managed execution inactive",
        action: "DetectStackSetDrift",
        managed: false,
    },
    Row {
        case: "DetectStackSetDrift, managed execution active",
        action: "DetectStackSetDrift",
        managed: true,
    },
];

/// The members the row's second request carries, beside its `StackSetName`.
fn second_request(action: &str) -> Vec<(String, String)> {
    match action {
        "UpdateStackSet" => {
            let mut members = vec![
                member("UsePreviousTemplate", "true"),
                member("Parameters.member.1.ParameterKey", "Note"),
                member("Parameters.member.1.ParameterValue", "queued-note"),
            ];
            members.extend(selection(&[ACCOUNT_ID], &[REGION]));
            members
        }
        "UpdateStackInstances" => {
            let mut members = vec![
                member("ParameterOverrides.member.1.ParameterKey", "Note"),
                member("ParameterOverrides.member.1.ParameterValue", "queued-note"),
            ];
            members.extend(selection(&[ACCOUNT_ID], &[REGION]));
            members
        }
        "CreateStackInstances" => selection(&[ACCOUNT_ID], &[REGION_B]),
        "DetectStackSetDrift" => Vec::new(),
        other => panic!("the suite states no members for {other}"),
    }
}

#[tokio::test]
async fn managed_execution_queues_a_request_that_arrives_while_an_operation_runs() {
    let router = router();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let stack_set_name = format!("managed-execution-{index}");

        let mut members = vec![
            member("StackSetName", &stack_set_name),
            member("TemplateBody", TEMPLATE),
            member("Parameters.member.1.ParameterKey", "Note"),
            member("Parameters.member.1.ParameterValue", "created-note"),
        ];
        if row.managed {
            members.push(member("ManagedExecution.Active", "true"));
        }
        let (http_status, body) = call(&router, "CreateStackSet", &members).await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: expected CreateStackSet to succeed, got {http_status} {body}"
        );
        let (http_status, body) = call(
            &router,
            "DescribeStackSet",
            &[member("StackSetName", &stack_set_name)],
        )
        .await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: expected DescribeStackSet to succeed, got {http_status} {body}"
        );
        let stack_set_arn = xml_text(&body, "StackSetARN")
            .unwrap_or_else(|| panic!("case {case:?}: no StackSetARN in {body}"));

        // One instance to act on, deployed and concluded before the pair of operations the
        // row is about.
        let mut members = vec![member("StackSetName", &stack_set_name)];
        members.extend(selection(&[ACCOUNT_ID], &[REGION]));
        let (http_status, body) = call(&router, "CreateStackInstances", &members).await;
        let deployment = operation_id_of(case, http_status, &body);
        let status = concluded_operation(case, &router, &stack_set_name, &deployment).await;
        assert_eq!(
            status,
            operation_status::SUCCEEDED,
            "case {case:?}: expected the deployment to succeed, got {status:?}"
        );

        // The operation the row's second request arrives behind.
        let mut members = vec![
            member("StackSetName", &stack_set_name),
            member("UsePreviousTemplate", "true"),
            member("Parameters.member.1.ParameterKey", "Note"),
            member("Parameters.member.1.ParameterValue", "first-note"),
        ];
        members.extend(selection(&[ACCOUNT_ID], &[REGION]));
        let (http_status, body) = call(&router, "UpdateStackSet", &members).await;
        let first = operation_id_of(case, http_status, &body);

        // ...and the request itself, while that operation has not concluded.
        let mut members = vec![member("StackSetName", &stack_set_name)];
        members.extend(second_request(row.action));
        let (http_status, body) = call(&router, row.action, &members).await;

        if !row.managed {
            // "When false (default), StackSets performs one operation at a time in request
            // order": refused, naming the StackSet and the operation that holds it.
            assert_eq!(
                http_status, 409,
                "case {case:?}: expected the conflicting request to be refused with 409, got \
                 {http_status} {body}"
            );
            assert_eq!(
                xml_text(&body, "Code").as_deref(),
                Some("OperationInProgressException"),
                "case {case:?}: expected the modelled refusal, got {body}"
            );
            assert_eq!(
                xml_text(&body, "Message").as_deref(),
                Some(
                    format!("Another Operation on StackSet {stack_set_arn} is in progress: {first}")
                        .as_str()
                ),
                "case {case:?}: expected the refusal to name the StackSet and the operation \
                 holding it, got {body}"
            );
            // Nothing was queued: the StackSet is still carrying out exactly one operation.
            let status = concluded_operation(case, &router, &stack_set_name, &first).await;
            assert_eq!(
                status,
                operation_status::SUCCEEDED,
                "case {case:?}: expected the operation in flight to succeed, got {status:?}"
            );
            continue;
        }

        // "When true, CloudFormation performs non-conflicting operations concurrently and
        // queues conflicting operations": ACCEPTED, with an operation of its own.
        let queued = operation_id_of(case, http_status, &body);
        assert_ne!(
            queued, first,
            "case {case:?}: expected the queued request to answer its own operation id"
        );

        // It is QUEUED while the operation it waits for has not concluded. Read in that
        // order: the queued operation first, the one it waits for second — so a read that
        // found the latter still in flight proves the former was read while it was.
        let queued_status = operation_status_of(case, &router, &stack_set_name, &queued).await;
        let first_status = operation_status_of(case, &router, &stack_set_name, &first).await;
        if operation_status::is_in_flight(&first_status) {
            assert_eq!(
                queued_status,
                operation_status::QUEUED,
                "case {case:?}: expected the second request's operation to be queued while \
                 {first} reports {first_status:?}, got {queued_status:?}"
            );
        }

        // Both conclude, and the queued one runs AFTER the one it waited for: by the time it
        // has concluded, the operation it was queued behind has too.
        let status = concluded_operation(case, &router, &stack_set_name, &queued).await;
        assert_eq!(
            status,
            operation_status::SUCCEEDED,
            "case {case:?}: expected the queued operation to succeed, got {status:?}"
        );
        let first_status = operation_status_of(case, &router, &stack_set_name, &first).await;
        assert!(
            !operation_status::is_in_flight(&first_status),
            "case {case:?}: expected the operation the second request queued behind to have \
             ended first, got {first_status:?}"
        );
    }
}

#[tokio::test]
async fn managed_execution_queues_every_incoming_operation_and_runs_them_in_request_order() {
    // "If there are already running or queued operations, CloudFormation queues all incoming
    // operations even if they are non-conflicting. After conflicting operations finish,
    // CloudFormation starts queued operations in request order": the deployment that creates
    // the instances is left running, and the two updates behind it are queued and then run in
    // the order they were requested, so the StackSet ends up carrying the LAST of them.
    let case = "three operations, none of them waited for";
    let router = router();
    let stack_set_name = "managed-execution-in-order";
    let (http_status, body) = call(
        &router,
        "CreateStackSet",
        &[
            member("StackSetName", stack_set_name),
            member("TemplateBody", TEMPLATE),
            member("ManagedExecution.Active", "true"),
            member("Parameters.member.1.ParameterKey", "Note"),
            member("Parameters.member.1.ParameterValue", "created-note"),
        ],
    )
    .await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: expected CreateStackSet to succeed, got {http_status} {body}"
    );

    // The deployment, NOT waited for: the two updates below arrive while it is in flight.
    let mut members = vec![member("StackSetName", stack_set_name)];
    members.extend(selection(&[ACCOUNT_ID], &[REGION, REGION_B]));
    let (http_status, body) = call(&router, "CreateStackInstances", &members).await;
    let deployment = operation_id_of(case, http_status, &body);

    let mut started = vec![deployment];
    for note in ["second-note", "third-note"] {
        let mut members = vec![
            member("StackSetName", stack_set_name),
            member("UsePreviousTemplate", "true"),
            member("Parameters.member.1.ParameterKey", "Note"),
            member("Parameters.member.1.ParameterValue", note),
        ];
        members.extend(selection(&[ACCOUNT_ID], &[REGION, REGION_B]));
        let (http_status, body) = call(&router, "UpdateStackSet", &members).await;
        started.push(operation_id_of(case, http_status, &body));
    }

    for operation_id in &started {
        let status = concluded_operation(case, &router, stack_set_name, operation_id).await;
        assert_eq!(
            status,
            operation_status::SUCCEEDED,
            "case {case:?}: expected the operation {operation_id} to succeed, got {status:?}"
        );
    }

    // The queue ran in request order, so the StackSet carries the last update's value.
    let (http_status, body) = call(
        &router,
        "DescribeStackSet",
        &[member("StackSetName", stack_set_name)],
    )
    .await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: expected DescribeStackSet to succeed, got {http_status} {body}"
    );
    assert!(
        body.contains("third-note"),
        "case {case:?}: expected the StackSet to carry the last update's value, got {body}"
    );
}

#[tokio::test]
async fn a_queued_operation_the_caller_stops_is_never_started() {
    // "StopStackSetOperation: stops an in-progress operation" — a queued operation has not
    // concluded, so a stop reaches it; and the operation the caller CANCELLED leaves the
    // queue, so nothing ever reports it as being performed. It ends STOPPED ("the user has
    // canceled the operation"), and the operation it was queued behind is unaffected.
    let case = "a stop of the queued operation";
    let router = router();
    let stack_set_name = "managed-execution-stopped";
    let (http_status, body) = call(
        &router,
        "CreateStackSet",
        &[
            member("StackSetName", stack_set_name),
            member("TemplateBody", TEMPLATE),
            member("ManagedExecution.Active", "true"),
            member("Parameters.member.1.ParameterKey", "Note"),
            member("Parameters.member.1.ParameterValue", "created-note"),
        ],
    )
    .await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: expected CreateStackSet to succeed, got {http_status} {body}"
    );

    let mut members = vec![member("StackSetName", stack_set_name)];
    members.extend(selection(&[ACCOUNT_ID], &[REGION]));
    let (http_status, body) = call(&router, "CreateStackInstances", &members).await;
    let first = operation_id_of(case, http_status, &body);

    // The operation queued behind that deployment...
    let mut members = vec![
        member("StackSetName", stack_set_name),
        member("UsePreviousTemplate", "true"),
        member("Parameters.member.1.ParameterKey", "Note"),
        member("Parameters.member.1.ParameterValue", "queued-note"),
    ];
    members.extend(selection(&[ACCOUNT_ID], &[REGION]));
    let (http_status, body) = call(&router, "UpdateStackSet", &members).await;
    let queued = operation_id_of(case, http_status, &body);

    // ...which the caller stops while it is still waiting its turn.
    let (http_status, body) = call(
        &router,
        "StopStackSetOperation",
        &[
            member("StackSetName", stack_set_name),
            member("OperationId", &queued),
        ],
    )
    .await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: expected the stop to be served, got {http_status} {body}"
    );

    // From here the stopped operation never reports as being performed: it is STOPPING until
    // the stop concludes and STOPPED after it, and never RUNNING.
    let started = Instant::now();
    loop {
        let status = operation_status_of(case, &router, stack_set_name, &queued).await;
        assert!(
            status == operation_status::STOPPING || status == operation_status::STOPPED,
            "case {case:?}: expected the stopped operation to be stopping or stopped, got \
             {status:?}"
        );
        if status == operation_status::STOPPED {
            break;
        }
        assert!(
            started.elapsed() < CONCLUSION_DEADLINE,
            "case {case:?}: the stopped operation never reached {:?}",
            operation_status::STOPPED
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // ...and the operation it was queued behind concluded on its own terms.
    let status = concluded_operation(case, &router, stack_set_name, &first).await;
    assert_eq!(
        status,
        operation_status::SUCCEEDED,
        "case {case:?}: expected the deployment to succeed, got {status:?}"
    );
    let status = operation_status_of(case, &router, stack_set_name, &queued).await;
    assert_eq!(
        status,
        operation_status::STOPPED,
        "case {case:?}: expected the stopped operation to stay stopped, got {status:?}"
    );
}
