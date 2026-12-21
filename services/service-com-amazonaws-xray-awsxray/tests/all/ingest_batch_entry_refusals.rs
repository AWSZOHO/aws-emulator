// SPDX-License-Identifier: CC0-1.0

//! What `PutTraceSegments` reports PER ENTRY for a batch member it cannot process — end to
//! end over the wire (the `Xray` harness in [`super::xray_wire`]).
//!
//! The rules under test:
//!
//! * a batch member that carries NO DOCUMENT — a JSON null where a document was to be, or
//!   text with no content — is reported as its own `UnprocessedTraceSegments` entry with the
//!   code `MissingContent` and no `Id`, in the place the request put it, while every document
//!   beside it is ingested and the call answers 200. The batch is never refused as a whole
//!   for something about one of its members: reporting each refused document is the whole of
//!   this operation's partial-failure contract;
//! * a member the operation documents as required that the document supplies NO VALUE for is
//!   reported as `Missing<Member>` — whether the member is absent, null, or carries a value
//!   of a JSON type that member is not read in, all three of which leave the service with no
//!   value for it — while a value READ as the type it documents and then unusable is
//!   `Invalid<Member>`.
//!
//! Each rule is checked over a table whose rows differ along what it generalises over: which
//! member is at fault and in which way, the JSON type the value carries, where the refused
//! member sits in the batch, and what the batch carries beside it.

use serde_json::{json, Value};

use service_com_amazonaws_xray_awsxray::state::INVALID_SEGMENT_MESSAGE_PREFIX;

use super::xray_wire::{array, root_document, trace_id, Answer, Xray};

/// The instants every document below carries: an interval in the past, read from no clock, so
/// what a case asserts follows from the documents alone.
const STARTED: f64 = 1_700_000_300.0;
const ENDED: f64 = 1_700_000_301.0;

/// The code X-Ray gives a batch member that carries no document at all.
const MISSING_CONTENT: &str = "MissingContent";

/// The `UnprocessedTraceSegment` entries of one answer, as (`Id`, `ErrorCode`, `Message`).
fn entries(answer: &Answer) -> Vec<(Option<&str>, Option<&str>, Option<&str>)> {
    array(&answer.body, "UnprocessedTraceSegments")
        .iter()
        .map(|value| {
            (
                value.get("Id").and_then(Value::as_str),
                value.get("ErrorCode").and_then(Value::as_str),
                value.get("Message").and_then(Value::as_str),
            )
        })
        .collect()
}

/// The `Message` X-Ray states beside `code` for a document it read as a segment.
fn message_for(code: &str) -> String {
    format!("{INVALID_SEGMENT_MESSAGE_PREFIX}{code}")
}

/// Whether the store holds the trace `trace`, read back through `BatchGetTraces`.
async fn holds(xray: &Xray, trace: &str) -> bool {
    let read = xray.batch_get(std::slice::from_ref(&trace.to_string()), None).await;
    assert_eq!(
        read.status, 200,
        "reading {trace:?} back must succeed, got {read:?}"
    );
    !array(&read.body, "Traces").is_empty()
}

/// RULE: a batch member carrying no document is reported for the content it does not carry,
/// in the place the request put it, and the documents beside it are ingested.
///
/// The rows differ in how the member states nothing (a JSON null, empty text, text that is
/// nothing but whitespace), where it sits in the batch, and how many such members there are.
#[tokio::test]
async fn a_batch_member_with_no_document_is_reported_as_missing_content() {
    // (case, the batch as the request states it, the traces whose documents must land)
    let rows: Vec<(&str, Vec<Value>, Vec<u32>, usize)> = vec![
        (
            "a null between two documents",
            vec![
                json!(document(701, "9ab0000000000701")),
                Value::Null,
                json!(document(702, "9ab0000000000702")),
            ],
            vec![701, 702],
            1,
        ),
        (
            "a null first in the batch",
            vec![Value::Null, json!(document(703, "9ab0000000000703"))],
            vec![703],
            1,
        ),
        (
            "a null last in the batch",
            vec![json!(document(704, "9ab0000000000704")), Value::Null],
            vec![704],
            1,
        ),
        (
            "two nulls around a document",
            vec![
                Value::Null,
                json!(document(705, "9ab0000000000705")),
                Value::Null,
            ],
            vec![705],
            2,
        ),
        (
            "empty text where a document was to be",
            vec![json!(""), json!(document(706, "9ab0000000000706"))],
            vec![706],
            1,
        ),
        (
            "text that is nothing but whitespace",
            vec![json!("  \n"), json!(document(707, "9ab0000000000707"))],
            vec![707],
            1,
        ),
    ];

    for (case, batch, landed, missing) in rows {
        let xray = Xray::new();
        // Sent as BYTES: a member stating null is not a value an SDK's own parameter
        // validation would send, and it is the member under test.
        let body = json!({ "TraceSegmentDocuments": batch }).to_string();
        let put = xray.call_raw("/TraceSegments", &body).await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: a member carrying no document must not fail the call, got {put:?}"
        );
        let answered = entries(&put);
        let expected: Vec<(Option<&str>, Option<&str>, Option<&str>)> = (0..missing)
            .map(|_| (None, Some(MISSING_CONTENT), Some(MISSING_CONTENT_MESSAGE)))
            .collect();
        assert_eq!(
            answered, expected,
            "case {case:?}: expected one {MISSING_CONTENT} entry per member with no document, \
             got {answered:?}"
        );
        // The entry STATES its `Id`, as an explicit null: the document it is about named no
        // entity, which is what a sender reconciling its batch reads there.
        for entry in array(&put.body, "UnprocessedTraceSegments") {
            assert_eq!(
                entry.get("Id"),
                Some(&Value::Null),
                "case {case:?}: the entry must state Id as an explicit null, got {entry}"
            );
        }
        for trace in landed.iter().map(|n| trace_id(*n)) {
            assert!(
                holds(&xray, &trace).await,
                "case {case:?}: the document beside it must be ingested, yet {trace:?} is not \
                 held"
            );
        }
    }
}

