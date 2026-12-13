// SPDX-License-Identifier: CC0-1.0

//! What this service RECORDS of the control-plane calls it serves: the management events
//! CloudTrail reports for API Gateway and delivers into every logging trail's bucket.
//!
//! THE RULE UNDER TEST: a service records every control-plane call it serves as a management
//! event of its own event source — `apigateway.amazonaws.com` here — whatever that call
//! answered. A call it served, a call its handler refused and a call the layer in front of
//! the operation refused are all events of the account, each carrying the operation's own
//! name as `eventName`, that operation's own read/write semantics as `readOnly`, the Region
//! the call was served in, the caller the credential speaks for, the error code and message
//! the caller was answered with, and the `requestID` that very response named — so a client
//! holding a response finds the record of that one call. A call that was DISPATCHED records
//! the parameters it was dispatched with and, when it changed something, what it answered; a
//! call refused before it reached the operation records neither. A credential never goes
//! into the trail: a record of a call that mints or answers an API key carries the redaction
//! literal in place of the key's own secret.
//!
//! The rows span what the rule generalises over: the OPERATION (a create, a read of one
//! record, a listing that names none, an update, a delete, a write on a child resource), the
//! four outcomes a call can have (served, refused by the handler, refused ahead of dispatch
//! by the constraint walk or by the query-value conversion, refused by the IAM gate), the
//! operation's read/write kind and the PRINCIPAL the credential speaks for — not one
//! recorded call.
//!
//! Every call goes over the wire the way a client makes it, through this crate's own harness,
//! and the records are read back out of the SHARED management-event log in the engine the
//! service is mounted on: the one store CloudTrail's own reader reports and its trail
//! delivery writes log files from.

use bytes::Bytes;
use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};

use crate::rest_api_lifecycle::{create_api, string_member, Gateway};
use crate::stage_invoke_identity_policy::{given_policy, given_session, Entity, SESSION_KEY_ID};

/// The `eventSource` CloudTrail stamps on a management event of this service, spelled here
/// independently of the crate under test.
const EVENT_SOURCE: &str = "apigateway.amazonaws.com";

/// The account's own published credential, which every call below but the denied one is
/// signed with.
const ACCOUNT_KEY_ID: &str = "AKIAIOSFODNN7EXAMPLE";

/// The Region every call below is signed for, which is the Region its record is of.
const REGION: &str = "us-east-1";

/// The `eventType` of an API call's record, and the `eventCategory` a control-plane call
/// falls in — both spelled here independently of the crate under test.
const EVENT_TYPE: &str = "AwsApiCall";
const EVENT_CATEGORY: &str = "Management";

/// The literal a record carries in place of a value it withholds, spelled here independently
/// of the crate under test.
const WITHHELD: &str = "HIDDEN_DUE_TO_SECURITY_REASONS";

/// The header a response names the request it answers in, lowercased as HTTP compares it.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The fewest characters a caller-supplied `ApiKey$value` may carry (`CreateApiKey`'s own
/// bound, as the sibling `api_key_lifecycle` suite states it).
const MIN_API_KEY_VALUE_CHARS: usize = 20;

/// A rest api id of the right shape that this account holds no api for: what the rows whose
/// call is refused address.
const ABSENT_API: &str = "abcde12345";

/// One answered request: the status, the error code, the id the response named its request
/// by and the parsed body.
struct Answered {
    status: u16,
    error: Option<String>,
    request_id: String,
    body: Value,
}

/// Make one control-plane request over the wire and read the whole answer, the
/// `x-amzn-requestid` header included — which the harness's own `call` does not expose and
/// this suite joins each record to its response by.
async fn answered(gateway: &Gateway, method: &str, uri: &str, body: Option<Value>) -> Answered {
    answered_as(gateway, ACCOUNT_KEY_ID, method, uri, body).await
}

