// SPDX-License-Identifier: CC0-1.0

//! A member of an ingest BATCH that carries no document at all.
//!
//! # The rule this module implements
//!
//! `PutTraceSegments` answers 200 with one `UnprocessedTraceSegments` entry per document it
//! could not process, and the rest of the batch is ingested: that partial-failure contract is
//! the whole point of the call, so a batch is never refused as a whole for something about
//! ONE of its members. A member stating `null` where a document was to be carries no document
//! — exactly as empty text carries none — so it is reported per entry like every other
//! document the service could not process (`crate::state::parse_segment_document` words it),
//! and the documents beside it land.
//!
//! The framework's codec reads it the other way: an element of a list of strings is read by
//! the string leaf reader, which takes the null token for a value of the wrong type and fails
//! the WHOLE read (`vendor/smithy-schema-server`'s JSON deserializer), so the request is
//! refused before the handler sees any of the batch and the sibling documents are lost. The
//! vendored tree is read-only from a service crate, so the gap is closed here, at the seam
//! this service already reads a request through ([`crate::service`]).
//!
//! [`with_contentless_members_read_as_empty`] closes it by reading such a member as the
//! document it carries: NONE. The member keeps its POSITION in the batch — an element's place
//! is part of what the request states, which is why the shared unstating walk
//! (`service_common::stated_nulls`) leaves a null element alone — and the rebuilt request then
//! goes through the same deserializer, the same constraint walk and the same handler as any
//! other, so WHAT a contentless document is answered with is decided where every other
//! per-document refusal is decided and nothing about the wording lives here.
//!
//! A request for another operation, a body that is not a JSON object, one whose batch member
//! carries no null, and a request whose body cannot be replayed are all handed on unchanged,
//! so this module can only ever replace a null element of that one member.
//!
//! # The entries the answer states
//!
//! The other half of the same contract is on the way out: each entry of the answer states the
//! `Id` of the document it is about, as an explicit null where that document named no entity
//! ([`with_stated_entry_ids`]) — which is what a sender reconciling its batch against the
//! answer reads. The framework's codec writes an unset member by leaving it out, so that one
//! member is stated here.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_types::body::SdkBody;
use serde_json::Value;

/// The operation whose input carries a batch of documents each judged on its own.
const BATCHED_OPERATION: &str = "PutTraceSegments";

/// The member that batch travels in: "a string containing a JSON document defining one or
/// more segments or subsegments"
/// (`smithy_query(query="operation",operation="PutTraceSegments")`), one per element.
const BATCH_MEMBER: &str = "TraceSegmentDocuments";

/// What a member carrying no document is read as: text with no content, which is what the
/// member states.
const NO_DOCUMENT: &str = "";

/// The token a body states a member with nothing by. A body that does not carry it states no
/// member as null, so it is handed on without being read as a document at all — the ordinary
/// request, which every ingest pays for.
const NULL_TOKEN: &[u8] = b"null";

/// `req` with every element of the batch its body states as JSON `null` read as a document
/// with no content, or `None` when the request states none — in which case it is read exactly
/// as it arrived.
///
/// `operation` is the operation the request names ([`smithy_server_runtime::Operation::NAME`],
/// which is also the routing key a REST protocol resolves): only the batched ingest carries a
/// member whose elements are reported one by one.
#[must_use]
pub fn with_contentless_members_read_as_empty(
    operation: &str,
    req: &RtRequest,
) -> Option<RtRequest> {
    if operation != BATCHED_OPERATION {
        return None;
    }
    let stated = req.body().bytes()?;
    if !stated.windows(NULL_TOKEN.len()).any(|at| at == NULL_TOKEN) {
        return None;
    }
    let mut document: Value = serde_json::from_slice(stated).ok()?;
    let elements = document
        .as_object_mut()?
        .get_mut(BATCH_MEMBER)?
        .as_array_mut()?;
    let contentless: Vec<&mut Value> = elements
        .iter_mut()
        .filter(|element| element.is_null())
        .collect();
    if contentless.is_empty() {
        return None;
    }
    for element in contentless {
        *element = Value::String(NO_DOCUMENT.to_string());
    }
    let body = document.to_string();
    let mut rebuilt = req.try_clone()?;
    // The declared length belongs to the body it declares, so a request carrying one carries
    // the rebuilt body's length.
    if rebuilt.headers().get("content-length").is_some() {
        rebuilt
            .headers_mut()
            .insert("content-length", body.len().to_string());
    }
    *rebuilt.body_mut() = SdkBody::from(body);
    Some(rebuilt)
}

