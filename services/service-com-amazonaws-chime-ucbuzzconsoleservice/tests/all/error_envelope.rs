// SPDX-License-Identifier: CC0-1.0

//! What this service ANSWERS a failed call with, end to end over the wire.
//!
//! Two rules, each pinned over a SET of inputs rather than one request:
//!
//! 1. a request is checked against the contract the API PUBLISHES for it before it reaches this
//!    service, and against this service's own declarations once it has: a value the published
//!    contract does not admit is refused by the validation layer in front, under that layer's
//!    own shape and with the published bound or value set in the clause, while a value that
//!    contract admits but a NARROWER declaration of this service's own refuses is answered by
//!    the service, under the `BadRequestException` its model declares and stating its own bound.
//!    Which operations have two bounds at all is read off the two models
//!    (`src/service/published_page_size.rs`), so the same page-size member refused on an
//!    operation the published model does not bind quotes this model's own number;
//! 2. every client-error body this service renders carries the `Code` its error class publishes
//!    and the `RequestId` the answer is correlated by — whichever layer answered, and whether
//!    the refusal came from the input-validation layer ahead of any handler or from a handler
//!    itself.
//!
//! The harness is the sibling suite's (`crate::account_user_lifecycle`): one shared engine and
//! the router dispatching restJson1 requests to it, so routing, deserialization, the modelled
//! constraints, the handler and the response envelope are all exercised.

use serde_json::{json, Value};
use service_common::query_error_envelope::is_request_id;
use smithy_server_runtime::MultiServiceRouter;

use crate::account_user_lifecycle::{router, AUTHORIZATION};

/// The header a restJson1 client resolves a failure's error shape from.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The error shape this service answers a refusal of its OWN rules under
/// (`smithy_query(query="shape", shape="BadRequestException")`, HTTP 400), and the `Code` that
/// shape publishes (`smithy_query(query="shape", shape="ErrorCode")`).
const BAD_REQUEST_SHAPE: &str = "BadRequestException";
const BAD_REQUEST_CODE: &str = "BadRequest";

/// The shape the validation layer in FRONT of this service names when it refuses a value the
/// published range does not admit. It is that layer's, so no `Code` of this model's enum names
/// it.
const VALIDATION_SHAPE: &str = "ValidationException";

/// This service's own page-size cap: `ResultMax` is `@range(min: 1, max: 99)`
/// (`smithy_query(query="shape", shape="ResultMax")`).
const PAGE_SIZE_CAP: i64 = 99;

/// The page-size maximum the API PUBLISHES for the telephony space this endpoint shares with
/// the Chime SDK Voice endpoint: that model's `ResultMax` is `@range(min: 1, max: 100)` and it
/// binds the same URIs for the same operation names.
const PUBLISHED_PAGE_SIZE_MAX: i64 = 100;

/// The page-size maximum `ListAccounts` declares, which the published API does not narrow:
/// `ProfileServiceMaxResults` is `@range(min: 1, max: 200)`
/// (`smithy_query(query="operation", operation="ListAccounts")`).
const ACCOUNTS_PAGE_SIZE_MAX: i64 = 200;

/// The value set the published contract declares for `ListPhoneNumbers$FilterName`
/// (`PhoneNumberAssociationName` in the Chime SDK Voice model: `VoiceConnectorId`,
/// `VoiceConnectorGroupId`, `SipRuleId`), in the order the layer in front lists a set — which is
/// not the order either model declares it in.
const PUBLISHED_FILTER_NAMES: &str = "SipRuleId, VoiceConnectorId, VoiceConnectorGroupId";

/// One answer of this service: the status, the parsed JSON body and the error shape the
/// response names.
struct Reply {
    status: u16,
    body: Value,
    error_type: Option<String>,
}

impl Reply {
    /// The `message` member the validation report travels in, or the `Message` member a
    /// modelled error declares.
    fn sentence(&self, case: &str) -> String {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected a sentence, got {}", self.body))
            .to_string()
    }
}