/// [`answered`], signed with the credential `access_key_id` names — what a row whose caller
/// is a role session the account's policies allow nothing of varies.
async fn answered_as(
    gateway: &Gateway,
    access_key_id: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Answered {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("apigateway.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential={access_key_id}/20260101/{REGION}/apigateway/aws4_request, \
                 SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(Bytes::from(payload))
        .expect("the test request is well formed");
    let response = gateway.send(request).await;
    let status = response.status().as_u16();
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    };
    let error = header("x-amzn-errortype");
    let request_id = header(REQUEST_ID_HEADER).unwrap_or_default();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Answered {
        status,
        error,
        request_id,
        body,
    }
}

/// Every record the shared log holds, oldest first.
fn recorded(gateway: &Gateway) -> Vec<ManagementEvent> {
    let log = gateway.engine().state::<ManagementEventLog>();
    let guard = log.lock();
    guard.iter().cloned().collect()
}

/// The ONE record naming request `request_id` — the join a client holding a response makes
/// into the account's audit trail — as the document CloudTrail reports for it.
fn joined_by_request_id(case: &str, records: &[ManagementEvent], request_id: &str) -> Value {
    assert!(
        !request_id.is_empty(),
        "case {case:?}: the response named no request, so no record can be joined to it"
    );
    let found: Vec<&ManagementEvent> = records
        .iter()
        .filter(|record| record.request_id == request_id)
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one record naming request {request_id:?}, got {}",
        found.len()
    );
    found[0].to_cloudtrail_event_json()
}