/// The `Message` beside the `MissingContent` code, as this service states it.
const MISSING_CONTENT_MESSAGE: &str = "Invalid segment. ErrorCode: MissingContent";

/// One complete segment document under the trace `n`, keyed under `id`.
fn document(n: u32, id: &str) -> String {
    root_document(id, &trace_id(n), "svc", STARTED, Some(ENDED)).to_string()
}

/// RULE: a required member the document supplies no value for is `Missing<Member>`, whatever
/// JSON type the value carries, and a value read as the type the member documents and then
/// not of its documented form is `Invalid<Member>` — one entry per document, whatever else
/// the batch carries.
///
/// The rows differ in which member is at fault, the JSON type its value carries, and whether
/// the fault is "no value for this member" or "a value that is not one this member admits".
#[tokio::test]
async fn a_member_with_no_value_of_its_own_type_is_reported_as_missing() {
    let xray = Xray::new();

    type Spoil = fn(&mut Value);
    // (case, the code due, how the complete document is spoiled)
    let rows: Vec<(&str, &str, Spoil)> = vec![
        // No value for the member: the three ways a document supplies none.
        ("trace_id absent", "MissingTraceId", |document| {
            drop_member(document, "trace_id");
        }),
        ("trace_id null", "MissingTraceId", |document| {
            document["trace_id"] = Value::Null;
        }),
        ("a numeric trace_id", "MissingTraceId", |document| {
            document["trace_id"] = json!(1_581_237_105_u64);
        }),
        ("a trace_id carrying an object", "MissingTraceId", |document| {
            document["trace_id"] = json!({ "Root": "1-581cf771-a006649127e371903a2de979" });
        }),
        ("a numeric name", "MissingName", |document| {
            document["name"] = json!(7);
        }),
        ("a boolean id", "MissingId", |document| {
            document["id"] = json!(true);
        }),
        ("a start_time carried as text", "MissingStartTime", |document| {
            document["start_time"] = json!("1700000300");
        }),
        ("an end_time carried as text", "MissingEndTime", |document| {
            document["end_time"] = json!("1700000301");
        }),
        // A value of the member's own type that is not one the member admits: the three
        // malformed spellings of a trace id, and an instant no trace could be recorded at.
        (
            "a trace_id upper-cased throughout",
            "InvalidTraceId",
            |document| {
                document["trace_id"] = json!("1-581CF771-A006649127E371903A2DE979");
            },
        ),
        ("a trace_id with no field separators", "InvalidTraceId", |document| {
            document["trace_id"] = json!("1581cf771a006649127e371903a2de979");
        }),
        ("a trace_id of another version", "InvalidTraceId", |document| {
            document["trace_id"] = json!("2-581cf771-a006649127e371903a2de979");
        }),
        ("an id that is not 16 hex digits", "InvalidId", |document| {
            document["id"] = json!("9ab01");
        }),
        (
            "a start_time further from the epoch than a trace can be recorded at",
            "InvalidStartTime",
            |document| {
                document["start_time"] = json!(1e300_f64);
            },
        ),
    ];

    // The whole batch at once: each document is judged on its own, so a batch of nothing but
    // defective documents answers one entry for each, in the order they were sent.
    let mut documents: Vec<String> = Vec::new();
    let mut expected: Vec<(Option<String>, String, String)> = Vec::new();
    for (index, (_, code, spoil)) in rows.iter().enumerate() {
        let position = u32::try_from(index).expect("the index fits");
        let id = format!("9ab000000000{index:04x}");
        let mut document = root_document(&id, &trace_id(720 + position), "svc", STARTED, Some(ENDED));
        spoil(&mut document);
        let keyed = document
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string);
        documents.push(document.to_string());
        expected.push((keyed, (*code).to_string(), message_for(code)));
    }

    let put = xray.put_segments(&documents).await;
    assert_eq!(
        put.status, 200,
        "a batch of defective documents must still answer 200, got {put:?}"
    );
    let answered = entries(&put);
    assert_eq!(
        answered.len(),
        rows.len(),
        "one refusal per sent document is expected, got {answered:?}"
    );
    for ((row, got), due) in rows.iter().zip(&answered).zip(&expected) {
        assert_eq!(
            (got.0, got.1, got.2),
            (
                due.0.as_deref(),
                Some(due.1.as_str()),
                Some(due.2.as_str())
            ),
            "case {:?}: expected Id {:?} with ErrorCode {:?} and Message {:?}, got {got:?}",
            row.0,
            due.0,
            due.1,
            due.2
        );
    }

    // Nothing was stored for any of them.
    for position in 0..u32::try_from(rows.len()).expect("the count fits") {
        let trace = trace_id(720 + position);
        assert!(
            !holds(&xray, &trace).await,
            "a refused document must store nothing, yet {trace:?} is held"
        );
    }
}

/// Remove `member` from a document a row is spoiling.
fn drop_member(document: &mut Value, member: &str) {
    document
        .as_object_mut()
        .expect("a segment document is a JSON object")
        .remove(member);
}
