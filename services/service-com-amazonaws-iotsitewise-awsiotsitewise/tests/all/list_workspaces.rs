// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `ListWorkspaces`, driven over HTTP through the same
//! `MultiServiceRouter` the emulator boots with, so every assertion is about the
//! wire behaviour a real client sees.
//!
//! The rule these suites pin: this service does not serve the account-and-region-wide
//! workspace enumeration. Every call to it is refused with the modelled
//! `InvalidRequestException` (HTTP 400) carrying the one sentence `This feature is not
//! supported yet` — fixed text in full, with no variable part — under the
//! `x-amzn-errortype` header naming that modelled shape, whatever the request's
//! `maxResults` and `nextToken` carry and however many workspaces the store holds. The
//! refusal reads nothing: the workspaces the store does hold are untouched by it and
//! still read back through `DescribeWorkspace`, which is the operation that reports
//! one.
//!
//! Answering a PAGE here would be the worse answer: `workspaceSummaries` is
//! `@required`, so the only success this operation has is a list, and a list this
//! service answered without serving the enumeration says "this account holds no
//! workspaces" — a different fact from "the enumeration is not available here", and
//! the one a caller would act on.
//!
//! The rows span what the rule generalises over: no parameters at all, each published
//! bound of `maxResults`'s range and a value outside it, a `nextToken` of the form the
//! member admits, both together, and a store holding no workspace, one and several.
//!
//! The expected sentence is written out BY HAND as an independent oracle: this suite
//! never reads the crate's own constant, so a handler that drifts cannot agree with
//! itself.
//!
//! The HTTP harness (`call`, `error_code`, `router`) is the one the asset suite
//! already has and the workspace steps (`create`, `describe`, `default_encryption`)
//! are the workspace-lifecycle suite's; this suite reuses both rather than growing a
//! second copy.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::asset_lifecycle::{call, error_code, router, router_with_engine};
use crate::hierarchies_etags_and_refusals::{call_with_headers, error_message};
use crate::workspace_lifecycle::{create, default_encryption, describe, registry_names};

/// Where every workspace listing goes, as `OPERATIONS.md` reports the route:
/// `GET /workspaces`.
const WORKSPACES: &str = "/workspaces";

/// The error code this service answers a request it will not act on with, as the wire
/// reports it.
const INVALID_REQUEST: &str = "InvalidRequestException";

/// The whole sentence the refusal carries, written out by hand.
const NOT_SUPPORTED: &str = "This feature is not supported yet";

/// The query strings the rows send, spanning the two members the request has.
///
/// `maxResults` carries `@range(min: 1, max: 250)` and `nextToken`
/// `@length(min: 1, max: 4096)` with pattern `^[A-Za-z0-9+/=]+$`
/// (`smithy_query(query="operation", operation="ListWorkspaces")`), so the rows
/// carry each published bound of the range and a token of the form the member
/// admits. A value OUTSIDE the range never reaches the handler: the boundary
/// refuses it against the model first, which the last suite below pins.
fn query_strings() -> Vec<(&'static str, String)> {
    vec![
        ("no parameters at all", String::new()),
        ("the page-size minimum", "maxResults=1".to_string()),
        ("the page-size maximum", "maxResults=250".to_string()),
        ("a resume token", "nextToken=QUFB".to_string()),
        (
            "a page size and a resume token together",
            "maxResults=10&nextToken=QUFB".to_string(),
        ),
    ]
}

/// Call `ListWorkspaces` with `query` (empty for none).
async fn list(
    router: &MultiServiceRouter,
    query: &str,
) -> (u16, ::http::HeaderMap, Value) {
    let uri = if query.is_empty() {
        WORKSPACES.to_string()
    } else {
        format!("{WORKSPACES}?{query}")
    };
    call_with_headers(router, "GET", &uri, None, &[]).await
}

