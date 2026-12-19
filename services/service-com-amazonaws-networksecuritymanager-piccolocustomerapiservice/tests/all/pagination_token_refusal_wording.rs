// SPDX-License-Identifier: CC0-1.0

//! What this service states when a `nextToken` is not one it issued.
//!
//! RULE under test: a paginated listing of this service refuses a `nextToken` it did not mint
//! with the modelled `ValidationException` (HTTP 400, that `x-amzn-errortype`), reason
//! `FIELD_VALIDATION_FAILED` and the error class's one fixed sentence, naming `nextToken` in
//! its `fieldList`. The sentence interpolates nothing: a token is a value one run produced,
//! so neither the token nor anything else of the request appears in it. The model fixes only
//! the token's character set (`NextToken` `@length(1..4096)`,
//! `@pattern("^[0-9A-Za-z:/+=_-]+$")` — `smithy_query(query="shape", shape="NextToken")`), so
//! the boundary validator admits every token inside it and the listing itself owes the
//! refusal.
//!
//! The rule belongs to the pagination, not to one operation, so every listing of this service
//! that decodes a `nextToken` is driven below, each against tokens spanning what the rule
//! generalises over — a token of another encoding, a token whose payload decodes to nothing,
//! one at each published bound of the member's `@length`, and a token this service DID issue
//! with its payload altered.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with a signed
//! restJson1 request — so what is asserted is what a client sees.

use std::sync::Arc;

use service_com_amazonaws_networksecuritymanager_piccolocustomerapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The sentence this refusal is required to state, spelled as a literal here rather than read
/// from the crate's constant, so a change to the constant cannot carry this assertion with it.
const INVALID_TOKEN_MESSAGE: &str = "Invalid pagination token provided";

/// The published bounds of `NextToken`'s `@length`.
const TOKEN_MIN_LEN: usize = 1;
const TOKEN_MAX_LEN: usize = 4096;

/// A protected resource ARN, for the coverage listing that takes one: the listing pages over
/// whatever covers it, so no resource of this service has to exist for the token to be read.
const RESOURCE_ARN: &str =
    "arn:aws:elasticloadbalancing:us-east-1:111122223333:loadbalancer/app/web/0123456789abcdef";

/// A policy ARN, for the coverage listing that pages over one entity's coverage: the entity
/// type that listing serves, so the token is what the request is refused for.
const ENTITY_ARN: &str = "arn:aws:network-security-manager:us-east-1:000000000000:policy:tokenpolicy";

/// What a caller sees: the HTTP facts it branches on plus the JSON body.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    json: serde_json::Value,
}

/// The emulator under test: this one service mounted on the production router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The wire behaviour under test is the operations', not SigV4's.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<serde_json::Value>) -> Reply {
        let payload = match &body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", "network-security-manager.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/us-east-1/\
                 network-security-manager/aws4_request, SignedHeaders=host, Signature=0",
            )
            .body(payload)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let raw = response.into_body();
        let json = if raw.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(serde_json::Value::Null)
        };
        Reply {
            status,
            error_code,
            json,
        }
    }

    /// One page of `listing`, with the query parameters the listing requires plus `nextToken`.
    async fn page(&self, listing: &Listing, token: &str) -> Reply {
        let mut query: Vec<String> = listing
            .required_query
            .iter()
            .map(|(name, value)| format!("{name}={}", escape(value)))
            .collect();
        query.push(format!("nextToken={}", escape(token)));
        self.call("GET", &format!("{}?{}", listing.path, query.join("&")), None)
            .await
    }
}

/// `value` as one query-parameter value: percent-encoded by the maintained encoder, so a
/// token's every character reaches the service as sent.
fn escape(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC)
        .to_string()
}

/// One paginated listing: where it hangs and what it requires beside the token.
struct Listing {
    operation: &'static str,
    path: &'static str,
    required_query: &'static [(&'static str, &'static str)],
}

/// Every listing of this service that decodes a `nextToken`.
fn listings() -> Vec<Listing> {
    vec![
        Listing {
            operation: "ListRules",
            path: "/rules",
            required_query: &[],
        },
        Listing {
            operation: "ListTemplates",
            path: "/templates",
            required_query: &[],
        },
        Listing {
            operation: "ListPolicies",
            path: "/policies",
            required_query: &[],
        },
        Listing {
            operation: "ListScopes",
            path: "/scopes",
            required_query: &[],
        },
        Listing {
            operation: "ListDeployments",
            path: "/deployments",
            required_query: &[],
        },
        Listing {
            operation: "ListEntityCoverages",
            path: "/resource-coverage/entities",
            required_query: &[("entityArn", ENTITY_ARN)],
        },
        Listing {
            operation: "ListProtectedResourceCoverages",
            path: "/resource-coverage/protected-resources",
            required_query: &[("resourceArn", RESOURCE_ARN)],
        },
    ]
}

