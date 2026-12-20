// SPDX-License-Identifier: CC0-1.0

//! The X-Ray TRACE HEADER a publication carries travels onto the DEAD LETTER of a
//! delivery that failed, end to end over the wire through the real
//! `MultiServiceRouter` with Amazon SQS beside EventBridge on one engine — so the
//! header is read back where a consumer of a dead-letter queue reads it: as the
//! message system attribute of the parked copy.
//!
//! The RULE asserted here: `PutEventsRequestEntry$TraceHeader` is "an X-Ray trace
//! header, which is an http header (`X-Amzn-Trace-Id`) that contains the trace-id
//! associated with the event", so the header travels with the event onto EVERY
//! Amazon SQS message EventBridge writes for it — the delivery to a queue target
//! and the dead letter of a delivery that failed alike — as that message's
//! `AWSTraceHeader` system attribute ("currently, the only supported message
//! system attribute is `AWSTraceHeader`", `SendMessage$MessageSystemAttributes`),
//! so a dead letter can be stitched back to the trace that produced it. Text that
//! names no trace is not a trace header: the entry is published all the same — the
//! header says nothing about whether the event is publishable — and the dead
//! letter carries it NOWHERE, neither as the attribute nor inside the parked
//! envelope, rather than carrying text no consumer can read as a trace. The
//! header is a property of the publication rather than a member of the event, so
//! it never reaches the envelope at all.
//!
//! The rows span the class rather than the recorded case: they differ along what
//! the entry carries (no header, the documented tracing-header forms, and every
//! shape of text that is not one — no field at all, a `Root` that is not a trace
//! id, a trace id of the wrong length) and along WHICH delivery failed — a queue
//! target that granted this service nothing, whose dead letter is written from the
//! batched send's answer, and a state-machine target naming a role this service
//! cannot assume, whose dead letter is written from the invocation's own refusal —
//! because the rule is about the dead letter, not about the step that produced it.
//!
//! The harness (the router with EventBridge, Amazon SQS, Step Functions, IAM and
//! CloudWatch on one engine, and the rule/queue/role fixtures) is
//! `tests/all/target_dispatch.rs`'s.

use serde_json::{json, Value};

use crate::target_dispatch::{
    emulator, events, given_queue, given_queue_with_policy, given_role, given_rule,
    given_state_machine, sqs, Emulator, DETAIL_TYPE, SOURCE,
};

/// The system attribute name Amazon SQS publishes a trace header under. Source:
/// `SendMessage$MessageSystemAttributes` ("the only supported message system
/// attribute is `AWSTraceHeader`"), stated here rather than imported so a wrong
/// name in the implementation cannot make a row pass.
const TRACE_ATTRIBUTE: &str = "AWSTraceHeader";

/// The dead-letter attribute a consumer triages the refusal on, which every row
/// must still carry: the trace header is carried BESIDE the attributes a dead
/// letter already has, not instead of them.
const ERROR_CODE_ATTRIBUTE: &str = "ERROR_CODE";

/// Which target's failed delivery the row parks.
#[derive(Clone, Copy, Debug)]
enum Failing {
    /// A queue target carrying no resource policy at all, so Amazon SQS refuses
    /// the send: the dead letter is written from the batched send's answer.
    QueueGrantingNothing,
    /// A state-machine target naming a role this service cannot assume, so the
    /// invocation is never made: the dead letter is written from that refusal.
    StateMachineWithUntrustedRole,
}

/// Every message waiting on the queue at `url`, with its system attributes and its
/// own attributes asked for by name — a system attribute is reported only when the
/// receive requests it.
async fn parked(emulator: &Emulator, url: &str) -> Vec<Value> {
    let (status, body) = sqs(
        emulator,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "MessageSystemAttributeNames": ["All"],
            "MessageAttributeNames": ["All"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "receive {url}: ReceiveMessage answered {status} {body}"
    );
    body["Messages"].as_array().cloned().unwrap_or_default()
}

/// Publish one matching event, carrying `trace` when the row names one, and
/// answer its `EventId`.
async fn publish(emulator: &Emulator, case: &str, trace: Option<&str>) -> String {
    let mut entry = json!({
        "Source": SOURCE,
        "DetailType": DETAIL_TYPE,
        "Detail": r#"{"orderId":"A-1"}"#,
    });
    if let Some(trace) = trace {
        entry["TraceHeader"] = json!(trace);
    }
    let (status, body) = events(emulator, "PutEvents", &json!({ "Entries": [entry] })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutEvents answered {status} {body}"
    );
    assert_eq!(
        body["FailedEntryCount"],
        json!(0),
        "case {case:?}: PutEvents reported a failed entry: {body}"
    );
    body["Entries"][0]["EventId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no EventId in {body}"))
        .to_string()
}

/// The rule, its undeliverable target and the dead-letter queue the row parks on;
/// answers that queue's url.
async fn given_failing_target(emulator: &Emulator, case: &str, failing: Failing) -> String {
    let (dead_letter_url, dead_letter_arn) = given_queue(emulator, "trace-dead-letters").await;
    let mut target = match failing {
        Failing::QueueGrantingNothing => {
            let (_, arn) = given_queue_with_policy(emulator, "trace-bare-target", None).await;
            json!({ "Id": "t1", "Arn": arn })
        }
        Failing::StateMachineWithUntrustedRole => {
            let arn = given_state_machine(emulator, "trace-flow").await;
            // A role trusting ANOTHER service principal: this service cannot act
            // as it, so the state machine is never started.
            let role = given_role(
                emulator,
                "trace-untrusted",
                "lambda.amazonaws.com",
                Some("states:StartExecution"),
            )
            .await;
            json!({ "Id": "t1", "Arn": arn, "RoleArn": role })
        }
    };
    target["DeadLetterConfig"] = json!({ "Arn": dead_letter_arn });
    given_rule(emulator, "trace-dead-letter", json!([target])).await;
    assert!(
        !dead_letter_url.is_empty(),
        "case {case:?}: the dead-letter queue has no url"
    );
    dead_letter_url
}

