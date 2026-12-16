// SPDX-License-Identifier: CC0-1.0

//! What a `ListPolicyEngines` PAGE reports about a policy engine's guardrail providers,
//! read where a client reads it: off the `restJson1` wire.
//!
//! The rule under test: **a listing entry is the same value the single read of that resource
//! reports — every member, the element ORDER of every modelled list inside it, and every
//! address it announces — on every element of the page and whatever page bounds the caller
//! asked for.** `PolicyEngine` declares the members `GetPolicyEngineResponse` declares
//! (`smithy_query(query="shape",shape="PolicyEngine")`) and both are projected from the one
//! stored engine, so the page walk may choose WHICH engines an answer carries and nothing
//! else: a projection that re-ordered a list member or named a different endpoint on the
//! list path would make the same engine two different values depending on how it was fetched.
//!
//! Where that bites inside the provider map: a capability's `outputType.required` targets
//! `PolicyInformationProviderRequiredFields`, a `list` of `String` with no `@uniqueItems`
//! (`smithy_query(query="shape",shape="PolicyInformationProviderRequiredFields")`), so its
//! element positions are part of the value; and `url` is `@required`, the endpoint "through
//! which the policy engine calls the provider"
//! (`smithy_query(query="doc",shape="PolicyInformationProviderConfiguration",member="url")`),
//! so it has to be an address the caller that was handed it can actually reach.
//!
//! The rows differ along what the rule generalises over:
//!
//! * the PAGE BOUNDS — each documented bound of `maxResults` (1 and 100), sizes between them,
//!   and no `maxResults` at all, which is the documented default;
//! * the PAGE SHAPE that follows — a page holding every engine, pages holding one engine
//!   each so that an engine is read off a continuation page, and a page holding some of them;
//! * how many engines the account holds, and what their creates registered, so an entry
//!   carrying a third-party provider beside the built-in one is a row too;
//! * the authority the asking request reached, since that is what the announced endpoint is
//!   read from.
//!
//! These rows say nothing about WHICH sequence the built-in provider publishes
//! (`provider_capability_catalog_order.rs` pins that) or which authority a given `Host` is
//! resolved to (`built_in_provider_endpoint.rs` pins that): what they pin is that the page
//! walk changes neither.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The provider ID the built-in guardrail provider is keyed by in the map every read of a
/// policy engine reports.
const BUILT_IN_PROVIDER: &str = "BedrockGuardrails";

/// The member whose projection these rows compare.
const PROVIDER_MAP: &str = "policyInformationProviderConfiguration";

/// The most pages a walk is allowed to take before a row calls it a loop: far more than the
/// handful of engines any row creates.
const MAX_PAGES: usize = 32;

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service in `region`: what the router routes on when
/// the `Host` names no service of its own, and what the handlers read the Region from.
fn authorization(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

/// Send one request that arrived at `host`.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    region: &str,
    host: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization(region))
        .header("host", host);
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Send one request and require it to have succeeded: a row says nothing about a wire form the
/// service never produced.
async fn ok(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    region: &str,
    host: &str,
    body: Option<&Value>,
) -> Value {
    let (status, answer) = send(router, method, uri, region, host, body).await;
    assert!(
        (200..300).contains(&status),
        "{method} {uri} at {host}: expected a success for this row to say anything, got \
         {status} with {answer}"
    );
    answer
}

/// Create one policy engine, registering `registered` third-party providers beside the
/// built-in one, and report its id.
async fn create_engine(
    router: &MultiServiceRouter,
    region: &str,
    host: &str,
    name: &str,
    registered: &[&str],
) -> String {
    let mut body = json!({ "name": name });
    if !registered.is_empty() {
        // "The URL through which the policy engine calls the provider", with the API-key
        // credential type a third-party provider is registered with
        // (`smithy_query(query="shape",
        // shape="PolicyInformationProviderCredentialProvider")`).
        let providers: serde_json::Map<String, Value> = registered
            .iter()
            .map(|provider| {
                (
                    (*provider).to_string(),
                    json!({
                        "url": format!("https://{}.example.com/guardrails", provider.to_lowercase()),
                        "credentialProvider": {
                            "apiKey": {
                                "arn": format!(
                                    "arn:aws:bedrock-agentcore:{region}:000000000000:\
                                     token-vault/default/apikeycredentialprovider/guardrails"
                                ),
                            }
                        },
                    }),
                )
            })
            .collect();
        body[PROVIDER_MAP] = Value::Object(providers);
    }
    let created = ok(router, "POST", "/policy-engines", region, host, Some(&body)).await;
    created
        .get("policyEngineId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: the create reports no id, got {created}"))
        .to_string()
}

