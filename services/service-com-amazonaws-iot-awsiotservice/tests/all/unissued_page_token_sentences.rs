// SPDX-License-Identifier: CC0-1.0

//! How each `@paginated` listing of this service refuses a page token it never issued, end to
//! end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — so what is asserted is the status, the error
//! shape and the `message` an SDK surfaces, not an internal function's return value.
//!
//! The rule under test: a well-formed page token a listing never issued is refused with the
//! modelled `InvalidRequestException` (HTTP 400, every listing below declares it,
//! `smithy_query(query="operation",operation="ListThings")`) carrying the FIXED sentence AWS
//! answers THAT operation with. The sentence belongs to the operation and not to the token or
//! to the store: it has no variable part at all, and the listings differ in it right down to
//! the capital of the member name (`Invalid NextToken` against `Invalid nextToken`), the
//! trailing stop (`Next token is invalid.`), what the sentence is about (`Error decoding page
//! token`) and the member a listing pages by (`marker` rather than `nextToken`, named beside
//! the listing it was passed for). One shared sentence for all of them is what a client
//! branching on the message cannot tell an invalid page token from any other invalid request
//! by.
//!
//! The table spans what the rule generalises over rather than one recorded request: seven
//! listings across six planes of this service (the thing registry, billing groups, mitigation
//! actions, job templates, topic rules, topic rule destinations and certificates), both
//! members a page is resumed by, and three ways a token fails to be one THIS listing issued —
//! a value that is not an encoded position at all, an encoded value carrying no position, and
//! a position another listing of this service issued. The admitted side is asserted beside
//! them: a token a listing DID issue resumes that listing, so what the rows pin is the
//! refusal of a foreign token and not the paging itself.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request in this suite is signed for. No refusal here is regional.
const REGION: &str = "us-west-2";

/// `InvalidRequestException` as AWS IoT names it in `x-amzn-errortype`: the shape name, a `:`,
/// and the service's API doc namespace.
const QUALIFIED_INVALID_REQUEST: &str =
    "InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/";

/// A SigV4 `Authorization` header whose credential scope names the `iot` signing name: the
/// scope is how the router picks the claiming service. The signature itself is never checked
/// here — the harness turns request authentication off, exactly as an unauthenticated emulator
/// runs.
fn signed_for_iot() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    /// The `message` the body carries, or `""` when it carries none.
    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// A string member of the body, or `None` when it is absent or not a string.
    fn text(&self, name: &str) -> Option<String> {
        self.body
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it, reached the
/// way the production router reaches it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let host = format!("iot.{REGION}.amazonaws.com");
        let payload = body.map_or_else(bytes::Bytes::new, |value| {
            bytes::Bytes::from(serde_json::to_vec(value).expect("a request body serializes"))
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host)
            .header("authorization", signed_for_iot())
            .header("content-type", "application/json")
            .body(payload)
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_code,
            body,
        }
    }

    async fn get(&self, path: &str) -> Reply {
        self.call("GET", path, None).await
    }
}

/// One listing, the member it resumes a page by, and the sentence AWS refuses a token it never
/// issued with.
struct Listing {
    /// The operation this row is about, for the assertion messages.
    operation: &'static str,
    /// Its `@http` URI (`smithy_query(query="operation",operation="<operation>")`).
    path: &'static str,
    /// The query member the page token travels in: `nextToken` for every listing of this
    /// service but the certificate one, which pages by `marker`.
    member: &'static str,
    /// The FIXED sentence this operation's refusal states, written out per row rather than
    /// read from the code under test.
    refusal: &'static str,
}

/// The rows: one per listing the issue's rule covers, each with the sentence that operation
/// answers.
fn listings() -> Vec<Listing> {
    vec![
        Listing {
            operation: "ListThings",
            path: "/things",
            member: "nextToken",
            refusal: "Invalid NextToken",
        },
        Listing {
            operation: "ListBillingGroups",
            path: "/billing-groups",
            member: "nextToken",
            refusal: "Invalid NextToken",
        },
        Listing {
            operation: "ListMitigationActions",
            path: "/mitigationactions/actions",
            member: "nextToken",
            refusal: "Invalid NextToken",
        },
        Listing {
            operation: "ListJobTemplates",
            path: "/job-templates",
            member: "nextToken",
            refusal: "Next token is invalid.",
        },
        Listing {
            operation: "ListTopicRules",
            path: "/rules",
            member: "nextToken",
            refusal: "Error decoding page token",
        },
        Listing {
            operation: "ListTopicRuleDestinations",
            path: "/destinations",
            member: "nextToken",
            refusal: "Invalid nextToken",
        },
        Listing {
            operation: "ListCertificates",
            path: "/certificates",
            member: "marker",
            refusal: "Invalid/Malformed marker passed for listCertificate",
        },
    ]
}

