// SPDX-License-Identifier: CC0-1.0

//! `InvokeWebSearch`, driven end to end over the wire.
//!
//! THE RULE:
//!
//! > A web search invocation is authorized against the identity-based policies in force on
//! > the principal its credential names, on the action `bedrock-agentcore:InvokeWebSearch`
//! > and on the ARN of the tool the request addresses
//! > (`arn:aws:bedrock-agentcore:<region>:aws:tool/<webSearchId>`), and a call IAM does not
//! > permit is refused `AccessDeniedException` (HTTP 403) with the sentence this surface
//! > states; a call it permits is answered with the pages this service's own index holds,
//! > narrowed by the request's `filters`, ranked by the share of the `searchQuery` each page
//! > carries and cut to `maxResults`, each result carrying that page's title, address,
//! > publication time where the index holds one, and an extract of its own text. A request
//! > naming a web search tool this service does not hold is refused
//! > `ResourceNotFoundException`, and one whose `userLocation.country` the ISO 3166-1
//! > register assigns to no country or whose publication window has its bounds crossed is
//! > refused `ValidationException`.
//!
//! The rows span what the rule generalises over: the statements a policy can carry (an allow
//! of the exact action on the exact tool, a wildcard allow, an allow scoped to the tool in
//! ANOTHER region, an allow whose region segment is a wildcard, an explicit deny beside an
//! allow, no policy at all); the filters a request can carry (a root domain, a subdomain of
//! one, an exclusion, a publication window at each bound and a window of one instant); the
//! caps `maxResults` can state; and the values the two stated input rules admit and refuse.
//!
//! The harness is the one the identity plane's authorization suite drives
//! ([`super::workload_access_token_authorization::Harness`]): this service mounted beside the
//! two that own the identity a credential speaks for and the policies in force on it.

use serde_json::{json, Value};

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

use super::workload_access_token_authorization::{
    error_code, Harness, ACCOUNT_KEY, ACTION_PREFIX, DENIED_CODE, DENIED_STATUS, REGION,
};

/// The web search tool Amazon Web Services manages, which is the one this service holds.
const MANAGED_TOOL: &str = agentcore::state::WEB_SEARCH_TOOL_ID;

/// The operation this suite drives, which is also the second half of the IAM action it is
/// decided on.
const OPERATION: &str = "InvokeWebSearch";

/// An identifier inside `WebSearchId` (len 1..100, pattern `^[a-z0-9]+([.-][a-z0-9]+)*$`)
/// that names no tool this service holds.
const UNHELD_TOOL: &str = "web-search.v2";

/// The bounds the model states on the members a caller sizes, restated by the crate under
/// test.
const MAX_SEARCH_QUERY_CHARS: usize = agentcore::state::MAX_WEB_SEARCH_QUERY_CHARS;
/// See [`MAX_SEARCH_QUERY_CHARS`].
const MAX_DOMAIN_FILTER_DOMAINS: usize = agentcore::state::MAX_DOMAIN_FILTER_DOMAINS;

/// `count` distinct domain names inside `DomainName`'s pattern, for the rows that fill a
/// filter list to its bound and one past it.
fn domains(count: usize) -> Vec<String> {
    (0..count)
        .map(|at| format!("host{at}.example.org"))
        .collect()
}

/// One invocation of the tool `web_search_id`, signed with `access_key_id`.
async fn invoke(
    harness: &Harness,
    access_key_id: &str,
    web_search_id: &str,
    body: Value,
) -> (u16, Value) {
    harness
        .call(
            access_key_id,
            "POST",
            &format!("/web-search/{web_search_id}/invoke"),
            Some(body),
        )
        .await
}

/// An identity-based policy with one statement.
fn policy(effect: &str, actions: &[&str], resources: &[&str]) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Action": actions,
            "Resource": resources,
        }],
    })
    .to_string()
}

/// The ARN of the managed tool in `region`, which is the resource a statement scopes a grant
/// of this action to.
fn tool_arn(region: &str) -> String {
    agentcore::state::web_search_tool_arn(region, MANAGED_TOOL)
}

