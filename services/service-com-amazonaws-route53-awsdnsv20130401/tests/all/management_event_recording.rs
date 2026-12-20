// SPDX-License-Identifier: CC0-1.0

//! The AUDIT leg of this front door: every control-plane call it serves is a management event
//! of `route53.amazonaws.com`, recorded in the account's event history.
//!
//! RULE: a service that serves a management (control-plane) API call records that call in the
//! account's shared management-event log — the operation's own modelled name as `eventName`,
//! this service's modelled `eventSource`, the `Management` category, the Region that service's
//! records are filed in, the account that served it, `readOnly` from the operation's own
//! semantics, the members the request carried as `requestParameters`, what a MUTATING call
//! answered as `responseElements` (a reporting call and a refused call answer none), the fault
//! SHAPE's name and its sentence as `errorCode` / `errorMessage` for a call that was refused,
//! and the id the CALLER was answered under as `requestID`.
//!
//! The table spans what the rule generalises over rather than the one refused batch that
//! motivated it: the kind of call (create, single read, listing, a change batch, a read of a
//! resource that is not there), both read/write classes, and both outcomes — served and
//! refused.
//!
//! Every call goes over the wire through the same router the production emulator uses (the
//! harness `hosted_zone_records.rs` publishes); the records are read back out of the SHARED
//! log in the engine the service was built from — the one store CloudTrail's `LookupEvents`
//! reads.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::service::management_events::{
    EVENT_REGION, EVENT_SOURCE,
};
use service_common::management_events::{ManagementEvent, ManagementEventLog};

use crate::hosted_zone_records::{change_batch_body, create_zone_body, unescape_xml, ENDPOINT};
use crate::record_set_validation::{change, Rrset};

/// The `eventCategory` CloudTrail stamps on a control-plane call's record.
const MANAGEMENT: &str = "Management";

/// The `eventType` of a recorded API call.
const AWS_API_CALL: &str = "AwsApiCall";

/// The header every Route 53 answer names the request it answered in, which a record carries
/// as its `requestID`.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The zone the rows below work inside.
const ZONE: &str = "audited.example.com";

/// A hosted zone id no account of this emulator holds, used by the row whose read is refused.
/// Inside `ResourceId`'s own length bound, so the request itself is readable.
const ABSENT_ZONE: &str = "Z0000000000000NOTHERE";

/// One exchange with the service: everything the assertions below read off an answer.
struct Answer {
    status: u16,
    body: String,
    /// The id the answer named its request by — what the record must carry as `requestID`.
    request_id: String,
}

impl Answer {
    /// The text of the first `<name>` element of the answer, or `None` when it has none.
    fn element(&self, name: &str) -> Option<&str> {
        let after_open = self.body.split_once(&format!("<{name}>"))?.1;
        Some(after_open.split_once(&format!("</{name}>"))?.0)
    }
}

/// A router with just this service mounted, and the engine it was built from — the one that
/// carries the shared management-event log the records are read out of.
fn router_and_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_route53_awsdnsv20130401::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// Send one request through the router and read the answer.
async fn exchange(router: &MultiServiceRouter, method: &str, uri: &str, body: &str) -> Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header(http::header::HOST, ENDPOINT)
        .header(http::header::CONTENT_TYPE, "application/xml")
        .body(Bytes::from(body.to_owned()))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        request_id: response
            .headers()
            .get(REQUEST_ID_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string(),
        body: String::from_utf8_lossy(response.body()).to_string(),
    }
}

/// Every record in the shared log, oldest first, as the CloudTrail event document a lookup
/// reports.
fn records(engine: &Arc<engine::InMemoryEngine>) -> Vec<Value> {
    let log = engine.state::<ManagementEventLog>();
    let held = log.lock();
    held.iter()
        .map(ManagementEvent::to_cloudtrail_event_json)
        .collect()
}

