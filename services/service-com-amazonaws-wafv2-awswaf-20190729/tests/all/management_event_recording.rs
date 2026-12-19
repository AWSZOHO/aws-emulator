// SPDX-License-Identifier: CC0-1.0

//! The AUDIT leg of this service, and the request id its answers name: every call WAFv2
//! serves is a management event of `wafv2.amazonaws.com` in the account's event history,
//! and every response names the request it answered.
//!
//! RULE: a service that serves a control-plane API call records that call in the account's
//! shared management-event log, whatever the call ANSWERED — the operation's own name as
//! `eventName`, this service's `eventSource`, the Region the call was served in, the
//! account as `recipientAccountId`, `readOnly` telling a call that only reports state from
//! one that changes it, the parameters the request carried as `requestParameters` (and, for
//! a mutating call that succeeded, the members it answered as `responseElements`), and for
//! a refused call the error code and the message its caller was answered with.
//!
//! RULE: every response of this service names the request it answered, in the response
//! header this protocol reports that id in — a success, a modelled refusal and a refusal
//! raised before any handler ran alike, each under an id of its own. The record of a call
//! carries that same id as its `requestID`, which is what lets a client holding a response
//! find the record of that very call.
//!
//! The tables below span what those rules generalise over rather than the one call a
//! recording made: both read/write KINDS, three OUTCOMES (served, refused by the handler,
//! refused before dispatch), several OPERATIONS over two resource kinds, and both
//! namespaces — a `CLOUDFRONT`-scoped call is served at its own Region endpoint, so its
//! record is filed in that Region.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the production
//! router uses; the records are read back out of the SHARED log in the engine the service
//! was built from — the one store CloudTrail's `LookupEvents` reads.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};
use smithy_server_runtime::MultiServiceRouter;

use crate::web_acl_lifecycle::{visibility, CLOUDFRONT_ENDPOINT_REGION, TEST_REGION};

/// The `eventSource` CloudTrail stamps on a management event of this service: the value the
/// model states for it (`smithy_query(query="service_info")` reports
/// `awsService.cloudTrailEventSource`).
const EVENT_SOURCE: &str = "wafv2.amazonaws.com";

/// The response header this protocol names the request a response answers in. HTTP header
/// names are case-insensitive; the wire carries this one spelled `x-amzn-RequestId`.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// A `LockToken`-shaped token no stored resource holds, for the row that asks for an update
/// under a token that is not the current one.
const FOREIGN_LOCK_TOKEN: &str = "00000000-0000-4000-8000-000000000000";

/// An `EntityId`-shaped id no create minted, so it names nothing stored.
const MISSING_ID: &str = "00000000-1111-2222-3333-444444444444";

/// What one call answered: the status, the id the response named its request by, and the
/// parsed body.
struct Answer {
    status: u16,
    request_id: String,
    body: Value,
}

/// One emulator with this service mounted on a single shared engine — the engine carrying
/// the account's management-event log.
struct Audited {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Audited {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // This suite exercises the service, not SigV4: the `Authorization` header below is
        // present so the request ROUTES and names a Region, and is never verified.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_wafv2_awswaf_20190729::EmulatedService::new(Arc::clone(&engine)),
        );
        Self { router, engine }
    }

    /// One awsJson1_1 call to this service, credential-scoped for `region`, answered with
    /// the status, the request id the response reported and the parsed body.
    async fn call(&self, region: &str, operation: &str, body: Value) -> Answer {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLEWAFV2/20260101/{region}/wafv2/\
             aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
        );
        let request = ::http::Request::builder()
            .method("POST")
            .uri("https://wafv2.example.com/")
            .header("host", "wafv2.example.com")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AWSWAF_20190729.{operation}"))
            .header("authorization", authorization)
            .body(::bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let request_id = response
            .headers()
            .get(REQUEST_ID_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Answer {
            status,
            request_id,
            body,
        }
    }

    /// Every record in the shared log, oldest first, as the CloudTrail event document a
    /// lookup reports.
    fn records(&self) -> Vec<Value> {
        let log = self.engine.state::<ManagementEventLog>();
        let held = log.lock();
        held.iter()
            .map(ManagementEvent::to_cloudtrail_event_json)
            .collect()
    }

    /// The record of the call its caller was answered under `request_id` — the join a client
    /// holding a response makes.
    fn record_of(&self, case: &str, request_id: &str) -> Value {
        let records = self.records();
        let found: Vec<&Value> = records
            .iter()
            .filter(|event| event.get("requestID") == Some(&json!(request_id)))
            .collect();
        assert_eq!(
            found.len(),
            1,
            "case {case:?}: expected exactly one record naming request {request_id:?}, got \
             {found:?}"
        );
        found[0].clone()
    }
}