/// Assert `(status, headers, body)` is the modelled refusal this service answers the
/// enumeration with.
fn assert_not_supported(case: &str, status: u16, headers: &::http::HeaderMap, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: the enumeration is refused, got {status} {body}"
    );
    assert_eq!(
        error_code(body),
        INVALID_REQUEST,
        "case {case:?}: unexpected error code in {body}"
    );
    assert_eq!(
        error_message(body),
        NOT_SUPPORTED,
        "case {case:?}: expected the fixed sentence {NOT_SUPPORTED:?}, got {body}"
    );
    let error_type = headers
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    assert!(
        error_type.starts_with(INVALID_REQUEST),
        "case {case:?}: the refusal must name the modelled shape in x-amzn-errortype, got \
         {error_type:?}"
    );
    assert!(
        body.get("workspaceSummaries").is_none(),
        "case {case:?}: a refusal carries no page, got {body}"
    );
    assert!(
        body.get("nextToken").is_none(),
        "case {case:?}: a refusal carries no resume token, got {body}"
    );
}

/// Open `count` workspaces, named after `round`, and return their names.
async fn open_workspaces(
    router: &MultiServiceRouter,
    round: usize,
    count: usize,
) -> Vec<String> {
    let mut names = Vec::new();
    for index in 0..count {
        let name = format!("listed-workspace-{round}-{index}");
        let (status, created) = create(
            router,
            json!({
                "workspaceName": &name,
                "encryptionConfiguration": default_encryption(),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "create {name}: CreateWorkspace expected 200, got {status} {created}"
        );
        names.push(name);
    }
    names
}

#[tokio::test]
async fn the_enumeration_is_refused_whatever_the_request_carries() {
    let router = router();

    // Rows differ in how many workspaces the store holds when the call lands: none,
    // one, and several — so the refusal cannot be passing for an empty account.
    let mut open: Vec<String> = Vec::new();
    for (round, held) in [0_usize, 1, 3].into_iter().enumerate() {
        open.extend(open_workspaces(&router, round, held).await);
        for (case, query) in query_strings() {
            let label = format!("{case} over {} workspace(s)", open.len());
            let (status, headers, body) = list(&router, &query).await;
            assert_not_supported(&label, status, &headers, &body);
        }

        // Every workspace the store holds still reads back through the operation
        // that reports one, so the refusal is about the enumeration and not about
        // the workspaces.
        for name in &open {
            let (status, described) = describe(&router, name).await;
            assert_eq!(
                status, 200,
                "case {name:?}: DescribeWorkspace expected 200, got {status} {described}"
            );
            assert_eq!(
                described["workspaceName"],
                json!(name),
                "case {name:?}: the read must report the workspace it names, got {described}"
            );
        }
    }
}

#[tokio::test]
async fn the_refusal_reads_and_writes_nothing() {
    let (router, engine) = router_with_engine();
    let names = open_workspaces(&router, 9, 2).await;

    let before = registry_names(&engine);
    for (case, query) in query_strings() {
        for attempt in 1..=2 {
            let (status, headers, body) = list(&router, &query).await;
            assert_not_supported(
                &format!("{case} (attempt {attempt})"),
                status,
                &headers,
                &body,
            );
        }
    }
    let after = registry_names(&engine);
    assert_eq!(
        after, before,
        "the refused calls must leave the registry alone: expected {before:?}, got {after:?}"
    );

    // And the two workspaces are still there, addressed the way this service
    // addresses one.
    for name in &names {
        let (status, described) = call(&router, "GET", &format!("{WORKSPACES}/{name}"), None).await;
        assert_eq!(
            status, 200,
            "case {name:?}: the workspace must still read back, got {status} {described}"
        );
    }
}

/// A `maxResults` outside the modelled range is refused against the MODEL, before
/// the operation is reached at all — so it is answered the request-validation
/// report rather than the feature's own sentence.
#[tokio::test]
async fn a_page_size_outside_the_modelled_range_is_refused_by_the_model() {
    let router = router();

    // One step past each published bound of `maxResults`'s `@range(min: 1, max: 250)`.
    for (case, max_results) in [("one under the minimum", 0), ("one past the maximum", 251)] {
        let (status, _, body) = list(&router, &format!("maxResults={max_results}")).await;
        assert_eq!(
            status, 400,
            "case {case:?} (maxResults={max_results}): a page size outside the modelled range \
             is refused, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_REQUEST,
            "case {case:?} (maxResults={max_results}): unexpected error code in {body}"
        );
        assert_ne!(
            error_message(&body),
            NOT_SUPPORTED,
            "case {case:?} (maxResults={max_results}): the model's own refusal is stated \
             rather than the feature's sentence, got {body}"
        );
    }
}
