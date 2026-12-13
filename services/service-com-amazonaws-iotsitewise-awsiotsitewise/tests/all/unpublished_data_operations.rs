// SPDX-License-Identifier: CC0-1.0

//! What this service answers a request for an operation its DATA endpoint publishes
//! no route for, driven over HTTP through the same `MultiServiceRouter` the emulator
//! boots with, so every assertion is about the wire behaviour a client sees.
//!
//! The rule these suites pin: such a request is answered from the request line
//! alone — HTTP 404, the body `{"message":"Unknown Operation"}` and the
//! `content-type: application/json; charset=utf-8` the endpoint announces it under,
//! with no error code in the body and no `x-amzn-errortype` naming a modelled shape
//! — so a caller can tell "this operation is not published here" from "that
//! resource does not exist", which a resource refusal cannot say. Nothing of the
//! request reaches the answer, nothing is validated against the model's constraints
//! and nothing of the store is read or written.
//!
//! The rows span what the rule generalises over: every operation of the census
//! (`crate::service::unserved_operations`), the workspace held and never opened,
//! workspace names at both published bounds of the modelled `WorkspaceName`, inner
//! identifiers that are well formed and ones outside the modelled pattern, requests
//! with a body and without, and requests carrying query parameters. The published
//! operations on the neighbouring routes of the same two families are exercised in
//! the same suites, so the refusal is pinned to the OPERATION rather than to
//! anything about the path it hangs under.
//!
//! The expected status, document and media type are written out BY HAND as an
//! independent oracle: this suite never reads the crate's own constants, so a seam
//! that drifts cannot agree with itself.

use serde_json::{json, Value};

use service_com_amazonaws_iotsitewise_awsiotsitewise::state::service_state;

use crate::asset_lifecycle::{call, router, router_with_engine};
use crate::hierarchies_etags_and_refusals::call_with_headers;
use crate::support::ensure_workspace;

/// A workspace these suites open, so a refusal cannot be passing for the
/// workspace's absence.
const WORKSPACE: &str = "unpublished-routes-workspace";

/// A workspace no create in this file opens.
const UNHELD_WORKSPACE: &str = "never-opened-workspace";

/// A pipeline name no create opens either: the pipeline-execution routes are not
/// published, so no pipeline needs to exist for them to be answered.
const PIPELINE: &str = "unpublished-routes-pipeline";

/// A `pipelineExecutionId` in the form the model declares (`ID`: exactly 36
/// characters, the UUID form, and not the nil UUID).
const EXECUTION: &str = "6f1b4e3a-9d2c-4f58-8a71-2b0c5d9e4a77";

/// A `queryId` in the form the model declares (`QueryId`: len 1..64, pattern
/// `^[a-zA-Z0-9-]+$`).
const QUERY: &str = "f3a9c1d2-7b64-4e21-9f05-8c6d2a4b1e30";

/// One request the endpoint publishes no route for.
struct Row {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
}