/// The ways a token fails to be one THIS listing issued, as (case, the token's text).
///
/// Every value satisfies the members' own modelled constraints — `Marker` is
/// `pattern ^[A-Za-z0-9+/]+={0,2}$` (`smithy_query(query="shape",shape="Marker")`), which hex
/// and plain letters both satisfy — so each row reaches the listing rather than being refused
/// for the member's shape.
fn unissued_tokens() -> Vec<(&'static str, String)> {
    vec![
        ("a value that is no encoded position", "zzzz".to_string()),
        ("an encoded value carrying no position", ::hex::encode("no-position-here")),
        (
            "a position another listing issued",
            ::hex::encode("things\u{1f}token-probe"),
        ),
    ]
}

/// RULE: a page token a listing never issued is refused `InvalidRequestException` (400) with
/// the FIXED sentence AWS answers THAT listing with, whichever way the token fails to be one
/// of its own and whichever member it travelled in.
#[tokio::test]
async fn an_unissued_page_token_is_refused_in_each_listings_own_sentence() {
    let emulator = Emulator::new();
    for listing in listings() {
        for (case, token) in unissued_tokens() {
            let reply = emulator
                .get(&format!(
                    "{}?{}={token}",
                    listing.path, listing.member
                ))
                .await;
            assert_eq!(
                (reply.status, reply.error_code.as_deref()),
                (400, Some(QUALIFIED_INVALID_REQUEST)),
                "case {} with {case:?}: expected 400 {QUALIFIED_INVALID_REQUEST}, got {} {:?}",
                listing.operation,
                reply.status,
                reply.body
            );
            assert_eq!(
                reply.message(),
                listing.refusal,
                "case {} with {case:?}: expected {:?}, got {:?}",
                listing.operation,
                listing.refusal,
                reply.message()
            );
        }
    }
}

/// RULE, from the other side: the sentences are the OPERATIONS' own, so the listings do not
/// share one — the rows above would pass against a single shared sentence only if AWS stated
/// one, and it does not.
#[test]
fn the_listings_do_not_share_one_sentence() {
    let mut sentences: Vec<&str> = listings().iter().map(|listing| listing.refusal).collect();
    sentences.sort_unstable();
    sentences.dedup();
    assert_eq!(
        sentences.len(),
        5,
        "expected the seven listings to state five distinct sentences, got {sentences:?}"
    );
}

/// RULE, from the admitted side: a token a listing DID issue resumes that listing, so what the
/// refusals above are about is the token's provenance and not the paging.
#[tokio::test]
async fn a_token_the_listing_issued_resumes_it() {
    let emulator = Emulator::new();

    // Two planes, each paged one row at a time: the registry a thing is created in, and the
    // job templates beside it. Both refuse a foreign token with their own sentence above, so
    // this is the same decision read the other way.
    for thing_name in ["token-probe-a", "token-probe-b"] {
        let created = emulator
            .call("POST", &format!("/things/{thing_name}"), Some(&json!({})))
            .await;
        assert_eq!(
            created.status, 200,
            "setup: CreateThing {thing_name} must be served, got {created:?}"
        );
    }
    for template_id in ["token-probe-x", "token-probe-y"] {
        let created = emulator
            .call(
                "PUT",
                &format!("/job-templates/{template_id}"),
                Some(&json!({
                    "description": "a template the page token probe pages over",
                    "document": "{\"operation\":\"reboot\"}",
                })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "setup: CreateJobTemplate {template_id} must be served, got {created:?}"
        );
    }

    // (case, the listing's path, the member a page is resumed by, the member holding the rows)
    let rows = [
        ("ListThings", "/things", "nextToken", "things"),
        (
            "ListJobTemplates",
            "/job-templates",
            "nextToken",
            "jobTemplates",
        ),
    ];
    for (case, path, member, items) in rows {
        let first = emulator.get(&format!("{path}?maxResults=1")).await;
        assert_eq!(
            first.status, 200,
            "case {case}: the first page must be served, got {first:?}"
        );
        let rows_on_the_page = first
            .body
            .get(items)
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default();
        assert_eq!(
            rows_on_the_page, 1,
            "case {case}: expected one row on the first page, got {:?}",
            first.body
        );
        let token = first
            .text("nextToken")
            .unwrap_or_else(|| panic!("case {case}: the first page must carry a token"));

        let second = emulator
            .get(&format!("{path}?maxResults=1&{member}={token}"))
            .await;
        assert_eq!(
            second.status, 200,
            "case {case}: the token this listing issued must resume it, got {second:?}"
        );
        assert_eq!(
            second
                .body
                .get(items)
                .and_then(Value::as_array)
                .map(Vec::len)
                .unwrap_or_default(),
            1,
            "case {case}: expected the second page to carry the other row, got {:?}",
            second.body
        );
    }
}
