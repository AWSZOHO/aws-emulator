// SPDX-License-Identifier: CC0-1.0

//! End-to-end test for the invocation RECORD a failed asynchronous event earns when the
//! function runs as a role THIS ACCOUNT'S IAM holds — the delivery Lambda makes acting as that
//! role, signed with a session the token service minted for it.
//!
//! RULE: the invocation record of an asynchronous event whose handler errored on the last
//! attempt its `MaximumRetryAttempts` allows is delivered to the queue the qualifier's
//! `DestinationConfig$OnFailure` names, and it is delivered AS THE FUNCTION'S EXECUTION ROLE —
//! so a role this account's IAM holds, whose policies allow the write that destination takes,
//! has the record land on the queue a client reads.
//!
//! Lambda, Amazon SQS, IAM and the token service are mounted on ONE engine, so the role is the
//! record `iam:CreateRole` wrote, the session is the one `sts` minted for it, and the record is
//! read back through Amazon SQS's own `ReceiveMessage` — where a client reads it.
//!
//! Nothing here waits a span of its own: the wait looks again until the record is there or a
//! generous deadline passes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_role_access::{allow, given_role, logs_only};
use crate::event_source_mappings::{call_signed_by, call_sqs, create_queue};
use crate::function_lifecycle::make_activation_due;
use crate::synchronous_invoke_run::package;

/// Where `CreateFunction` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `PutFunctionEventInvokeConfig` is bound.
const EVENT_INVOKE_CONFIG_URI: &str = "/2019-09-25/functions";

/// The handler the function below runs: it always raises, so the one attempt its configuration
/// allows errors and the event is a failed invocation.
const HANDLER_SOURCE: &str = r#"
def lambda_handler(event, context):
    raise RuntimeError("the handler refused this event")
"#;

/// The `requestContext.condition` of the record of an event whose attempts are spent.
const CONDITION_RETRIES_EXHAUSTED: &str = "RetriesExhausted";

/// How long the record is waited for: a ceiling on PATIENCE, never a span anything counts on.
const BUDGET: Duration = Duration::from_secs(60);

/// How long between two looks while waiting.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// Lambda beside the services a role-signed delivery goes through: the queue the record is
/// delivered to, the IAM store the role lives in and the token service a session of it is
/// minted by — the shape `core/router/src/lib.rs` mounts them in.
fn emulator(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(engine),
        ),
    );
    router
}

/// RULE: the invocation record of a failed asynchronous event reaches the queue the
/// configuration's `OnFailure` names when the function runs as a role this account's IAM holds
/// and that role may write the queue.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failure_record_reaches_the_queue_as_the_execution_role_session() {
    let case = "a role IAM holds, granted the send on the destination queue";
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = emulator(&engine);
    let (url, arn) = create_queue(&router, case, "role-session-failures", &json!({})).await;
    let role = given_role(
        &router,
        case,
        "async-destination-writer",
        Some(json!([logs_only(), allow("sqs", &["SendMessage"], &arn)])),
    )
    .await;
    let function = "async-destination-role-session";

    let created = call_signed_by(
        &router,
        None,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": function,
            "Role": role,
            "Runtime": "python3.12",
            "Handler": "lambda_function.lambda_handler",
            "Timeout": 10,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(HANDLER_SOURCE)),
            },
        }),
        &[],
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: CreateFunction answered {} {}",
        created.status,
        created.text()
    );
    make_activation_due(&engine);

    let configured = call_signed_by(
        &router,
        None,
        "PUT",
        &format!("{EVENT_INVOKE_CONFIG_URI}/{function}/event-invoke-config"),
        &json!({
            "MaximumRetryAttempts": 0,
            "DestinationConfig": { "OnFailure": { "Destination": arn } },
        }),
        &[],
    )
    .await;
    assert_eq!(
        configured.status,
        200,
        "case {case:?}: PutFunctionEventInvokeConfig answered {} {}",
        configured.status,
        configured.text()
    );

    let accepted = call_signed_by(
        &router,
        None,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations"),
        &json!({ "probe": 1 }),
        &[("x-amz-invocation-type", "Event")],
    )
    .await;
    assert_eq!(
        accepted.status,
        202,
        "case {case:?}: the asynchronous Invoke answered {} {}",
        accepted.status,
        accepted.text()
    );

    let deadline = Instant::now() + BUDGET;
    loop {
        let (status, received) = call_sqs(
            &router,
            "ReceiveMessage",
            &json!({ "QueueUrl": url, "MaxNumberOfMessages": 10, "WaitTimeSeconds": 20 }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ReceiveMessage answered {status} {received}"
        );
        if let Some(messages) = received["Messages"].as_array() {
            if !messages.is_empty() {
                let body: Value =
                    serde_json::from_str(messages[0]["Body"].as_str().unwrap_or_default())
                        .unwrap_or(Value::Null);
                assert_eq!(
                    body.pointer("/requestContext/condition")
                        .and_then(Value::as_str),
                    Some(CONDITION_RETRIES_EXHAUSTED),
                    "case {case:?}: expected a {CONDITION_RETRIES_EXHAUSTED} record, got {body}"
                );
                return;
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: no record reached the on-failure queue within {BUDGET:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}
