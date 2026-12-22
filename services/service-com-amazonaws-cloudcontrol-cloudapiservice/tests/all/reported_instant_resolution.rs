// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION the instants of a resource operation request reach a client at.
//!
//! The rule every case here holds the service to: **every instant this service reports for a
//! resource operation request — `ProgressEvent$EventTime`, "When the resource operation
//! request was initiated", and `ProgressEvent$RetryAfter`, "When to next request the status
//! of this resource operation request", both of which target the model's `Timestamp` shape
//! with no `@timestampFormat` override (`smithy_query(query="shape",shape="ProgressEvent")`)
//! and so travel over this service's `awsJson1_0` protocol as a JSON number of epoch
//! SECONDS — states that instant to the MILLISECOND at most, so the number carries no more
//! than three fractional digits whatever resolution the host clock that stamped the record
//! reads.**
//!
//! A number with a finer remainder is one the real service never emits, so a client that
//! round-trips the value through a millisecond-resolution type, keys its events by the
//! instant, compares two responses or validates the response against the modelled contract
//! diverges on an otherwise successful call.
//!
//! The rows differ along what the rule generalises over: which operation rendered the event
//! (`CreateResource`, `UpdateResource`, `DeleteResource`, `CancelResourceRequest`, the
//! `GetResourceRequestStatus` poll and the `ListResourceRequests` summary), which status the
//! record was in when it was reported (a running request, which still owes a `RetryAfter`,
//! and a settled one, which owes none), and the resource type the request named.

use serde_json::{json, Value};

use super::emulator::{
    progress, text, Emulator, STATUS_CANCEL_COMPLETE, STATUS_CANCEL_IN_PROGRESS,
    STATUS_IN_PROGRESS,
};

/// The most fractional digits an epoch-seconds number of this API may carry: a millisecond
/// is the finest remainder an AWS timestamp states, and three digits is what one takes.
const MAX_FRACTIONAL_DIGITS: usize = 3;

/// The members of `ProgressEvent` that target the model's `Timestamp` shape, which is what
/// this rule is about.
///
/// Catalog source: the timestamp members of `ProgressEvent`
/// (`smithy_query(query="shape",shape="ProgressEvent")`) — `EventTime` and `RetryAfter`,
/// both targeting `com.amazonaws.cloudcontrol#Timestamp`.
const INSTANT_MEMBERS: [&str; 2] = ["EventTime", "RetryAfter"];

/// How many request records one listing call reports here: far more than any case of this
/// suite initiates, so the record a case looks for is on the first page whichever order the
/// listing reports them in.
const EVERY_REQUEST: i64 = 100;

/// How many fractional digits the rendered number `rendered` carries.
fn fractional_digits(rendered: &str) -> usize {
    rendered
        .split_once('.')
        .map_or(0, |(_whole, fraction)| fraction.len())
}

/// RULE over one reported instant: an epoch-seconds number after the epoch, stating no
/// finer a remainder than a millisecond.
fn assert_reported_instant(case: &str, member: &str, reported: &Value) {
    let seconds = reported.as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected {member} as an epoch-seconds number, got {reported}")
    });
    assert!(
        seconds > 0.0 && seconds.is_finite(),
        "case {case:?}: expected {member} to name an instant after the epoch, got {seconds}"
    );
    let rendered = reported.to_string();
    assert!(
        fractional_digits(&rendered) <= MAX_FRACTIONAL_DIGITS,
        "case {case:?}: expected {member} at most millisecond resolution \
         ({MAX_FRACTIONAL_DIGITS} fractional digits), got {rendered}"
    );
}

/// RULE over one `ProgressEvent`: it reports the instant the request was initiated, and
/// every instant it carries states no finer a remainder than a millisecond.
fn assert_event_instants(case: &str, event: &Value) {
    assert!(
        !event["EventTime"].is_null(),
        "case {case:?}: an event must report when the request was initiated, got {event}"
    );
    for member in INSTANT_MEMBERS {
        if event[member].is_null() {
            continue;
        }
        assert_reported_instant(case, member, &event[member]);
    }
}

