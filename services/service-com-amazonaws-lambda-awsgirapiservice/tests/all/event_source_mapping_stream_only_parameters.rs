// SPDX-License-Identifier: CC0-1.0

//! How `CreateEventSourceMapping` and `UpdateEventSourceMapping` hold an option the model
//! scopes to a SET of event sources to that set.
//!
//! The rule under test: a polling option the model documents for named event sources only is
//! not a setting of a mapping on any other source, so a request stating one is refused with
//! the modelled `InvalidParameterValueException` (HTTP 400) and nothing is created or changed.
//! Two scopes are driven here:
//!
//! * the three ERROR-HANDLING options, each "(Kinesis, DynamoDB Streams, Amazon MSK, and
//!   self-managed Apache Kafka)" — `MaximumRecordAgeInSeconds`, `BisectBatchOnFunctionError`
//!   and `MaximumRetryAttempts` (`smithy_query(query="doc",
//!   shape="CreateEventSourceMappingRequest", member="MaximumRetryAttempts")`) — which are the
//!   handling of a batch of a stream the poller holds a place in, and so belong to no mapping
//!   on a source that redelivers what its consumer did not take;
//! * the POSITION, `StartingPosition` — "The position in a stream from which to start reading"
//!   (`smithy_query(query="doc", shape="CreateEventSourceMappingRequest",
//!   member="StartingPosition")`) — and `StartingPositionTimestamp`, the instant that position
//!   reads from, which belong to the sources whose records sit in a stream: the four above and
//!   the Amazon DocumentDB change stream the member's own instant restriction names beside
//!   them.
//!
//! The two refusals are worded differently, which is why both are asserted verbatim: an
//! unsupported PARAMETER is named by the fixed sentence this service words that refusal in (the
//! same one a `DestinationConfig` outside its scope answers, recorded from AWS), and a POSITION
//! member stated for a source read from no position names that member and the service the source
//! belongs to, as AWS names it — recorded from AWS's answer to a create naming a queue and a
//! starting position. ([`crate::event_source_mapping_starting_position_support`] pins the OTHER
//! position refusal: the one a source that IS read from a position but not from a stated instant
//! answers, which is worded about the ARN type.)
//!
//! The rows differ along what the rule generalises over: WHICH member is stated, the SOURCE it
//! is stated for (a queue, a broker queue, a change stream — and, on the accepting side, a data
//! stream, a table stream, an Amazon MSK cluster and the self-managed cluster named by no ARN
//! at all), the VALUE it carries (including each member's documented default and published
//! bounds), and HOW MANY of them one request states. The Amazon DocumentDB change stream is in
//! both halves of the table: it takes a position and takes none of the error handling.
//!
//! Every row drives a real request through the production `MultiServiceRouter` and reads back
//! what the call left behind.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{
    await_mapping_state, call, create_function, create_mapping, create_request, get_mapping,
    given_broker, list_mappings, refusal_message, router_on, Answer, DYNAMODB_SOURCE,
    KINESIS_SOURCE, MAPPINGS_URI, MQ_BROKER_NAME, MSK_SOURCE, QUEUE_SOURCE, STATE_ENABLED,
};

/// The modelled error a request no mapping can satisfy is refused with
/// (`smithy_query(query="operation", operation="CreateEventSourceMapping")`:
/// `InvalidParameterValueException`, httpError 400).
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// An Amazon MQ broker, "Amazon MQ – The ARN of the broker", of the broker these rows create in
/// the service that owns brokers ([`given_broker`]).
const MQ_SOURCE: &str = "arn:aws:mq:us-east-1:000000000000:broker:order-broker:b-1111";

/// A DocumentDB change stream, "Amazon DocumentDB – The ARN of the DocumentDB change stream",
/// which is an Amazon RDS cluster.
const DOCDB_SOURCE: &str = "arn:aws:rds:us-east-1:000000000000:cluster:order-docdb";

