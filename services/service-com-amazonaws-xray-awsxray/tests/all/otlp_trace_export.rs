// SPDX-License-Identifier: CC0-1.0

//! The OpenTelemetry protocol's trace export, served at `POST /v1/traces` — end to end over
//! the wire (the `Xray` harness in [`super::xray_wire`]), in the protocol an exporter speaks.
//!
//! The rules under test:
//!
//! * the endpoint serves the export: a batch of spans posted as the protocol's own protobuf
//!   message is answered HTTP 200 with an `ExportTraceServiceResponse`, never with a routing
//!   failure;
//! * an exported span becomes the segment it records — the same ingest `PutTraceSegments`
//!   performs — so the trace it belongs to is read back through `BatchGetTraces` under the
//!   trace id X-Ray's own documentation gives for a W3C one, with the service its resource
//!   named and the instants the span carried;
//! * the export asks for `xray:PutTraceSegments`, the ingest it performs: a caller granted
//!   that action is served and one whose policies do not grant it is refused HTTP 403
//!   `AccessDeniedException` with IAM's wording, having ingested nothing;
//! * a partially accepted export is reported as the protocol has a receiver report one — the
//!   count of spans it did not take in `partial_success.rejected_spans` — rather than by
//!   failing the whole export.
//!
//! The tables span what the rules generalise over: how many resources, scopes and spans one
//! export carries, whether a span is closed or still open, whether it is parented on another,
//! and whether the caller's policies grant the ingest.

use opentelemetry_proto::tonic::collector::trace::v1::{
    ExportTraceServiceRequest, ExportTraceServiceResponse,
};
use opentelemetry_proto::tonic::common::v1::{any_value, AnyValue, KeyValue};
use opentelemetry_proto::tonic::resource::v1::Resource;
use opentelemetry_proto::tonic::trace::v1::{ResourceSpans, ScopeSpans, Span};
use prost::Message as _;
use serde_json::{json, Value};

use super::identity_authorization::{
    allow, emulator_with_identity, given_user_key, given_user_policy, not_authorized, user_arn,
    Refusal, ACCESS_DENIED_STATUS, ACTION_PREFIX, USER_KEY_ID,
};
use super::xray_wire::{array, RawAnswer, Xray, DEFAULT_ACCESS_KEY_ID};

/// The route the protocol's trace export is posted to, and the media type it travels in.
const EXPORT_PATH: &str = "/v1/traces";
const PROTOBUF: &str = "application/x-protobuf";

/// An export addressing no destination of its own.
const NO_HEADERS: &[(&str, &str)] = &[];

/// The headers an exporter addresses a destination log group with, which are the ones
/// CloudWatch Logs' own OTLP endpoint takes.
const LOG_GROUP_HEADER: &str = "x-aws-log-group";
const LOG_STREAM_HEADER: &str = "x-aws-log-stream";

/// The action an export asks for: the ingest it performs.
const EXPORT_ACTION: &str = "PutTraceSegments";

/// How many spans one export may carry: the ingest's own maximum for a batch of documents,
/// read from the service's own statement of it so this suite cannot drift from it.
const MAX_SPANS_PER_EXPORT: usize =
    service_com_amazonaws_xray_awsxray::state::MAX_SEGMENT_DOCUMENTS_PER_CALL;

/// The instants the spans below carry, in the nanoseconds the protocol counts them in.
const STARTED_NANOS: u64 = 1_700_000_400_000_000_000;
const ENDED_NANOS: u64 = 1_700_000_401_500_000_000;

/// One span of `trace`, identified by `span_id` and closed at `ended` (0 for a span the
/// exporter sent before it closed).
fn span(trace: [u8; 16], span_id: [u8; 8], parent: Vec<u8>, ended: u64) -> Span {
    Span {
        trace_id: trace.to_vec(),
        span_id: span_id.to_vec(),
        parent_span_id: parent,
        name: "handler".to_string(),
        start_time_unix_nano: STARTED_NANOS,
        end_time_unix_nano: ended,
        ..Span::default()
    }
}

/// One export of `spans`, recorded by the service `service_name` names.
fn export(service_name: &str, spans: Vec<Span>) -> Vec<u8> {
    let request = ExportTraceServiceRequest {
        resource_spans: vec![ResourceSpans {
            resource: Some(Resource {
                attributes: vec![KeyValue {
                    key: "service.name".to_string(),
                    value: Some(AnyValue {
                        value: Some(any_value::Value::StringValue(service_name.to_string())),
                    }),
                    ..KeyValue::default()
                }],
                ..Resource::default()
            }),
            scope_spans: vec![ScopeSpans {
                spans,
                ..ScopeSpans::default()
            }],
            ..ResourceSpans::default()
        }],
    };
    let mut body = Vec::new();
    request.encode(&mut body).expect("the export encodes");
    body
}

