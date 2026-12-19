// SPDX-License-Identifier: CC0-1.0

//! An event bus's own dead-letter configuration, written and TAKEN AWAY — end to
//! end over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: AWSEvents.<Operation>`) through the real `MultiServiceRouter`.
//!
//! The RULE asserted here: a bus holds its dead-letter queue as a SETTING, and
//! `DeadLetterConfig` carries nothing but the `Arn` of that queue
//! (`smithy_query(query="shape", shape="DeadLetterConfig")`) — so a configuration
//! naming NO queue states the absence of the setting on the UPDATE that takes it
//! away: the write is taken, answers the bus, and leaves the bus holding no
//! dead-letter configuration at all, exactly as the empty `KmsKeyIdentifier` leaves
//! it on the Amazon Web Services owned key. A CREATE holds no setting to take away,
//! so an EMPTY `Arn` there is a value that is no ARN and is refused with this
//! service's ARN-format sentence, while a create carrying no `Arn` at all breaks no
//! bound and leaves the new bus holding none. A configuration that does name a queue
//! is held to everything this service checks about one: the published length of the
//! member, and the queue it has to be.
//!
//! The rows span the class: the configuration that names no queue in both of its
//! spellings (the empty ARN and no ARN at all), both writers of a bus's
//! configuration, and queue ARNs of three lengths — a short one, one AT the
//! member's published maximum, and one past it. The last section keeps the rule one
//! position wide: the same member inside a TARGET of a rule is part of the target
//! being written and keeps its refusal.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-east-2";

/// `ResourceArn`'s modelled `@length` maximum — the shape `DeadLetterConfig$Arn`
/// targets (`smithy_query(query="shape", shape="ResourceArn")` reports
/// `@length 1..1600`). Written out here rather than imported, so a wrong constant
/// in the implementation cannot make a row pass.
const RESOURCE_ARN_MAX: usize = 1600;

/// One router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// One `awsJson1_1` call to EventBridge over the router.
async fn events(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("events.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTTESTTEST/20260101/{REGION}/events/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&payload).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&payload)
            )
        })
    };
    (status, parsed)
}

/// The wire error code (`__type`), without its namespace; the empty string on a
/// success.
fn error_code(body: &Value) -> &str {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
}

/// The `message` member of a failure body.
fn message(body: &Value) -> &str {
    body.get("message").and_then(Value::as_str).unwrap_or_default()
}

/// The ARN of an Amazon SQS queue whose whole text is `length` characters long: the
/// queue's NAME carries whatever the fixed fields leave, so a row can sit exactly on
/// the member's published bound.
fn queue_arn_of_length(length: usize) -> String {
    let prefix = format!("arn:aws:sqs:{REGION}:{}:", engine::emulator_account_id());
    assert!(
        prefix.len() < length,
        "a queue ARN of {length} characters has room for a name after {prefix:?}"
    );
    format!("{prefix}{}", "q".repeat(length - prefix.len()))
}

/// The ARN of the bus `name` on this account and region.
fn bus_arn(name: &str) -> String {
    format!(
        "arn:aws:events:{REGION}:{}:event-bus/{name}",
        engine::emulator_account_id()
    )
}

/// What `DescribeEventBus` reports for `name`.
async fn describe_bus(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let (status, body) = events(router, "DescribeEventBus", &json!({ "Name": name })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeEventBus answered {status} {body}"
    );
    body
}