/// The Smithy member names of the three error-handling options under test, and of the two
/// position members, each as the model spells it.
const MAXIMUM_RECORD_AGE: &str = "MaximumRecordAgeInSeconds";
/// See [`MAXIMUM_RECORD_AGE`].
const BISECT_BATCH: &str = "BisectBatchOnFunctionError";
/// See [`MAXIMUM_RECORD_AGE`].
const MAXIMUM_RETRY_ATTEMPTS: &str = "MaximumRetryAttempts";
/// See [`MAXIMUM_RECORD_AGE`].
const STARTING_POSITION: &str = "StartingPosition";
/// See [`MAXIMUM_RECORD_AGE`].
const STARTING_POSITION_TIMESTAMP: &str = "StartingPositionTimestamp";

/// The published bounds of the two bounded members (`smithy_query(query="shape",
/// shape="CreateEventSourceMappingRequest")`: `MaximumRecordAgeInSeconds` range -1..604800,
/// `MaximumRetryAttempts` range -1..10000), so a row can state one at a bound rather than only
/// in the middle.
const RECORD_AGE_MAX: i64 = 604_800;
/// See [`RECORD_AGE_MAX`]: the value both members document as "infinite", which is also their
/// floor.
const INFINITE: i64 = -1;
/// See [`RECORD_AGE_MAX`].
const RETRY_ATTEMPTS_MAX: i64 = 10_000;

/// Two of the three values `EventSourcePosition` declares (`smithy_query(query="shape",
/// shape="EventSourcePosition")`: `TRIM_HORIZON | LATEST | AT_TIMESTAMP`).
const TRIM_HORIZON: &str = "TRIM_HORIZON";
/// See [`TRIM_HORIZON`].
const LATEST: &str = "LATEST";

/// An instant in the past, since "StartingPositionTimestamp cannot be in the future".
const PAST_INSTANT: i64 = 1_700_000_000;

/// The whole refusal a request stating a parameter the mapping's event source does not take is
/// answered with: the fixed sentence, naming the parameter to drop.
fn unsupported_parameter_refusal(member: &str) -> String {
    format!("Unsupported {member} parameter for given event source mapping type.")
}

/// The whole refusal a request stating one of the two POSITION members for a source that is read
/// from no position at all is answered with: AWS's fixed sentence over the member to drop and the
/// service the source belongs to, as AWS names that service (`SQS`, `MQ`).
fn unsupported_position_member_refusal(member: &str, service: &str) -> String {
    format!("{member} is not valid for {service} event sources.")
}

/// How AWS names the two services whose sources are read from no position, in that sentence.
const QUEUE_SERVICE: &str = "SQS";
/// See [`QUEUE_SERVICE`].
const BROKER_SERVICE: &str = "MQ";