/// The X-Ray trace id a 16-byte trace id becomes, as X-Ray's own documentation gives it for a
/// W3C one: the first 4 bytes as the time field and the remaining 12 as the unique field.
fn xray_trace_id(trace: [u8; 16]) -> String {
    let hex = |bytes: &[u8]| -> String {
        bytes.iter().fold(String::new(), |mut written, byte| {
            use std::fmt::Write as _;
            let _ = write!(written, "{byte:02x}");
            written
        })
    };
    format!("1-{}-{}", hex(&trace[..4]), hex(&trace[4..]))
}

/// The export response an answer carries, which is the protocol's own message.
fn exported(answer: &RawAnswer) -> ExportTraceServiceResponse {
    assert_eq!(
        answer.content_type.as_deref(),
        Some(PROTOBUF),
        "an export is answered in the protocol it was sent in, got {answer:?}"
    );
    ExportTraceServiceResponse::decode(answer.body.as_slice())
        .expect("the answer is the protocol's own export response")
}

/// `google.rpc.Status`, the message the protocol states a REJECTED export in: an exporter
/// decodes a rejection as this to learn whether to retry or to re-authenticate. Declared here
/// with the field numbers the protocol's own definition assigns, so a rejection is read back
/// with the published layout rather than with the declarations that wrote it.
#[derive(Clone, PartialEq, ::prost::Message)]
struct Status {
    #[prost(int32, tag = "1")]
    code: i32,
    #[prost(string, tag = "2")]
    message: String,
}

/// The rejection an answer carries, as the protocol's own message.
fn rejected(answer: &RawAnswer) -> Status {
    assert_eq!(
        answer.content_type.as_deref(),
        Some(PROTOBUF),
        "a rejection is stated in the protocol the export was sent in, got {answer:?}"
    );
    Status::decode(answer.body.as_slice())
        .expect("the answer is the protocol's own rejection message")
}

/// The canonical `google.rpc.Code` of a refusal: the codes the statuses this endpoint answers
/// map onto (gRPC's own "HTTP to gRPC Status Code Mapping").
const INVALID_ARGUMENT: i32 = 3;
const PERMISSION_DENIED: i32 = 7;

/// RULE: an exported span becomes the segment it records, so the trace it belongs to is read
/// back through `BatchGetTraces` with the service its resource named and the instants it
/// carried — and an export every span of which was accepted reports no partial success.
#[tokio::test]
async fn an_exported_span_becomes_a_readable_trace() {
    let xray = Xray::new();
    let trace: [u8; 16] = [
        0x4e, 0xfa, 0xaf, 0x4d, 0x1e, 0x87, 0x20, 0xb3, 0x95, 0x41, 0x90, 0x19, 0x50, 0x01, 0x9e,
        0xe5,
    ];
    let root: [u8; 8] = [0x9a, 0xb0, 0, 0, 0, 0, 0, 1];
    let child: [u8; 8] = [0x9a, 0xb0, 0, 0, 0, 0, 0, 2];
    let body = export(
        "checkout",
        vec![
            span(trace, root, Vec::new(), ENDED_NANOS),
            span(trace, child, root.to_vec(), ENDED_NANOS),
        ],
    );

    let answered = xray
        .post_bytes(DEFAULT_ACCESS_KEY_ID, EXPORT_PATH, PROTOBUF, NO_HEADERS, body)
        .await;
    assert_eq!(
        answered.status, 200,
        "the export endpoint must serve the export, got {answered:?}"
    );
    let response = exported(&answered);
    assert!(
        response.partial_success.is_none(),
        "every span was accepted, so the export reports no partial success, got {response:?}"
    );

    // The spans are the segments of one trace, read back through the API.
    let id = xray_trace_id(trace);
    let read = xray.batch_get(std::slice::from_ref(&id), None).await;
    assert_eq!(
        read.status, 200,
        "reading the exported trace back must succeed, got {read:?}"
    );
    let traces = array(&read.body, "Traces");
    assert_eq!(
        traces.len(),
        1,
        "the export must be readable as one trace, got {:?}",
        read.body
    );
    let segments = array(&traces[0], "Segments");
    let documents: Vec<Value> = segments
        .iter()
        .map(|segment| {
            segment
                .get("Document")
                .and_then(Value::as_str)
                .map(|document| {
                    serde_json::from_str(document).expect("a stored document is a JSON document")
                })
                .unwrap_or(Value::Null)
        })
        .collect();
    assert_eq!(
        documents.len(),
        1,
        "the exported spans are the one trace tree they record, got {documents:?}"
    );
    let root_document = documents
        .iter()
        .find(|document| document.get("id").and_then(Value::as_str) == Some("9ab0000000000001"))
        .unwrap_or_else(|| panic!("the root span must be stored, got {documents:?}"));
    assert_eq!(
        (
            root_document.get("name").and_then(Value::as_str),
            root_document.get("trace_id").and_then(Value::as_str),
            root_document.get("start_time").and_then(Value::as_f64),
            root_document.get("end_time").and_then(Value::as_f64),
        ),
        (
            Some("checkout"),
            Some(id.as_str()),
            Some(1_700_000_400.0),
            Some(1_700_000_401.5),
        ),
        "the stored segment must carry what the span recorded, got {root_document}"
    );
    // The span recorded under it is the subsegment of its parent, which is how this service
    // assembles a trace's entities for a reader.
    let child_document = array(root_document, "subsegments")
        .iter()
        .find(|document| document.get("id").and_then(Value::as_str) == Some("9ab0000000000002"))
        .unwrap_or_else(|| panic!("the child span must be stored, got {root_document}"))
        .clone();
    assert_eq!(
        (
            child_document.get("parent_id").and_then(Value::as_str),
            child_document.get("type").and_then(Value::as_str),
        ),
        (Some("9ab0000000000001"), Some("subsegment")),
        "a span recorded under another is stored as its subsegment, got {child_document}"
    );
}