/// A string member of a record, or `None` when the record does not carry it.
fn at(event: &Value, member: &str) -> Option<String> {
    event
        .get(member)
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// One row: the call to make, and what the record of it must say.
struct Row {
    label: &'static str,
    method: &'static str,
    uri: String,
    body: String,
    /// The `eventName` the record carries — the operation's own modelled name.
    event_name: &'static str,
    /// The operation's own read/write property, which is the event's `readOnly`.
    read_only: bool,
    /// The status the caller is answered with.
    status: u16,
    /// The fault SHAPE's name for a refused call, `None` for one that was served.
    error_code: Option<&'static str>,
}

/// Create the zone every row works inside, and answer its BARE id.
async fn seed_zone(router: &MultiServiceRouter) -> String {
    let answer = exchange(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(ZONE, "audit-suite-zone", ""),
    )
    .await;
    assert_eq!(
        answer.status, 201,
        "seeding the zone: expected 201, got {} with body {}",
        answer.status, answer.body
    );
    answer
        .element("Id")
        .unwrap_or_else(|| panic!("the create must answer the zone's Id; body {}", answer.body))
        .trim_start_matches("/hostedzone/")
        .to_string()
}

/// Every served call of this service is recorded in the account's event history with the facts
/// the rule states, whatever the call's kind, class and outcome.
#[tokio::test]
async fn every_served_call_is_recorded_in_event_history() {
    let (router, engine) = router_and_engine();
    let zone = seed_zone(&router).await;
    let rrset = format!("/2013-04-01/hostedzone/{zone}/rrset/");
    let held = change(
        "CREATE",
        &Rrset::new(&format!("www.{ZONE}"), "A")
            .ttl(300)
            .values(&["203.0.113.10"]),
    );

    let rows = vec![
        Row {
            label: "a create that was served",
            method: "POST",
            uri: "/2013-04-01/hostedzone".to_string(),
            body: create_zone_body("other.example.com", "audit-suite-other", ""),
            event_name: "CreateHostedZone",
            read_only: false,
            status: 201,
            error_code: None,
        },
        Row {
            label: "a single read that was served",
            method: "GET",
            uri: format!("/2013-04-01/hostedzone/{zone}"),
            body: String::new(),
            event_name: "GetHostedZone",
            read_only: true,
            status: 200,
            error_code: None,
        },
        Row {
            label: "a listing that was served",
            method: "GET",
            uri: "/2013-04-01/hostedzone".to_string(),
            body: String::new(),
            event_name: "ListHostedZones",
            read_only: true,
            status: 200,
            error_code: None,
        },
        Row {
            label: "a change batch that was served",
            method: "POST",
            uri: rrset.clone(),
            body: change_batch_body(&held, Some("audited")),
            event_name: "ChangeResourceRecordSets",
            read_only: false,
            status: 200,
            error_code: None,
        },
        Row {
            label: "a change batch the service refused",
            method: "POST",
            uri: rrset.clone(),
            body: change_batch_body(
                &change(
                    "DELETE",
                    &Rrset::new(&format!("absent.{ZONE}"), "AAAA")
                        .ttl(300)
                        .values(&["2001:db8::1"]),
                ),
                None,
            ),
            event_name: "ChangeResourceRecordSets",
            read_only: false,
            status: 400,
            error_code: Some("InvalidChangeBatch"),
        },
        Row {
            label: "a read of a zone that is not there",
            method: "GET",
            uri: format!("/2013-04-01/hostedzone/{ABSENT_ZONE}"),
            body: String::new(),
            event_name: "GetHostedZone",
            read_only: true,
            status: 404,
            error_code: Some("NoSuchHostedZone"),
        },
    ];

    for row in rows {
        let case = row.label;
        let before = records(&engine).len();
        let answer = exchange(&router, row.method, &row.uri, &row.body).await;
        assert_eq!(
            answer.status, row.status,
            "case {case:?}: expected status {}, got {} with body {}",
            row.status, answer.status, answer.body
        );
        let written = records(&engine);
        assert_eq!(
            written.len(),
            before + 1,
            "case {case:?}: expected exactly one new record, got {}",
            written.len() - before
        );
        let event = written
            .last()
            .unwrap_or_else(|| panic!("case {case:?}: the log must hold the new record"));

        let actual = at(event, "eventName");
        assert_eq!(
            actual.as_deref(),
            Some(row.event_name),
            "case {case:?}: expected eventName {:?}, got {actual:?}",
            row.event_name
        );
        let actual = at(event, "eventSource");
        assert_eq!(
            actual.as_deref(),
            Some(EVENT_SOURCE),
            "case {case:?}: expected eventSource {EVENT_SOURCE:?}, got {actual:?}"
        );
        let actual = at(event, "awsRegion");
        assert_eq!(
            actual.as_deref(),
            Some(EVENT_REGION),
            "case {case:?}: expected awsRegion {EVENT_REGION:?}, got {actual:?}"
        );
        let actual = at(event, "eventCategory");
        assert_eq!(
            actual.as_deref(),
            Some(MANAGEMENT),
            "case {case:?}: expected eventCategory {MANAGEMENT:?}, got {actual:?}"
        );
        let actual = at(event, "eventType");
        assert_eq!(
            actual.as_deref(),
            Some(AWS_API_CALL),
            "case {case:?}: expected eventType {AWS_API_CALL:?}, got {actual:?}"
        );
        let actual = at(event, "recipientAccountId");
        assert_eq!(
            actual.as_deref(),
            Some(engine::emulator_account_id()),
            "case {case:?}: expected the serving account, got {actual:?}"
        );
        let actual = event.get("readOnly").and_then(Value::as_bool);
        assert_eq!(
            actual,
            Some(row.read_only),
            "case {case:?}: expected readOnly {}, got {actual:?}",
            row.read_only
        );
        let actual = at(event, "requestID");
        assert!(
            !answer.request_id.is_empty() && actual.as_deref() == Some(answer.request_id.as_str()),
            "case {case:?}: the record must name the request the caller was answered under \
             ({:?}), got {actual:?}",
            answer.request_id
        );
        // The parameters a DISPATCHED call carried: a document, never null, for every call
        // this service serves — none of its refusals is decided before dispatch.
        let actual = event.get("requestParameters");
        assert!(
            actual.is_some_and(|parameters| parameters.is_object()),
            "case {case:?}: expected the dispatched parameters, got {actual:?}"
        );

        match row.error_code {
            Some(expected) => {
                let actual = at(event, "errorCode");
                assert_eq!(
                    actual.as_deref(),
                    Some(expected),
                    "case {case:?}: expected errorCode {expected:?}, got {actual:?}"
                );
                // The sentence the CALLER was answered with, read off the very answer it was
                // answered in (with the document's own escaping resolved) rather than written
                // out here.
                let answered = answer.element("Message").map(unescape_xml).unwrap_or_default();
                let actual = at(event, "errorMessage");
                assert!(
                    !answered.is_empty() && actual.as_deref() == Some(answered.as_str()),
                    "case {case:?}: expected errorMessage {answered:?}, got {actual:?}"
                );
                let actual = event.get("responseElements");
                assert_eq!(
                    actual,
                    Some(&Value::Null),
                    "case {case:?}: a refused call answered nothing, got {actual:?}"
                );
            }
            None => {
                let actual = at(event, "errorCode");
                assert_eq!(
                    actual, None,
                    "case {case:?}: a served call carries no errorCode, got {actual:?}"
                );
                let actual = event.get("responseElements");
                match row.read_only {
                    // A reporting call answers the state it reported, which is no response
                    // element at all.
                    true => assert_eq!(
                        actual,
                        Some(&Value::Null),
                        "case {case:?}: a reporting call answers no response elements, got \
                         {actual:?}"
                    ),
                    // A mutating call that succeeded is recorded with what it answered.
                    false => assert!(
                        actual.is_some_and(|answered| answered.is_object()),
                        "case {case:?}: expected the answer this call made, got {actual:?}"
                    ),
                }
            }
        }
    }
}

/// Two calls are recorded as two events, each naming its OWN request: a client holding one
/// answer finds the record of that very call rather than guessing which of two records of one
/// operation is its own.
#[tokio::test]
async fn two_calls_to_one_operation_are_two_records_naming_two_requests() {
    let (router, engine) = router_and_engine();
    let zone = seed_zone(&router).await;
    let read = format!("/2013-04-01/hostedzone/{zone}");

    let first = exchange(&router, "GET", &read, "").await;
    let second = exchange(&router, "GET", &read, "").await;
    for (case, answer) in [("the first read", &first), ("the second read", &second)] {
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200, got {} with body {}",
            answer.status, answer.body
        );
    }

    let reads: Vec<Value> = records(&engine)
        .into_iter()
        .filter(|event| at(event, "eventName").as_deref() == Some("GetHostedZone"))
        .collect();
    assert_eq!(
        reads.len(),
        2,
        "expected one record per read, got {}",
        reads.len()
    );
    let named: Vec<Option<String>> = reads.iter().map(|event| at(event, "requestID")).collect();
    assert_eq!(
        named,
        vec![
            Some(first.request_id.clone()),
            Some(second.request_id.clone())
        ],
        "each record must name the request its own caller was answered under, got {named:?}"
    );
    let ids: Vec<Option<String>> = reads.iter().map(|event| at(event, "eventID")).collect();
    assert!(
        ids.iter().all(Option::is_some) && ids[0] != ids[1],
        "two records must carry two event ids, got {ids:?}"
    );
}