/// What one row expects of the call it drives.
enum Outcome {
    /// The source takes every member the row states: the mapping is created and reports them.
    Accepted,
    /// The source takes none of them: the parameter sentence over the member named here, which
    /// is the FIRST of the stated members the model declares.
    Parameter(&'static str),
    /// The source is read from no position at all: the sentence over the member stated and the
    /// service the source belongs to, as AWS names it.
    Position(&'static str, &'static str),
}

/// One create row: the source the mapping would poll, what that source needs beside the
/// members under test, the members under test themselves, and what must happen.
struct CreateRow {
    case: &'static str,
    /// `EventSourceArn`, or `None` for the self-managed Apache Kafka cluster, which carries
    /// none.
    event_source: Option<&'static str>,
    /// The members the source needs for the create to be about the options and nothing else.
    extras: Value,
    /// The scoped members the row states, which an accepted row must report back.
    stated: Value,
    outcome: Outcome,
}

/// The rows.
fn create_rows() -> Vec<CreateRow> {
    vec![
        CreateRow {
            case: "a queue mapping asking to discard records after a number of retries",
            event_source: Some(QUEUE_SOURCE),
            extras: json!({}),
            stated: json!({ MAXIMUM_RETRY_ATTEMPTS: 2 }),
            outcome: Outcome::Parameter(MAXIMUM_RETRY_ATTEMPTS),
        },
        CreateRow {
            case: "a queue mapping asking for infinite retries, the member's own default",
            event_source: Some(QUEUE_SOURCE),
            extras: json!({}),
            stated: json!({ MAXIMUM_RETRY_ATTEMPTS: INFINITE }),
            outcome: Outcome::Parameter(MAXIMUM_RETRY_ATTEMPTS),
        },
        CreateRow {
            case: "a queue mapping asking for the published maximum of retries",
            event_source: Some(QUEUE_SOURCE),
            extras: json!({}),
            stated: json!({ MAXIMUM_RETRY_ATTEMPTS: RETRY_ATTEMPTS_MAX }),
            outcome: Outcome::Parameter(MAXIMUM_RETRY_ATTEMPTS),
        },
        CreateRow {
            case: "a queue mapping asking to discard records older than an age",
            event_source: Some(QUEUE_SOURCE),
            extras: json!({}),
            stated: json!({ MAXIMUM_RECORD_AGE: 3_600 }),
            outcome: Outcome::Parameter(MAXIMUM_RECORD_AGE),
        },
        CreateRow {
            case: "a queue mapping asking to split a failed batch in two",
            event_source: Some(QUEUE_SOURCE),
            extras: json!({}),
            stated: json!({ BISECT_BATCH: true }),
            outcome: Outcome::Parameter(BISECT_BATCH),
        },
        CreateRow {
            // Stating the member at the value it documents as its default is still stating it.
            case: "a queue mapping asking not to split a failed batch",
            event_source: Some(QUEUE_SOURCE),
            extras: json!({}),
            stated: json!({ BISECT_BATCH: false }),
            outcome: Outcome::Parameter(BISECT_BATCH),
        },
        CreateRow {
            // Three stated at once: the refusal names the first of them the model declares, so
            // a caller fixing one is told about the next rather than about a renamed rule.
            case: "a queue mapping stating all three error-handling options",
            event_source: Some(QUEUE_SOURCE),
            extras: json!({}),
            stated: json!({
                MAXIMUM_RECORD_AGE: 60,
                BISECT_BATCH: true,
                MAXIMUM_RETRY_ATTEMPTS: 3,
            }),
            outcome: Outcome::Parameter(MAXIMUM_RECORD_AGE),
        },
        CreateRow {
            case: "a broker-queue mapping asking to discard records at the published maximum age",
            event_source: Some(MQ_SOURCE),
            extras: json!({ "Queues": ["order-jobs"] }),
            stated: json!({ MAXIMUM_RECORD_AGE: RECORD_AGE_MAX }),
            outcome: Outcome::Parameter(MAXIMUM_RECORD_AGE),
        },
        CreateRow {
            case: "a change-stream mapping asking to split a failed batch",
            event_source: Some(DOCDB_SOURCE),
            extras: json!({ "DocumentDBEventSourceConfig": { "DatabaseName": "orders" } }),
            stated: json!({ BISECT_BATCH: true }),
            outcome: Outcome::Parameter(BISECT_BATCH),
        },
        CreateRow {
            case: "a queue mapping asking to be read from the oldest retained records",
            event_source: Some(QUEUE_SOURCE),
            extras: json!({}),
            stated: json!({ STARTING_POSITION: TRIM_HORIZON }),
            outcome: Outcome::Position(STARTING_POSITION, QUEUE_SERVICE),
        },
        CreateRow {
            case: "a queue mapping asking to be read from the newest records",
            event_source: Some(QUEUE_SOURCE),
            extras: json!({}),
            stated: json!({ STARTING_POSITION: LATEST }),
            outcome: Outcome::Position(STARTING_POSITION, QUEUE_SERVICE),
        },
        CreateRow {
            case: "a broker-queue mapping asking to be read from the newest records",
            event_source: Some(MQ_SOURCE),
            extras: json!({ "Queues": ["order-jobs"] }),
            stated: json!({ STARTING_POSITION: LATEST }),
            outcome: Outcome::Position(STARTING_POSITION, BROKER_SERVICE),
        },
        CreateRow {
            // The instant with no position beside it: the source has no place to start from, so
            // it has no instant to start at either.
            case: "a queue mapping asking to be read from an instant and no position",
            event_source: Some(QUEUE_SOURCE),
            extras: json!({}),
            stated: json!({ STARTING_POSITION_TIMESTAMP: PAST_INSTANT }),
            outcome: Outcome::Position(STARTING_POSITION_TIMESTAMP, QUEUE_SERVICE),
        },
        CreateRow {
            case: "a data-stream mapping stating every error-handling option, which it takes",
            event_source: Some(KINESIS_SOURCE),
            extras: json!({ STARTING_POSITION: LATEST }),
            stated: json!({
                MAXIMUM_RECORD_AGE: 3_600,
                BISECT_BATCH: true,
                MAXIMUM_RETRY_ATTEMPTS: 2,
            }),
            outcome: Outcome::Accepted,
        },
        CreateRow {
            case: "a table-stream mapping asking for no retries, which it takes",
            event_source: Some(DYNAMODB_SOURCE),
            extras: json!({ STARTING_POSITION: TRIM_HORIZON }),
            stated: json!({ MAXIMUM_RETRY_ATTEMPTS: 0 }),
            outcome: Outcome::Accepted,
        },
        CreateRow {
            case: "an msk-cluster mapping asking to split a failed batch, which it takes",
            event_source: Some(MSK_SOURCE),
            extras: json!({ "Topics": ["order-events"] }),
            stated: json!({ BISECT_BATCH: true, MAXIMUM_RECORD_AGE: 86_400 }),
            outcome: Outcome::Accepted,
        },
        CreateRow {
            case: "a self-managed kafka mapping asking for a retry ceiling, which it takes",
            event_source: None,
            extras: json!({
                "SelfManagedEventSource": {
                    "Endpoints": { "KAFKA_BOOTSTRAP_SERVERS": ["broker-7.example.com:9092"] },
                },
                "Topics": ["order-events"],
            }),
            stated: json!({ MAXIMUM_RETRY_ATTEMPTS: 5 }),
            outcome: Outcome::Accepted,
        },
        CreateRow {
            // The one source in both halves: a change stream IS read from a position, even
            // though none of the error handling above is its setting.
            case: "a change-stream mapping asking to be read from the newest records",
            event_source: Some(DOCDB_SOURCE),
            extras: json!({ "DocumentDBEventSourceConfig": { "DatabaseName": "orders" } }),
            stated: json!({ STARTING_POSITION: LATEST }),
            outcome: Outcome::Accepted,
        },
    ]
}

/// The request one create row sends: the members its source needs and the members under test.
fn request_of(function: &str, row: &CreateRow) -> Value {
    let mut members = Map::new();
    for source in [&row.extras, &row.stated] {
        for (member, value) in source.as_object().expect("a row states an object") {
            members.insert(member.clone(), value.clone());
        }
    }
    create_request(function, row.event_source, &Value::Object(members))
}

/// Assert `answer` carries every member of `stated`, as stated.
fn assert_reports(case: &str, label: &str, answer: &Value, stated: &Value) {
    for (member, want) in stated.as_object().expect("a row states an object") {
        let got = answer.get(member).cloned().unwrap_or(Value::Null);
        assert_eq!(
            &got, want,
            "case {case:?}: {label} must report {member} as {want}, got {got} in {answer}"
        );
    }
}

/// Assert `answer` is the modelled 400 carrying `expected`, and that `function` holds no
/// mapping: a refused create stores nothing.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    function: &str,
    answer: &Answer,
    expected: &str,
) {
    assert_eq!(
        answer.status,
        400,
        "case {case:?}: this source does not take the member stated, so the create must answer \
         400, got {} {}",
        answer.status,
        answer.text()
    );
    let code = answer.error_code();
    assert!(
        code.contains(INVALID_PARAMETER),
        "case {case:?}: the refusal must be {INVALID_PARAMETER}, got {code:?}"
    );
    let message = refusal_message(answer).unwrap_or_default();
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
    let listed = list_mappings(router, &format!("FunctionName={function}")).await;
    let held = listed.mappings().len();
    assert_eq!(
        held,
        0,
        "case {case:?}: a refused create stores no mapping, got {held} in {}",
        listed.text()
    );
}

