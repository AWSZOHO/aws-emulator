// SPDX-License-Identifier: CC0-1.0

//! The INVOCATION MODE a universal target's request may ask for, driven over the real
//! `restJson1` front door on BOTH operations that write a schedule.
//!
//! RULE: EventBridge Scheduler invokes a universal target ASYNCHRONOUSLY — it makes the
//! call the `Target$Arn` names when the schedule is due and there is no caller of its own
//! waiting for the answer. Where the invoked operation takes the MODE of the invocation as
//! a member of its own request, that member is therefore not free: the one mode a
//! schedule's call carries is the asynchronous one, so a `Target$Input` asking for any
//! other names a call this service never makes, and the write is refused 400
//! `ValidationException` with the family's own `RequestJson` sentence — `Invalid
//! RequestJson provided. Reason Synchronous invocation type is not supported, please use
//! InvocationType parameter with value Event to invoke Lambda asynchronously.` — leaving
//! nothing created and nothing changed.
//!
//! The operation that states it is AWS Lambda's `Invoke`, whose `InvocationType` chooses
//! between `Event` ("invoke the function asynchronously"), the default `RequestResponse`
//! ("invoke the function synchronously") and `DryRun` ("validate parameter values"), as
//! that model's own member documents
//! (`smithy_query(query="shape",shape="InvocationType",model_path="services/
//! service-com-amazonaws-lambda-awsgirapiservice/smithy-model/
//! com-amazonaws-lambda-awsgirapiservice.json")`).
//!
//! The rows span what the rule generalises over rather than the one recorded request: the
//! value the member states (the asynchronous one, each of the two modelled modes that are
//! not it, a value the member's own enum does not carry at all), the SPELLING the member
//! is written in, a request that states no mode at all, a request that is not a JSON
//! object, the same member carried by a universal target of ANOTHER operation — one that
//! takes no invocation mode, so the member is just a member of its request — and a
//! TEMPLATED function target, whose `Input` is the event the function is handed rather
//! than a request.

use smithy_server_runtime::MultiServiceRouter;

use crate::wire_harness::{account_id, call, error_code, error_message, scheduler_router, REGION};

/// The universal target naming the operation whose request states the mode.
const INVOKE_TARGET: &str = "arn:aws:scheduler:::aws-sdk:lambda:invoke";

/// A universal target naming an operation that states none, which every row that is about
/// the member's own meaning is read against.
const SEND_TARGET: &str = "arn:aws:scheduler:::aws-sdk:sqs:sendMessage";

/// The expression a seeded schedule carries, which a refused update must leave on it.
const SEEDED_EXPRESSION: &str = "rate(1 hour)";

/// The whole refusal a request asking to be invoked and answered earns.
const SYNCHRONOUS_REFUSAL: &str = "Invalid RequestJson provided. Reason Synchronous invocation \
                                   type is not supported, please use InvocationType parameter \
                                   with value Event to invoke Lambda asynchronously.";

/// The function every universal row's request names, by the ARN Lambda holds one under.
fn function_arn() -> String {
    format!("arn:aws:lambda:{REGION}:{}:function:handler", account_id())
}

/// The queue the rows naming the other universal target address.
fn queue_url() -> String {
    format!(
        "https://sqs.{REGION}.amazonaws.com/{}/orders",
        account_id()
    )
}

/// The `Input` the seeded schedule carries, and the target it names: a universal
/// invocation that asks for the one mode this service makes, so every refused row's update
/// must leave exactly this behind.
fn seed_input() -> String {
    serde_json::json!({
        "FunctionName": function_arn(),
        "InvocationType": "Event",
        "Payload": "{}",
    })
    .to_string()
}

/// A write body whose target names `arn` and hands it `input`.
fn body(arn: &str, input: &str) -> serde_json::Value {
    serde_json::json!({
        "ScheduleExpression": SEEDED_EXPRESSION,
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "State": "DISABLED",
        "Target": {
            "Arn": arn,
            "RoleArn": format!("arn:aws:iam::{}:role/r", account_id()),
            "Input": input,
        }
    })
}