/// The addresses a successful invocation reported, in the order it reported them.
fn reported_urls(body: &Value) -> Vec<String> {
    body.get("results")
        .and_then(Value::as_array)
        .map(|results| {
            results
                .iter()
                .map(|result| {
                    result
                        .get("url")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A search is served only to a caller IAM permits, and the refusal names that principal.
#[tokio::test]
async fn a_web_search_is_served_only_to_a_caller_iam_permits() {
    let harness = Harness::new();

    /// One row: the policy a principal holds, and whether the invocation is served.
    struct Row {
        case: &'static str,
        role: &'static str,
        /// The inline policy the role carries; `None` for a principal the account grants
        /// nothing.
        policy: Option<String>,
        served: bool,
    }

    let rows = vec![
        Row {
            case: "an allow of this action on this tool",
            role: "exact-grant",
            policy: Some(policy(
                "Allow",
                &[&format!("{ACTION_PREFIX}:{OPERATION}")],
                &[&tool_arn(REGION)],
            )),
            served: true,
        },
        Row {
            case: "a wildcard allow of every action on every resource",
            role: "wildcard",
            policy: Some(policy("Allow", &[&format!("{ACTION_PREFIX}:*")], &["*"])),
            served: true,
        },
        Row {
            case: "an allow of the tool in another region",
            role: "other-region",
            policy: Some(policy(
                "Allow",
                &[&format!("{ACTION_PREFIX}:{OPERATION}")],
                &[&tool_arn("eu-west-1")],
            )),
            served: false,
        },
        Row {
            case: "an allow whose region segment is a wildcard",
            role: "any-region",
            policy: Some(policy(
                "Allow",
                &[&format!("{ACTION_PREFIX}:{OPERATION}")],
                &[&tool_arn("*")],
            )),
            served: true,
        },
        Row {
            case: "an explicit deny beside an allow of every action",
            role: "deny-wins",
            policy: Some(
                json!({
                    "Version": "2012-10-17",
                    "Statement": [
                        {
                            "Effect": "Allow",
                            "Action": format!("{ACTION_PREFIX}:*"),
                            "Resource": "*",
                        },
                        {
                            "Effect": "Deny",
                            "Action": format!("{ACTION_PREFIX}:{OPERATION}"),
                            "Resource": "*",
                        },
                    ],
                })
                .to_string(),
            ),
            served: false,
        },
        Row {
            case: "a principal the account grants nothing",
            role: "no-policy",
            policy: None,
            served: false,
        },
        Row {
            case: "an allow of another action of this service only",
            role: "other-action",
            policy: Some(policy(
                "Allow",
                &[&format!("{ACTION_PREFIX}:GetWorkloadAccessToken")],
                &["*"],
            )),
            served: false,
        },
    ];

    for row in rows {
        let case = row.case;
        let (key, _principal) = harness.assumed_role(row.role, row.policy.as_deref()).await;
        let (status, body) = invoke(
            &harness,
            &key,
            MANAGED_TOOL,
            json!({ "searchQuery": "agent runtime" }),
        )
        .await;
        if row.served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the search to be served, got {status} {body}"
            );
            assert!(
                !reported_urls(&body).is_empty(),
                "case {case:?}: a served search reports the pages the index holds, got {body}"
            );
        } else {
            assert_eq!(
                status, DENIED_STATUS,
                "case {case:?}: expected HTTP {DENIED_STATUS}, got {status} {body}"
            );
            assert_eq!(
                error_code(&body),
                DENIED_CODE,
                "case {case:?}: expected {DENIED_CODE}, got {body}"
            );
            let message = body
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert_eq!(
                message,
                agentcore::state::WEB_SEARCH_NOT_AUTHORIZED,
                "case {case:?}: expected the sentence this surface refuses with, got \
                 {message:?}"
            );
        }
    }

    // The account's own published credential holds no IAM policies, which is the position
    // AWS account root credentials are in, and is served.
    let (status, body) = invoke(
        &harness,
        ACCOUNT_KEY,
        MANAGED_TOOL,
        json!({ "searchQuery": "agent runtime" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the account's own credential\": expected the search to be served, got {status} \
         {body}"
    );
}

/// A served search reports the pages the index holds that carry the query, each with the
/// page's own title, address, extract and — where the index holds one — publication time, as
/// the RFC 3339 string the modelled `date-time` timestamp is.
#[tokio::test]
async fn a_served_search_reports_the_pages_of_the_index_that_carry_the_query() {
    let harness = Harness::new();

    let (status, body) = invoke(
        &harness,
        ACCOUNT_KEY,
        MANAGED_TOOL,
        json!({ "searchQuery": "agent runtime sessions" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a query the index answers\": expected HTTP 200, got {status} {body}"
    );
    let results = body
        .get("results")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        results.len() > 1,
        "case \"a query the index answers\": several pages carry these terms, got {body}"
    );
    let mut dated = 0usize;
    for (at, result) in results.iter().enumerate() {
        let case = format!("result {at}");
        for member in ["title", "url", "text"] {
            let value = result.get(member).and_then(Value::as_str).unwrap_or_default();
            assert!(
                !value.is_empty(),
                "case {case:?}: every result carries {member}, got {result}"
            );
        }
        if let Some(published_at) = result.get("publishedAt") {
            let rendered = published_at.as_str().unwrap_or_else(|| {
                panic!(
                    "case {case:?}: publishedAt is a date-time string on the wire, got \
                     {published_at}"
                )
            });
            assert!(
                rendered.contains('T') && rendered.ends_with('Z'),
                "case {case:?}: expected an RFC 3339 instant, got {rendered:?}"
            );
            dated += 1;
        }
    }
    assert!(
        dated > 0,
        "case \"a query the index answers\": the index holds a publication time for its pages, \
         got {body}"
    );

    // The extract is of the page's own text: the first result carries a term of the query.
    let first = results.first().cloned().unwrap_or(Value::Null);
    let extract = first
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    assert!(
        ["agent", "runtime", "session"]
            .iter()
            .any(|term| extract.contains(term)),
        "case \"the extract is of the matched text\": expected a term of the query in the \
         extract, got {extract:?}"
    );

    // A query whose terms no page carries is still answered out of the index, least relevant
    // last: how far down the ranking the answer reaches is `maxResults` and not a relevance
    // floor.
    let (status, body) = invoke(
        &harness,
        ACCOUNT_KEY,
        MANAGED_TOOL,
        json!({ "searchQuery": "zzzznotapage" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a query nothing carries\": expected HTTP 200, got {status} {body}"
    );
    assert!(
        !reported_urls(&body).is_empty(),
        "case \"a query nothing carries\": the nearest pages are still reported, got {body}"
    );

    // Reading does not change what a later caller sees: the same request answers the same
    // list.
    let (_, again) = invoke(
        &harness,
        ACCOUNT_KEY,
        MANAGED_TOOL,
        json!({ "searchQuery": "agent runtime sessions" }),
    )
    .await;
    assert_eq!(
        reported_urls(&again),
        reported_urls(
            &invoke(
                &harness,
                ACCOUNT_KEY,
                MANAGED_TOOL,
                json!({ "searchQuery": "agent runtime sessions" }),
            )
            .await
            .1
        ),
        "case \"a search reports rather than writes\": two identical invocations answer alike"
    );
}

/// The request's filters and `maxResults` narrow what is reported.
#[tokio::test]
async fn the_filters_and_the_cap_narrow_what_is_reported() {
    let harness = Harness::new();
    /// The publication time of one page the index holds, which the window rows bound on.
    /// Source: `src/state/web_search.rs` (`https://docs.example.com/tools/web-search`,
    /// published 2025-11-02T00:00:00Z).
    const BOUND: &str = "2025-11-02T00:00:00Z";
    const ON_THE_BOUND: &str = "https://docs.example.com/tools/web-search";

    /// One row: the body sent, and what the reported addresses must satisfy.
    struct Row {
        case: &'static str,
        body: Value,
        /// Every reported address must contain this, when the row states one.
        every_contains: Option<&'static str>,
        /// No reported address may contain this, when the row states one.
        none_contains: Option<&'static str>,
        /// The most results the row admits, when it states a cap.
        at_most: Option<usize>,
        expect_results: bool,
    }

    let query = "agent search sessions retrieval";
    let rows = vec![
        Row {
            case: "no filter at all",
            body: json!({ "searchQuery": query }),
            every_contains: None,
            none_contains: None,
            at_most: None,
            expect_results: true,
        },
        Row {
            case: "a root domain, which also matches its subdomains",
            body: json!({
                "searchQuery": query,
                "filters": { "domainFilter": { "include": ["example.com"] } },
            }),
            every_contains: Some("example.com"),
            none_contains: Some("example.net"),
            at_most: None,
            expect_results: true,
        },
        Row {
            case: "a subdomain, which matches only itself",
            body: json!({
                "searchQuery": query,
                "filters": { "domainFilter": { "include": ["docs.example.com"] } },
            }),
            every_contains: Some("docs.example.com"),
            none_contains: None,
            at_most: None,
            expect_results: true,
        },
        Row {
            case: "an exclusion drops the domain it names",
            body: json!({
                "searchQuery": query,
                "filters": { "domainFilter": { "exclude": ["example.com"] } },
            }),
            every_contains: None,
            none_contains: Some("example.com"),
            at_most: None,
            expect_results: true,
        },
        Row {
            case: "a domain the index holds no page under",
            body: json!({
                "searchQuery": query,
                "filters": { "domainFilter": { "include": ["nothing.example.org"] } },
            }),
            every_contains: None,
            none_contains: None,
            at_most: None,
            expect_results: false,
        },
        Row {
            case: "a window of one instant, both bounds inclusive",
            body: json!({
                "searchQuery": query,
                "filters": {
                    "publishedDateFilter": {
                        "publishedAfter": BOUND,
                        "publishedBefore": BOUND,
                    },
                },
            }),
            every_contains: Some(ON_THE_BOUND),
            none_contains: None,
            at_most: Some(1),
            expect_results: true,
        },
        Row {
            case: "a cap of one",
            body: json!({ "searchQuery": query, "maxResults": 1 }),
            every_contains: None,
            none_contains: None,
            at_most: Some(1),
            expect_results: true,
        },
        Row {
            case: "a cap of two",
            body: json!({ "searchQuery": query, "maxResults": 2 }),
            every_contains: None,
            none_contains: None,
            at_most: Some(2),
            expect_results: true,
        },
    ];

    for row in rows {
        let case = row.case;
        let (status, body) = invoke(&harness, ACCOUNT_KEY, MANAGED_TOOL, row.body.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} {body}"
        );
        let urls = reported_urls(&body);
        assert_eq!(
            !urls.is_empty(),
            row.expect_results,
            "case {case:?}: expected results {}, got {urls:?}",
            row.expect_results
        );
        if let Some(needle) = row.every_contains {
            assert!(
                urls.iter().all(|url| url.contains(needle)),
                "case {case:?}: every result must be under {needle:?}, got {urls:?}"
            );
        }
        if let Some(needle) = row.none_contains {
            assert!(
                urls.iter().all(|url| !url.contains(needle)),
                "case {case:?}: no result may be under {needle:?}, got {urls:?}"
            );
        }
        if let Some(cap) = row.at_most {
            assert!(
                urls.len() <= cap,
                "case {case:?}: expected at most {cap} results, got {urls:?}"
            );
        }
    }

    // A cap reports the head of the same ranking rather than a different selection.
    let (_, capped) = invoke(
        &harness,
        ACCOUNT_KEY,
        MANAGED_TOOL,
        json!({ "searchQuery": query, "maxResults": 2 }),
    )
    .await;
    let (_, uncapped) = invoke(&harness, ACCOUNT_KEY, MANAGED_TOOL, json!({ "searchQuery": query }))
        .await;
    assert_eq!(
        reported_urls(&capped),
        reported_urls(&uncapped)
            .into_iter()
            .take(2)
            .collect::<Vec<String>>(),
        "case \"a cap reports the head of the ranking\": the capped list must be the first two \
         of the full one"
    );
}

/// A request the stated rules do not admit is refused, and one they admit is served.
#[tokio::test]
async fn a_request_the_stated_rules_do_not_admit_is_refused() {
    let harness = Harness::new();

    /// One row: the tool addressed, the body sent, and the refusal it earns (or `None` for a
    /// request that is served).
    struct Row {
        case: &'static str,
        tool: &'static str,
        body: Value,
        refusal: Option<(u16, &'static str)>,
    }

    let rows = vec![
        Row {
            case: "a web search tool this service does not hold",
            tool: UNHELD_TOOL,
            body: json!({ "searchQuery": "agent runtime" }),
            refusal: Some((404, "ResourceNotFoundException")),
        },
        Row {
            case: "a searchQuery longer than the member admits",
            tool: MANAGED_TOOL,
            body: json!({ "searchQuery": "a".repeat(MAX_SEARCH_QUERY_CHARS + 1) }),
            refusal: Some((400, "ValidationException")),
        },
        Row {
            case: "a searchQuery of exactly the length the member admits",
            tool: MANAGED_TOOL,
            body: json!({ "searchQuery": "a".repeat(MAX_SEARCH_QUERY_CHARS) }),
            refusal: None,
        },
        Row {
            case: "more domains than one filter list admits",
            tool: MANAGED_TOOL,
            body: json!({
                "searchQuery": "agent runtime",
                "filters": { "domainFilter": { "include": domains(MAX_DOMAIN_FILTER_DOMAINS + 1) } },
            }),
            refusal: Some((400, "ValidationException")),
        },
        Row {
            case: "as many domains as one filter list admits",
            tool: MANAGED_TOOL,
            body: json!({
                "searchQuery": "agent runtime",
                "filters": { "domainFilter": { "include": domains(MAX_DOMAIN_FILTER_DOMAINS) } },
            }),
            refusal: None,
        },
        Row {
            case: "more results than the member admits",
            tool: MANAGED_TOOL,
            body: json!({ "searchQuery": "agent runtime", "maxResults": 26 }),
            refusal: Some((400, "ValidationException")),
        },
        Row {
            case: "a country code ISO 3166-1 reserves rather than assigns",
            tool: MANAGED_TOOL,
            body: json!({
                "searchQuery": "agent runtime",
                "userLocation": { "country": "UK" },
            }),
            refusal: Some((400, "ValidationException")),
        },
        Row {
            case: "a user-assigned country code",
            tool: MANAGED_TOOL,
            body: json!({
                "searchQuery": "agent runtime",
                "userLocation": { "country": "XK" },
            }),
            refusal: Some((400, "ValidationException")),
        },
        Row {
            case: "a country code the register assigns",
            tool: MANAGED_TOOL,
            body: json!({
                "searchQuery": "agent runtime",
                "userLocation": { "country": "NZ" },
            }),
            refusal: None,
        },
        Row {
            case: "a publication window whose bounds cross",
            tool: MANAGED_TOOL,
            body: json!({
                "searchQuery": "agent runtime",
                "filters": {
                    "publishedDateFilter": {
                        "publishedAfter": "2026-01-01T00:00:00Z",
                        "publishedBefore": "2025-01-01T00:00:00Z",
                    },
                },
            }),
            refusal: Some((400, "ValidationException")),
        },
        Row {
            case: "a publication window whose bounds do not cross",
            tool: MANAGED_TOOL,
            body: json!({
                "searchQuery": "agent runtime",
                "filters": {
                    "publishedDateFilter": {
                        "publishedAfter": "2023-01-01T00:00:00Z",
                        "publishedBefore": "2026-12-31T23:59:59Z",
                    },
                },
            }),
            refusal: None,
        },
    ];

    for row in rows {
        let case = row.case;
        let (status, body) = invoke(&harness, ACCOUNT_KEY, row.tool, row.body.clone()).await;
        match row.refusal {
            Some((expected_status, expected_code)) => {
                assert_eq!(
                    status, expected_status,
                    "case {case:?}: expected HTTP {expected_status}, got {status} {body}"
                );
                assert_eq!(
                    error_code(&body),
                    expected_code,
                    "case {case:?}: expected {expected_code}, got {body}"
                );
                let message = body
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                assert!(
                    !message.is_empty(),
                    "case {case:?}: the refusal must say what was wrong, got {body}"
                );
            }
            None => assert_eq!(
                status, 200,
                "case {case:?}: expected the search to be served, got {status} {body}"
            ),
        }
    }

    // The refusal of a tool this service does not hold names the identifier the request
    // carried, and nothing of what the index holds.
    let (_, body) = invoke(
        &harness,
        ACCOUNT_KEY,
        UNHELD_TOOL,
        json!({ "searchQuery": "agent runtime" }),
    )
    .await;
    let message = body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert!(
        message.contains(UNHELD_TOOL),
        "case \"the not-found names the identifier\": expected {UNHELD_TOOL:?} in {message:?}"
    );
}