/// Walk the whole listing at `max_results` — `None` for a caller that names none — and report
/// every entry it carried, in the order the pages carried them.
async fn walk_listing(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    host: &str,
    max_results: Option<i32>,
) -> Vec<Value> {
    let query = max_results.map_or_else(String::new, |size| format!("?maxResults={size}"));
    let mut uri = format!("/policy-engines{query}");
    let mut entries = Vec::new();
    for page_number in 0..MAX_PAGES {
        let page = ok(router, "GET", &uri, region, host, None).await;
        let carried = page
            .get("policyEngines")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: page {page_number} carries no array: {page}"))
            .clone();
        if let Some(size) = max_results {
            assert!(
                carried.len() <= size as usize,
                "case {case:?}: page {page_number} may hold at most {size} engines, got {}",
                carried.len()
            );
        }
        entries.extend(carried);
        match page.get("nextToken").and_then(Value::as_str) {
            Some(token) => {
                let separator = if query.is_empty() { '?' } else { '&' };
                uri = format!("/policy-engines{query}{separator}nextToken={token}");
            }
            None => return entries,
        }
    }
    panic!("case {case:?}: the listing never ran out of pages within {MAX_PAGES} of them");
}

/// The provider map `body` reports.
fn provider_map<'a>(case: &str, body: &'a Value) -> &'a Value {
    body.get(PROVIDER_MAP)
        .unwrap_or_else(|| panic!("case {case:?}: no {PROVIDER_MAP} in {body}"))
}

/// Every `outputType.required` sequence the built-in provider's capabilities report in `body`,
/// keyed by the capability that published it.
fn required_sequences(case: &str, body: &Value) -> Vec<(String, Vec<String>)> {
    let capabilities = provider_map(case, body)
        .get(BUILT_IN_PROVIDER)
        .and_then(|provider| provider.get("providerCapabilities"))
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("case {case:?}: no built-in provider capabilities in {body}"));
    capabilities
        .iter()
        .map(|(name, capability)| {
            let required = capability
                .pointer("/outputType/required")
                .and_then(Value::as_array)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {name} reports no outputType.required: {capability}")
                })
                .iter()
                .map(|field| {
                    field
                        .as_str()
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: {name} reports {field}, not a field name")
                        })
                        .to_string()
                })
                .collect();
            (name.clone(), required)
        })
        .collect()
}

/// RULE: whatever page bounds a caller asks for, each entry the pages carry reports exactly
/// the provider map the single read of that same engine reports — the same entries, the same
/// endpoints, and the same element order inside every list member.
#[tokio::test]
async fn every_page_shape_projects_what_the_single_read_projects() {
    // Each documented bound of `maxResults` (1 and 100), sizes between them, and no
    // `maxResults` at all, which is the documented default of ten per page.
    let page_sizes: [Option<i32>; 5] = [Some(1), Some(2), Some(3), Some(100), None];
    // What each engine's create registers: an engine with nothing but the built-in provider,
    // one with a third-party provider beside it, and one with two.
    let registrations: [&[&str]; 3] = [&[], &["CheckPoint"], &["CheckPoint", "Zscaler"]];

    for region in ["us-east-1", "eu-west-1"] {
        let host = "127.0.0.1:9297";
        for engines in [2_usize, 3] {
            // A store per row, so one row's engines cannot explain another's page.
            let router = router();
            let mut reads = Vec::new();
            for index in 0..engines {
                let id = create_engine(
                    &router,
                    region,
                    host,
                    &format!("PageProjectionEngine{index}"),
                    registrations[index % registrations.len()],
                )
                .await;
                let read = ok(
                    &router,
                    "GET",
                    &format!("/policy-engines/{id}"),
                    region,
                    host,
                    None,
                )
                .await;
                reads.push((id, read));
            }

            for size in page_sizes {
                let case = format!(
                    "{engines} engines in {region} paged by {}",
                    size.map_or_else(|| "the default".to_string(), |size| size.to_string())
                );
                let entries = walk_listing(&case, &router, region, host, size).await;
                assert_eq!(
                    entries.len(),
                    engines,
                    "case {case:?}: expected the walk to carry every engine, got {}",
                    entries.len()
                );

                for (id, read) in &reads {
                    let case = format!("{case}, engine {id}");
                    let entry = entries
                        .iter()
                        .find(|entry| {
                            entry.get("policyEngineId").and_then(Value::as_str) == Some(id.as_str())
                        })
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: the walk carries no such engine: {entries:?}")
                        });
                    let listed = provider_map(&case, entry);
                    let fetched = provider_map(&case, read);
                    assert_eq!(
                        listed, fetched,
                        "case {case:?}: expected the entry to project what the read projects \
                         {fetched}, got {listed}"
                    );
                }
            }
        }
    }
}