/// The tokens a listing must refuse, each inside `NextToken`'s modelled character set: the
/// rows differ along the token's ENCODING, its PAYLOAD and its LENGTH.
fn unissued_tokens() -> Vec<(String, String)> {
    vec![
        (
            "a token of another encoding entirely".to_string(),
            "notatokenthisserviceissued".to_string(),
        ),
        (
            "a token carrying an unknown version tag".to_string(),
            "9:deadbeef".to_string(),
        ),
        (
            // The right shape, but the payload is not what the codec writes.
            "a token whose payload is not decodable".to_string(),
            "1:zzzz".to_string(),
        ),
        (
            "a token whose payload decodes to nothing".to_string(),
            "1:".to_string(),
        ),
        (
            format!("the shortest token the model admits ({TOKEN_MIN_LEN} character)"),
            "x".repeat(TOKEN_MIN_LEN),
        ),
        (
            format!("the longest token the model admits ({TOKEN_MAX_LEN} characters)"),
            "a".repeat(TOKEN_MAX_LEN),
        ),
    ]
}

/// Assert `reply` is the modelled refusal of an unissued pagination token.
fn assert_token_refused(case: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 400,
        "case {case}: expected 400, got {} {:?}",
        reply.status, reply.json
    );
    assert_eq!(
        reply.error_code.as_deref(),
        Some("ValidationException"),
        "case {case}: expected the ValidationException error code, got {:?}",
        reply.error_code
    );
    assert_eq!(
        reply.json["message"].as_str(),
        Some(INVALID_TOKEN_MESSAGE),
        "case {case}: expected the message {INVALID_TOKEN_MESSAGE:?}, got {:?}",
        reply.json["message"]
    );
    assert_eq!(
        reply.json["reason"].as_str(),
        Some("FIELD_VALIDATION_FAILED"),
        "case {case}: expected the reason FIELD_VALIDATION_FAILED, got {:?}",
        reply.json["reason"]
    );
    assert_eq!(
        reply.json["fieldList"],
        serde_json::json!([{ "name": "nextToken", "message": INVALID_TOKEN_MESSAGE }]),
        "case {case}: expected the fieldList to name nextToken, got {:?}",
        reply.json["fieldList"]
    );
}

/// RULE: every listing of this service refuses a token it did not issue with the one fixed
/// sentence, whatever form that token takes.
#[tokio::test]
async fn every_listing_refuses_an_unissued_pagination_token_alike() {
    let emulator = Emulator::new();

    for listing in listings() {
        for (label, token) in unissued_tokens() {
            let reply = emulator.page(&listing, &token).await;
            assert_token_refused(&format!("{} with {label}", listing.operation), &reply);
        }
    }
}

/// RULE: the refusal is about the token, not about the store — a token the service DID issue
/// resumes the listing, and that same token with its payload altered is refused like any
/// other.
#[tokio::test]
async fn an_issued_token_resumes_while_an_altered_one_is_refused() {
    let emulator = Emulator::new();

    // Two rules, so one page of one leaves a token to resume after.
    for index in 0..2 {
        let created = emulator
            .call(
                "POST",
                "/rules",
                Some(serde_json::json!({
                    "ruleName": format!("token-wording-rule-{index}"),
                    "firewallType": "WAF",
                    "ruleType": "CONFIGURATION",
                    "configuration": { "DefaultAction": "ALLOW" },
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "setup: creating rule {index} expected 201, got {} {:?}",
            created.status, created.json
        );
    }

    let first = emulator.call("GET", "/rules?maxResults=1", None).await;
    assert_eq!(
        first.status, 200,
        "case the first page: expected 200, got {} {:?}",
        first.status, first.json
    );
    let issued = first.json["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case the first page: expected a nextToken, got {:?}", first.json))
        .to_string();

    let listing = Listing {
        operation: "ListRules",
        path: "/rules",
        required_query: &[],
    };
    let resumed = emulator.page(&listing, &issued).await;
    assert_eq!(
        resumed.status, 200,
        "case the issued token: expected 200, got {} {:?}",
        resumed.status, resumed.json
    );

    // The same token with a character appended no longer decodes to a page this service
    // issued, so it is refused like any other unissued token.
    let altered = format!("{issued}z");
    let refused = emulator.page(&listing, &altered).await;
    assert_token_refused(
        "ListRules with an issued token's payload altered",
        &refused,
    );
}