/// Send one request to `router` and report what it answered.
async fn call(router: &MultiServiceRouter, method: &str, path: &str, body: Option<Value>) -> Reply {
    let payload = match body {
        Some(value) => bytes::Bytes::from(serde_json::to_vec(&value).expect("serialize body")),
        None => bytes::Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://chime.us-east-1.amazonaws.com{path}"))
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(payload)
        .expect("build request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get(ERROR_TYPE_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.body().clone();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|err| {
            panic!(
                "{method} {path}: the body is not JSON ({err}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Reply {
        status,
        body,
        error_type,
    }
}

/// RULE 1: which layer refuses a request, and what its clause states — over both telephony list
/// operations, an operation of the same page-size member whose URI the published model does not
/// bind, the classes a page size can break, and an enumerated member whose published value set is
/// narrower than this model's.
#[tokio::test]
async fn a_request_is_refused_by_the_layer_whose_contract_it_broke() {
    let router = router();
    // (case, path, the shape the refusal is answered under, the sentence)
    let mut rows: Vec<(String, String, &str, String)> = Vec::new();
    for space in ["/phone-number-orders", "/phone-numbers"] {
        rows.push((
            format!("{space}: below the minimum both ranges state"),
            format!("{space}?max-results=0"),
            VALIDATION_SHAPE,
            "1 validation error detected: Value '0' at 'maxResults' failed to satisfy \
             constraint: Member must have value greater than or equal to 1"
                .to_string(),
        ));
        rows.push((
            format!("{space}: one above the published maximum"),
            format!("{space}?max-results={}", PUBLISHED_PAGE_SIZE_MAX + 1),
            VALIDATION_SHAPE,
            format!(
                "1 validation error detected: Value '{}' at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to \
                 {PUBLISHED_PAGE_SIZE_MAX}",
                PUBLISHED_PAGE_SIZE_MAX + 1
            ),
        ));
        rows.push((
            format!("{space}: far above the published maximum"),
            format!("{space}?max-results=4096"),
            VALIDATION_SHAPE,
            format!(
                "1 validation error detected: Value '4096' at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to \
                 {PUBLISHED_PAGE_SIZE_MAX}"
            ),
        ));
        rows.push((
            format!("{space}: the published maximum, which this service's cap refuses"),
            format!("{space}?max-results={PUBLISHED_PAGE_SIZE_MAX}"),
            BAD_REQUEST_SHAPE,
            format!(
                "1 validation error detected: Value '{PUBLISHED_PAGE_SIZE_MAX}' at \
                 'maxResults' failed to satisfy constraint: Member must have value less than \
                 or equal to {PAGE_SIZE_CAP}"
            ),
        ));
    }
    // A page size of the SAME member and the same declared maximum on an operation whose URI the
    // published model does not bind: both bounds are this model's own there, so the layer in
    // front refuses it quoting this model's number rather than the published one.
    for size in [PUBLISHED_PAGE_SIZE_MAX, PUBLISHED_PAGE_SIZE_MAX + 1] {
        rows.push((
            format!("/accounts/.../rooms: {size}, a page size the published model does not bind"),
            format!("/accounts/an-account/rooms?max-results={size}"),
            VALIDATION_SHAPE,
            format!(
                "1 validation error detected: Value '{size}' at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to {PAGE_SIZE_CAP}"
            ),
        ));
    }
    // A page size whose maximum the published API does not narrow: both bounds are that
    // member's own, so the layer in front is what refused it.
    rows.push((
        "/accounts: above a maximum the published API does not narrow".to_string(),
        format!("/accounts?max-results={}", ACCOUNTS_PAGE_SIZE_MAX + 1),
        VALIDATION_SHAPE,
        format!(
            "1 validation error detected: Value '{}' at 'maxResults' failed to satisfy \
             constraint: Member must have value less than or equal to {ACCOUNTS_PAGE_SIZE_MAX}",
            ACCOUNTS_PAGE_SIZE_MAX + 1
        ),
    ));
    // An enumerated member whose published value set is NARROWER than this model's: the clause
    // names the published set, listed the way the layer in front lists one.
    rows.push((
        "/phone-numbers: a filter name outside the published value set".to_string(),
        "/phone-numbers?filter-name=VoiceConnectorName&filter-value=x".to_string(),
        VALIDATION_SHAPE,
        format!(
            "1 validation error detected: Value 'VoiceConnectorName' at 'filterName' failed to \
             satisfy constraint: Member must satisfy enum value set: [{PUBLISHED_FILTER_NAMES}]"
        ),
    ));

    for (case, path, shape, sentence) in rows {
        let reply = call(&router, "GET", &path, None).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_type.as_deref(),
            Some(shape),
            "case {case:?}: expected the error shape {shape:?}, got {:?}",
            reply.error_type
        );
        assert_eq!(
            reply.sentence(&case),
            sentence,
            "case {case:?}: expected {sentence:?}, got {:?}",
            reply.sentence(&case)
        );
        // Only a refusal of this service's OWN rules names a `Code` of its model's enum: the
        // layer in front answers under its own shape, which declares no such member.
        let expected_code = (shape == BAD_REQUEST_SHAPE).then_some(BAD_REQUEST_CODE);
        assert_eq!(
            reply.body.get("Code").and_then(Value::as_str),
            expected_code,
            "case {case:?}: expected the Code {expected_code:?}, got {}",
            reply.body
        );
    }
}

/// RULE 1, the other edge: a page size the published range AND this service's cap both admit is
/// served, so the refusals above are the rule's edge and not a blanket rejection — and a
/// success carries neither envelope member.
#[tokio::test]
async fn a_page_size_inside_both_bounds_is_served() {
    let router = router();
    for size in [1, PAGE_SIZE_CAP] {
        let case = format!("max-results={size}");
        let reply = call(&router, "GET", &format!("/accounts?max-results={size}"), None).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected HTTP 200 inside both bounds, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.body.get("RequestId"),
            None,
            "case {case:?}: expected no RequestId on a success, got {}",
            reply.body
        );
        assert_eq!(
            reply.error_type, None,
            "case {case:?}: expected no error shape on a success, got {:?}",
            reply.error_type
        );
    }
}