/// What the record of one call under test has to say.
struct Expected {
    case: &'static str,
    /// The `eventName`: the operation the request named.
    event_name: &'static str,
    /// The event's `readOnly`: the operation's own property, whatever the call answered.
    read_only: bool,
    /// The status the caller must see, so a row cannot pass on a call that did something
    /// else than the row says.
    status: u16,
    /// The `errorCode` the record must carry, and `None` for a call that was served.
    error_code: Option<&'static str>,
    /// Whether the call was DISPATCHED: a dispatched call's record carries the parameters it
    /// was dispatched with, and one refused ahead of the operation carries none.
    dispatched: bool,
    /// For a dispatched call, `(pointer, value)` pairs its `requestParameters` must hold.
    parameters: Vec<(&'static str, Value)>,
    /// Pointers its `responseElements` must hold: what a MUTATING call that succeeded
    /// answered. Empty for a read and for a refusal, whose `responseElements` is null.
    answered: Vec<&'static str>,
}

/// One row: what the record must say, and the request that produces it.
struct Row {
    expected: Expected,
    method: &'static str,
    uri: String,
    body: Option<Value>,
}

#[tokio::test]
async fn every_control_plane_call_this_service_serves_is_recorded_as_a_management_event() {
    let gateway = Gateway::new();
    // The api the rows below read, update and delete, stood up through this service's own
    // control plane — which is itself a recorded call, asserted as the first row.
    let (api, root) = create_api(&gateway, "audited-api").await;

    let rows = vec![
        Row {
            expected: Expected {
                case: "a create",
                event_name: "CreateRestApi",
                read_only: false,
                status: 201,
                error_code: None,
                dispatched: true,
                parameters: vec![("/name", json!("recorded-create"))],
                answered: vec!["/id", "/name"],
            },
            method: "POST",
            uri: "/restapis".to_string(),
            body: Some(json!({ "name": "recorded-create" })),
        },
        Row {
            expected: Expected {
                case: "a read of one record",
                event_name: "GetRestApi",
                read_only: true,
                status: 200,
                error_code: None,
                dispatched: true,
                parameters: vec![("/restApiId", json!(api))],
                answered: Vec::new(),
            },
            method: "GET",
            uri: format!("/restapis/{api}"),
            body: None,
        },
        Row {
            expected: Expected {
                case: "a listing that names no record",
                event_name: "GetRestApis",
                read_only: true,
                status: 200,
                error_code: None,
                dispatched: true,
                parameters: Vec::new(),
                answered: Vec::new(),
            },
            method: "GET",
            uri: "/restapis".to_string(),
            body: None,
        },
        Row {
            expected: Expected {
                case: "an update",
                event_name: "UpdateRestApi",
                read_only: false,
                status: 200,
                error_code: None,
                dispatched: true,
                parameters: vec![
                    ("/restApiId", json!(api)),
                    ("/patchOperations/0/path", json!("/description")),
                    ("/patchOperations/0/value", json!("audited")),
                ],
                answered: vec!["/id", "/description"],
            },
            method: "PATCH",
            uri: format!("/restapis/{api}"),
            body: Some(json!({
                "patchOperations": [
                    { "op": "replace", "path": "/description", "value": "audited" },
                ]
            })),
        },
        Row {
            expected: Expected {
                case: "a write on a child resource",
                event_name: "CreateResource",
                read_only: false,
                status: 201,
                error_code: None,
                dispatched: true,
                parameters: vec![("/restApiId", json!(api)), ("/pathPart", json!("orders"))],
                answered: vec!["/id", "/pathPart"],
            },
            method: "POST",
            uri: format!("/restapis/{api}/resources/{root}"),
            body: Some(json!({ "pathPart": "orders" })),
        },
        Row {
            expected: Expected {
                // The HANDLER refused this one, so it WAS dispatched: its record carries the
                // parameters it was dispatched with beside the refusal.
                case: "a read the handler refuses",
                event_name: "GetRestApi",
                read_only: true,
                status: 404,
                error_code: Some("NotFoundException"),
                dispatched: true,
                parameters: vec![("/restApiId", json!(ABSENT_API))],
                answered: Vec::new(),
            },
            method: "GET",
            uri: format!("/restapis/{ABSENT_API}"),
            body: None,
        },
        Row {
            expected: Expected {
                // Refused by the layer in FRONT of the operation (a `statusCode` outside its
                // modelled `@pattern`), so it reached no handler: the record names the call
                // and its refusal, and carries no parameters.
                case: "a request refused ahead of the operation",
                event_name: "PutGatewayResponse",
                read_only: false,
                status: 400,
                error_code: Some("ValidationException"),
                dispatched: false,
                parameters: Vec::new(),
                answered: Vec::new(),
            },
            method: "PUT",
            uri: format!("/restapis/{ABSENT_API}/gatewayresponses/DEFAULT_4XX"),
            body: Some(json!({ "statusCode": "6xx" })),
        },
        Row {
            expected: Expected {
                // Refused even earlier, because a query value cannot be CONVERTED to the
                // modelled type of its member: a deserialization failure, and a call that
                // reached no operation either.
                case: "a query value that is not of its member's type",
                event_name: "GetRestApis",
                read_only: true,
                status: 400,
                error_code: Some("SerializationException"),
                dispatched: false,
                parameters: Vec::new(),
                answered: Vec::new(),
            },
            method: "GET",
            uri: "/restapis?limit=abc".to_string(),
            body: None,
        },
        Row {
            expected: Expected {
                case: "a delete",
                event_name: "DeleteRestApi",
                read_only: false,
                status: 202,
                error_code: None,
                dispatched: true,
                parameters: vec![("/restApiId", json!(api))],
                answered: Vec::new(),
            },
            method: "DELETE",
            uri: format!("/restapis/{api}"),
            body: None,
        },
    ];

    for row in rows {
        let Expected {
            case,
            event_name,
            read_only,
            status,
            error_code,
            dispatched,
            parameters,
            answered: answered_pointers,
        } = row.expected;
        let before = recorded(&gateway).len();
        let answer = answered(&gateway, row.method, &row.uri, row.body).await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} ({:?}) with body {}",
            answer.status, answer.error, answer.body
        );
        let records = recorded(&gateway);
        assert_eq!(
            records.len(),
            before + 1,
            "case {case:?}: expected the served call to add exactly one record, went from \
             {before} to {}",
            records.len()
        );
        let event = joined_by_request_id(case, &records, &answer.request_id);
        assert_eq!(
            event["eventSource"],
            json!(EVENT_SOURCE),
            "case {case:?}: expected eventSource {EVENT_SOURCE:?}, got {}",
            event["eventSource"]
        );
        assert_eq!(
            event["eventName"],
            json!(event_name),
            "case {case:?}: expected eventName {event_name:?}, got {}",
            event["eventName"]
        );
        assert_eq!(
            event["readOnly"],
            json!(read_only),
            "case {case:?}: expected readOnly {read_only}, got {}",
            event["readOnly"]
        );
        assert_eq!(
            event["awsRegion"],
            json!(REGION),
            "case {case:?}: expected awsRegion {REGION:?}, got {}",
            event["awsRegion"]
        );
        assert_eq!(
            event["eventType"],
            json!(EVENT_TYPE),
            "case {case:?}: expected eventType {EVENT_TYPE:?}, got {}",
            event["eventType"]
        );
        assert_eq!(
            event["eventCategory"],
            json!(EVENT_CATEGORY),
            "case {case:?}: expected eventCategory {EVENT_CATEGORY:?}, got {}",
            event["eventCategory"]
        );
        assert_eq!(
            event["userIdentity"]["accessKeyId"],
            json!(ACCOUNT_KEY_ID),
            "case {case:?}: expected the record to name the credential the call was signed \
             with, got {}",
            event["userIdentity"]
        );
        match error_code {
            Some(code) => {
                assert_eq!(
                    event["errorCode"],
                    json!(code),
                    "case {case:?}: expected errorCode {code:?}, got {}",
                    event["errorCode"]
                );
                assert!(
                    event["errorMessage"].as_str().is_some_and(|m| !m.is_empty()),
                    "case {case:?}: expected the sentence the caller was answered with, got {}",
                    event["errorMessage"]
                );
            }
            None => assert!(
                event["errorCode"].is_null() && event["errorMessage"].is_null(),
                "case {case:?}: expected a served call to carry no failure, got {} / {}",
                event["errorCode"],
                event["errorMessage"]
            ),
        }
        if dispatched {
            assert!(
                event["requestParameters"].is_object(),
                "case {case:?}: expected the parameters the call was dispatched with, got {}",
                event["requestParameters"]
            );
            for (pointer, value) in parameters {
                let found = event["requestParameters"].pointer(pointer);
                assert_eq!(
                    found,
                    Some(&value),
                    "case {case:?}: expected requestParameters{pointer} to be {value}, got \
                     {found:?} in {}",
                    event["requestParameters"]
                );
            }
        } else {
            assert!(
                event["requestParameters"].is_null(),
                "case {case:?}: a call refused before the operation records no parameters, got {}",
                event["requestParameters"]
            );
        }
        if answered_pointers.is_empty() {
            assert!(
                event["responseElements"].is_null(),
                "case {case:?}: expected no responseElements, got {}",
                event["responseElements"]
            );
        } else {
            for pointer in answered_pointers {
                assert!(
                    event["responseElements"].pointer(pointer).is_some(),
                    "case {case:?}: expected responseElements{pointer}, got {}",
                    event["responseElements"]
                );
            }
        }
    }
}

