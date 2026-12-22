// SPDX-License-Identifier: CC0-1.0

//! What a client SEES on the DEAD-LETTER QUEUE of a source whose event source mapping reads its
//! function's report of which messages of a batch failed: the messages the report leaves behind
//! are moved there by the source queue's own `RedrivePolicy`, each carrying the body and the
//! message attributes it was sent with and naming the queue it was moved out of.
//!
//! RULE under test, in one sentence: a mapping whose `FunctionResponseTypes` asks for that report
//! leaves exactly the messages the report NAMES on its source queue and deletes the rest, and a
//! report that cannot be read — an `itemIdentifier` that is empty, or one that names no message
//! of the batch — leaves the WHOLE batch there; whatever the source queue's `RedrivePolicy`
//! allows is then spent on each message left behind, and the move that follows hands the
//! dead-letter target the message as it was sent (its `Body` and every `MessageAttributes` entry
//! with the `DataType` the sender gave it) with the ARN of the queue it was moved out of reported
//! as `DeadLetterQueueSourceArn`.
//!
//! What grounds it: `FunctionResponseTypes` is "a list of current response type enums applied to
//! the event source mapping", whose one value — `smithy_query(query = "shape", shape =
//! "FunctionResponseType")` — is `ReportBatchItemFailures`; `maxReceiveCount` is "the number of
//! times a message is delivered to the source queue before being moved to the dead-letter queue"
//! (`RedrivePolicy`), and a delivery a mapping's poller makes counts exactly as a client's
//! `ReceiveMessage` does. `DeadLetterQueueSourceArn` is the Amazon SQS message system attribute
//! naming the source queue a message was dead-lettered from, and a message's `MessageAttributes`
//! are the sender's own, which no consumer and no move rewrites.
//!
//! The rows differ along what the rule generalises over — the FORM of the report the function
//! returns: one naming a message of the batch (so the batch is split, and only the named message
//! is left for the policy to spend), one whose single `itemIdentifier` is EMPTY, and one naming
//! an identifier no message of the batch carries (the last two being the reports that cannot be
//! read, so the whole batch is left). Every row drives real HTTP requests through the production
//! `MultiServiceRouter` with Lambda, Amazon SQS and CloudWatch Logs on ONE engine and runs a real
//! `python3.12` handler, exactly as `core/router` assembles them.
//!
//! What the neighbours pin and this suite does not repeat:
//! `sqs_event_source_partial_batch_redrive` drives how many DELIVERIES a named message gets before
//! the move and the twin arm whose mapping asks for no report at all, and
//! `event_source_mapping_batch_item_failures` tables the report READING itself. What only this one
//! reaches is the far end of the chain: what the dead-letter queue is HANDED for a batch a
//! partial-batch report left behind, and that a report nobody can read sends the whole batch the
//! same way.
//!
//! Nothing waits a span of its own choosing: the state each row needs is waited for by looking
//! again until it holds ([`WATCH_BUDGET`] is only the backstop against a chain that never gets
//! there), so no assertion depends on how fast the host runs.
//!
//! The suite RUNS handlers, so it takes this target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::execution::{
    HOST_WAIT_CEILING, PERMIT_WAIT,
};
use service_com_amazonaws_lambda_awsgirapiservice::state::REPORT_BATCH_ITEM_FAILURES;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{
    call_sqs, create_queue, create_running_function, given_enabled_mapping, messages_held,
    queue_message_counts, send_attributed_message, LOOK_AGAIN,
};
use crate::sqs_event_source_log_delivery::emulator;

/// How long every source queue below hides a delivered message for, and the `Timeout` of the
/// function they all map onto: Lambda accepts a queue mapping only while the queue's
/// `VisibilityTimeout` is at least the function's `Timeout`, so the two are one span here. It is
/// the span the neighbouring suite over the same redrive uses
/// (`sqs_event_source_partial_batch_redrive`): well above what a handler returning one document
/// needs even on a host running every other suite of the workspace beside it, so an attempt is
/// never cut short by it, and short enough that a row waits seconds rather than minutes for the
/// message a report left behind to come back.
const VISIBILITY_TIMEOUT: i64 = 10;