/// The members an `UnprocessedTraceSegments` entry states, in the order the shape declares
/// them (`smithy_query(query="shape",shape="com.amazonaws.xray#UnprocessedTraceSegment")`).
const ENTRY_MEMBERS: [&str; 3] = ["Id", "ErrorCode", "Message"];

/// The member every entry states, as null where the document it is about named no entity to
/// key it by.
const ENTRY_ID_MEMBER: &str = "Id";

/// `response` with every `UnprocessedTraceSegments` entry STATING its `Id`.
///
/// X-Ray states the `Id` of each entry whether or not the document it is about named one: a
/// document that named no entity carries `Id` as an explicit null, which is what a sender
/// reconciling its batch against the answer reads to tell "this document named nothing" from
/// "this member was not reported". The framework's codec writes an unset member by leaving it
/// out, so the member is stated here — the one place this service's answers are rendered
/// before they leave it — and nothing about WHICH documents are reported, or what each entry
/// says, is decided here.
///
/// `operation` is the operation the answer belongs to; every other answer, and any answer
/// that is not the ingest's own 200, is handed back exactly as it was rendered.
#[must_use]
pub fn with_stated_entry_ids(operation: &str, response: RtResponse) -> RtResponse {
    if operation != BATCHED_OPERATION || response.status().as_u16() != 200 {
        return response;
    }
    let Some(stated) = response.body().bytes() else {
        return response;
    };
    let Ok(mut answered) = serde_json::from_slice::<Value>(stated) else {
        return response;
    };
    let Some(entries) = answered
        .as_object_mut()
        .and_then(|members| members.get_mut(UNPROCESSED_MEMBER))
        .and_then(Value::as_array_mut)
    else {
        return response;
    };
    let mut restated = false;
    for entry in entries.iter_mut() {
        let Some(members) = entry.as_object() else {
            continue;
        };
        if members.contains_key(ENTRY_ID_MEMBER) {
            continue;
        }
        // Rebuilt in the order the shape declares its members, so the stated `Id` leads the
        // entry exactly as a reported one does.
        let mut stated = serde_json::Map::new();
        stated.insert(ENTRY_ID_MEMBER.to_string(), Value::Null);
        for member in ENTRY_MEMBERS
            .iter()
            .filter(|member| **member != ENTRY_ID_MEMBER)
        {
            if let Some(value) = members.get(*member) {
                stated.insert((*member).to_string(), value.clone());
            }
        }
        for (member, value) in members {
            stated.entry(member.clone()).or_insert(value.clone());
        }
        *entry = Value::Object(stated);
        restated = true;
    }
    if !restated {
        return response;
    }
    let body = answered.to_string();
    let mut response = response;
    if response.headers().get("content-length").is_some() {
        response
            .headers_mut()
            .insert("content-length", body.len().to_string());
    }
    *response.body_mut() = SdkBody::from(body);
    response
}

/// The member of the ingest's answer that carries one entry per document it could not
/// process.
const UNPROCESSED_MEMBER: &str = "UnprocessedTraceSegments";