/// The requests whose operation the census names, over a held workspace and an
/// unheld one, both published bounds of the workspace name's length, identifiers
/// inside and outside the modelled pattern, and bodies and query strings present
/// and absent.
///
/// The routes come from `OPERATIONS.md` (and `smithy_query(query="operation",
/// operation=…)`, which reports each `@http` binding and the `data.` host prefix).
fn unpublished_rows() -> Vec<Row> {
    // Both published bounds of `WorkspaceName`'s @length(min: 1, max: 64).
    let shortest = "u".to_string();
    let longest = "u".repeat(64);
    vec![
        Row {
            case: "CancelQuery in a workspace this service holds",
            method: "POST",
            uri: format!("/workspaces/{WORKSPACE}/queries/{QUERY}/cancel"),
            body: None,
        },
        Row {
            case: "CancelQuery in a workspace nothing opened",
            method: "POST",
            uri: format!("/workspaces/{UNHELD_WORKSPACE}/queries/{QUERY}/cancel"),
            body: None,
        },
        Row {
            case: "CancelQuery under the shortest workspace name the model admits",
            method: "POST",
            uri: format!("/workspaces/{shortest}/queries/q/cancel"),
            body: None,
        },
        Row {
            case: "DescribeQuery in a workspace this service holds",
            method: "GET",
            uri: format!("/workspaces/{WORKSPACE}/queries/{QUERY}"),
            body: None,
        },
        Row {
            case: "DescribeQuery under the longest workspace name the model admits",
            method: "GET",
            uri: format!("/workspaces/{longest}/queries/{QUERY}"),
            body: None,
        },
        Row {
            case: "DescribeQuery naming a queryId outside the modelled pattern",
            method: "GET",
            uri: format!("/workspaces/{WORKSPACE}/queries/not_a_query_id"),
            body: None,
        },
        Row {
            case: "StartPipelineExecution with no body members at all",
            method: "POST",
            uri: format!("/workspaces/{WORKSPACE}/pipelines/{PIPELINE}/executions"),
            body: Some(json!({})),
        },
        Row {
            case: "StartPipelineExecution with every optional member the model has",
            method: "POST",
            uri: format!("/workspaces/{UNHELD_WORKSPACE}/pipelines/{PIPELINE}/executions"),
            body: Some(json!({
                "executionPriority": 1,
                "executionEnvironmentVariableOverrides": { "STAGE": "test" },
                "clientToken": "0a3f6d6c-2f3a-4e5b-9c8d-7a1b2c3d4e5f",
            })),
        },
        Row {
            case: "ListPipelineExecutions with no filters",
            method: "GET",
            uri: format!("/workspaces/{WORKSPACE}/pipelines/{PIPELINE}/executions"),
            body: None,
        },
        Row {
            case: "ListPipelineExecutions with a page size and a state filter",
            method: "GET",
            uri: format!(
                "/workspaces/{WORKSPACE}/pipelines/{PIPELINE}/executions?maxResults=7&state=RUNNING"
            ),
            body: None,
        },
        Row {
            case: "ListPipelineExecutions with a page size outside the modelled range",
            method: "GET",
            uri: format!(
                "/workspaces/{WORKSPACE}/pipelines/{PIPELINE}/executions?maxResults=9999"
            ),
            body: None,
        },
        Row {
            case: "DescribePipelineExecution on an execution id in the modelled form",
            method: "GET",
            uri: format!(
                "/workspaces/{WORKSPACE}/pipelines/{PIPELINE}/executions/{EXECUTION}"
            ),
            body: None,
        },
        Row {
            case: "DescribePipelineExecution on an execution id outside the modelled form",
            method: "GET",
            uri: format!("/workspaces/{WORKSPACE}/pipelines/{PIPELINE}/executions/0"),
            body: None,
        },
        Row {
            case: "CancelPipelineExecution with no reason",
            method: "POST",
            uri: format!(
                "/workspaces/{WORKSPACE}/pipelines/{PIPELINE}/executions/{EXECUTION}/cancel"
            ),
            body: None,
        },
        Row {
            case: "CancelPipelineExecution with a reason",
            method: "POST",
            uri: format!(
                "/workspaces/{UNHELD_WORKSPACE}/pipelines/{PIPELINE}/executions/{EXECUTION}/cancel"
            ),
            body: Some(json!({ "reason": "the operator asked for it" })),
        },
        Row {
            case: "RedrivePipelineExecution over named compute nodes",
            method: "POST",
            uri: format!(
                "/workspaces/{WORKSPACE}/pipelines/{PIPELINE}/executions/{EXECUTION}/redrive"
            ),
            body: Some(json!({ "computeNodeNames": ["extract"] })),
        },
        Row {
            case: "DeletePipelineExecutionArtifacts",
            method: "DELETE",
            uri: format!(
                "/workspaces/{WORKSPACE}/pipelines/{PIPELINE}/executions/{EXECUTION}/artifacts"
            ),
            body: None,
        },
    ]
}