/// "The number of times a message is delivered to the source queue before being moved to the
/// dead-letter queue" every row's `RedrivePolicy` allows: one, so a message a report left behind
/// is moved once the one delivery the mapping already made is spent.
const MAX_RECEIVE_COUNT: &str = "1";

/// The Amazon SQS message system attribute naming the queue a dead-lettered message was moved out
/// of.
const DEAD_LETTER_SOURCE_ARN: &str = "DeadLetterQueueSourceArn";

/// The marker a body carries to be one the handler names in its report, when the report it
/// returns is one that CAN be read. Nothing in the emulator reads it: the handler reads it off
/// the record's own body.
const POISON: &str = "reject-";

/// The name suffix of the source queue whose batches the handler answers with an EMPTY
/// `itemIdentifier`, and the one whose batches it answers with an identifier no message carries.
/// ONE spelling of each, bound into the handler's source and into the queue names below.
const EMPTY_REPORT_SUFFIX: &str = "-empty";
/// See [`EMPTY_REPORT_SUFFIX`].
const UNMATCHED_REPORT_SUFFIX: &str = "-unmatched";

/// The identifier the handler returns for the queue above: a well-formed message id that names no
/// message of any batch, so the report is one that cannot be read.
const UNMATCHED_IDENTIFIER: &str = "00000000-0000-0000-0000-000000000000";

/// The one message attribute every message below is sent with, and the `DataType` it is sent
/// under — "Amazon SQS supports the following logical data types: String, Number, and Binary"
/// (`smithy_query(query = "doc", shape = "MessageAttributeValue")`).
const TRACER: &str = "tracer";
/// See [`TRACER`].
const TRACER_TYPE: &str = "String";

/// How long a row watches for the state the clock owes it — the mapping's passes, the invocation,
/// the lapse of the hold the delivery took and the move to the dead-letter queue — before it is a
/// failure.
///
/// PATIENCE, not a weakened expectation: every assertion below is unchanged. The bound is taken
/// from what the EMULATOR itself allows ONE attempt rather than picked here — the wait for a share
/// of the run capacity ([`PERMIT_WAIT`]) and the wait for the run's own answer
/// ([`HOST_WAIT_CEILING`]) — with room for the hold a row waits out, because a whole-workspace run
/// shares its cores with every other suite.
const WATCH_BUDGET: Duration = PERMIT_WAIT
    .saturating_add(HOST_WAIT_CEILING)
    .saturating_add(Duration::from_secs(60));

/// The handler every row runs: it answers each batch with the report the SOURCE QUEUE of that
/// batch asks for, read off the record's own `eventSourceARN`, so one function serves every row.
fn reporting_handler() -> String {
    format!(
        r#"
EMPTY_SUFFIX = "{EMPTY_REPORT_SUFFIX}"
UNMATCHED_SUFFIX = "{UNMATCHED_REPORT_SUFFIX}"
UNMATCHED_IDENTIFIER = "{UNMATCHED_IDENTIFIER}"
POISON = "{POISON}"


def lambda_handler(event, context):
    records = event["Records"]
    if not records:
        raise ValueError("a batch was handed over holding no record")
    for record in records:
        if record["eventSource"] != "aws:sqs":
            raise ValueError("eventSource is " + repr(record["eventSource"]))
        if not record["messageId"]:
            raise ValueError("a record carries no messageId")
    queue = records[0]["eventSourceARN"].rsplit(":", 1)[-1]
    if queue.endswith(EMPTY_SUFFIX):
        return {{"batchItemFailures": [{{"itemIdentifier": ""}}]}}
    if queue.endswith(UNMATCHED_SUFFIX):
        return {{"batchItemFailures": [{{"itemIdentifier": UNMATCHED_IDENTIFIER}}]}}
    return {{
        "batchItemFailures": [
            {{"itemIdentifier": record["messageId"]}}
            for record in records
            if record["body"].startswith(POISON)
        ]
    }}
"#
    )
}