#[tokio::test]
async fn no_record_of_an_api_key_call_carries_the_key_secret() {
    let gateway = Gateway::new();
    let supplied = "s".repeat(MIN_API_KEY_VALUE_CHARS);

    // A created key, whose secret the caller supplied: the request carried it and the answer
    // repeats it, so both halves of the record would hold it.
    let created = answered(
        &gateway,
        "POST",
        "/apikeys",
        Some(json!({ "name": "audited-key", "value": supplied.clone(), "enabled": true })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case a created key: expected HTTP 201, got {} ({:?})",
        created.status, created.error
    );
    let key = string_member(&created.body, "id", "a created key");

    // And a key the service itself minted, read back through the update that answers the
    // whole record — the second call whose answer carries a secret.
    let updated = answered(
        &gateway,
        "PATCH",
        &format!("/apikeys/{key}"),
        Some(json!({
            "patchOperations": [
                { "op": "replace", "path": "/description", "value": "audited" },
            ]
        })),
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "case an updated key: expected HTTP 200, got {} ({:?})",
        updated.status, updated.error
    );

    let records = recorded(&gateway);
    for (case, request_id) in [
        ("a created key", created.request_id.as_str()),
        ("an updated key", updated.request_id.as_str()),
    ] {
        let event = joined_by_request_id(case, &records, request_id);
        let rendered = event.to_string();
        assert!(
            !rendered.contains(&supplied),
            "case {case:?}: the key's own secret reached the audit trail: {rendered}"
        );
        assert!(
            rendered.contains(WITHHELD),
            "case {case:?}: expected the record to carry {WITHHELD:?} in place of the key's \
             secret, got {rendered}"
        );
    }

    // The boundary of the rule: the same member NAME on an operation whose `value` is no
    // credential is recorded as the call carried it, so the withholding is not a blanket one.
    let api = answered(
        &gateway,
        "POST",
        "/restapis",
        Some(json!({ "name": "value-bearing-patch" })),
    )
    .await;
    assert_eq!(
        api.status, 201,
        "case a patched api: expected HTTP 201, got {} ({:?})",
        api.status, api.error
    );
    let api = string_member(&api.body, "id", "a patched api");
    let patched = answered(
        &gateway,
        "PATCH",
        &format!("/restapis/{api}"),
        Some(json!({
            "patchOperations": [
                { "op": "replace", "path": "/description", "value": "recorded verbatim" },
            ]
        })),
    )
    .await;
    assert_eq!(
        patched.status, 200,
        "case a patched api: expected HTTP 200, got {} ({:?})",
        patched.status, patched.error
    );
    let records = recorded(&gateway);
    let event = joined_by_request_id("a patched api", &records, &patched.request_id);
    let found = event["requestParameters"].pointer("/patchOperations/0/value");
    assert_eq!(
        found,
        Some(&json!("recorded verbatim")),
        "case a patched api: expected the patch value as the call carried it, got {found:?} in {}",
        event["requestParameters"]
    );
}

#[tokio::test]
async fn a_call_the_iam_gate_refuses_is_recorded_with_the_refusal_the_caller_was_answered() {
    let gateway = Gateway::new();
    // The role the seeded session speaks for, holding NO identity-based policy at all: the
    // position a principal the account allows nothing of is in. Both are written through
    // the stores IAM's and STS's own handlers write, by this crate's one seeded-session
    // harness.
    given_session(&gateway);
    given_policy(&gateway, Entity::Role, None);
    // The api the denied call addresses, created under the account's own published
    // credential — which holds no IAM record, so the gate does not bound it.
    let (api, _root) = create_api(&gateway, "denied-read").await;

    let before = recorded(&gateway).len();
    let refused = answered_as(
        &gateway,
        SESSION_KEY_ID,
        "GET",
        &format!("/restapis/{api}"),
        None,
    )
    .await;
    assert_eq!(
        refused.status, 403,
        "case a denied read: expected HTTP 403, got {} ({:?}) with body {}",
        refused.status, refused.error, refused.body
    );
    assert_eq!(
        refused.error.as_deref(),
        Some("AccessDeniedException"),
        "case a denied read: expected the authorization error class, got {:?}",
        refused.error
    );
    let records = recorded(&gateway);
    assert_eq!(
        records.len(),
        before + 1,
        "case a denied read: expected the refused call to add exactly one record, went from \
         {before} to {}",
        records.len()
    );
    let event = joined_by_request_id("a denied read", &records, &refused.request_id);
    assert_eq!(
        event["eventSource"],
        json!(EVENT_SOURCE),
        "case a denied read: expected eventSource {EVENT_SOURCE:?}, got {}",
        event["eventSource"]
    );
    assert_eq!(
        event["eventName"],
        json!("GetRestApi"),
        "case a denied read: expected the operation the request named, got {}",
        event["eventName"]
    );
    // The OPERATION's own property, not the outcome's: a refused read is recorded as a read.
    assert_eq!(
        event["readOnly"],
        json!(true),
        "case a denied read: expected readOnly true, got {}",
        event["readOnly"]
    );
    assert_eq!(
        event["errorCode"],
        json!("AccessDeniedException"),
        "case a denied read: expected the code the caller was answered with, got {}",
        event["errorCode"]
    );
    // The SENTENCE the caller read, not a summary of it: a reader of the trail and the
    // client that was refused see one refusal.
    assert_eq!(
        event["errorMessage"],
        refused.body["message"],
        "case a denied read: expected the sentence the caller was answered with ({}), got {}",
        refused.body["message"],
        event["errorMessage"]
    );
    // A call the permission check stopped was never dispatched, so there is nothing it was
    // dispatched with to record.
    assert!(
        event["requestParameters"].is_null() && event["responseElements"].is_null(),
        "case a denied read: expected neither parameters nor response elements, got {} / {}",
        event["requestParameters"],
        event["responseElements"]
    );
    assert_eq!(
        event["userIdentity"]["accessKeyId"],
        json!(SESSION_KEY_ID),
        "case a denied read: expected the record to name the credential the call was signed \
         with, got {}",
        event["userIdentity"]
    );
}
