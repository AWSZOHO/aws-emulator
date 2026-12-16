// SPDX-License-Identifier: CC0-1.0

//! The crate's one page-token rule, driven through an operation of each of the five
//! paginated listings that used to state it inline.
//!
//! Every case here drives the service the way the production router does — a buffered
//! `http::Request` in, a buffered `http::Response` out — so what it asserts is the wire
//! behaviour a client sees, not the shape of a Rust struct.
//!
//! The RULE: every paginated listing of this service answers a `NextToken` it did not issue
//! with ONE refusal — the modelled `BadRequestException` (HTTP 400) carrying
//! [`super::UNISSUED_PAGE_TOKEN_CODE`] and [`super::UNISSUED_PAGE_TOKEN_MESSAGE`] — and a
//! token is one a listing issued only under that listing's own scope, so a token another
//! listing of the same store minted resumes nothing here.
//!
//! The table spans what the rule generalises over: which listing serves the request (all
//! five, including the account-wide one whose scope carries no ARN) against how the token
//! fails to be one that listing issued (a value that is not hex at all, a well-formed hex
//! value no key authenticated, a RE-SPELLING of a token this very listing issued, and a token
//! another listing of the same store issued over the same store's key).

use std::sync::Arc;

use ::bytes::Bytes;
use ::serde_json::{json, Value};
use ::smithy_server_runtime::MultiServiceRouter;

/// The region every request below signs for, which the minted ARNs are scoped to.
const REGION: &str = "us-west-2";

/// A well-formed Amazon Lex V2 bot-alias ARN, which `Configuration.Lex.LexBotAliasArn` is
/// pattern-bound to (`smithy_query(query="shape",shape="LexConfiguration")`).
const LEX_BOT_ALIAS_ARN: &str =
    "arn:aws:lex:us-west-2:123456789012:bot-alias/BOTIDAAAAA/ALIASAAAAA";

/// This service mounted on one shared engine, behind the production router.
/// Request authentication is switched off, so the signature itself is never checked.
fn emulator() -> MultiServiceRouter {
    let engine = Arc::new(::engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(engine));
    router
}

/// One caller value as the single URI component it occupies, through the maintained coder
/// for that encoding: an ARN carries `:` and `/`, which a path segment and a query value
/// both escape.
fn uri_component(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC)
        .to_string()
}

/// One buffered request in, the status and the parsed body out.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    path_and_query: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .map(|body| Bytes::from(::serde_json::to_vec(&body).expect("a serializable body")))
        .unwrap_or_default();
    let host = format!("identity-chime.{REGION}.amazonaws.com");
    let request = ::http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path_and_query}"))
        .header("host", host.clone())
        .header("content-type", "application/json")
        // A SigV4 `Authorization` header is how a request names the service it is for and
        // the region it addressed.
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/chime/aws4_request, \
                 SignedHeaders=host, Signature=00"
            ),
        )
        .body(payload)
        .expect("a well-formed request");
    let answer = router.dispatch(request).await;
    let status = answer.status().as_u16();
    let raw = answer.into_body();
    if raw.is_empty() {
        return (status, Value::Null);
    }
    let parsed = ::serde_json::from_slice(&raw).unwrap_or_else(|_| {
        panic!(
            "{method} {path_and_query} answered {status} with a non-JSON body: {:?}",
            String::from_utf8_lossy(&raw)
        )
    });
    (status, parsed)
}

