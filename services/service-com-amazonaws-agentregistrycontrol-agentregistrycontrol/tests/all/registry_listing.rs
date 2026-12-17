// SPDX-License-Identifier: CC0-1.0

//! `ListRegistries` reports the registries this account and Region hold, computed from the
//! state the create path wrote.
//!
//! The rule under test: **a paginated LIST of this service reports the stored resources of the
//! collection it names, in one well-defined order, narrowed to the entries every one of the
//! request's filters selects, cut to `maxResults` entries with an opaque `nextToken` that
//! resumes exactly where the page stopped — and refuses a filter attribute the model does not
//! declare and a token it did not issue for that collection rather than silently widening the
//! answer.** Every assertion is made over a TABLE of inputs, so it holds for a class of
//! requests and not for one recorded shape.
//!
//! The rows differ along what the rule generalises over: how many registries the account holds
//! (none, one, several), which configuration each was created with (the default discovery
//! configuration, an explicit `AWS_IAM` one, a `CUSTOM_JWT` one), which attribute a filter
//! selects on and with which value, how many entries a page carries, and whether a token is one
//! this service issued for this collection at all.
//!
//! Nothing here waits a fixed time: a registry's creation is clock-owed, so the wait for one to
//! reach `READY` polls that condition until it holds or a generous deadline passes
//! ([`ready_registry`]).

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region in the test's SigV4 credential scope; every minted ARN must carry it.
const REGION: &str = "us-west-2";

/// A signed-looking request, so the router resolves this service's signing name
/// (`agent-registry`) and the handlers read the region from the credential scope. The signature
/// itself is never checked: the test router runs with authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTAGENTREGISTRY/20260101/us-west-2/agent-registry/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";

/// How long a wait for the transition the clock owes a created registry may take before the
/// test gives up. Generous on purpose: the wait is on the CONDITION, so a loaded host only
/// polls more times.
const READY_DEADLINE: Duration = Duration::from_secs(30);

/// How long a poll loop pauses between two looks at a registry.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The status a created registry settles at, and the one it is reported in while it is still
/// being created (`RegistryStatus`).
const READY: &str = "READY";
const CREATING: &str = "CREATING";

/// The operation under test, as its `@http` binding binds it (`POST /registries-list`), and the
/// collection a registry is created in (`POST /registries`).
const LIST_URI: &str = "/registries-list";
const REGISTRIES_URI: &str = "/registries";

/// One HTTP answer, reduced to what these tests assert on.
struct Reply {
    status: u16,
    body: Value,
    /// The wire error code (`x-amzn-errortype`), present only on a failure.
    error_code: Option<String>,
}

impl Reply {
    fn str_field(&self, name: &str) -> &str {
        self.body[name].as_str().unwrap_or_default()
    }