#[cfg(test)]
mod tests {
    use super::*;
    /// One request carrying `body` as its JSON payload, as the seam is handed it.
    fn request(body: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::from(body.to_string()));
        req.headers_mut()
            .insert("content-length", body.len().to_string());
        req
    }

    /// The body of `req` as text.
    fn body_of(req: &RtRequest) -> String {
        String::from_utf8(req.body().bytes().expect("a replayable body").to_vec())
            .expect("a UTF-8 body")
    }

    /// RULE: an element of the ingest batch stated with null is read as a document with no
    /// content, in the place the request put it, and everything else about the request is
    /// handed on exactly as it arrived.
    ///
    /// The rows differ along what the rule generalises over: where the contentless member
    /// sits, how many of them there are, what the batch carries beside them, and the forms
    /// that state no contentless member at all.
    #[test]
    fn a_batch_member_stated_with_null_is_read_as_a_document_with_no_content() {
        // (case, the body as sent, the body the request is read as)
        let rows: Vec<(&str, String, Option<&str>)> = vec![
            (
                "a null between two documents",
                r#"{"TraceSegmentDocuments":["{\"a\":1}",null,"{\"b\":2}"]}"#.to_string(),
                Some(r#"{"TraceSegmentDocuments":["{\"a\":1}","","{\"b\":2}"]}"#),
            ),
            (
                "a null first in the batch",
                r#"{"TraceSegmentDocuments":[null,"{\"b\":2}"]}"#.to_string(),
                Some(r#"{"TraceSegmentDocuments":["","{\"b\":2}"]}"#),
            ),
            (
                "a null last in the batch",
                r#"{"TraceSegmentDocuments":["{\"b\":2}",null]}"#.to_string(),
                Some(r#"{"TraceSegmentDocuments":["{\"b\":2}",""]}"#),
            ),
            (
                "every member of the batch null",
                r#"{"TraceSegmentDocuments":[null,null]}"#.to_string(),
                Some(r#"{"TraceSegmentDocuments":["",""]}"#),
            ),
            (
                "a document that itself carries a null member",
                r#"{"TraceSegmentDocuments":["{\"end_time\":null}",null]}"#.to_string(),
                Some(r#"{"TraceSegmentDocuments":["{\"end_time\":null}",""]}"#),
            ),
            (
                "a batch of documents only",
                r#"{"TraceSegmentDocuments":["{\"a\":1}"]}"#.to_string(),
                None,
            ),
            (
                "a batch member list that is empty",
                r#"{"TraceSegmentDocuments":[]}"#.to_string(),
                None,
            ),
            (
                "the batch member stated as null itself",
                r#"{"TraceSegmentDocuments":null}"#.to_string(),
                None,
            ),
            ("a body carrying no batch member", "{}".to_string(), None),
            (
                "a body that is not a JSON object",
                "[null]".to_string(),
                None,
            ),
            ("a body that is not JSON", "null-ish".to_string(), None),
        ];
        for (case, sent, expected) in rows {
            let read = with_contentless_members_read_as_empty(BATCHED_OPERATION, &request(&sent));
            let actual = read.as_ref().map(body_of);
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {case:?}: expected the request to be read as {expected:?}, got {actual:?}"
            );
            if let Some(read) = read {
                let length = read
                    .headers()
                    .get("content-length")
                    .map(str::to_string)
                    .expect("the rebuilt request declares the length it carries");
                assert_eq!(
                    length,
                    body_of(&read).len().to_string(),
                    "case {case:?}: the declared length must be the rebuilt body's"
                );
            }
        }
    }

    /// RULE: only the batched ingest carries a member reported one element at a time, so a
    /// request naming any other operation is handed on exactly as it arrived.
    #[test]
    fn another_operations_request_is_handed_on_unchanged() {
        let sent = r#"{"TraceSegmentDocuments":["{\"a\":1}",null]}"#;
        for operation in ["PutTelemetryRecords", "BatchGetTraces", "GetTraceSummaries"] {
            let read = with_contentless_members_read_as_empty(operation, &request(sent));
            assert!(
                read.is_none(),
                "case {operation:?}: a request naming another operation must be handed on \
                 unchanged, got {:?}",
                read.as_ref().map(body_of)
            );
        }
    }

    /// One answer of `operation` carrying `body`, as the framework rendered it.
    fn answer(status: u16, body: &str) -> RtResponse {
        use aws_smithy_runtime_api::http::StatusCode;

        let mut response = RtResponse::new(
            StatusCode::try_from(status).expect("a status"),
            SdkBody::from(body.to_string()),
        );
        response
            .headers_mut()
            .insert("content-length", body.len().to_string());
        response
    }

    /// The body of `response` as text.
    fn answered_body(response: &RtResponse) -> String {
        String::from_utf8(response.body().bytes().expect("a buffered body").to_vec())
            .expect("a UTF-8 body")
    }

    /// RULE: every entry of the ingest's answer states its `Id` — as an explicit null where
    /// the document it is about named no entity — with the entry's members in the order the
    /// shape declares them, and every other answer is handed back as it was rendered.
    ///
    /// The rows differ along what the rule generalises over: whether an entry reports an id,
    /// how many entries the answer carries, what the answer carries beside them, and the
    /// answers that state no entry at all.
    #[test]
    fn every_entry_of_the_ingests_answer_states_its_id() {
        // (case, the answer as rendered, the answer as it leaves the service)
        let rows: Vec<(&str, &str, &str)> = vec![
            (
                "an entry whose document named no entity",
                r#"{"UnprocessedTraceSegments":[{"ErrorCode":"MissingContent","Message":"m"}]}"#,
                r#"{"UnprocessedTraceSegments":[{"Id":null,"ErrorCode":"MissingContent","Message":"m"}]}"#,
            ),
            (
                "an entry keyed under the document's own id",
                r#"{"UnprocessedTraceSegments":[{"Id":"9ab0000000000001","ErrorCode":"MissingName","Message":"m"}]}"#,
                r#"{"UnprocessedTraceSegments":[{"Id":"9ab0000000000001","ErrorCode":"MissingName","Message":"m"}]}"#,
            ),
            (
                "an answer carrying both",
                r#"{"UnprocessedTraceSegments":[{"ErrorCode":"ParseError","Message":"m"},{"Id":"9ab0000000000001","ErrorCode":"MissingName","Message":"m"}]}"#,
                r#"{"UnprocessedTraceSegments":[{"Id":null,"ErrorCode":"ParseError","Message":"m"},{"Id":"9ab0000000000001","ErrorCode":"MissingName","Message":"m"}]}"#,
            ),
            (
                "an answer reporting nothing unprocessed",
                r#"{"UnprocessedTraceSegments":[]}"#,
                r#"{"UnprocessedTraceSegments":[]}"#,
            ),
            (
                "an answer carrying no such member",
                r#"{"Traces":[]}"#,
                r#"{"Traces":[]}"#,
            ),
        ];
        for (case, rendered, expected) in rows {
            let answered =
                with_stated_entry_ids(BATCHED_OPERATION, answer(200, rendered));
            let actual = answered_body(&answered);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the answer {expected}, got {actual}"
            );
            let declared = answered
                .headers()
                .get("content-length")
                .map(str::to_string)
                .expect("the answer declares the length it carries");
            assert_eq!(
                declared,
                actual.len().to_string(),
                "case {case:?}: the declared length must be the answered body's"
            );
        }

        // Another operation's answer, and a refusal of this one, are handed back as rendered.
        let rendered = r#"{"UnprocessedTraceSegments":[{"ErrorCode":"ParseError"}]}"#;
        for (case, operation, status) in [
            ("another operation's answer", "BatchGetTraces", 200u16),
            ("a refusal of the ingest", BATCHED_OPERATION, 400),
        ] {
            let answered = with_stated_entry_ids(operation, answer(status, rendered));
            assert_eq!(
                answered_body(&answered),
                rendered,
                "case {case:?}: the answer must be handed back as it was rendered"
            );
        }
    }
}
