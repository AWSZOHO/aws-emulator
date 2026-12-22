// SPDX-License-Identifier: CC0-1.0

//! How a read reports the resource a COMPOUND identifier names when it finds none.
//!
//! The two rules the cases here hold the service to:
//!
//! * **a handler that names the resource as its type's primary-identifier object names it as
//!   the WHOLE object: one key per pointer the schema's `primaryIdentifier` holds, each
//!   carrying the segment of the identifier that property holds — whichever of the two forms
//!   the request addressed the resource in, since the handler resolves the reference against
//!   the schema before it reports anything**, and
//! * **a read is the type's handler calling the owning service, and that call may resolve
//!   ANOTHER resource first: where the resource it had to resolve — the parent a compound
//!   identifier's leading segment names — is one that service does not hold, the refusal
//!   carries that service's own sentence about THAT resource, inside its client's account of
//!   the refused call, rather than the not-found of a child nothing ever looked for.**
//!
//! The two diagnoses are different facts: one says the parent is absent, the other says the
//! child is. A caller sent the second when the first is true goes on to create a resource under
//! a parent that does not exist.
//!
//! The rows differ along what the rules generalise over: which form the request addressed the
//! resource in (the joined string, the schema's identifier object, that object with its keys in
//! the other order), which segment names something that is not there (the child, the parent,
//! both), and how the resource came to be absent (never created, deleted through this API).
//! The controls are a live resource, which reads, and a type identified by ONE property, whose
//! object carries that one pointer.

use serde_json::json;

use super::emulator::{code, message, Emulator};
use super::refusal_wording::{assert_handler_not_found, handler_rendered_not_found};

/// The type whose schema points `primaryIdentifier` at two properties
/// (`["/properties/LogGroupName", "/properties/LogStreamName"]`).
const LOG_STREAM: &str = "AWS::Logs::LogStream";

/// The type whose schema points it at one, whose object therefore carries one key.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// The delimiter the values of a compound primary identifier are joined by.
const DELIMITER: char = '|';

/// The owning service's own sentence for a log group it does not hold, which is what the
/// stream read's call comes back with — read from that service rather than written out here.
fn group_absent() -> String {
    service_com_amazonaws_cloudwatchlogs_logs_20140328::state::resource_not_found_message(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::state::LOG_GROUP_RESOURCE_KIND,
    )
}

/// The name the CloudWatch Logs client the stream handler reaches that service through
/// carries, which its rendering of an exception names the service by.
const RELAYED_SERVICE: &str = "CloudWatchLogs";

/// The status that service answers a call it refuses with.
const REFUSAL_STATUS: u16 = 400;

#[tokio::test]
async fn an_absent_child_is_named_as_the_whole_identifier_object() {
    let emulator = Emulator::with_cloudwatch_logs();
    let group = "compound-diagnosis";
    emulator
        .provision(LOG_GROUP, &json!({ "LogGroupName": group }))
        .await;
    // One stream, created and then deleted through this API, so a row is about a resource that
    // WAS there as well as ones that never were.
    let deleted = emulator
        .provision(
            LOG_STREAM,
            &json!({ "LogGroupName": group, "LogStreamName": "host-gone" }),
        )
        .await;
    emulator
        .delete_and_settle(
            LOG_STREAM,
            &json!({ "LogGroupName": group, "LogStreamName": "host-gone" }).to_string(),
        )
        .await;

    // (case, the reference the request carries, the identifier the diagnostic must name)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a stream the group never held, addressed by the joined identifier",
            format!("{group}{DELIMITER}host-never"),
            format!("{group}{DELIMITER}host-never"),
        ),
        (
            "the stream this case deleted, addressed the same way",
            deleted.clone(),
            deleted.clone(),
        ),
        (
            "the same stream addressed by the schema's identifier object",
            json!({ "LogGroupName": group, "LogStreamName": "host-gone" }).to_string(),
            deleted.clone(),
        ),
        (
            "that object with its keys in the other order",
            json!({ "LogStreamName": "host-gone", "LogGroupName": group }).to_string(),
            deleted.clone(),
        ),
        (
            "an object keyed by the schema's own pointers",
            json!({
                "/properties/LogGroupName": group,
                "/properties/LogStreamName": "host-gone",
            })
            .to_string(),
            deleted.clone(),
        ),
    ];

    let mut tokens: Vec<String> = Vec::new();
    for (case, reference, named) in rows {
        let (status, body) = emulator.get(LOG_STREAM, &reference).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert!(
            code(&body).contains("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {:?}",
            code(&body)
        );
        // The identifier is echoed as the WHOLE object: one key per pointer, each carrying its
        // own segment — never the joined string the request may have carried.
        let token = assert_handler_not_found(
            &message(&body),
            LOG_STREAM,
            &handler_rendered_not_found(LOG_STREAM, &named),
            case,
        );
        assert!(
            !tokens.contains(&token),
            "case {case:?}: expected each refusal its own handler invocation, got {token:?} twice"
        );
        tokens.push(token);
    }

    // The control for the rendering: a type identified by ONE property names the object with
    // that one pointer in it.
    let (status, body) = emulator.get(LOG_GROUP, "compound-absent-group").await;
    assert_eq!(
        status, 400,
        "case \"a type identified by one property\": expected HTTP 400, got {status} with body \
         {body:?}"
    );
    assert_handler_not_found(
        &message(&body),
        LOG_GROUP,
        &handler_rendered_not_found(LOG_GROUP, "compound-absent-group"),
        "a type identified by one property",
    );

    // ...and the control for the refusal itself: a live stream still reads.
    let live = emulator
        .provision(
            LOG_STREAM,
            &json!({ "LogGroupName": group, "LogStreamName": "host-live" }),
        )
        .await;
    let reported = emulator.properties(LOG_STREAM, &live).await;
    assert_eq!(
        reported,
        json!({ "LogGroupName": group, "LogStreamName": "host-live" }),
        "case \"a live stream\": expected the read to report it, got {reported:?}"
    );
}