/// Mint one resource and answer the ARN member the create reported, failing the test when
/// the create was refused.
async fn created(
    router: &MultiServiceRouter,
    path: &str,
    body: Value,
    member: &str,
    case: &str,
) -> String {
    let (status, answer) = call(router, "POST", path, Some(body)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected the create at {path} to answer 201, got {status} with \
         {answer:?}"
    );
    answer[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create reported no {member}: {answer:?}"))
        .to_string()
}

/// One paginated listing of this service, as a caller reaches it.
struct Listing {
    /// The operation it serves, which is also the first field of its token's scope.
    operation: &'static str,
    /// Everything before the query string of the request that drives it.
    path: String,
    /// The query parameter the listing REQUIRES (the parent it pages under), already
    /// percent-encoded, or empty for the listing that pages the account's own collection.
    required_query: String,
    /// The response member carrying the page.
    member: &'static str,
}

impl Listing {
    /// One page of this listing at `max_results`, resuming after `next_token`.
    async fn page(
        &self,
        router: &MultiServiceRouter,
        max_results: i32,
        next_token: Option<&str>,
    ) -> (u16, Value) {
        let mut query = self.required_query.clone();
        if !query.is_empty() {
            query.push('&');
        }
        query.push_str(&format!("max-results={max_results}"));
        if let Some(token) = next_token {
            query.push_str(&format!("&next-token={}", uri_component(token)));
        }
        call(router, "GET", &format!("{}?{query}", self.path), None).await
    }

    /// How many entries a page of this listing reported.
    fn reported(&self, body: &Value) -> usize {
        body[self.member].as_array().map_or(0, Vec::len)
    }
}

/// A store holding two entries in each of the five paginated collections, so every listing
/// both issues a token at `MaxResults` 1 and has a position after it that an unissued token
/// could name.
async fn listings(router: &MultiServiceRouter) -> Vec<Listing> {
    let instance = created(
        router,
        "/app-instances",
        json!({ "Name": "paging", "ClientRequestToken": "tok-instance-0" }),
        "AppInstanceArn",
        "the instance the per-parent listings page under",
    )
    .await;
    // A second instance, so the account-wide listing pages as well.
    created(
        router,
        "/app-instances",
        json!({ "Name": "paging-sibling", "ClientRequestToken": "tok-instance-1" }),
        "AppInstanceArn",
        "the second instance of the account-wide listing",
    )
    .await;

    let mut users: Vec<String> = Vec::new();
    for index in 0..2 {
        users.push(
            created(
                router,
                "/app-instance-users",
                json!({
                    "AppInstanceArn": instance,
                    "AppInstanceUserId": format!("user-{index}"),
                    "Name": format!("user-{index}"),
                    "ClientRequestToken": format!("tok-user-{index}"),
                }),
                "AppInstanceUserArn",
                "a user of the paged instance",
            )
            .await,
        );
    }
    for index in 0..2 {
        created(
            router,
            "/app-instance-bots",
            json!({
                "AppInstanceArn": instance,
                "Name": format!("bot-{index}"),
                "ClientRequestToken": format!("tok-bot-{index}"),
                "Configuration": {
                    "Lex": {
                        "LexBotAliasArn": LEX_BOT_ALIAS_ARN,
                        "LocaleId": "en_US",
                        "RespondsTo": "STANDARD_MESSAGES",
                    }
                },
            }),
            "AppInstanceBotArn",
            "a bot of the paged instance",
        )
        .await;
    }
    for index in 0..2 {
        // `ResourceArn` is the Amazon Pinpoint application ARN
        // `smithy_query(query="operation",operation="RegisterAppInstanceUserEndpoint")`
        // documents, whose application id is 32 hexadecimal characters.
        created(
            router,
            &format!("/app-instance-users/{}/endpoints", uri_component(&users[0])),
            json!({
                "ClientRequestToken": format!("tok-endpoint-{index}"),
                "Type": "APNS",
                "ResourceArn": format!(
                    "arn:aws:mobiletargeting:us-east-1:123456789012:apps/{:032x}",
                    index + 1
                ),
                "EndpointAttributes": { "DeviceToken": format!("device-token-{index}") },
            }),
            "EndpointId",
            "an endpoint of the paged user",
        )
        .await;
    }
    for user in &users {
        let (status, answer) = call(
            router,
            "POST",
            &format!("/app-instances/{}/admins", uri_component(&instance)),
            Some(json!({ "AppInstanceAdminArn": user })),
        )
        .await;
        assert_eq!(
            status, 201,
            "expected the promotion of {user} to answer 201, got {status} with {answer:?}"
        );
    }

    let encoded_instance = uri_component(&instance);
    vec![
        Listing {
            operation: "ListAppInstances",
            path: "/app-instances".to_string(),
            required_query: String::new(),
            member: "AppInstances",
        },
        Listing {
            operation: "ListAppInstanceUsers",
            path: "/app-instance-users".to_string(),
            required_query: format!("app-instance-arn={encoded_instance}"),
            member: "AppInstanceUsers",
        },
        Listing {
            operation: "ListAppInstanceBots",
            path: "/app-instance-bots".to_string(),
            required_query: format!("app-instance-arn={encoded_instance}"),
            member: "AppInstanceBots",
        },
        Listing {
            operation: "ListAppInstanceUserEndpoints",
            path: format!("/app-instance-users/{}/endpoints", uri_component(&users[0])),
            required_query: String::new(),
            member: "AppInstanceUserEndpoints",
        },
        Listing {
            operation: "ListAppInstanceAdmins",
            path: format!("/app-instances/{encoded_instance}/admins"),
            required_query: String::new(),
            member: "AppInstanceAdmins",
        },
    ]
}

/// RULE: every paginated listing answers a `NextToken` it did not issue with the one modelled
/// `BadRequestException` (HTTP 400) the crate states once, carrying one `Code` and one
/// sentence — while the token it DID issue resumes it.
#[tokio::test]
async fn every_listing_answers_a_token_it_did_not_issue_with_the_one_refusal() {
    let router = emulator();
    let listings = listings(&router).await;

    // What each listing actually issued: the token off its first page of one entry.
    let mut issued: Vec<String> = Vec::new();
    for listing in &listings {
        let operation = listing.operation;
        let (status, first) = listing.page(&router, 1, None).await;
        assert_eq!(
            status, 200,
            "case {operation:?}: a first page of one entry answered {status} with {first:?}"
        );
        assert_eq!(
            listing.reported(&first),
            1,
            "case {operation:?}: expected a first page of one entry, got {first:?}"
        );
        issued.push(
            first["NextToken"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {operation:?}: a first page of one entry issued no NextToken: \
                         {first:?}"
                    )
                })
                .to_string(),
        );
    }

    for (index, listing) in listings.iter().enumerate() {
        let operation = listing.operation;
        let token = &issued[index];

        // The token this listing issued resumes it: the rule refuses what a listing did not
        // issue and nothing else.
        let (status, resumed) = listing.page(&router, 1, Some(token)).await;
        assert_eq!(
            status, 200,
            "case {operation:?} / the token this listing issued: expected the page to be \
             served, got {status} with {resumed:?}"
        );
        assert_eq!(
            listing.reported(&resumed),
            1,
            "case {operation:?} / the token this listing issued: expected it to resume at the \
             next entry, got {resumed:?}"
        );

        // A token another listing of the SAME store minted, under the same store's key: it
        // is authentic, and it is not one this listing issued, which is what the scope
        // decides.
        let another_listings_token = issued[(index + 1) % issued.len()].clone();
        let rows: [(&str, String); 4] = [
            ("a value that is not hex at all", "not-a-token".to_string()),
            (
                "a well-formed hex value no key authenticated",
                "deadbeefdeadbeef".to_string(),
            ),
            (
                "a re-spelling of the token this listing issued",
                token.to_uppercase(),
            ),
            (
                "the token another listing of this store issued",
                another_listings_token,
            ),
        ];

        for (label, unissued) in rows {
            let case = format!("{operation} / {label}");
            let (status, body) = listing.page(&router, 1, Some(&unissued)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the modelled BadRequestException (400), got {status} \
                 with {body:?}"
            );
            assert_eq!(
                body["Code"].as_str(),
                Some(super::UNISSUED_PAGE_TOKEN_CODE),
                "case {case:?}: expected the refusal to carry one Code, got {body:?}"
            );
            assert_eq!(
                body["Message"].as_str(),
                Some(super::UNISSUED_PAGE_TOKEN_MESSAGE),
                "case {case:?}: expected the refusal to carry one sentence, got {body:?}"
            );
        }
    }
}