/// RULE: a span the exporter sent before it closed is the in-progress segment X-Ray
/// documents, and every span of every resource and scope of one export is taken in.
#[tokio::test]
async fn every_span_of_an_export_is_taken_in() {
    let xray = Xray::new();
    let first: [u8; 16] = [1; 16];
    let second: [u8; 16] = [2; 16];
    let request = ExportTraceServiceRequest {
        resource_spans: vec![
            ResourceSpans {
                resource: Some(Resource {
                    attributes: vec![KeyValue {
                        key: "service.name".to_string(),
                        value: Some(AnyValue {
                            value: Some(any_value::Value::StringValue("front".to_string())),
                        }),
                        ..KeyValue::default()
                    }],
                    ..Resource::default()
                }),
                scope_spans: vec![
                    ScopeSpans {
                        spans: vec![span(first, [0x11; 8], Vec::new(), ENDED_NANOS)],
                        ..ScopeSpans::default()
                    },
                    // A second scope of the same resource, carrying a span that is still open.
                    ScopeSpans {
                        spans: vec![span(second, [0x22; 8], Vec::new(), 0)],
                        ..ScopeSpans::default()
                    },
                ],
                ..ResourceSpans::default()
            },
        ],
    };
    let mut body = Vec::new();
    request.encode(&mut body).expect("the export encodes");

    let answered = xray
        .post_bytes(DEFAULT_ACCESS_KEY_ID, EXPORT_PATH, PROTOBUF, NO_HEADERS, body)
        .await;
    assert_eq!(
        answered.status, 200,
        "the export must be served, got {answered:?}"
    );
    assert!(
        exported(&answered).partial_success.is_none(),
        "both spans were accepted, got {answered:?}"
    );

    for (case, trace, in_progress) in [
        ("the closed span", first, false),
        ("the span that is still open", second, true),
    ] {
        let id = xray_trace_id(trace);
        let read = xray.batch_get(std::slice::from_ref(&id), None).await;
        let traces = array(&read.body, "Traces");
        assert_eq!(
            traces.len(),
            1,
            "case {case:?}: the span's trace must be readable, got {:?}",
            read.body
        );
        let document: Value = array(&traces[0], "Segments")
            .first()
            .and_then(|segment| segment.get("Document"))
            .and_then(Value::as_str)
            .map(|document| serde_json::from_str(document).expect("a JSON document"))
            .unwrap_or(Value::Null);
        assert_eq!(
            document.get("in_progress").and_then(Value::as_bool),
            in_progress.then_some(true),
            "case {case:?}: expected in_progress {in_progress}, got {document}"
        );
    }
}