/// The summary `ListResourceRequests` reports for `token`, required to be there.
async fn summary(emulator: &Emulator, case: &str, token: &str) -> Value {
    let listed = emulator
        .cc_ok(
            "ListResourceRequests",
            json!({ "MaxResults": EVERY_REQUEST }),
        )
        .await;
    listed["ResourceRequestStatusSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|summary| text(summary, "RequestToken") == token)
        .unwrap_or_else(|| {
            panic!("case {case:?}: the listing must report the request {token:?}, got {listed}")
        })
}

/// One row of the table: what it is about, the resource type the request names, the desired
/// state a create carries and a patch an update applies to the model that leaves behind.
struct Row {
    /// What this row is about.
    case: &'static str,
    /// The resource type every request of the row names. Its resources live in THIS
    /// service's own store, so the row is about the request record rather than about one
    /// owning service.
    type_name: &'static str,
    /// The desired state the create carries.
    desired: Value,
    /// The patch document the update applies.
    patch: Value,
}

/// The requests every case of this suite initiates.
///
/// The rows differ along the resource type, the shape of the model asked for (a nested
/// object and a list, a scalar) and the patch operation the update applies (adding a
/// property the model did not carry, replacing one it did).
fn rows() -> [Row; 2] {
    [
        Row {
            case: "a table whose model carries a nested object",
            type_name: "AWS::Timestream::Table",
            desired: json!({
                "TableName": "instant-table",
                "Tags": [],
                "PointInTimeRecoverySpecification": { "PointInTimeRecoveryEnabled": true },
            }),
            patch: json!([{ "op": "add", "path": "/TableClass", "value": "STANDARD" }]),
        },
        Row {
            case: "a stream whose model carries scalars alone",
            type_name: "AWS::KinesisVideo::Stream",
            desired: json!({ "StreamName": "instant-stream", "DataRetentionInHours": 1 }),
            patch: json!([{ "op": "replace", "path": "/DataRetentionInHours", "value": 3 }]),
        },
    ]
}

#[tokio::test]
async fn every_request_view_reports_its_instants_at_millisecond_resolution() {
    for Row {
        case,
        type_name,
        desired,
        patch,
    } in rows()
    {
        let emulator = Emulator::new();

        // The create's own event: a request that has just been accepted is still running,
        // so it reports both the instant it was initiated and the instant to poll again at.
        let accepted = emulator.create_ok(type_name, &desired, None).await;
        let token = text(&accepted, "RequestToken");
        assert_eq!(
            text(&accepted, "OperationStatus"),
            STATUS_IN_PROGRESS,
            "case {case:?}: a create that has not completed must report a running request, \
             got {accepted}"
        );
        assert!(
            !accepted["RetryAfter"].is_null(),
            "case {case:?}: a running request must say when to ask again, got {accepted}"
        );
        assert_event_instants(&format!("{case}: the create"), &accepted);

        // The status poll of that same running request, and the listing's summary of it.
        let (status, body) = emulator.status(&token).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetResourceRequestStatus expected HTTP 200, got {status} with \
             body {body}"
        );
        assert_event_instants(&format!("{case}: the status poll"), &progress(&body));
        assert_event_instants(
            &format!("{case}: the listing summary"),
            &summary(&emulator, case, &token).await,
        );

        // And of the SETTLED request, which owes no further poll and therefore reports the
        // initiating instant alone.
        let settled = emulator.settled(&token).await;
        assert_event_instants(&format!("{case}: the settled create"), &settled);
        assert_eq!(
            settled["EventTime"], accepted["EventTime"],
            "case {case:?}: EventTime is when the request was INITIATED, so it must not move \
             as the request progresses: the create reported {}, the status call {}",
            accepted["EventTime"], settled["EventTime"]
        );
        assert_event_instants(
            &format!("{case}: the settled listing summary"),
            &summary(&emulator, case, &token).await,
        );

        let identifier = text(&settled, "Identifier");

        // The update's event, running and then settled.
        let (status, body) = emulator
            .update(type_name, &identifier, &patch, None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateResource expected HTTP 200, got {status} with body {body}"
        );
        let updating = progress(&body);
        assert_event_instants(&format!("{case}: the update"), &updating);
        let updated = emulator.settled(&text(&updating, "RequestToken")).await;
        assert_event_instants(&format!("{case}: the settled update"), &updated);

        // The delete's event, running and then settled.
        let (status, body) = emulator.delete(type_name, &identifier).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteResource expected HTTP 200, got {status} with body {body}"
        );
        let deleting = progress(&body);
        assert_event_instants(&format!("{case}: the delete"), &deleting);
        let deleted = emulator.settled(&text(&deleting, "RequestToken")).await;
        assert_event_instants(&format!("{case}: the settled delete"), &deleted);
    }
}

#[tokio::test]
async fn a_cancelled_request_reports_its_instants_at_millisecond_resolution() {
    for Row {
        case,
        type_name,
        desired,
        ..
    } in rows()
    {
        let emulator = Emulator::new();

        // A request still running is one a cancel acts on, so the cancel's own event and
        // every later view of that record are rendered the same way.
        let accepted = emulator.create_ok(type_name, &desired, None).await;
        let token = text(&accepted, "RequestToken");
        let (status, body) = emulator.cancel(&token).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CancelResourceRequest expected HTTP 200, got {status} with body \
             {body}"
        );
        let cancelling = progress(&body);
        assert_eq!(
            text(&cancelling, "OperationStatus"),
            STATUS_CANCEL_IN_PROGRESS,
            "case {case:?}: a cancel of a running request must report the cancellation it \
             started, got {cancelling}"
        );
        assert_event_instants(&format!("{case}: the cancel"), &cancelling);
        assert_eq!(
            cancelling["EventTime"], accepted["EventTime"],
            "case {case:?}: a cancel reports the instant the request was INITIATED, so it \
             must not re-stamp it: the create reported {}, the cancel {}",
            accepted["EventTime"], cancelling["EventTime"]
        );

        let cancelled = emulator.reaching(&token, &[STATUS_CANCEL_COMPLETE]).await;
        assert_event_instants(&format!("{case}: the completed cancellation"), &cancelled);
        assert_event_instants(
            &format!("{case}: the cancelled listing summary"),
            &summary(&emulator, case, &token).await,
        );
    }
}