/// RULE: an option the model scopes to named event sources is refused for a mapping on a source
/// outside that scope — the error-handling trio with the sentence naming the parameter, a
/// position with the sentence naming the ARN type — and nothing is created; the sources the
/// option IS documented for take it and report it back.
#[tokio::test]
async fn an_option_scoped_to_other_sources_is_refused_for_the_mapping_that_states_it() {
    let router = router_on(&Arc::new(engine::InMemoryEngine::new()));
    // A mapping onto a broker is accepted only against one Amazon MQ itself holds, so those
    // rows are decided on the option they state and on nothing else.
    given_broker(&router, MQ_BROKER_NAME).await;

    for (index, row) in create_rows().iter().enumerate() {
        let case = row.case;
        // One function per row: a function reads a given source through at most one mapping, so
        // two rows naming the same source must not be two mappings of one function.
        let function = format!("esm-scoped-option-{index}");
        create_function(&router, &function).await;

        let answer = create_mapping(&router, &request_of(&function, row)).await;

        match row.outcome {
            Outcome::Parameter(member) => {
                assert_refused(
                    &router,
                    case,
                    &function,
                    &answer,
                    &unsupported_parameter_refusal(member),
                )
                .await;
            }
            Outcome::Position(member, service) => {
                assert_refused(
                    &router,
                    case,
                    &function,
                    &answer,
                    &unsupported_position_member_refusal(member, service),
                )
                .await;
            }
            Outcome::Accepted => {
                assert_eq!(
                    answer.status,
                    202,
                    "case {case:?}: this source takes every member stated, so the create must \
                     be accepted, got {} {}",
                    answer.status,
                    answer.text()
                );
                assert_reports(case, "the create", &answer.json(), &row.stated);
                // The round trip: the values come back out of the store.
                let uuid = answer.string("UUID").unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the create answers a UUID, got {}",
                        answer.text()
                    )
                });
                let fetched = get_mapping(&router, &uuid).await;
                assert_eq!(
                    fetched.status,
                    200,
                    "case {case:?}: the created mapping must read back, got {} {}",
                    fetched.status,
                    fetched.text()
                );
                assert_reports(case, "the read-back", &fetched.json(), &row.stated);
            }
        }
    }
}

