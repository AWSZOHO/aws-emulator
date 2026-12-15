// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for WHICH error a paginated listing answers a `nextToken` past
//! its published span with.
//!
//! The rule under test is per MEMBER, not per service: a listing answers a token of
//! its own whose published span has elapsed with the error its OWN `nextToken`
//! documentation names for that trigger. The two module listings carry
//! "Each pagination token expires after 24 hours; using an expired token fails with
//! ValidationException." on that member (`smithy_query(query="doc",
//! shape="ListAvailableModulesRequest", member="nextToken")`, and the same for
//! `ListAvailableModuleVersionsRequest`), so they answer the modelled
//! `ValidationException` they declare (HTTP 400). The listings addressed to gateways
//! carry a different sentence on the same member — "Using an expired pagination token
//! will return an HTTP 400 InvalidToken error." (`smithy_query(query="doc",
//! shape="ListRequesterGatewaysRequest", member="nextToken")`) — and keep answering
//! that code, which is the row below that pins the rule in the other direction; the
//! rest of those surfaces are covered by `pagination_token_refusal.rs`.
//!
//! The table spans what the rule generalises over: both surfaces whose member names
//! the modelled error and one whose member names the unmodelled code; a walk over the
//! whole catalog, a walk narrowed by a filter, and a walk addressed to a parent
//! resource with and without a filter; the age of the token, at the published bound,
//! one second past it and far past it; and, for the refusal that must NOT be read as
//! expiry, the forms a token the store never minted can take.
//!
//! Nothing here waits for the clock: a token of any age is minted at a computed
//! issuing instant, through the store's own codec and under the store's own secret,
//! so the outcome cannot turn on how fast the host runs.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::Value;
use service_com_amazonaws_rtbfabric_rtbfabric::state::{
    encode_next_token, listed_modules, service_state, PageTokenKey, Walk,
    MODULE_VERSION_STATUS_ACTIVE, SUBSCRIPTION_TYPE_AWS_BUILT_IN, TOKEN_LIFETIME,
};
use service_com_amazonaws_rtbfabric_rtbfabric::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the test signs for.
const REGION: &str = "us-west-2";

/// The status every refusal of a `nextToken` carries: both documented sentences name
/// HTTP 400, and the modelled client-input error is a 400 as well
/// (`smithy_query(query="operation", operation="ListAvailableModules")`).
const REFUSAL_STATUS: u16 = 400;

/// The modelled client-input error both module listings declare, which their own
/// `nextToken` documentation names for an expired token.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The unmodelled code the gateway listings' `nextToken` documentation names for the
/// same trigger, written out here rather than read back from the crate under test.
const INVALID_TOKEN: &str = "InvalidToken";

/// The published span, in hours, from either sentence — what the refusal has to
/// state, so a caller learns that restarting the walk is the fix.
const PUBLISHED_SPAN_HOURS: u64 = 24;

fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or_default().to_string()
}

/// The one emulated service, behind the same `MultiServiceRouter` the production
/// router assembles, so these calls take the real deserialize -> validate -> handle
/// -> serialize path.
struct Fabric {
    router: MultiServiceRouter,
    /// The same engine the service was built on, so a test can mint a token the store
    /// itself would have minted — the only way to hold an authentic token of any
    /// chosen age, since the secret it is authenticated under is never revealed.
    engine: Arc<engine::InMemoryEngine>,
}

impl Fabric {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// The store's own page-token secret, so a token this test hands over is one the
    /// store itself would have issued.
    fn token_key(&self) -> PageTokenKey {
        service_state(&*self.engine)
            .expect("the service's own store")
            .lock()
            .page_tokens
    }

    /// A `nextToken` this store itself would have handed out for `walk`, issued `age`
    /// before now. The issuing instant is computed rather than waited for.
    fn token_aged(&self, walk: &Walk, cursor: &str, age: Duration) -> String {
        let issued_at = SystemTime::now()
            .checked_sub(age)
            .expect("an issuing instant inside the clock's range");
        encode_next_token(&self.token_key(), walk, cursor, issued_at)
    }