/// One row: the report form its source queue's batches are answered with, and which of the two
/// bodies it sends have to end up on its dead-letter queue.
struct Row {
    case: &'static str,
    /// The suffix of this row's source queue name, which is what the handler reads the report
    /// form off and what keeps the rows' queues apart.
    suffix: &'static str,
    /// The bodies the dead-letter queue has to hold, in no particular order.
    dead_lettered: &'static [&'static str],
}

/// The bodies every row sends to its source queue: one the handler's readable report names, and
/// one it leaves out.
const SENT: [&str; 2] = ["reject-poison", "accept-handled"];

/// The catalog: the three forms a report takes, which is what the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a report naming one message of the batch",
            suffix: "-named",
            dead_lettered: &["reject-poison"],
        },
        Row {
            case: "a report whose only itemIdentifier is empty",
            suffix: EMPTY_REPORT_SUFFIX,
            dead_lettered: &["reject-poison", "accept-handled"],
        },
        Row {
            case: "a report naming an identifier no message of the batch carries",
            suffix: UNMATCHED_REPORT_SUFFIX,
            dead_lettered: &["reject-poison", "accept-handled"],
        },
    ]
}

/// The `tracer` value the message whose body is `body` is sent with: one value per body, so a
/// message that reached the dead-letter queue carrying another body's attribute fails here.
fn tracer_of(body: &str) -> String {
    format!("traced-{body}")
}