/// RULE: the export asks for the ingest's own action, so a caller granted
/// `xray:PutTraceSegments` is served and one whose policies do not grant it is refused 403
/// `AccessDeniedException` with IAM's wording, having ingested nothing.
#[tokio::test]
async fn the_export_is_authorized_as_the_ingest_it_performs() {
    let (emulator, engine) = emulator_with_identity();
    given_user_key(&engine);
    let trace: [u8; 16] = [7; 16];
    let id = xray_trace_id(trace);
    let body = || {
        export(
            "checkout",
            vec![span(trace, [0x9a; 8], Vec::new(), ENDED_NANOS)],
        )
    };

    // (case, the document in force, the refusal the export then meets)
    let rows: Vec<(&str, Option<Value>, bool)> = vec![
        ("no policy at all", None, true),
        (
            "an allow of another action of this service",
            Some(allow(json!(format!("{ACTION_PREFIX}:GetGroup")))),
            true,
        ),
        (
            "an allow of exactly the ingest",
            Some(allow(json!(format!("{ACTION_PREFIX}:{EXPORT_ACTION}")))),
            false,
        ),
        (
            "an allow of every action of this service",
            Some(allow(json!(format!("{ACTION_PREFIX}:*")))),
            false,
        ),
    ];

    for (case, document, refused) in rows {
        given_user_policy(&engine, document.as_ref());
        let answered = emulator
            .post_bytes(USER_KEY_ID, EXPORT_PATH, PROTOBUF, NO_HEADERS, body())
            .await;
        if refused {
            assert_eq!(
                answered.status, ACCESS_DENIED_STATUS,
                "case {case:?}: expected the authorization refusal, got {answered:?}"
            );
            let expected = not_authorized(
                &user_arn(),
                &format!("{ACTION_PREFIX}:{EXPORT_ACTION}"),
                None,
                Refusal::DefaultDeny,
            );
            // The rejection is the protocol's own message, carrying the canonical code of the
            // class and IAM's sentence: an exporter decodes that, not an AWS envelope.
            assert_eq!(
                rejected(&answered),
                Status {
                    code: PERMISSION_DENIED,
                    message: expected.clone(),
                },
                "case {case:?}: expected the rejection to state IAM's wording, got {answered:?}"
            );
            let read = emulator.batch_get(std::slice::from_ref(&id), None).await;
            assert!(
                array(&read.body, "Traces").is_empty(),
                "case {case:?}: a refused export must ingest nothing, got {:?}",
                read.body
            );
        } else {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: a granted export must be served, got {answered:?}"
            );
            let read = emulator.batch_get(std::slice::from_ref(&id), None).await;
            assert_eq!(
                array(&read.body, "Traces").len(),
                1,
                "case {case:?}: a granted export must ingest its spans, got {:?}",
                read.body
            );
        }
    }
}

/// RULE: an export the service could not take every span of reports how many it rejected,
/// in the protocol's own partial success, and takes in the rest; an export carrying no span
/// at all is a well-formed export of nothing; and a body that is no export at all is refused
/// as a bad request rather than reported as an accepted one.
#[tokio::test]
async fn a_partially_accepted_export_reports_what_it_rejected() {
    let xray = Xray::new();
    let trace: [u8; 16] = [9; 16];

    // One span carrying no trace id at all beside one that records a segment: the first
    // records no entity this service could hold.
    let body = export(
        "checkout",
        vec![
            span([0; 16], [0x31; 8], Vec::new(), ENDED_NANOS),
            span(trace, [0x32; 8], Vec::new(), ENDED_NANOS),
        ],
    );
    let answered = xray
        .post_bytes(DEFAULT_ACCESS_KEY_ID, EXPORT_PATH, PROTOBUF, NO_HEADERS, body)
        .await;
    assert_eq!(
        answered.status, 200,
        "a partially accepted export is still served, got {answered:?}"
    );
    let partial = exported(&answered)
        .partial_success
        .expect("the export reports what it rejected");
    assert_eq!(
        partial.rejected_spans, 1,
        "expected exactly the span carrying no trace id to be rejected, got {partial:?}"
    );
    let id = xray_trace_id(trace);
    let read = xray.batch_get(std::slice::from_ref(&id), None).await;
    assert_eq!(
        array(&read.body, "Traces").len(),
        1,
        "the span beside it must be taken in, got {:?}",
        read.body
    );

    // An export of no spans at all.
    let mut empty = Vec::new();
    ExportTraceServiceRequest::default()
        .encode(&mut empty)
        .expect("the export encodes");
    let answered = xray
        .post_bytes(DEFAULT_ACCESS_KEY_ID, EXPORT_PATH, PROTOBUF, NO_HEADERS, empty)
        .await;
    assert_eq!(
        answered.status, 200,
        "an export carrying no span is a well-formed export of nothing, got {answered:?}"
    );
    assert!(
        exported(&answered).partial_success.is_none(),
        "an export of nothing rejected nothing, got {answered:?}"
    );

    // A body that is no export of this protocol.
    let answered = xray
        .post_bytes(
            DEFAULT_ACCESS_KEY_ID,
            EXPORT_PATH,
            PROTOBUF,
            NO_HEADERS,
            b"not an export at all".to_vec(),
        )
        .await;
    assert_eq!(
        answered.status, 400,
        "a body that is no export must be refused as a bad request, got {answered:?}"
    );
    assert_eq!(
        rejected(&answered).code,
        INVALID_ARGUMENT,
        "the rejection carries the canonical code of its class, got {answered:?}"
    );

    // An export carrying more spans than the ingest takes in one batch is refused whole, in
    // the protocol's own rejection: the endpoint reads at most one span past that maximum, so
    // no export can grow what it builds without bound.
    let over_long: Vec<Span> = (0..=MAX_SPANS_PER_EXPORT)
        .map(|at| {
            let mut trace = [0u8; 16];
            trace[..8].copy_from_slice(&u64::try_from(at + 1).expect("the index fits").to_be_bytes());
            span(trace, [0x51; 8], Vec::new(), ENDED_NANOS)
        })
        .collect();
    let answered = xray
        .post_bytes(
            DEFAULT_ACCESS_KEY_ID,
            EXPORT_PATH,
            PROTOBUF,
            NO_HEADERS,
            export("checkout", over_long),
        )
        .await;
    assert_eq!(
        (answered.status, rejected(&answered).code),
        (400, INVALID_ARGUMENT),
        "an export past the ingest's batch maximum must be refused whole, got {answered:?}"
    );
}