/// Assert `(status, headers, body)` is the endpoint's unknown-operation answer,
/// stated here by hand.
fn assert_unknown_operation(case: &str, status: u16, headers: &::http::HeaderMap, body: &Value) {
    assert_eq!(
        status, 404,
        "case {case:?}: an unpublished route is answered 404, got {status} {body}"
    );
    assert_eq!(
        body,
        &json!({ "message": "Unknown Operation" }),
        "case {case:?}: expected the fixed unknown-operation document, got {body}"
    );
    let content_type = headers
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    assert_eq!(
        content_type, "application/json; charset=utf-8",
        "case {case:?}: expected the endpoint's own media type, got {content_type:?}"
    );
    assert!(
        headers.get("x-amzn-errortype").is_none(),
        "case {case:?}: the answer names no modelled shape, got {:?}",
        headers.get("x-amzn-errortype")
    );
}

/// Every request whose operation the endpoint publishes no route for is answered
/// the same way, whatever the request carries and whatever the store holds.
#[tokio::test]
async fn an_unpublished_operation_answers_the_unknown_operation_document() {
    let router = router();
    ensure_workspace(&router, WORKSPACE).await;

    for row in unpublished_rows() {
        let (status, headers, body) =
            call_with_headers(&router, row.method, &row.uri, row.body.clone(), &[]).await;
        assert_unknown_operation(row.case, status, &headers, &body);
    }
}