/// RULE: the trace header a publication carried reaches the dead letter of a
/// failed delivery as its `AWSTraceHeader` system attribute, and text that is not
/// a trace header reaches it nowhere.
#[tokio::test]
async fn a_dead_letter_carries_the_publications_trace_header() {
    // (case, the entry's TraceHeader, the attribute the dead letter must carry,
    //  which delivery failed)
    let rows: [(&str, Option<&str>, Option<&str>, Failing); 9] = [
        ("no trace header", None, None, Failing::QueueGrantingNothing),
        (
            // The form X-Ray documents for a tracing header: a `Root` field
            // holding `<version>-<8 hex>-<24 hex>`, and optional fields beside it.
            "a trace id alone",
            Some("Root=1-5759e988-bd862e3fe1be46a994272793"),
            Some("Root=1-5759e988-bd862e3fe1be46a994272793"),
            Failing::QueueGrantingNothing,
        ),
        (
            "a trace header naming a parent segment and its sampling decision",
            Some("Root=1-67891233-abcdef012345678912345678;Parent=53995c3f42cd8ad8;Sampled=1"),
            Some("Root=1-67891233-abcdef012345678912345678;Parent=53995c3f42cd8ad8;Sampled=1"),
            Failing::QueueGrantingNothing,
        ),
        (
            // Whatever a well-formed header's fields say is what the dead letter
            // carries: the header is carried, not interpreted.
            "a trace header carrying a field of its own",
            Some("Root=1-00000000-000000000000000000000000;Tenant=alpha"),
            Some("Root=1-00000000-000000000000000000000000;Tenant=alpha"),
            Failing::QueueGrantingNothing,
        ),
        // Text that names no trace is not a trace header, so nothing is carried.
        (
            "text carrying no field at all",
            Some("not-a-trace-header"),
            None,
            Failing::QueueGrantingNothing,
        ),
        (
            "a Root that is not a trace id",
            Some("Root=not-a-trace-id"),
            None,
            Failing::QueueGrantingNothing,
        ),
        (
            "a trace id of the wrong length",
            Some("Root=1-5759e988-bd862e3fe1be46a9942727"),
            None,
            Failing::QueueGrantingNothing,
        ),
        // The same two verdicts on a delivery that failed for an entirely
        // different reason, which the dead letter is no different for.
        (
            "a sampled header on a target whose role cannot be assumed",
            Some("Root=1-6b22f198-8094564be5cf42bb894c8b30;Sampled=1"),
            Some("Root=1-6b22f198-8094564be5cf42bb894c8b30;Sampled=1"),
            Failing::StateMachineWithUntrustedRole,
        ),
        (
            "a malformed header on a target whose role cannot be assumed",
            Some("Root=1-5759e988-zzzzzzzzzzzzzzzzzzzzzzzz"),
            None,
            Failing::StateMachineWithUntrustedRole,
        ),
    ];

    for (case, published, expected, failing) in rows {
        let emulator = emulator();
        let dead_letter_url = given_failing_target(&emulator, case, failing).await;

        let event_id = publish(&emulator, case, published).await;

        let letters = parked(&emulator, &dead_letter_url).await;
        assert_eq!(
            letters.len(),
            1,
            "case {case:?}: expected exactly one dead letter, got {letters:?}"
        );
        let letter = &letters[0];
        let carried = letter["Attributes"][TRACE_ATTRIBUTE].as_str();
        assert_eq!(
            carried, expected,
            "case {case:?}: expected the dead letter's {TRACE_ATTRIBUTE} to be {expected:?}, \
             got {carried:?} in {:?}",
            letter["Attributes"]
        );
        // The dead letter still reports WHY the delivery failed: the trace header
        // travels beside those attributes rather than in place of them.
        let class = letter["MessageAttributes"][ERROR_CODE_ATTRIBUTE]["StringValue"].as_str();
        assert!(
            class.is_some_and(|class| !class.is_empty()),
            "case {case:?}: expected the dead letter to still carry {ERROR_CODE_ATTRIBUTE}, \
             got {letter:?}"
        );
        // The parked copy is the event itself: the header is a property of the
        // publication, so it is in no member of the envelope.
        let body = letter["Body"].as_str().unwrap_or_default().to_string();
        let envelope: Value = serde_json::from_str(&body)
            .unwrap_or_else(|error| panic!("case {case:?}: the parked body is not JSON ({error})"));
        assert_eq!(
            envelope["id"].as_str(),
            Some(event_id.as_str()),
            "case {case:?}: expected the parked envelope to be the published event, got {envelope}"
        );
        assert!(
            envelope.get("TraceHeader").is_none() && envelope.get("trace-header").is_none(),
            "case {case:?}: the trace header is not a member of the event, got {envelope}"
        );
        // Text that is not a trace header reaches the dead letter NOWHERE — not in
        // the attribute, and not anywhere in the message either.
        if expected.is_none() {
            if let Some(published) = published {
                assert!(
                    !letter.to_string().contains(published),
                    "case {case:?}: expected {published:?} to reach the dead letter nowhere, \
                     got {letter:?}"
                );
            }
        }
    }
}