/// RULE: a listing's token scope is the operation serving it, plus the ARN it pages the
/// children OF where it has one — so two listings of one store, and one listing over two
/// parents, never share a scope.
#[test]
fn a_listing_scope_names_the_operation_and_the_arn_it_pages_under() {
    let arn = "arn:aws:chime:us-west-2:123456789012:app-instance/0123";
    let sibling = "arn:aws:chime:us-west-2:123456789012:app-instance/4567";

    // Rows span what the rule generalises over: a listing with no parent, two listings over
    // one parent, and one listing over two parents.
    let rows: [(&str, String, &str); 4] = [
        (
            "the account-wide listing, which pages no parent",
            super::listing_scope("ListAppInstances", None),
            "ListAppInstances",
        ),
        (
            "a per-parent listing",
            super::listing_scope("ListAppInstanceUsers", Some(arn)),
            "ListAppInstanceUsers:arn:aws:chime:us-west-2:123456789012:app-instance/0123",
        ),
        (
            "another listing over the same parent",
            super::listing_scope("ListAppInstanceBots", Some(arn)),
            "ListAppInstanceBots:arn:aws:chime:us-west-2:123456789012:app-instance/0123",
        ),
        (
            "the same listing over another parent",
            super::listing_scope("ListAppInstanceUsers", Some(sibling)),
            "ListAppInstanceUsers:arn:aws:chime:us-west-2:123456789012:app-instance/4567",
        ),
    ];

    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (case, built, expected) in rows {
        assert_eq!(
            built, expected,
            "case {case:?}: expected the scope {expected:?}, got {built:?}"
        );
        assert!(
            seen.insert(built.clone()),
            "case {case:?}: expected every listing to carry a scope of its own, but {built:?} \
             was already taken"
        );
    }
}

/// RULE: a request carrying no `NextToken` asks for the first page, which is no position at
/// all rather than a refusal, and a position a listing issued is read back under its own
/// scope and under no other.
#[test]
fn a_position_resolves_only_under_the_scope_it_was_issued_for() {
    let key = ::service_common::page_tokens::PageTokenKey::new();
    let scope = super::listing_scope("ListAppInstanceUsers", Some("arn:aws:chime:::instance/a"));
    let other = super::listing_scope("ListAppInstanceBots", Some("arn:aws:chime:::instance/a"));

    assert_eq!(
        super::page_position(&key, &scope, None),
        Ok(None),
        "case \"no NextToken\": expected the first page rather than a refusal"
    );

    // Positions spanning a walk that reported nothing yet, a first boundary and a full page
    // at the modelled `MaxResults` maximum (`smithy_query(query="shape",shape="MaxResults")`
    // — `range(min: 1, max: 50)`).
    for position in [0_usize, 1, 50] {
        let token = crate::state::encode_page_token(&key, &scope, position);
        assert_eq!(
            super::page_position(&key, &scope, Some(&token)),
            Ok(Some(position)),
            "case \"position {position}\": expected the issued token to resume there"
        );
        assert_eq!(
            super::page_position(&key, &other, Some(&token)),
            Err(super::unissued_page_token_refusal()),
            "case \"position {position} under another listing's scope\": expected the one \
             unissued-token refusal"
        );
    }
}