    /// The registry ARNs this answer reports, in the order it carries them.
    fn listed(&self) -> Vec<String> {
        self.body["registries"]
            .as_array()
            .map(|listed| {
                listed
                    .iter()
                    .filter_map(|summary| summary["registryArn"].as_str())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_agentregistrycontrol_agentregistrycontrol::EmulatedService::new(
            engine,
        ),
    );
    router
}

async fn call(router: &MultiServiceRouter, method: &str, path: &str, body: Option<Value>) -> Reply {
    let payload = match &body {
        Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serializable body")),
        None => bytes::Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://agent-registry-control.{REGION}.amazonaws.com{path}"
        ))
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(payload)
        .expect("a valid request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.rsplit('#').next().unwrap_or(value).to_string());
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Reply {
        status,
        body,
        error_code,
    }
}

/// The registry id one registry ARN carries, which is the single path segment a read of that
/// registry is addressed by.
fn id_of(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

/// Create a registry and poll until this service reports it `READY`, answering its ARN.
///
/// The wait is on the CONDITION the clock makes true — the status the read reports — never on an
/// elapsed span, so a loaded host only looks more times.
async fn ready_registry(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    discovery: Option<Value>,
) -> String {
    let mut request = json!({ "name": name });
    if let Some(discovery) = discovery {
        request["discoveryConfiguration"] = discovery;
    }
    let created = call(router, "POST", REGISTRIES_URI, Some(request)).await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: CreateRegistry answers 202 for {name:?}, got {} {:?}",
        created.status, created.body
    );
    let registry_arn = created.str_field("registryArn").to_string();
    assert!(
        !registry_arn.is_empty(),
        "case {case:?}: CreateRegistry answers the ARN it minted, got {:?}",
        created.body
    );

    let deadline = Instant::now() + READY_DEADLINE;
    loop {
        let read = call(
            router,
            "GET",
            &format!("{REGISTRIES_URI}/{}", id_of(&registry_arn)),
            None,
        )
        .await;
        if read.str_field("status") == READY {
            return registry_arn;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the registry {name:?} never reached {READY}; last read {} {:?}",
            read.status,
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// `ListRegistries` with the request given.
async fn list(router: &MultiServiceRouter, request: Value) -> Reply {
    call(router, "POST", LIST_URI, Some(request)).await
}

/// A `CUSTOM_JWT` discovery configuration, whose authorizer configuration is the one union
/// member that type declares (`AuthorizerConfiguration`: "Exactly one member is set").
fn custom_jwt_discovery() -> Value {
    json!({
        "authorizerType": "CUSTOM_JWT",
        "authorizerConfiguration": {
            "customJWTAuthorizer": {
                "discoveryUrl": "https://example.com/.well-known/openid-configuration",
                "allowedAudience": ["agent-registry"]
            }
        }
    })
}

#[tokio::test]
async fn the_listing_reports_every_registry_the_account_holds() {
    // Rows differ along HOW MANY registries the account holds when the listing is asked,
    // starting with none: an account with no registry is answered the empty list and not a
    // failure.
    for count in [0_usize, 1, 3] {
        let case = &format!("{count} registries");
        let router = router();
        let mut created: BTreeSet<String> = BTreeSet::new();
        for index in 0..count {
            created.insert(
                ready_registry(&router, case, &format!("catalog-{index}"), None).await,
            );
        }

        let listed = list(&router, json!({})).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: ListRegistries is a read that answers 200, got {} {:?}",
            listed.status, listed.body
        );
        assert_eq!(
            listed.listed().into_iter().collect::<BTreeSet<String>>(),
            created,
            "case {case:?}: expected exactly the registries the creates persisted, got {:?}",
            listed.body
        );
        assert!(
            listed.body.get("nextToken").is_none_or(Value::is_null),
            "case {case:?}: a page that carries every registry hands out no resume token, got \
             {:?}",
            listed.body
        );

        // Every summary reports what this service's own read of that registry reports: the
        // listing is computed from the same stored registry rather than from anything the
        // request carried.
        for summary in listed.body["registries"].as_array().into_iter().flatten() {
            let arn = summary["registryArn"].as_str().unwrap_or_default();
            let read = call(
                &router,
                "GET",
                &format!("{REGISTRIES_URI}/{}", id_of(arn)),
                None,
            )
            .await;
            for member in ["name", "registryId", "registryArn", "status", "createdAt"] {
                assert_eq!(
                    summary[member],
                    read.body[member],
                    "case {case:?}: expected the summary's {member} to be what GetRegistry \
                     reports, got {summary:?} against {:?}",
                    read.body
                );
            }
        }
    }
}

#[tokio::test]
async fn a_filter_selects_the_registries_whose_attribute_it_names() {
    let router = router();
    let case = "the account's three registries";
    // Two registries reached under the account's own IAM authorization — one that asked for it
    // and one that named no discovery configuration at all, which this service settles at the
    // same authorizer — and one reached through a custom JWT authorizer.
    let defaulted = ready_registry(&router, case, "catalog-defaulted", None).await;
    let iam = ready_registry(
        &router,
        case,
        "catalog-iam",
        Some(json!({ "authorizerType": "AWS_IAM" })),
    )
    .await;
    let jwt = ready_registry(&router, case, "catalog-jwt", Some(custom_jwt_discovery())).await;

    // The filter attributes `RegistryFilterName` declares, each with a value and the registries
    // it selects. A filter carries exactly one value (`RegistryFilter.values` is
    // `@length(min: 1, max: 1)`), and the list of filters is an AND.
    let rows: Vec<(&str, Value, BTreeSet<String>)> = vec![
        (
            "the status every created registry settles at",
            json!([{ "name": "status", "values": [READY] }]),
            BTreeSet::from([defaulted.clone(), iam.clone(), jwt.clone()]),
        ),
        (
            "a status no registry of the account is in",
            json!([{ "name": "status", "values": [CREATING] }]),
            BTreeSet::new(),
        ),
        (
            "the authorizer a registry created without a discovery configuration settles at",
            json!([{ "name": "discoveryConfiguration.authorizerType", "values": ["AWS_IAM"] }]),
            BTreeSet::from([defaulted.clone(), iam.clone()]),
        ),
        (
            "the authorizer only one registry was configured with",
            json!([{ "name": "discoveryConfiguration.authorizerType", "values": ["CUSTOM_JWT"] }]),
            BTreeSet::from([jwt.clone()]),
        ),
        (
            "two filters, which hold together",
            json!([
                { "name": "status", "values": [READY] },
                { "name": "discoveryConfiguration.authorizerType", "values": ["CUSTOM_JWT"] }
            ]),
            BTreeSet::from([jwt.clone()]),
        ),
        (
            "two filters one registry cannot satisfy at once",
            json!([
                { "name": "status", "values": [CREATING] },
                { "name": "discoveryConfiguration.authorizerType", "values": ["AWS_IAM"] }
            ]),
            BTreeSet::new(),
        ),
    ];

    for (row, filters, expected) in rows {
        let listed = list(&router, json!({ "filters": filters })).await;
        assert_eq!(
            listed.status, 200,
            "case {row:?}: a filtered listing answers 200, got {} {:?}",
            listed.status, listed.body
        );
        assert_eq!(
            listed.listed().into_iter().collect::<BTreeSet<String>>(),
            expected,
            "case {row:?}: expected {expected:?}, got {:?}",
            listed.body
        );
    }
}

#[tokio::test]
async fn a_page_resumes_exactly_where_the_previous_one_stopped() {
    let router = router();
    let case = "five registries paged";
    let mut created: BTreeSet<String> = BTreeSet::new();
    for index in 0..5 {
        created.insert(ready_registry(&router, case, &format!("paged-{index}"), None).await);
    }

    // Rows differ along the page SIZE, from one entry per page up to one page that carries
    // every registry and past it: each walk reports every registry exactly once.
    for page_size in [1_usize, 2, 5, 10] {
        let row = &format!("{page_size} per page");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // Bounded: a walk that kept being handed a token would otherwise never end, and five
        // registries cannot need more pages than that.
        for _ in 0..(created.len() + 2) {
            let mut request = json!({ "maxResults": page_size });
            if let Some(resume) = token.take() {
                request["nextToken"] = Value::String(resume);
            }
            let page = list(&router, request).await;
            assert_eq!(
                page.status, 200,
                "case {row:?}: a page answers 200, got {} {:?}",
                page.status, page.body
            );
            let entries = page.listed();
            assert!(
                entries.len() <= page_size,
                "case {row:?}: a page carries at most maxResults entries, got {:?}",
                page.body
            );
            seen.extend(entries);
            match page.body.get("nextToken").and_then(Value::as_str) {
                Some(resume) => token = Some(resume.to_string()),
                None => break,
            }
        }
        assert!(
            token.is_none(),
            "case {row:?}: expected the walk to end rather than keep being handed a token"
        );
        let unique: BTreeSet<String> = seen.iter().cloned().collect();
        assert_eq!(
            unique, created,
            "case {row:?}: expected the pages together to report every registry, got {seen:?}"
        );
        assert_eq!(
            seen.len(),
            unique.len(),
            "case {row:?}: expected no registry to be reported twice, got {seen:?}"
        );
    }
}

#[tokio::test]
async fn a_filter_the_model_does_not_declare_and_a_token_from_elsewhere_are_refused() {
    let router = router();
    let case = "one registry to list";
    ready_registry(&router, case, "catalog-refusals", None).await;

    // Rows differ along the CLASS of request this read refuses: a filter attribute outside the
    // catalogue the model declares, and a `nextToken` this service did not issue for this
    // collection — including one it issued for ANOTHER collection of its own.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a filter attribute the model does not declare",
            json!({ "filters": [{ "name": "name", "values": ["catalog-refusals"] }] }),
        ),
        (
            "a filter attribute spelled in another case",
            json!({ "filters": [{ "name": "Status", "values": [READY] }] }),
        ),
        (
            "a nextToken that is not a token at all",
            json!({ "nextToken": "not-a-token" }),
        ),
        (
            // Hex of `publishers/example.com`: a token of the FORM this service issues, for
            // another of its own collections, so it resumes nothing here.
            "a nextToken issued for another collection",
            json!({ "nextToken": "7075626c6973686572732f6578616d706c652e636f6d" }),
        ),
    ];

    for (row, request) in rows {
        let refused = list(&router, request).await;
        assert_eq!(
            refused.status, 400,
            "case {row:?}: expected the modelled 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code.as_deref(),
            Some("ValidationException"),
            "case {row:?}: expected ValidationException, got {:?}",
            refused.error_code
        );
        assert!(
            refused.body["registries"].is_null(),
            "case {row:?}: expected no registry list beside a refusal, got {:?}",
            refused.body
        );
    }
}