/// `UpdateEventSourceMapping` on the mapping `uuid` names
/// (`PUT /2015-03-31/event-source-mappings/{UUID}`).
async fn update_mapping(router: &MultiServiceRouter, uuid: &str, body: &Value) -> Answer {
    call(router, "PUT", &format!("{MAPPINGS_URI}/{uuid}"), body).await
}

/// One update row: the option it states on a LIVE queue mapping, and the member the refusal
/// must name.
struct UpdateRow {
    case: &'static str,
    update: Value,
    member: &'static str,
}

/// The rows: each of the three error-handling options, at values differing in type and in
/// magnitude, plus one request stating two of them.
fn update_rows() -> Vec<UpdateRow> {
    vec![
        UpdateRow {
            case: "an update asking a live queue mapping to split a failed batch",
            update: json!({ BISECT_BATCH: true }),
            member: BISECT_BATCH,
        },
        UpdateRow {
            case: "an update asking a live queue mapping for a retry ceiling",
            update: json!({ MAXIMUM_RETRY_ATTEMPTS: 2 }),
            member: MAXIMUM_RETRY_ATTEMPTS,
        },
        UpdateRow {
            case: "an update asking a live queue mapping to discard records past an age",
            update: json!({ MAXIMUM_RECORD_AGE: 120 }),
            member: MAXIMUM_RECORD_AGE,
        },
        UpdateRow {
            case: "an update stating two of the options at once",
            update: json!({ BISECT_BATCH: false, MAXIMUM_RETRY_ATTEMPTS: INFINITE }),
            member: BISECT_BATCH,
        },
    ]
}

