// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a request that ADDRESSES a dataset, driven over HTTP
//! through the same `MultiServiceRouter` the emulator boots with, so every
//! assertion is about the wire behaviour a real client sees.
//!
//! The rules these suites pin, each over a SET of inputs rather than over the one
//! request a recording happened to carry:
//!
//! 1. a dataset this service does not hold is refused 404 naming the MEMBER the
//!    request addressed it by and the id that member carried — one wording for
//!    every operation that resolves a dataset, whatever form the id took;
//! 2. a `datasetId` outside the expression its shape declares is refused 400 with
//!    this service's constraint report, BEFORE the dataset is resolved, so a
//!    request that can never succeed is not answered as a missing resource;
//! 3. a `datasetSource` naming the source type whose detail the model declares has
//!    to carry that detail, on the create and on the update alike, and a source
//!    that carries it is accepted and reads back;
//! 4. a `clientToken` that fell under its length floor AND outside its expression
//!    is reported with the floor first and the expression quoted as this service
//!    publishes it.
//!
//! The expected strings are written out BY HAND from the model, as an independent
//! oracle: nothing here calls the crate's message helpers, so a seam that drifts
//! into a wording of its own cannot agree with itself.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::asset_lifecycle::{call, error_code, router};
use crate::support::ensure_workspace;

/// The workspace the datasets of these suites live in.
const WORKSPACE: &str = "kiln-refusals";

/// The code this service answers a request that broke one of the model's own rules
/// with ("The request isn't valid. …",
/// `smithy_query(query="operation", operation="CreateDataset")`).
const INVALID_REQUEST: &str = "InvalidRequestException";

/// The code it answers a resource it does not hold with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The `@pattern` the model declares on `ID` — what every `datasetId` targets —
/// written out BY HAND as the oracle.
///
/// Source: `smithy_query(query="shape", shape="ID")` — `@length 36..36` and an
/// expression opening with the negative lookahead that excludes the nil UUID. This
/// service publishes it exactly as the model declares it.
const ID_PATTERN: &str = r"^(?!00000000-0000-0000-0000-000000000000)[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$";

/// The `@pattern` the model declares on `ClientToken`
/// (`smithy_query(query="shape", shape="ClientToken")` — `@length 36..64`), written
/// out by hand less the pair of anchors that wraps it, which is how this service
/// publishes that expression.
const CLIENT_TOKEN_PATTERN: &str = r"\S{36,64}";

/// The one value of `DatasetSourceType` whose detail the model declares, and the
/// other value of that enum. Source:
/// `smithy_query(query="shape", shape="DatasetSourceType")` — KENDRA, SITEWISE.
const SOURCE_TYPE_KENDRA: &str = "KENDRA";
const SOURCE_TYPE_SITEWISE: &str = "SITEWISE";

/// The `DatasetSourceFormat` values a source states, in the same way. Source:
/// `smithy_query(query="shape", shape="DatasetSourceFormat")` — KNOWLEDGE_BASE,
/// TIMESERIES.
const SOURCE_FORMAT_KNOWLEDGE_BASE: &str = "KNOWLEDGE_BASE";
const SOURCE_FORMAT_TIMESERIES: &str = "TIMESERIES";

/// How this service states the absence of a dataset, written out by hand: the
/// member a request addresses one by, and the id it carried.
fn absent_dataset(dataset_id: &str) -> String {
    format!("Dataset not found, datasetId={dataset_id}")
}

/// One clause of a constraint report, as AWS words it for this service's control
/// plane: the member path and the requirement, and nothing of the value sent.
fn clause(member_path: &str, requirement: &str) -> String {
    format!("Value at '{member_path}' failed to satisfy constraint: {requirement}")
}

/// The whole report: the envelope counts the clauses and joins them with `; `.
fn report(clauses: &[String]) -> String {
    match clauses {
        [one] => format!("1 validation error detected: {one}"),
        many => format!(
            "{} validation errors detected: {}",
            many.len(),
            many.join("; ")
        ),
    }
}