/// RULE: an export that NAMES its destination log group has its accepted spans delivered
/// there — each span's own document as the event, readable through CloudWatch Logs' own
/// reads — while a span the ingest refused is delivered nowhere; an export that names no
/// group delivers to no group of its own.
#[tokio::test]
async fn an_export_naming_a_log_group_delivers_its_spans_there() {
    let xray = Xray::with_cloud_watch_logs();
    let group = "otlp-spans-probe";
    let trace: [u8; 16] = [0x5a; 16];
    let id = xray_trace_id(trace);

    // Two spans: one that records a segment, and one carrying no span id, which records no
    // entity this service could hold.
    let body = export(
        "checkout",
        vec![
            span(trace, [0x41; 8], Vec::new(), ENDED_NANOS),
            span(trace, [0; 8], Vec::new(), ENDED_NANOS),
        ],
    );
    let answered = xray
        .post_bytes(
            DEFAULT_ACCESS_KEY_ID,
            EXPORT_PATH,
            PROTOBUF,
            &[(LOG_GROUP_HEADER, group), (LOG_STREAM_HEADER, "spans")],
            body,
        )
        .await;
    assert_eq!(
        answered.status, 200,
        "the export must be served, got {answered:?}"
    );

    // The accepted span is an event of the named group, read through the API that group's
    // own service serves.
    let events = xray
        .logs_call(
            "FilterLogEvents",
            &json!({ "logGroupName": group, "logStreamNames": ["spans"] }),
        )
        .await;
    assert_eq!(
        events.status, 200,
        "the named log group must be readable, got {events:?}"
    );
    let messages: Vec<String> = array(&events.body, "events")
        .iter()
        .filter_map(|event| event.get("message").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    assert_eq!(
        messages.len(),
        1,
        "exactly the accepted span must be delivered, got {messages:?}"
    );
    assert!(
        messages[0].contains(&id),
        "the delivered event must be the span's own document, got {messages:?}"
    );

    // An export naming no group delivers to no group of its own: the account's own
    // destination is where its spans go, and this account has not switched it.
    let other: [u8; 16] = [0x6b; 16];
    let body = export(
        "checkout",
        vec![span(other, [0x42; 8], Vec::new(), ENDED_NANOS)],
    );
    let answered = xray
        .post_bytes(DEFAULT_ACCESS_KEY_ID, EXPORT_PATH, PROTOBUF, NO_HEADERS, body)
        .await;
    assert_eq!(
        answered.status, 200,
        "the export must be served, got {answered:?}"
    );
    let events = xray
        .logs_call("FilterLogEvents", &json!({ "logGroupName": group }))
        .await;
    let delivered = array(&events.body, "events").len();
    assert_eq!(
        delivered, 1,
        "an export naming no group must deliver nothing to the named one, got {:?}",
        events.body
    );
    // And it is still readable as a trace, which is where an export with no destination of
    // its own goes.
    let read = xray
        .batch_get(std::slice::from_ref(&xray_trace_id(other)), None)
        .await;
    assert_eq!(
        array(&read.body, "Traces").len(),
        1,
        "the export must still be taken in as a trace, got {:?}",
        read.body
    );
}