/// The answer is decided before anything is resolved or written: the same request
/// answers the same way with the workspace open and with it gone, and nothing the
/// store holds changes across any of them.
#[tokio::test]
async fn an_unpublished_operation_reads_and_writes_nothing() {
    let (router, engine) = router_with_engine();
    ensure_workspace(&router, WORKSPACE).await;

    // A query the PUBLISHED start minted, so the store holds a record the censused
    // query routes would have resolved had they been published.
    let (status, started) = call(
        &router,
        "POST",
        &format!("/workspaces/{WORKSPACE}/queries"),
        Some(json!({ "queryStatement": "SELECT asset_id FROM asset" })),
    )
    .await;
    assert_eq!(status, 202, "StartQuery: got {status} {started}");
    let query_id = started["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("StartQuery: no queryId in {started}"))
        .to_string();

    /// What the store holds that an unpublished route could have touched.
    fn held(engine: &engine::InMemoryEngine) -> (usize, usize, usize) {
        let state = service_state(engine).expect("the IoT SiteWise store");
        let store = state.lock();
        (
            store.workspaces.len(),
            store.queries.len(),
            store.pipeline_executions.len(),
        )
    }

    let before = held(&engine);

    // The query the store DOES hold, addressed through the two censused query
    // routes: the answer is the unpublished one rather than that query's record.
    for (case, method, uri) in [
        (
            "DescribeQuery on a query the store holds",
            "GET",
            format!("/workspaces/{WORKSPACE}/queries/{query_id}"),
        ),
        (
            "CancelQuery on a query the store holds",
            "POST",
            format!("/workspaces/{WORKSPACE}/queries/{query_id}/cancel"),
        ),
    ] {
        let (status, headers, body) = call_with_headers(&router, method, &uri, None, &[]).await;
        assert_unknown_operation(case, status, &headers, &body);
    }

    // And every other row, twice, so a repeat cannot answer differently either.
    for row in unpublished_rows() {
        for attempt in 1..=2 {
            let (status, headers, body) =
                call_with_headers(&router, row.method, &row.uri, row.body.clone(), &[]).await;
            assert_unknown_operation(
                &format!("{} (attempt {attempt})", row.case),
                status,
                &headers,
                &body,
            );
        }
    }

    let after = held(&engine);
    assert_eq!(
        after, before,
        "an unpublished route must leave the store exactly as it was: expected \
         {before:?} (workspaces, queries, pipeline executions), got {after:?}"
    );
}

/// The published operations of the same two route families keep answering: the
/// refusal follows the OPERATION the request names, not the path it hangs under.
#[tokio::test]
async fn the_published_operations_of_those_routes_are_still_served() {
    let router = router();
    ensure_workspace(&router, WORKSPACE).await;

    // `StartQuery`, the published operation that mints a query on the very route
    // `ListQueries` enumerates.
    let (status, started) = call(
        &router,
        "POST",
        &format!("/workspaces/{WORKSPACE}/queries"),
        Some(json!({ "queryStatement": "SELECT asset_id FROM asset" })),
    )
    .await;
    assert_eq!(status, 202, "StartQuery: got {status} {started}");
    let query_id = started["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("StartQuery: no queryId in {started}"))
        .to_string();

    // (case, method, uri, the status the published operation answers)
    let published: [(&str, &str, String, u16); 4] = [
        (
            "ListQueries, the listing of the queries the start minted",
            "GET",
            format!("/workspaces/{WORKSPACE}/queries"),
            200,
        ),
        (
            "GetQueryResults, the published read of one query",
            "GET",
            format!("/workspaces/{WORKSPACE}/queries/{query_id}/results"),
            200,
        ),
        (
            "ListPipelines, the published listing under the pipelines route",
            "GET",
            format!("/workspaces/{WORKSPACE}/pipelines"),
            200,
        ),
        (
            "ListQueries filtered by status",
            "GET",
            format!("/workspaces/{WORKSPACE}/queries?filter=SUBMITTED"),
            200,
        ),
    ];
    for (case, method, uri, expected) in published {
        let (status, headers, body) = call_with_headers(&router, method, &uri, None, &[]).await;
        assert_eq!(
            status, expected,
            "case {case:?}: a published operation must be served, got {status} {body}"
        );
        let content_type = headers
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(
            content_type, "application/json",
            "case {case:?}: a served answer keeps the protocol's own media type, got \
             {content_type:?}"
        );
    }

    // The censused routes of the same two families still answer the unpublished
    // document in the very same store.
    for row in unpublished_rows() {
        let (status, headers, body) =
            call_with_headers(&router, row.method, &row.uri, row.body.clone(), &[]).await;
        assert_unknown_operation(row.case, status, &headers, &body);
    }
}

/// Every censused operation is covered by the rows above: the suites must grow with
/// the census rather than silently cover less of it.
#[tokio::test]
async fn every_censused_operation_has_a_row() {
    // The census, written out by hand as the independent oracle (the crate holds it
    // in `service::unserved_operations::UNPUBLISHED_DATA_OPERATIONS`), beside the
    // route fragment a row addressing that operation carries.
    let expected: [(&str, &str); 8] = [
        ("CancelQuery", "/queries/"),
        ("DescribeQuery", "/queries/"),
        ("StartPipelineExecution", "/executions"),
        ("ListPipelineExecutions", "/executions"),
        ("DescribePipelineExecution", "/executions/"),
        ("CancelPipelineExecution", "/cancel"),
        ("RedrivePipelineExecution", "/redrive"),
        ("DeletePipelineExecutionArtifacts", "/artifacts"),
    ];
    let rows = unpublished_rows();
    for (operation, fragment) in expected {
        let covered = rows
            .iter()
            .any(|row| row.case.starts_with(operation) && row.uri.contains(fragment));
        assert!(
            covered,
            "case {operation:?}: the suites must carry a row addressing it through a route \
             containing {fragment:?}, and none of the {} rows does",
            rows.len()
        );
    }
}

/// The router never resolves a censused operation to its handler, so the handler's
/// own state is never reached: a published reader of the same workspace still
/// answers, which is what tells "the route is unpublished" from "the service is
/// broken".
#[tokio::test]
async fn an_unpublished_route_does_not_disturb_the_service() {
    let router = router();
    ensure_workspace(&router, WORKSPACE).await;

    for row in unpublished_rows() {
        let (status, headers, body) =
            call_with_headers(&router, row.method, &row.uri, row.body.clone(), &[]).await;
        assert_unknown_operation(row.case, status, &headers, &body);

        let (status, described) = call(
            &router,
            "GET",
            &format!("/workspaces/{WORKSPACE}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: the workspace must still read back after it, got {status} {described}",
            row.case
        );
    }
}