    /// Send one restJson1 GET and return `(status, the error code, parsed body)`.
    async fn get(&self, path: &str) -> (u16, String, Value) {
        let request = ::http::Request::builder()
            .method("GET")
            .uri(format!("https://rtbfabric.{REGION}.amazonaws.com{path}"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/rtbfabric/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(Bytes::new())
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        let code = text(&parsed, "__type");
        (status, code, parsed)
    }

    /// Replay `token` on one listing, and return `(status, code, message)`.
    async fn resume(&self, listing: &Listing, token: &str) -> (u16, String, String) {
        let joiner = if listing.path.contains('?') { '&' } else { '?' };
        let (status, code, body) = self
            .get(&format!("{}{joiner}nextToken={token}", listing.path))
            .await;
        (status, code, text(&body, "message"))
    }
}

/// One paginated listing: the path a token is replayed on, the walk its tokens are
/// bound to, a cursor of the kind that walk pages by, and the error code its own
/// `nextToken` documentation names for a token past its published span.
struct Listing {
    name: &'static str,
    operation: &'static str,
    path: String,
    walk: Walk,
    cursor: String,
    expired_code: &'static str,
}

/// The surfaces the rule spans: both listings whose member names the modelled error,
/// each with and without the filter that narrows its walk, and one listing whose
/// member names the unmodelled code instead.
///
/// The cursors are values of the member each listing orders by, taken from the
/// catalog's own codec: which record a cursor names does not bear on whether the
/// token carrying it is still inside its span.
fn listings() -> Vec<Listing> {
    let catalog = listed_modules();
    let module = catalog.first().expect("the catalog holds a module");
    let version = module
        .listed_versions()
        .first()
        .copied()
        .expect("the module holds a listed version");

    vec![
        Listing {
            name: "a walk over the whole module catalog",
            operation: "ListAvailableModules",
            path: "/available-modules".to_string(),
            walk: Walk::within("ListAvailableModules", &[""]),
            cursor: module.cursor(),
            expired_code: VALIDATION_EXCEPTION,
        },
        Listing {
            name: "a walk over the catalog narrowed by subscription type",
            operation: "ListAvailableModules",
            path: format!("/available-modules?subscriptionType={SUBSCRIPTION_TYPE_AWS_BUILT_IN}"),
            walk: Walk::within("ListAvailableModules", &[SUBSCRIPTION_TYPE_AWS_BUILT_IN]),
            cursor: module.cursor(),
            expired_code: VALIDATION_EXCEPTION,
        },
        Listing {
            name: "a walk over one module's versions",
            operation: "ListAvailableModuleVersions",
            path: format!("/available-modules/{}/versions", module.module_id),
            walk: Walk::within("ListAvailableModuleVersions", &[module.module_id, ""]),
            cursor: version.cursor(),
            expired_code: VALIDATION_EXCEPTION,
        },
        Listing {
            name: "a walk over one module's versions narrowed by status",
            operation: "ListAvailableModuleVersions",
            path: format!(
                "/available-modules/{}/versions?status={MODULE_VERSION_STATUS_ACTIVE}",
                module.module_id
            ),
            walk: Walk::within(
                "ListAvailableModuleVersions",
                &[module.module_id, MODULE_VERSION_STATUS_ACTIVE],
            ),
            cursor: version.cursor(),
            expired_code: VALIDATION_EXCEPTION,
        },
        Listing {
            name: "a listing whose own member names the unmodelled code",
            operation: "ListRequesterGateways",
            path: "/requester-gateways".to_string(),
            walk: Walk::of("ListRequesterGateways"),
            cursor: "rtb-gw-0000000000000001".to_string(),
            expired_code: INVALID_TOKEN,
        },
    ]
}

/// The ages a token past its span can have: the published bound itself — a token at
/// the bound is already spent, since the span is how long it stays usable — one
/// second past it, and far past it.
fn expired_ages() -> [(&'static str, Duration); 3] {
    [
        ("exactly the published span", TOKEN_LIFETIME),
        (
            "one second past the published span",
            TOKEN_LIFETIME + Duration::from_secs(1),
        ),
        ("a week of spans past it", TOKEN_LIFETIME * 7),
    ]
}

#[tokio::test]
async fn each_listing_answers_an_expired_token_with_the_error_its_own_member_documents() {
    let fabric = Fabric::new();

    for listing in listings() {
        for (age_case, age) in expired_ages() {
            let row = format!("{} / {age_case}", listing.name);
            let token = fabric.token_aged(&listing.walk, &listing.cursor, age);
            let (status, code, message) = fabric.resume(&listing, &token).await;

            assert_eq!(
                status, REFUSAL_STATUS,
                "case {row:?}: expected the documented status for an expired token, got {status} with code {code:?} and message {message:?}"
            );
            assert_eq!(
                code, listing.expired_code,
                "case {row:?}: expected the error code this listing's own nextToken documentation names, got {code:?} with message {message:?}"
            );
            assert!(
                message.contains("expired")
                    && message.contains(&format!("{PUBLISHED_SPAN_HOURS} hours"))
                    && message.contains(listing.operation),
                "case {row:?}: expected the refusal to state that this listing's token expired after the published span, got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_token_no_walk_issued_is_refused_as_unrecognised_rather_than_as_expired() {
    let fabric = Fabric::new();
    let rows = listings();

    for (index, listing) in rows.iter().enumerate() {
        // Another listing of this service, whose own live token this walk must
        // refuse rather than read as a cursor into its own enumeration.
        let stranger = &rows[(index + 1) % rows.len()];

        for (form, token) in [
            ("not hex at all", "not-a-token".to_string()),
            ("an odd number of hex digits", "abc".to_string()),
            ("hex carrying no cursor", "6162".to_string()),
            ("far longer than any issued token", "61".repeat(256)),
            (
                "another listing's live token",
                fabric.token_aged(&stranger.walk, &stranger.cursor, Duration::from_secs(0)),
            ),
            // This very walk's scope and cursor, authenticated under a secret this
            // store never minted under: the cursor cannot be read at all, so the
            // token's age is unknown and the refusal is not the expired one, however
            // old the instant inside it claims to be.
            (
                "this walk's own shape under another store's secret",
                encode_next_token(
                    &PageTokenKey::new(),
                    &listing.walk,
                    &listing.cursor,
                    SystemTime::now()
                        .checked_sub(TOKEN_LIFETIME * 2)
                        .expect("an issuing instant inside the clock's range"),
                ),
            ),
        ] {
            let row = format!("{} / {form}", listing.name);
            let (status, code, message) = fabric.resume(listing, &token).await;

            assert_eq!(
                status, REFUSAL_STATUS,
                "case {row:?}: expected {token:?} to be refused with the modelled status, got {status} with code {code:?} and message {message:?}"
            );
            assert_eq!(
                code, VALIDATION_EXCEPTION,
                "case {row:?}: expected a token no walk issued to carry the operation's modelled error code, got {code:?} with message {message:?}"
            );
            assert!(
                !message.contains("expired"),
                "case {row:?}: a token that cannot be read at all has no known age, so it must not be refused as expired, got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn each_listing_resumes_from_its_own_token_while_it_is_inside_its_span() {
    let fabric = Fabric::new();

    // Inside the span, with generous room on either side of the bound, so the
    // outcome cannot turn on how fast the host runs.
    let ages = [
        ("just issued", Duration::from_secs(0)),
        (
            "an hour inside the published span",
            TOKEN_LIFETIME - Duration::from_secs(3_600),
        ),
        ("a minute inside the published span", Duration::from_secs(60)),
    ];

    for listing in listings() {
        for (age_case, age) in ages {
            let row = format!("{} / {age_case}", listing.name);
            let token = fabric.token_aged(&listing.walk, &listing.cursor, age);
            let (status, code, message) = fabric.resume(&listing, &token).await;
            assert_eq!(
                status, 200,
                "case {row:?}: expected a token inside its published span to be resumed from, got {status} with code {code:?} and message {message:?}"
            );
        }
    }
}