/// RULE: the same scope binds an update, which states a subset of a mapping's members — so an
/// option the mapping's source does not take is refused with that same sentence and the mapping
/// is left exactly as it was, still live and still taking the updates it does admit; a mapping
/// on a source the option IS documented for takes it.
#[tokio::test]
async fn an_update_stating_an_option_the_mapped_source_does_not_take_changes_nothing() {
    let router = router_on(&Arc::new(engine::InMemoryEngine::new()));
    let function = "esm-scoped-option-update";
    create_function(&router, function).await;

    // Both mappings are asked for before either is waited on, so the clock settles them
    // together rather than one span per mapping.
    let queue_mapping = create_mapping(
        &router,
        &create_request(function, Some(QUEUE_SOURCE), &json!({})),
    )
    .await;
    let stream_mapping = create_mapping(
        &router,
        &create_request(
            function,
            Some(KINESIS_SOURCE),
            &json!({ STARTING_POSITION: LATEST }),
        ),
    )
    .await;
    let queue_uuid = queue_mapping.string("UUID").unwrap_or_else(|| {
        panic!(
            "the queue mapping must be created, got {}",
            queue_mapping.text()
        )
    });
    let stream_uuid = stream_mapping.string("UUID").unwrap_or_else(|| {
        panic!(
            "the data-stream mapping must be created, got {}",
            stream_mapping.text()
        )
    });
    await_mapping_state(&router, "the queue mapping", &queue_uuid, STATE_ENABLED).await;
    await_mapping_state(&router, "the data-stream mapping", &stream_uuid, STATE_ENABLED).await;

    // What the live queue mapping reports before any of the refused updates: a refused update
    // changes nothing, so every reading below has to equal this one, down to `LastModified`.
    let before = get_mapping(&router, &queue_uuid).await.json();

    for row in update_rows() {
        let case = row.case;
        let answered = update_mapping(&router, &queue_uuid, &row.update).await;
        assert_eq!(
            answered.status,
            400,
            "case {case:?}: a queue mapping does not take the option stated, so the update must \
             answer 400, got {} {}",
            answered.status,
            answered.text()
        );
        let code = answered.error_code();
        assert!(
            code.contains(INVALID_PARAMETER),
            "case {case:?}: the refusal must be {INVALID_PARAMETER}, got {code:?}"
        );
        let expected = unsupported_parameter_refusal(row.member);
        let message = refusal_message(&answered).unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        let after = get_mapping(&router, &queue_uuid).await.json();
        assert_eq!(
            after, before,
            "case {case:?}: a refused update leaves the mapping exactly as it was, got {after} \
             instead of {before}"
        );
    }

    // The mapping is still live: the update it DOES admit is accepted after every refusal.
    let accepted = update_mapping(&router, &queue_uuid, &json!({ "BatchSize": 7 })).await;
    assert_eq!(
        accepted.status,
        202,
        "the queue mapping must still take an update it admits, got {} {}",
        accepted.status,
        accepted.text()
    );
    assert_eq!(
        accepted.json().get("BatchSize").cloned(),
        Some(json!(7)),
        "the accepted update must report the batch size it stated, got {}",
        accepted.text()
    );

    // And the same option on a mapping the model documents it for is accepted and reported.
    let stream_update = json!({ BISECT_BATCH: true, MAXIMUM_RETRY_ATTEMPTS: 4 });
    let answered = update_mapping(&router, &stream_uuid, &stream_update).await;
    assert_eq!(
        answered.status,
        202,
        "a data-stream mapping takes the error-handling options, got {} {}",
        answered.status,
        answered.text()
    );
    assert_reports(
        "a data-stream mapping updated with the error-handling options",
        "the update",
        &answered.json(),
        &stream_update,
    );
    let fetched = get_mapping(&router, &stream_uuid).await;
    assert_reports(
        "a data-stream mapping updated with the error-handling options",
        "the read-back",
        &fetched.json(),
        &stream_update,
    );
}