/// A configuration naming no queue, in both spellings the shape admits, with whether a
/// CREATE carrying it is taken: the empty `Arn` is a value that is no ARN, and a create holds
/// no setting to take away.
fn configurations_naming_no_queue() -> [(&'static str, Value, bool); 2] {
    [
        ("the empty ARN", json!({ "Arn": "" }), false),
        ("no ARN at all", json!({}), true),
    ]
}

/// The ARN-format sentence a value that is no ARN earns, quoting the submitted value.
fn arn_form_message(value: &str) -> String {
    format!("Parameter {value} is not valid. Reason: Provided Arn is not in correct format.")
}

/// A bus write carrying a configuration that names no queue is TAKEN on the UPDATE, and the
/// bus holds no dead-letter configuration afterwards; a CREATE takes the spelling that
/// carries no `Arn` at all and refuses the empty one.
///
/// Asserted on both writers of a bus's configuration and on both spellings of a
/// configuration that names none, and — for the update — from a bus that really
/// holds one, so the write is observed TAKING a queue away rather than never having
/// set one.
#[tokio::test]
async fn a_bus_configuration_naming_no_queue_leaves_the_bus_holding_none() {
    for (spelling, configuration, created) in configurations_naming_no_queue() {
        // The create: the bus comes into being holding none, where the spelling is one a
        // create takes at all.
        let case = format!("a create carrying {spelling}");
        let router = emulator();
        let name = "created-bus";
        let (status, answered) = events(
            &router,
            "CreateEventBus",
            &json!({ "Name": name, "DeadLetterConfig": configuration }),
        )
        .await;
        if created {
            assert_eq!(
                (status, answered["EventBusArn"].clone()),
                (200, json!(bus_arn(name))),
                "case {case:?}: the create is taken and answers the bus, got {status} {answered}"
            );
            assert_eq!(
                answered.get("DeadLetterConfig"),
                None,
                "case {case:?}: the created bus holds no configuration, got {answered}"
            );
            let described = describe_bus(&router, &case, name).await;
            assert_eq!(
                described.get("DeadLetterConfig"),
                None,
                "case {case:?}: the read reports no configuration, got {described}"
            );
        } else {
            assert_eq!(
                (status, error_code(&answered), message(&answered)),
                (400, "ValidationException", arn_form_message("").as_str()),
                "case {case:?}: expected the ARN-format sentence, got {status} {answered}"
            );
            let (status, read) =
                events(&router, "DescribeEventBus", &json!({ "Name": name })).await;
            assert_eq!(
                status, 400,
                "case {case:?}: a refused create leaves no bus behind, got {status} {read}"
            );
        }

        // The update: a bus that HOLDS a queue has it taken away, in either spelling.
        let case = format!("an update carrying {spelling}");
        let router = emulator();
        let name = "updated-bus";
        let (status, body) = events(&router, "CreateEventBus", &json!({ "Name": name })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateEventBus answered {status} {body}"
        );
        let queue = queue_arn_of_length(RESOURCE_ARN_MAX);
        let (status, body) = events(
            &router,
            "UpdateEventBus",
            &json!({ "Name": name, "DeadLetterConfig": { "Arn": &queue } }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a queue ARN at the published maximum is taken, got {status} {body}"
        );
        let described = describe_bus(&router, &case, name).await;
        assert_eq!(
            described["DeadLetterConfig"]["Arn"],
            json!(&queue),
            "case {case:?}: the bus holds the queue it was given, got {described}"
        );

        let (status, cleared) = events(
            &router,
            "UpdateEventBus",
            &json!({ "Name": name, "DeadLetterConfig": configuration }),
        )
        .await;
        assert_eq!(
            (status, cleared["Arn"].clone(), cleared["Name"].clone()),
            (200, json!(bus_arn(name)), json!(name)),
            "case {case:?}: the update is taken and answers the bus, got {status} {cleared}"
        );
        assert_eq!(
            cleared.get("DeadLetterConfig"),
            None,
            "case {case:?}: the answered bus holds no configuration, got {cleared}"
        );
        let described = describe_bus(&router, &case, name).await;
        assert_eq!(
            described.get("DeadLetterConfig"),
            None,
            "case {case:?}: the read reports no configuration, got {described}"
        );
    }
}

/// A configuration that DOES name a queue is held to the member's published length:
/// a value within it is stored and reported, a value past it is refused and the bus
/// keeps what it held.
///
/// The rows are a short ARN, one at the published maximum, and one a single
/// character past it.
#[tokio::test]
async fn a_named_queue_is_held_to_the_published_length_of_the_member() {
    // (case, how long the submitted ARN is, whether this API takes it)
    let rows: [(&str, usize, bool); 3] = [
        ("a short queue ARN", 48, true),
        ("a queue ARN at the published maximum", RESOURCE_ARN_MAX, true),
        (
            "a queue ARN one character past it",
            RESOURCE_ARN_MAX + 1,
            false,
        ),
    ];

    for (case, length, taken) in rows {
        let router = emulator();
        let name = "bounded-bus";
        let (status, body) = events(&router, "CreateEventBus", &json!({ "Name": name })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateEventBus answered {status} {body}"
        );
        let queue = queue_arn_of_length(length);
        let (status, body) = events(
            &router,
            "UpdateEventBus",
            &json!({ "Name": name, "DeadLetterConfig": { "Arn": &queue } }),
        )
        .await;
        let described = describe_bus(&router, case, name).await;
        if taken {
            assert_eq!(
                (status, body["Arn"].clone(), body["Name"].clone()),
                (200, json!(bus_arn(name)), json!(name)),
                "case {case:?}: expected the bus back, got {status} {body}"
            );
            assert_eq!(
                described["DeadLetterConfig"]["Arn"],
                json!(&queue),
                "case {case:?}: the bus holds the queue it was given, got {described}"
            );
        } else {
            assert_eq!(
                (status, error_code(&body)),
                (400, "ValidationException"),
                "case {case:?}: a value past the published maximum is refused, got {status} {body}"
            );
            assert_eq!(
                described.get("DeadLetterConfig"),
                None,
                "case {case:?}: a refused write stores nothing, got {described}"
            );
        }
    }
}

/// The relaxation is ONE position wide: the same member inside a target of a rule
/// is part of the target being written, so a value of it that is no ARN — the empty
/// one included — keeps this service's ARN-format refusal.
#[tokio::test]
async fn a_targets_own_dead_letter_destination_still_states_the_arn_sentence() {
    let router = emulator();
    // The rule the target is written to EXISTS, so the verdict read back is the one
    // about the target's own member rather than about a rule that is not there.
    let rule = "the-rule";
    let (status, body) = events(
        &router,
        "PutRule",
        &json!({
            "Name": rule,
            "EventPattern": json!({ "source": ["com.demo.orders"] }).to_string(),
        }),
    )
    .await;
    assert_eq!(status, 200, "PutRule answered {status} {body}");

    // (case, the Arn the target's configuration carries)
    let rows: [(&str, &str); 2] = [
        ("the empty value", ""),
        ("text that is no ARN at all", "not-an-arn"),
    ];

    for (case, arn) in rows {
        let (status, body) = events(
            &router,
            "PutTargets",
            &json!({
                "Rule": rule,
                "Targets": [{
                    "Id": "t1",
                    "Arn": format!("arn:aws:sqs:{REGION}:{}:a-queue", engine::emulator_account_id()),
                    "DeadLetterConfig": { "Arn": arn },
                }],
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&body), message(&body)),
            (400, "ValidationException", arn_form_message(arn).as_str()),
            "case {case:?}: expected the ARN-format sentence, got {status} {body}"
        );
    }
}