/// Create the schedule a row's update is applied to, and answer its name.
async fn seeded(router: &MultiServiceRouter, name: &str) -> String {
    let (status, answer) = call(
        router,
        "POST",
        &format!("/schedules/{name}"),
        Some(body(INVOKE_TARGET, &seed_input())),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateSchedule {name} must succeed, got {status} {answer}"
    );
    name.to_string()
}

/// The `Target$Input` a schedule read back carries.
fn stored_input(read: &serde_json::Value) -> String {
    read.get("Target")
        .and_then(|target| target.get("Input"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One case: the target the write names, the request it hands it, and whether the write is
/// refused.
struct Row {
    /// What this row is a case of.
    case: &'static str,
    /// The `Target$Arn` the write names.
    target: &'static str,
    /// `Target$Input` as the write states it.
    input: String,
    /// Whether the write earns [`SYNCHRONOUS_REFUSAL`].
    refused: bool,
}

/// The rows, built here because each request names the account's own function ARN.
fn rows() -> Vec<Row> {
    let function = function_arn();
    let invoked = |mode: Option<&str>| {
        let mut request = serde_json::json!({ "FunctionName": function, "Payload": "{}" });
        if let (Some(members), Some(mode)) = (request.as_object_mut(), mode) {
            members.insert("InvocationType".to_string(), serde_json::json!(mode));
        }
        request.to_string()
    };
    vec![
        Row {
            // The one mode a schedule's call is made in.
            case: "the asynchronous mode",
            target: INVOKE_TARGET,
            input: invoked(Some("Event")),
            refused: false,
        },
        Row {
            // The recorded case: the synchronous mode, which keeps the connection open
            // for an answer no schedule is waiting for.
            case: "the synchronous mode",
            target: INVOKE_TARGET,
            input: invoked(Some("RequestResponse")),
            refused: true,
        },
        Row {
            // The third modelled mode runs nothing at all, so it is no invocation either.
            case: "the mode that validates and runs nothing",
            target: INVOKE_TARGET,
            input: invoked(Some("DryRun")),
            refused: true,
        },
        Row {
            case: "a mode the member's own enum does not carry",
            target: INVOKE_TARGET,
            input: invoked(Some("Synchronous")),
            refused: true,
        },
        Row {
            // A request document's members are read ignoring case, so the same member in
            // another spelling states the same mode.
            case: "the synchronous mode under the member in another case",
            target: INVOKE_TARGET,
            input: serde_json::json!({
                "FunctionName": function,
                "invocationtype": "RequestResponse",
            })
            .to_string(),
            refused: true,
        },
        Row {
            // Nothing is claimed about a request that states no mode: it is invoked the
            // one way this service invokes anything.
            case: "a request stating no mode at all",
            target: INVOKE_TARGET,
            input: invoked(None),
            refused: false,
        },
        Row {
            // A document that is no JSON OBJECT states no request's members, which is the
            // rule beside this one rather than this one.
            case: "an Input that is a document but no JSON object",
            target: INVOKE_TARGET,
            input: "7".to_string(),
            refused: false,
        },
        Row {
            // The operation this target names takes no invocation mode, so the member is
            // a member of its request like any other and the rule does not reach it.
            case: "the same member on an operation that states no invocation mode",
            target: SEND_TARGET,
            input: serde_json::json!({
                "QueueUrl": queue_url(),
                "MessageBody": "a message",
                "InvocationType": "RequestResponse",
            })
            .to_string(),
            refused: false,
        },
    ]
}

/// Every row, on CreateSchedule and on UpdateSchedule alike: a request asking to be
/// invoked in a mode this service does not invoke a target in is refused 400
/// `ValidationException` in the one sentence, nothing is created and nothing is changed;
/// every other request is written and its `Input` round-trips.
#[tokio::test]
async fn a_universal_target_asking_for_a_synchronous_invocation_is_refused() {
    let router = scheduler_router();
    let held = seeded(&router, "held.invocation_mode").await;

    for (index, row) in rows().iter().enumerate() {
        let Row {
            case,
            target,
            input,
            refused,
        } = row;
        let name = format!("invocation-mode-{index}");
        let (status, answer) = call(
            &router,
            "POST",
            &format!("/schedules/{name}"),
            Some(body(target, input)),
        )
        .await;
        let (read_status, read) = call(&router, "GET", &format!("/schedules/{name}"), None).await;

        if *refused {
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, "ValidationException"),
                "case {case:?}: CreateSchedule must refuse {input} 400 ValidationException, \
                 got {status} {answer}"
            );
            assert_eq!(
                error_message(&answer),
                SYNCHRONOUS_REFUSAL,
                "case {case:?}: expected {SYNCHRONOUS_REFUSAL:?}, got {:?}",
                error_message(&answer)
            );
            assert_eq!(
                (read_status, error_code(&read).as_str()),
                (404, "ResourceNotFoundException"),
                "case {case:?}: a refused create persists nothing, got {read_status} {read}"
            );
            assert_eq!(
                error_message(&read),
                format!("Schedule {name} does not exist."),
                "case {case:?}: expected the not-found sentence for {name}, got {:?}",
                error_message(&read)
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: CreateSchedule must accept {input}, got {status} {answer}"
            );
            assert_eq!(
                &stored_input(&read),
                input,
                "case {case:?}: the Input must round-trip, got {read}"
            );
        }

        // The same rule on the other write path, over a schedule that already carries a
        // request this service invokes.
        let (status, answer) = call(
            &router,
            "PUT",
            &format!("/schedules/{held}"),
            Some(body(target, input)),
        )
        .await;
        let (_, held_read) = call(&router, "GET", &format!("/schedules/{held}"), None).await;
        let stored = stored_input(&held_read);
        if *refused {
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, "ValidationException"),
                "case {case:?}: UpdateSchedule must refuse {input} 400 ValidationException, \
                 got {status} {answer}"
            );
            assert_eq!(
                error_message(&answer),
                SYNCHRONOUS_REFUSAL,
                "case {case:?}: expected the same sentence from the update, got {:?}",
                error_message(&answer)
            );
            assert_eq!(
                stored,
                seed_input(),
                "case {case:?}: a refused update changes nothing, got {held_read}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: UpdateSchedule must accept {input}, got {status} {answer}"
            );
            assert_eq!(
                &stored, input,
                "case {case:?}: an accepted update must be applied, got {held_read}"
            );
            let (status, answer) = call(
                &router,
                "PUT",
                &format!("/schedules/{held}"),
                Some(body(INVOKE_TARGET, &seed_input())),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: restoring the held schedule, got {status} {answer}"
            );
        }
    }
}

/// The other half of the reach: a TEMPLATED function target's `Input` is the EVENT the
/// function is handed rather than a request made of it, so a document that happens to carry
/// the same member is written unchanged and round-trips.
#[tokio::test]
async fn a_function_targets_event_carrying_the_member_is_written_unchanged() {
    let case = "a templated function target whose event names an invocation mode";
    let router = scheduler_router();
    let event = serde_json::json!({ "InvocationType": "RequestResponse" }).to_string();
    let (status, answer) = call(
        &router,
        "POST",
        "/schedules/templated-invocation-mode",
        Some(body(&function_arn(), &event)),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSchedule must accept the event, got {status} {answer}"
    );
    let (_, read) = call(&router, "GET", "/schedules/templated-invocation-mode", None).await;
    assert_eq!(
        stored_input(&read),
        event,
        "case {case:?}: the event must round-trip, got {read}"
    );
}
