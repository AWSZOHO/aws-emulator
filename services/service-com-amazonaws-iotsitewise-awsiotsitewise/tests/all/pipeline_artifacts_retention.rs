// SPDX-License-Identifier: CC0-1.0

//! The `artifactsPersistenceConfiguration` of a pipeline, driven over HTTP through
//! the same `MultiServiceRouter` the emulator boots with.
//!
//! The rule these suites pin: the configuration round-trips through
//! `DescribePipeline` at every retention the modelled range admits, a value outside
//! that range is refused before the create stores anything, an update that OMITS the
//! member preserves what the pipeline carried ("If omitted, the existing
//! configuration is preserved") and an update that carries one replaces it — and a
//! pipeline created without one reports none rather than a configuration it never
//! carried.
//!
//! The rows span the published bounds of the retention's range and a value between
//! them, plus one step past each bound.
//!
//! What an EXECUTION of such a pipeline captures is not pinned here: the
//! pipeline-execution routes are ones this service's data endpoint publishes no
//! route for, which the `unpublished_data_operations` suite covers.
//!
//! The HTTP harness (`call`, `router`) is the asset suite's and the pipeline steps
//! (`create`, `describe`, `node`, `pipeline_uri`) are the pipeline-lifecycle suite's;
//! this suite reuses both rather than growing a second copy.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::asset_lifecycle::{call, error_code, router};
use crate::pipeline_lifecycle::{create, describe, node, pipeline_uri};

/// The workspace every pipeline below is created in.
const WORKSPACE: &str = "retention-workspace";

/// The pipeline every row addresses.
const PIPELINE: &str = "retention-pipeline";

/// The bottom of `failedExecutionRetentionInHours`'s modelled range.
///
/// Source: `smithy_query(query="shape", shape="ArtifactsPersistenceConfiguration")`
/// — `@range(min: 0, max: 168)`.
const RETENTION_MIN: i64 = 0;

/// The top of that range; see [`RETENTION_MIN`].
const RETENTION_MAX: i64 = 168;

/// Create [`PIPELINE`] out of one compute node, retaining its failed executions'
/// artifacts for `hours` when a retention is given at all.
async fn create_retaining(
    router: &MultiServiceRouter,
    hours: Option<i64>,
) -> (u16, Value) {
    let mut body = json!({
        "pipelineName": PIPELINE,
        "computations": [node("only", "alpha", &[])],
    });
    if let Some(hours) = hours {
        body.as_object_mut().expect("an object body").insert(
            "artifactsPersistenceConfiguration".to_string(),
            json!({ "failedExecutionRetentionInHours": hours }),
        );
    }
    create(router, WORKSPACE, body).await
}

/// The `failedExecutionRetentionInHours` a body reports, and `None` when it reports
/// no configuration at all.
fn reported_retention(body: &Value) -> Option<i64> {
    body["artifactsPersistenceConfiguration"]["failedExecutionRetentionInHours"].as_i64()
}

/// `DescribePipeline` on [`PIPELINE`], asserting it was answered.
async fn described(router: &MultiServiceRouter) -> Value {
    let (status, body) = describe(router, WORKSPACE, PIPELINE, None).await;
    assert_eq!(status, 200, "describe pipeline: got {status} {body}");
    body
}

#[tokio::test]
async fn the_retention_round_trips_and_an_update_preserves_or_replaces_it() {
    // The rows span the retention the modelled range admits — both published bounds
    // and a value between them — and one step past each bound, which the boundary
    // refuses before the handler runs.
    let cases: [(&str, i64, u16); 5] = [
        ("the bottom of the range", RETENTION_MIN, 200),
        ("a day", 24, 200),
        ("the top of the range", RETENTION_MAX, 200),
        ("one below the bottom", RETENTION_MIN - 1, 400),
        ("one above the top", RETENTION_MAX + 1, 400),
    ];

    for (case, hours, expected) in cases {
        // A router per row, so each row reads back exactly its own pipeline.
        let router = router();
        let (status, body) = create_retaining(&router, Some(hours)).await;
        assert_eq!(
            status, expected,
            "case {case:?}: create pipeline got {status} {body}"
        );
        if expected != 200 {
            assert_eq!(
                error_code(&body),
                "InvalidRequestException",
                "case {case:?}: a retention outside the modelled range is refused as an \
                 invalid request, got {body}"
            );
            continue;
        }

        let read = described(&router).await;
        assert_eq!(
            reported_retention(&read),
            Some(hours),
            "case {case:?}: the pipeline reports the retention it was created with, got {read}"
        );

        // "If omitted, the existing configuration is preserved."
        let (status, body) = call(
            &router,
            "PUT",
            &pipeline_uri(WORKSPACE, PIPELINE),
            Some(json!({ "description": "unchanged retention" })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: update without a retention got {status} {body}"
        );
        let read = described(&router).await;
        assert_eq!(
            reported_retention(&read),
            Some(hours),
            "case {case:?}: an update that omits the retention preserves it, got {read}"
        );

        // A present one replaces it.
        let replaced = if hours == RETENTION_MAX {
            RETENTION_MIN
        } else {
            RETENTION_MAX
        };
        let (status, body) = call(
            &router,
            "PUT",
            &pipeline_uri(WORKSPACE, PIPELINE),
            Some(json!({
                "artifactsPersistenceConfiguration": {
                    "failedExecutionRetentionInHours": replaced,
                },
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: update with a retention got {status} {body}"
        );
        let read = described(&router).await;
        assert_eq!(
            reported_retention(&read),
            Some(replaced),
            "case {case:?}: an update replaces the retention, got {read}"
        );
    }
}

#[tokio::test]
async fn a_pipeline_created_without_a_retention_reports_none() {
    let router = router();
    let (status, body) = create_retaining(&router, None).await;
    assert_eq!(status, 200, "create pipeline got {status} {body}");
    let read = described(&router).await;
    assert!(
        read["artifactsPersistenceConfiguration"].is_null(),
        "a pipeline created with no retention reports none, got {read}"
    );
}