#[tokio::test]
async fn an_absent_parent_is_reported_as_the_owning_services_own_answer() {
    let emulator = Emulator::with_cloudwatch_logs();
    let group = "compound-parent";
    emulator
        .provision(LOG_GROUP, &json!({ "LogGroupName": group }))
        .await;
    let stream = "host-1";
    emulator
        .provision(
            LOG_STREAM,
            &json!({ "LogGroupName": group, "LogStreamName": stream }),
        )
        .await;

    // Every row names a GROUP the owning service does not hold, which is the resource the
    // stream read resolves first. The rows differ along how the reference came to name one: the
    // two segments in the wrong order, a group nothing created under a stream that exists
    // elsewhere, and both segments naming nothing.
    let rows: Vec<(&str, String)> = vec![
        (
            "the two segments in the wrong order",
            format!("{stream}{DELIMITER}{group}"),
        ),
        (
            "a group nothing created",
            format!("compound-absent{DELIMITER}{stream}"),
        ),
        (
            "an identifier object naming such a group",
            json!({ "LogGroupName": "compound-absent", "LogStreamName": stream }).to_string(),
        ),
        (
            "neither segment naming anything",
            format!("compound-absent{DELIMITER}host-never"),
        ),
    ];

    let mut request_ids: Vec<String> = Vec::new();
    for (case, reference) in rows {
        let (status, body) = emulator.get(LOG_STREAM, &reference).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert!(
            code(&body).contains("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {:?}",
            code(&body)
        );
        let stated = message(&body);
        // The owning service's own sentence about the GROUP, with its client's account of the
        // call around it — and nothing of the generic not-found, which would name the child.
        let opening = format!(
            "{LOG_STREAM} Handler returned status FAILED: {} (Service: {RELAYED_SERVICE}, Status \
             Code: {REFUSAL_STATUS}, Request ID: ",
            group_absent()
        );
        let rest = stated.strip_prefix(&opening).unwrap_or_else(|| {
            panic!("case {case:?}: expected a message opening {opening:?}, got {stated:?}")
        });
        let request_id = rest
            .split_once(')')
            .map(|(request_id, _)| request_id.to_string())
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the relayed call to be identified, got {stated:?}")
            });
        assert!(
            !request_id.is_empty() && !request_ids.contains(&request_id),
            "case {case:?}: expected each refusal its own relayed call, got {request_id:?}"
        );
        request_ids.push(request_id);
        assert!(
            !stated.contains("was not found"),
            "case {case:?}: expected no generic not-found about the child, got {stated:?}"
        );
    }

    // The control: with the segments the right way round the same read reports the stream, so
    // what the rows show is the diagnosis and not a type that cannot be read.
    let reported = emulator
        .properties(LOG_STREAM, &format!("{group}{DELIMITER}{stream}"))
        .await;
    assert_eq!(
        reported["LogStreamName"].as_str(),
        Some(stream),
        "case \"the segments the right way round\": expected the stream, got {reported:?}"
    );
}