/// One row of the envelope table: the case, the method, the path, the body, the `Code` the
/// answer carries (or `None` where its class declares none) and the sentence.
type EnvelopeRow = (String, &'static str, String, Option<Value>, Option<&'static str>, String);

/// RULE 2: every client-error body carries the `Code` its error class publishes and a
/// `RequestId` of its own — over the constraint classes the validation layer refuses ahead of
/// any handler and a refusal a HANDLER raised.
#[tokio::test]
async fn every_client_error_carries_the_published_code_and_names_its_request() {
    let router = router();
    let rows: Vec<EnvelopeRow> = vec![
        (
            "the account's required Name absent".to_string(),
            "POST",
            "/accounts".to_string(),
            Some(json!({})),
            // The published contract declares the member too, so the layer in front is what
            // refused the request, under its own shape — which declares no `Code`.
            None,
            "1 validation error detected: Value null at 'name' failed to satisfy constraint: \
             Member must not be null"
                .to_string(),
        ),
        (
            "a page size this service's own cap refuses".to_string(),
            "GET",
            format!("/phone-number-orders?max-results={PUBLISHED_PAGE_SIZE_MAX}"),
            None,
            Some(BAD_REQUEST_CODE),
            format!(
                "1 validation error detected: Value '{PUBLISHED_PAGE_SIZE_MAX}' at \
                 'maxResults' failed to satisfy constraint: Member must have value less than \
                 or equal to {PAGE_SIZE_CAP}"
            ),
        ),
        (
            "a page size the published range refuses".to_string(),
            "GET",
            "/phone-numbers?max-results=0".to_string(),
            None,
            // The layer in front answers under its own shape, which declares no `Code`.
            None,
            "1 validation error detected: Value '0' at 'maxResults' failed to satisfy \
             constraint: Member must have value greater than or equal to 1"
                .to_string(),
        ),
        (
            "an account id that names no account".to_string(),
            "GET",
            "/accounts/nosuchaccount".to_string(),
            None,
            Some("NotFound"),
            "no Amazon Chime account with AccountId nosuchaccount".to_string(),
        ),
    ];

    let mut named: Vec<String> = Vec::new();
    for (case, method, path, body, code, sentence) in rows {
        let reply = call(&router, method, &path, body).await;
        assert!(
            reply.status >= 400,
            "case {case:?}: expected a client error, got {} with body {}",
            reply.status,
            reply.body
        );
        assert_eq!(
            reply.body.get("Code").and_then(Value::as_str),
            code,
            "case {case:?}: expected the Code {code:?}, got {}",
            reply.body
        );
        assert_eq!(
            reply.sentence(&case),
            sentence,
            "case {case:?}: expected {sentence:?}, got {:?}",
            reply.sentence(&case)
        );
        let request_id = reply
            .body
            .get("RequestId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a RequestId member, got {}",
                    reply.body
                )
            })
            .to_string();
        assert!(
            is_request_id(&request_id),
            "case {case:?}: expected a well-formed request id, got {request_id:?}"
        );
        named.push(request_id);
    }

    // Two answers never name the same request: the id belongs to the response, not to the
    // input.
    let mut unique = named.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(
        unique.len(),
        named.len(),
        "two answers named the same request: {named:?}"
    );
}