fn must_match(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

fn at_least(bound: usize) -> String {
    format!("Member must have length greater than or equal to {bound}")
}

/// A `KendraSourceDetail` carrying the two ARNs the shape requires
/// (`smithy_query(query="shape", shape="KendraSourceDetail")`).
fn kendra_detail() -> Value {
    json!({
        "knowledgeBaseArn": "arn:aws:kendra:us-east-1:000000000000:index/kiln",
        "roleArn": "arn:aws:iam::000000000000:role/kiln-reader",
    })
}

/// A `datasetSource` of `source_type` and `source_format`, carrying `source_detail`
/// when one is given.
fn source(source_type: &str, source_format: &str, source_detail: Option<Value>) -> Value {
    let mut body = json!({ "sourceType": source_type, "sourceFormat": source_format });
    if let Some(detail) = source_detail {
        body["sourceDetail"] = detail;
    }
    body
}

/// `POST /datasets` with `body`, as `(status, body)`.
async fn create(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    call(router, "POST", "/datasets", Some(body)).await
}

/// A create body naming a dataset of no workspace with `datasetSource`.
fn create_body(name: &str, dataset_source: Value) -> Value {
    json!({ "datasetName": name, "datasetSource": dataset_source })
}

/// The id of a dataset created in [`WORKSPACE`], so a row can address one that
/// exists.
async fn held_dataset(router: &MultiServiceRouter) -> String {
    ensure_workspace(router, WORKSPACE).await;
    let (status, created) = create(
        router,
        json!({
            "datasetName": "Kiln refusals",
            "datasetType": "SESSION",
            "workspaceName": WORKSPACE,
            "datasetSource": source(SOURCE_TYPE_SITEWISE, SOURCE_FORMAT_TIMESERIES, None),
        }),
    )
    .await;
    assert_eq!(status, 202, "the held dataset: got {status} {created}");
    created["datasetId"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The requests that ADDRESS a dataset by its `datasetId`, each as
/// `(the operation, the method, the URI for that id, the body for it)`.
///
/// Every operation of this model whose input shape declares `datasetId` directly
/// (`smithy_query(query="operation", operation="DescribeDataset")` and the others),
/// so neither rule below is pinned on one entry point.
#[allow(clippy::type_complexity)]
fn dataset_requests() -> Vec<(&'static str, &'static str, fn(&str) -> String, fn(&str) -> Option<Value>)> {
    vec![
        (
            "DescribeDataset",
            "GET",
            |dataset| format!("/datasets/{dataset}"),
            |_| None,
        ),
        (
            "UpdateDataset",
            "PUT",
            |dataset| format!("/datasets/{dataset}"),
            |_| {
                Some(json!({
                    "datasetName": "A write no dataset takes",
                    "datasetSource": {
                        "sourceType": "SITEWISE",
                        "sourceFormat": "TIMESERIES",
                    },
                }))
            },
        ),
        (
            "DeleteDataset",
            "DELETE",
            |dataset| format!("/datasets/{dataset}"),
            |_| None,
        ),
        (
            "ListDatasetDataSegments",
            "GET",
            |dataset| format!("/datasets/{dataset}/data-segments?workspaceName={WORKSPACE}"),
            |_| None,
        ),
        (
            "ListDatasetDataSegmentRelationships",
            "GET",
            |dataset| {
                format!("/datasets/{dataset}/data-segment-relationships?workspaceName={WORKSPACE}")
            },
            |_| None,
        ),
        (
            "BatchDeleteDatasetDataSegments",
            "POST",
            |dataset| format!("/datasets/{dataset}/data-segments/batch-delete"),
            |_| {
                Some(json!({
                    "workspaceName": WORKSPACE,
                    "deleteDataSegmentEntries": [{
                        "timeSeriesId": "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d",
                        "startTimestamp": { "timeInSeconds": 1, "offsetInNanos": 0 },
                        "endTimestamp": { "timeInSeconds": 2, "offsetInNanos": 0 },
                    }],
                }))
            },
        ),
    ]
}

/// RULE 1: a dataset this service does not hold is refused 404 naming the member it
/// was addressed by and the id that member carried — for every operation that
/// resolves one, and whatever well-formed id the request sent.
#[tokio::test]
async fn a_dataset_this_service_does_not_hold_is_named_by_its_member_and_its_id() {
    let router = router();
    ensure_workspace(&router, WORKSPACE).await;

    // Well-formed `ID` values no create of this suite minted: the lowest and the
    // highest the alphabet admits, one with every group mixed, and one differing
    // from the next only in its last digit.
    let unminted = [
        "00000000-0000-0000-0000-000000000001",
        "ffffffff-ffff-ffff-ffff-ffffffffffff",
        "5c2e1f30-8b4d-4f6e-a071-82b142f038a9",
        "5c2e1f30-8b4d-4f6e-a071-82b142f038aa",
    ];
    for (operation, method, uri, body) in dataset_requests() {
        for dataset in unminted {
            let expected = absent_dataset(dataset);
            let (status, answered) = call(&router, method, &uri(dataset), body(dataset)).await;
            assert_eq!(
                status, 404,
                "case {operation:?} on {dataset:?}: expected 404, got {status} {answered}"
            );
            assert_eq!(
                error_code(&answered),
                NOT_FOUND,
                "case {operation:?} on {dataset:?}: unexpected error code in {answered}"
            );
            assert_eq!(
                answered["message"].as_str().unwrap_or_default(),
                expected,
                "case {operation:?} on {dataset:?}: expected {expected:?}, got {answered}"
            );
        }
    }
}

/// RULE 2: a `datasetId` outside the expression its shape declares is refused 400
/// with the constraint report, before the dataset is resolved — so the answer says
/// the request is malformed rather than that a resource is missing.
#[tokio::test]
async fn a_dataset_id_outside_its_expression_is_refused_before_the_lookup() {
    let router = router();
    ensure_workspace(&router, WORKSPACE).await;

    // Values of the member's own LENGTH (36) that the expression refuses: the nil
    // identifier its lookahead excludes, the same identifier in upper case, a
    // hexadecimal run carrying no group separators, and a group outside the
    // hexadecimal alphabet.
    let refused = [
        "00000000-0000-0000-0000-000000000000",
        "5C2E1F30-8B4D-4F6E-A071-82B142F038A9",
        "5c2e1f308b4d4f6ea07182b142f038a9aaaa",
        "zzzzzzzz-8b4d-4f6e-a071-82b142f038a9",
    ];
    let expected = report(&[clause("datasetId", &must_match(ID_PATTERN))]);
    for (operation, method, uri, body) in dataset_requests() {
        for dataset in refused {
            let (status, answered) = call(&router, method, &uri(dataset), body(dataset)).await;
            assert_eq!(
                status, 400,
                "case {operation:?} on {dataset:?}: expected 400, got {status} {answered}"
            );
            assert_eq!(
                error_code(&answered),
                INVALID_REQUEST,
                "case {operation:?} on {dataset:?}: unexpected error code in {answered}"
            );
            assert_eq!(
                answered["message"].as_str().unwrap_or_default(),
                expected,
                "case {operation:?} on {dataset:?}: expected {expected:?}, got {answered}"
            );
        }
    }

    // The create takes the same member, optionally: an id outside the expression is
    // refused the same way and stores nothing, while the create that names none is
    // served.
    for dataset in refused {
        let (status, answered) = create(
            &router,
            json!({
                "datasetId": dataset,
                "datasetName": "A create naming a bad id",
                "datasetSource": source(SOURCE_TYPE_SITEWISE, SOURCE_FORMAT_TIMESERIES, None),
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case CreateDataset on {dataset:?}: expected 400, got {status} {answered}"
        );
        assert_eq!(
            answered["message"].as_str().unwrap_or_default(),
            expected,
            "case CreateDataset on {dataset:?}: expected {expected:?}, got {answered}"
        );
    }

    // And a dataset the store DOES hold still reads back through the same member, so
    // the rows above are refused for the values they carry and not for the member.
    let held = held_dataset(&router).await;
    let (status, described) = call(&router, "GET", &format!("/datasets/{held}"), None).await;
    assert_eq!(
        status, 200,
        "a held dataset must still read back, got {status} {described}"
    );
}

/// RULE 3: a `datasetSource` naming the source type whose detail the model declares
/// must carry that detail — on the create and on the update — while a source of the
/// other type carries none, and a source that does carry it is stored and reads
/// back.
#[tokio::test]
async fn a_source_type_that_declares_a_detail_is_refused_without_one() {
    let router = router();
    let held = held_dataset(&router).await;

    // The sentence AWS words this refusal with, entirely fixed text.
    let expected = "SourceDetail is required for Kendra source";

    // (case, the source the request carries, whether it is accepted)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "the Kendra source type with no sourceDetail at all",
            source(SOURCE_TYPE_KENDRA, SOURCE_FORMAT_KNOWLEDGE_BASE, None),
            false,
        ),
        (
            "the Kendra source type with a sourceDetail holding nothing for it",
            source(SOURCE_TYPE_KENDRA, SOURCE_FORMAT_KNOWLEDGE_BASE, Some(json!({}))),
            false,
        ),
        (
            "the Kendra source type stated with the other source format",
            source(SOURCE_TYPE_KENDRA, SOURCE_FORMAT_TIMESERIES, None),
            false,
        ),
        (
            "the Kendra source type with its detail",
            source(
                SOURCE_TYPE_KENDRA,
                SOURCE_FORMAT_KNOWLEDGE_BASE,
                Some(json!({ "kendra": kendra_detail() })),
            ),
            true,
        ),
        (
            "the other source type with no sourceDetail",
            source(SOURCE_TYPE_SITEWISE, SOURCE_FORMAT_TIMESERIES, None),
            true,
        ),
        (
            "the other source type carrying a Kendra detail",
            source(
                SOURCE_TYPE_SITEWISE,
                SOURCE_FORMAT_TIMESERIES,
                Some(json!({ "kendra": kendra_detail() })),
            ),
            true,
        ),
    ];

    for (case, dataset_source, accepted) in rows {
        // The CREATE, whose success stores a dataset and whose refusal must store
        // none.
        let (status, answered) = create(&router, create_body(case, dataset_source.clone())).await;
        if accepted {
            assert_eq!(
                status, 202,
                "case {case:?} on CreateDataset: expected 202, got {status} {answered}"
            );
            // Read back, so an accepted source is one the store really holds.
            let minted = answered["datasetId"].as_str().unwrap_or_default();
            let (status, described) =
                call(&router, "GET", &format!("/datasets/{minted}"), None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the created dataset must read back, got {status} {described}"
            );
            assert_eq!(
                described["datasetSource"], dataset_source,
                "case {case:?}: the stored source must be the one created, got {described}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?} on CreateDataset: expected 400, got {status} {answered}"
            );
            assert_eq!(
                error_code(&answered),
                INVALID_REQUEST,
                "case {case:?} on CreateDataset: unexpected error code in {answered}"
            );
            assert_eq!(
                answered["message"].as_str().unwrap_or_default(),
                expected,
                "case {case:?} on CreateDataset: expected {expected:?}, got {answered}"
            );
            assert!(
                answered["datasetId"].is_null(),
                "case {case:?}: a refused create must mint no dataset, got {answered}"
            );
        }

        // The UPDATE takes the same member, so the same rule decides it; the held
        // dataset is the subject, and a refused update must leave its source alone.
        let before = call(&router, "GET", &format!("/datasets/{held}"), None).await.1;
        let (status, answered) = call(
            &router,
            "PUT",
            &format!("/datasets/{held}"),
            Some(json!({
                "workspaceName": WORKSPACE,
                "datasetName": "Kiln refusals",
                "datasetSource": dataset_source,
            })),
        )
        .await;
        if accepted {
            assert_eq!(
                status, 202,
                "case {case:?} on UpdateDataset: expected 202, got {status} {answered}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?} on UpdateDataset: expected 400, got {status} {answered}"
            );
            assert_eq!(
                answered["message"].as_str().unwrap_or_default(),
                expected,
                "case {case:?} on UpdateDataset: expected {expected:?}, got {answered}"
            );
            let after = call(&router, "GET", &format!("/datasets/{held}"), None).await.1;
            assert_eq!(
                after["datasetSource"], before["datasetSource"],
                "case {case:?}: a refused update must leave the stored source, got {after}"
            );
        }
    }
}

/// RULE 4: a `clientToken` that fell under its length floor AND outside its
/// expression is reported with the floor first and the expression quoted as this
/// service publishes it.
///
/// Driven over token lengths from the shortest a request can carry up to one short
/// of the floor the model declares (`ClientToken` is `@length 36..64`), so no row
/// passes by matching one value.
#[tokio::test]
async fn a_client_token_under_its_floor_states_the_floor_before_the_expression() {
    let router = router();
    let held = held_dataset(&router).await;
    let expected = report(&[
        clause("clientToken", &at_least(36)),
        clause("clientToken", &must_match(CLIENT_TOKEN_PATTERN)),
    ]);

    for length in [1_usize, 10, 35] {
        let token = "t".repeat(length);
        let uri = format!("/datasets/{held}?workspaceName={WORKSPACE}&clientToken={token}");
        let (status, answered) = call(&router, "DELETE", &uri, None).await;
        assert_eq!(
            status, 400,
            "case a {length}-character token: expected 400, got {status} {answered}"
        );
        assert_eq!(
            error_code(&answered),
            INVALID_REQUEST,
            "case a {length}-character token: unexpected error code in {answered}"
        );
        assert_eq!(
            answered["message"].as_str().unwrap_or_default(),
            expected,
            "case a {length}-character token: expected {expected:?}, got {answered}"
        );
    }

    // The refusals removed nothing, and a token the model admits deletes it.
    let (status, described) = call(&router, "GET", &format!("/datasets/{held}"), None).await;
    assert_eq!(
        status, 200,
        "a refused delete must leave the dataset, got {status} {described}"
    );
    let token = "t".repeat(36);
    let (status, deleted) = call(
        &router,
        "DELETE",
        &format!("/datasets/{held}?workspaceName={WORKSPACE}&clientToken={token}"),
        None,
    )
    .await;
    assert_eq!(
        status, 202,
        "a token inside the modelled bounds must be accepted, got {status} {deleted}"
    );
}