/// The message an awsJson error body carries, whichever casing the shape models.
fn answered_message(body: &Value) -> Option<Value> {
    body.get("Message").or_else(|| body.get("message")).cloned()
}

/// One row: a call against the web ACL and the IP set the suite creates, and what its
/// record must carry.
struct Row {
    case: &'static str,
    /// The Region the call is signed for, which is the Region its record is filed in: a
    /// `CLOUDFRONT`-scoped call is served at that namespace's own endpoint.
    region: &'static str,
    /// The operation the call names, which is the record's `eventName`.
    operation: &'static str,
    body: Value,
    /// The status the caller is answered with.
    status: u16,
    /// Whether the operation only REPORTS state — the record's `readOnly`.
    read_only: bool,
    /// The error code the record must carry, and `None` for a call that was served.
    error_code: Option<&'static str>,
    /// Whether the record carries what the call answered: a mutating call that succeeded
    /// does, and a read or a refused call does not.
    answered: bool,
}

/// RULE, over both kinds, both outcomes a dispatched call has, several operations and both
/// namespaces: the call is recorded as a management event of this service, named by the
/// request id its caller was answered under.
#[tokio::test]
async fn every_served_call_is_recorded_as_a_management_event_of_this_service() {
    let emulator = Audited::new();

    // The web ACL the rows below address, created through this service's own wire — so the
    // record of that create is in the log too, and is checked exactly as the rows are.
    let acl_name = "audited-acl";
    let created = emulator
        .call(
            TEST_REGION,
            "CreateWebACL",
            json!({
                "Name": acl_name,
                "Scope": "REGIONAL",
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(acl_name),
                "Rules": [],
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the setup create must be served, got {} with {}",
        created.status, created.body
    );
    let acl_id = created.body["Summary"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateWebACL answers the web ACL's Id: {}", created.body))
        .to_string();
    let acl_lock = created.body["Summary"]["LockToken"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateWebACL answers a LockToken: {}", created.body))
        .to_string();
    let create_record = emulator.record_of("a web ACL created", &created.request_id);
    assert_eq!(
        (
            create_record.get("eventName"),
            create_record.get("eventSource"),
            create_record.get("readOnly"),
            create_record.pointer("/requestParameters/name"),
        ),
        (
            Some(&json!("CreateWebACL")),
            Some(&json!(EVENT_SOURCE)),
            Some(&json!(false)),
            Some(&json!(acl_name)),
        ),
        "case \"a web ACL created\": expected the create's own record, got {create_record}"
    );

    // The update the rows drive, and the body it is driven with: the one member that tells
    // the accepted update from the refused one is the lock token it carries.
    let update_under = |lock: &str| {
        json!({
            "Name": acl_name,
            "Scope": "REGIONAL",
            "Id": acl_id,
            "DefaultAction": { "Allow": {} },
            "VisibilityConfig": visibility(acl_name),
            "LockToken": lock,
            "Description": "audited",
            "Rules": [],
        })
    };
    let rows = vec![
        Row {
            case: "the web ACL read",
            region: TEST_REGION,
            operation: "GetWebACL",
            body: json!({ "Name": acl_name, "Scope": "REGIONAL", "Id": acl_id }),
            status: 200,
            read_only: true,
            error_code: None,
            answered: false,
        },
        Row {
            case: "the web ACL updated under its current lock token",
            region: TEST_REGION,
            operation: "UpdateWebACL",
            body: update_under(&acl_lock),
            status: 200,
            read_only: false,
            error_code: None,
            answered: true,
        },
        Row {
            // The token the row above consumed: the update rotated it, so the same token
            // is no longer the stored one.
            case: "an update under the token the accepted update consumed",
            region: TEST_REGION,
            operation: "UpdateWebACL",
            body: update_under(&acl_lock),
            status: 400,
            read_only: false,
            error_code: Some("WAFOptimisticLockException"),
            answered: false,
        },
        Row {
            case: "an update under a token nothing stored ever held",
            region: TEST_REGION,
            operation: "UpdateWebACL",
            body: update_under(FOREIGN_LOCK_TOKEN),
            status: 400,
            read_only: false,
            error_code: Some("WAFOptimisticLockException"),
            answered: false,
        },
        Row {
            case: "an IP set created",
            region: TEST_REGION,
            operation: "CreateIPSet",
            body: json!({
                "Name": "audited-ips",
                "Scope": "REGIONAL",
                "IPAddressVersion": "IPV4",
                "Addresses": ["10.0.0.0/8"],
            }),
            status: 200,
            read_only: false,
            error_code: None,
            answered: true,
        },
        Row {
            case: "the IP sets listed",
            region: TEST_REGION,
            operation: "ListIPSets",
            body: json!({ "Scope": "REGIONAL" }),
            status: 200,
            read_only: true,
            error_code: None,
            answered: false,
        },
        Row {
            case: "a read of a web ACL the account does not hold",
            region: TEST_REGION,
            operation: "GetWebACL",
            body: json!({ "Name": acl_name, "Scope": "REGIONAL", "Id": MISSING_ID }),
            status: 400,
            read_only: true,
            error_code: Some("WAFNonexistentItemException"),
            answered: false,
        },
        Row {
            // The global namespace is served at its own Region endpoint, so this call is
            // signed for that Region — and recorded in it.
            case: "a global-namespace web ACL created",
            region: CLOUDFRONT_ENDPOINT_REGION,
            operation: "CreateWebACL",
            body: json!({
                "Name": "audited-global-acl",
                "Scope": "CLOUDFRONT",
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility("audited-global-acl"),
                "Rules": [],
            }),
            status: 200,
            read_only: false,
            error_code: None,
            answered: true,
        },
    ];

    let mut named_requests: Vec<String> = vec![created.request_id.clone()];
    // The token the accepted update answered, which its own record must report as what the
    // call answered.
    let mut rotated_token: Option<String> = None;
    for row in &rows {
        let answered = emulator.call(row.region, row.operation, row.body.clone()).await;
        assert_eq!(
            answered.status, row.status,
            "case {:?}: expected status {}, got {} with {}",
            row.case, row.status, answered.status, answered.body
        );
        assert!(
            !answered.request_id.is_empty(),
            "case {:?}: the response names the request it answers, got {:?}",
            row.case,
            answered.body
        );
        named_requests.push(answered.request_id.clone());

        let record = emulator.record_of(row.case, &answered.request_id);
        assert_eq!(
            (
                record.get("eventName"),
                record.get("eventSource"),
                record.get("readOnly"),
                record.get("awsRegion"),
                record.get("eventType"),
                record.get("recipientAccountId"),
            ),
            (
                Some(&json!(row.operation)),
                Some(&json!(EVENT_SOURCE)),
                Some(&json!(row.read_only)),
                Some(&json!(row.region)),
                Some(&json!("AwsApiCall")),
                Some(&json!(::engine::emulator_account_id())),
            ),
            "case {:?}: expected the call's own record, got {record}",
            row.case
        );
        assert_eq!(
            record.get("errorCode"),
            row.error_code.map(|code| json!(code)).as_ref(),
            "case {:?}: expected error code {:?}, got {record}",
            row.case,
            row.error_code
        );
        // The message a record carries is the one the CALLER was answered with, down to the
        // byte: a client joining an SDK failure to its audit record reads one text.
        assert_eq!(
            record.get("errorMessage").cloned(),
            answered_message(&answered.body),
            "case {:?}: expected the record to carry the caller's own message, got {record}",
            row.case
        );
        // A dispatched call records what it was dispatched with: the member every row
        // carries is the namespace it named.
        assert_eq!(
            record.pointer("/requestParameters/scope"),
            row.body.get("Scope"),
            "case {:?}: a dispatched call records the parameters it carried, got {record}",
            row.case
        );
        let elements = record.get("responseElements");
        if row.answered {
            assert_ne!(
                elements,
                Some(&Value::Null),
                "case {:?}: a mutating call records what it answered, got {record}",
                row.case
            );
        } else {
            assert_eq!(
                elements,
                Some(&Value::Null),
                "case {:?}: a read, and a call that failed, record no response elements, got \
                 {record}",
                row.case
            );
        }
        // The lock-token chain, which is what makes event history an audit of the EDITS of a
        // web ACL: the token the caller sent is in the parameters of every update's record,
        // and the token the accepted update answered is in that record's response elements.
        if row.operation == "UpdateWebACL" {
            assert_eq!(
                record.pointer("/requestParameters/lockToken"),
                row.body.get("LockToken"),
                "case {:?}: an update records the lock token it was sent, got {record}",
                row.case
            );
        }
        if row.operation == "UpdateWebACL" && row.error_code.is_none() {
            let answered_next = answered.body["NextLockToken"].as_str().unwrap_or_else(|| {
                panic!(
                    "case {:?}: an accepted update answers a NextLockToken: {}",
                    row.case, answered.body
                )
            });
            assert_eq!(
                record.pointer("/responseElements/nextLockToken"),
                Some(&json!(answered_next)),
                "case {:?}: an accepted update records the next lock token it answered, got \
                 {record}",
                row.case
            );
            rotated_token = Some(answered_next.to_string());
        }
    }
    assert!(
        rotated_token.is_some_and(|rotated| rotated != acl_lock),
        "case \"the web ACL updated under its current lock token\": the accepted update \
         rotates the token, so the record reports a different one from the create's"
    );

    // Each call is answered under an id of its own, which is what the per-row lookup above
    // rests on: two calls to one operation are two records, told apart by that id.
    named_requests.sort();
    named_requests.dedup();
    assert_eq!(
        named_requests.len(),
        rows.len() + 1,
        "each call is answered under an id of its own, got {named_requests:?}"
    );
}

/// One row: a call and whether a record of it belongs in event history.
struct NamedRow {
    case: &'static str,
    operation: &'static str,
    body: Value,
    /// The status the caller is answered with.
    status: u16,
    /// Whether the call REACHED an operation: event history holds the calls an account's
    /// APIs actually served, so a request refused before any handler ran leaves no record —
    /// and still names the request it answered.
    dispatched: bool,
}

/// RULE: every response names the request it answered, whichever layer answered it — a
/// handler, a precondition WAF takes ahead of the request boundary, the request validator,
/// or the router's own routing failure.
#[tokio::test]
async fn every_response_names_the_request_it_answers() {
    let emulator = Audited::new();
    let rows = vec![
        NamedRow {
            case: "a call the handler served",
            operation: "ListWebACLs",
            body: json!({ "Scope": "REGIONAL" }),
            status: 200,
            dispatched: true,
        },
        NamedRow {
            case: "a modelled refusal the handler answered",
            operation: "GetWebACL",
            body: json!({ "Name": "never-created", "Scope": "REGIONAL", "Id": MISSING_ID }),
            status: 400,
            dispatched: true,
        },
        NamedRow {
            // The namespace this endpoint cannot act in: the precondition WAF takes ahead
            // of the request boundary, answered by the gate in front of the operation.
            case: "a refusal a precondition answered ahead of the boundary",
            operation: "ListIPSets",
            body: json!({ "Scope": "CLOUDFRONT" }),
            status: 400,
            dispatched: false,
        },
        NamedRow {
            // A value outside a modelled constraint: refused by the request validator
            // before any handler ran, so no typed call a record is built from happened.
            case: "a refusal raised before any handler ran",
            operation: "GetWebACL",
            body: json!({ "Name": "", "Scope": "REGIONAL", "Id": MISSING_ID }),
            status: 400,
            dispatched: false,
        },
        NamedRow {
            // A target this model binds no operation to: the routing failure the entry
            // renders, which no operation of this service produced.
            case: "a request naming no modelled operation",
            operation: "NotAnOperation",
            body: json!({}),
            status: 501,
            dispatched: false,
        },
    ];

    let mut named: Vec<String> = Vec::new();
    for row in &rows {
        let answered = emulator
            .call(TEST_REGION, row.operation, row.body.clone())
            .await;
        assert_eq!(
            answered.status, row.status,
            "case {:?}: expected status {}, got {} with {}",
            row.case, row.status, answered.status, answered.body
        );
        assert!(
            !answered.request_id.is_empty(),
            "case {:?}: expected the response to name the request it answers in the \
             {REQUEST_ID_HEADER} header, got {} with {}",
            row.case,
            answered.status,
            answered.body
        );
        let records = emulator.records();
        let recorded = records
            .iter()
            .filter(|event| event.get("requestID") == Some(&json!(answered.request_id)))
            .count();
        assert_eq!(
            recorded,
            usize::from(row.dispatched),
            "case {:?}: expected {} record(s) of the call answered under {:?}, got {records:?}",
            row.case,
            usize::from(row.dispatched),
            answered.request_id
        );
        named.push(answered.request_id.clone());
    }
    named.sort();
    named.dedup();
    assert_eq!(
        named.len(),
        rows.len(),
        "every response names its own request, got {named:?}"
    );
}