/// RULE, the part a value-by-value comparison cannot state: the sequences inside the page are
/// the provider's published ones, so they are not the ascending rendering of their own
/// element set — the one order a published sequence of more than a few names is known not to
/// be, and the one a projection that leaned on a sorted or keyed container would produce on
/// both the list and the read path at once.
#[tokio::test]
async fn no_element_of_a_page_reports_an_ascending_rendering_of_a_catalogue() {
    let region = "us-west-2";
    let host = "127.0.0.1:9297";
    let router = router();
    for index in 0..2 {
        create_engine(
            &router,
            region,
            host,
            &format!("AscendingCheckEngine{index}"),
            &[],
        )
        .await;
    }

    for size in [Some(1), Some(2), None] {
        let case = format!(
            "a two-engine account paged by {}",
            size.map_or_else(|| "the default".to_string(), |size| size.to_string())
        );
        let entries = walk_listing(&case, &router, region, host, size).await;
        assert_eq!(
            entries.len(),
            2,
            "case {case:?}: expected both engines across the pages, got {}",
            entries.len()
        );
        for (position, entry) in entries.iter().enumerate() {
            let case = format!("{case}, element {position}");
            let sequences = required_sequences(&case, entry);
            assert!(
                !sequences.is_empty(),
                "case {case:?}: expected the built-in provider to publish capabilities, got none"
            );
            // Only a sequence long enough for its published order to differ from the ascending
            // one says anything here; a two- or three-name one may legitimately be ascending.
            let long_enough: Vec<_> = sequences
                .iter()
                .filter(|(_, fields)| fields.len() > 3)
                .collect();
            assert!(
                !long_enough.is_empty(),
                "case {case:?}: expected a capability publishing more than three field names, \
                 got {sequences:?}"
            );
            for (capability, fields) in long_enough {
                let mut ascending = fields.clone();
                ascending.sort_unstable();
                assert_ne!(
                    fields, &ascending,
                    "case {case:?}: expected {capability} to report its published order, got the \
                     ascending one {ascending:?}"
                );
            }
        }
    }
}

/// RULE, the address half: every element of every page announces the built-in provider at an
/// address the caller that was handed it reached this emulator at — never a host of AWS's own,
/// which such a caller resolves nothing of.
#[tokio::test]
async fn every_element_of_a_page_announces_an_address_the_caller_reached() {
    let region = "ap-southeast-2";
    for host in ["127.0.0.1:9297", "[::1]:9297", "localhost:9297"] {
        let router = router();
        for index in 0..2 {
            create_engine(
                &router,
                region,
                host,
                &format!("ReachableEndpointEngine{index}"),
                &[],
            )
            .await;
        }

        for size in [Some(1), Some(2), None] {
            let case = format!(
                "a two-engine account reached at {host} and paged by {}",
                size.map_or_else(|| "the default".to_string(), |size| size.to_string())
            );
            let entries = walk_listing(&case, &router, region, host, size).await;
            assert_eq!(
                entries.len(),
                2,
                "case {case:?}: expected both engines across the pages, got {}",
                entries.len()
            );
            for (position, entry) in entries.iter().enumerate() {
                let case = format!("{case}, element {position}");
                let announced = provider_map(&case, entry)
                    .get(BUILT_IN_PROVIDER)
                    .and_then(|provider| provider.get("url"))
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: the entry announces no built-in provider url: {entry}")
                    });
                assert_eq!(
                    announced,
                    format!("https://{host}"),
                    "case {case:?}: expected the endpoint this call reached, got {announced:?}"
                );
            }
        }
    }
}