/// Every message the queue `url` addresses hands over right now, keyed by body, with the whole
/// message as the queue reports it: its `MessageAttributes` and every message system attribute
/// (`All` "returns all values").
///
/// Read with a zero hold, so a later look is handed the same messages again rather than waiting
/// one out — this is a reader of what the queue HOLDS, which is what a row waits for.
async fn held_messages(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
) -> BTreeMap<String, Value> {
    let (status, answered) = call_sqs(
        router,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "VisibilityTimeout": 0,
            "MessageAttributeNames": ["All"],
            "MessageSystemAttributeNames": ["All"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ReceiveMessage to answer 200, got {status} {answered}"
    );
    answered["Messages"]
        .as_array()
        .map(|messages| {
            messages
                .iter()
                .map(|message| {
                    (
                        message["Body"].as_str().unwrap_or_default().to_string(),
                        message.clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: the messages a partial-batch report leaves on its source queue — the ones it NAMES, or
/// every one of them when the report cannot be read — are moved to the queue's
/// `deadLetterTargetArn` once its `maxReceiveCount` is spent, each carrying the body and message
/// attributes it was sent with and naming the queue it was moved out of; the messages the report
/// left out are deleted and reach no dead-letter queue at all.
#[tokio::test]
async fn a_partial_batch_report_hands_the_dead_letter_queue_what_it_left_behind() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let router = emulator();
    let function = "esm-report-dead-letters";
    create_running_function(
        &router,
        "the function every row maps onto",
        function,
        &reporting_handler(),
        VISIBILITY_TIMEOUT,
        &json!({}),
    )
    .await;

    // Every row's queues, messages and mapping are put in place first, so the rows wait out ONE
    // hold between them rather than one each.
    let rows = rows();
    let mut wiring: Vec<(String, String, String)> = Vec::new();
    for row in &rows {
        let case = row.case;
        let base = format!("esm-report-dlq{}", row.suffix);
        // The dead-letter queue first: the source queue's policy names it, so it has to exist
        // before that policy is accepted.
        let (dead_letter_url, dead_letter_arn) =
            create_queue(&router, case, &format!("{base}-target"), &json!({})).await;
        let (source_url, source_arn) = create_queue(
            &router,
            case,
            &base,
            &json!({
                "VisibilityTimeout": VISIBILITY_TIMEOUT.to_string(),
                "RedrivePolicy": json!({
                    "deadLetterTargetArn": dead_letter_arn,
                    "maxReceiveCount": MAX_RECEIVE_COUNT,
                })
                .to_string(),
            }),
        )
        .await;
        for body in SENT {
            send_attributed_message(
                &router,
                case,
                &source_url,
                body,
                &json!({
                    TRACER: { "StringValue": tracer_of(body), "DataType": TRACER_TYPE },
                }),
            )
            .await;
        }
        let _uuid = given_enabled_mapping(
            &router,
            case,
            &json!({
                "FunctionName": function,
                "EventSourceArn": source_arn,
                "BatchSize": 10,
                "Enabled": true,
                "FunctionResponseTypes": [REPORT_BATCH_ITEM_FAILURES],
            }),
        )
        .await;
        wiring.push((source_url, source_arn, dead_letter_url));
    }

    // One state, waited for across every row: each source queue has let go of both its messages —
    // the ones the report left out because the mapping deleted them, the ones it left behind
    // because the queue moved them — and each dead-letter queue holds exactly as many messages as
    // its row's report left behind.
    let deadline = Instant::now() + WATCH_BUDGET;
    loop {
        let mut settled = true;
        let mut reading: Vec<String> = Vec::new();
        for (row, (source_url, _, dead_letter_url)) in rows.iter().zip(&wiring) {
            let counts = queue_message_counts(&router, row.case, source_url).await;
            let held = held_messages(&router, row.case, dead_letter_url).await;
            reading.push(format!(
                "{:?}: the source holds {counts:?} as (visible, in flight, delayed) and the \
                 dead-letter queue holds {:?}",
                row.case,
                held.keys().collect::<Vec<_>>()
            ));
            if messages_held(counts) != 0 || held.len() != row.dead_lettered.len() {
                settled = false;
            }
        }
        if settled {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "expected every source queue to let both its messages go and each dead-letter queue \
             to hold what its report left behind; {}",
            reading.join("; ")
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }

    // And what each dead-letter queue holds is the message as it was SENT, naming the queue it was
    // moved out of.
    for (row, (source_url, source_arn, dead_letter_url)) in rows.iter().zip(&wiring) {
        let case = row.case;
        let held = held_messages(&router, case, dead_letter_url).await;
        let bodies: Vec<&str> = held.keys().map(String::as_str).collect();
        let mut expected: Vec<&str> = row.dead_lettered.to_vec();
        expected.sort_unstable();
        assert_eq!(
            bodies, expected,
            "case {case:?}: the dead-letter queue must hold exactly the messages the report left \
             behind, got {bodies:?}"
        );
        for body in row.dead_lettered {
            let message = held
                .get(*body)
                .unwrap_or_else(|| panic!("case {case:?}: {body:?} was just read back"));
            let tracer = message["MessageAttributes"][TRACER].clone();
            assert_eq!(
                tracer,
                json!({ "StringValue": tracer_of(body), "DataType": TRACER_TYPE }),
                "case {case:?}: {body:?} must carry the message attribute it was sent with, got \
                 {tracer} in {message}"
            );
            let named = message["Attributes"][DEAD_LETTER_SOURCE_ARN].as_str();
            assert_eq!(
                named,
                Some(source_arn.as_str()),
                "case {case:?}: {body:?} must name the queue it was moved out of, got {named:?} \
                 in {message}"
            );
        }
        // The complement, read where a client reads it: a message the report left OUT is gone from
        // the source queue and reached no dead-letter queue, so it was deleted and not moved.
        let counts = queue_message_counts(&router, case, source_url).await;
        assert_eq!(
            messages_held(counts),
            0,
            "case {case:?}: the source queue must hold nothing once the report's messages were \
             deleted and the rest moved, got {counts:?} as (visible, in flight, delayed)"
        );
    }
}
