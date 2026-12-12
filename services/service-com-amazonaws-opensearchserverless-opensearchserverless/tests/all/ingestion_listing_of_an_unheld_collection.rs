// SPDX-License-Identifier: CC0-1.0

//! A collection-id-keyed ingestion LISTING reports the page of what is stored under the
//! `collectionId` the request names: it does not make that collection's existence a
//! precondition.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` with `POST /`,
//! `X-Amz-Target: OpenSearchServerless.<Operation>` and an `awsJson1_0` body — through the
//! harness `collection_lifecycle` owns, so the boundary validator, the protocol codec and
//! the handler all take part exactly as they do for an SDK client.
//!
//! The rule under test: each of this service's `@readonly` `@paginated` listings whose only
//! required input is a parent `collectionId` (`ListIngestionJobs`, `ListIngestionStreams` —
//! `smithy_query(query="operation", operation="ListIngestionJobs,ListIngestionStreams")`)
//! answers HTTP 200 with its item list PRESENT, holding exactly the resources stored under
//! that id and nothing else; an id nothing is stored under holds no resource, so the page is
//! empty and carries no `nextToken` rather than being refused. Only the request itself can be
//! refused: a `collectionId` outside the member's own constraints, or a `nextToken` the
//! listing never issued, is a `ValidationException`.
//!
//! The rows span what the rule generalises over: both listings, both halves of the rule
//! (stored rows and no stored row), the id's length from its 3-character minimum to its
//! 40-character maximum, an id of digits alone, a page bound narrower than the stored count,
//! and each way the id can fall outside its constraints.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::collection_lifecycle::{at, call, emulator, text, ACCOUNT, CLIENT_ERROR};

/// The listings keyed by nothing but a parent `collectionId`, each with the output member it
/// pages over (`smithy_query(query="operation",
/// operation="ListIngestionJobs,ListIngestionStreams")`).
const LISTINGS: [(&str, &str); 2] = [
    ("ListIngestionJobs", "ingestionJobSummaries"),
    ("ListIngestionStreams", "ingestionStreamSummaries"),
];

/// Ids spanning `CollectionId`'s own constraints — `@length(min: 3, max: 40)` and
/// `^[a-z0-9]{3,40}$` — that no collection of the account is stored under.
fn unheld_ids() -> Vec<(&'static str, String)> {
    vec![
        ("the 3-character minimum", "abc".to_string()),
        ("digits alone", "012".to_string()),
        ("a 20-character id", "a".repeat(20)),
        ("a 39-character id", format!("z{}", "9".repeat(38))),
        ("the 40-character maximum", format!("zq0{}", "a".repeat(37))),
    ]
}

/// Values outside `CollectionId`'s constraints, one per way the member can be violated.
fn refused_ids() -> Vec<(&'static str, String)> {
    vec![
        ("one character under the minimum", "ab".to_string()),
        ("one character over the maximum", "z".repeat(41)),
        ("an uppercase letter", "Abcdef".to_string()),
        ("a hyphen, which the class excludes", "ab-cdef".to_string()),
        ("an underscore, which the class excludes", "ab_cdef".to_string()),
    ]
}

/// The page `operation` answers for `collection_id`, asserting the listing was served.
async fn page(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    member: &str,
    request: Value,
) -> (Vec<Value>, Value) {
    let (status, code, answer) = call(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case}: expected 200 from {operation}, got {status} {code} with {answer}"
    );
    let rows = at(&answer, member)
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: {operation} must report {member}, got {answer}"));
    (rows, at(&answer, "nextToken").clone())
}

#[tokio::test]
async fn a_listing_of_an_id_nothing_is_stored_under_answers_an_empty_page() {
    let router = emulator();

    for (operation, member) in LISTINGS {
        for (case, id) in unheld_ids() {
            let case = format!("{operation} of {case}");
            let (rows, next) = page(
                &router,
                &case,
                operation,
                member,
                json!({ "collectionId": &id }),
            )
            .await;
            assert!(
                rows.is_empty(),
                "case {case}: an id nothing is stored under holds no resource, so {member} is \
                 served empty, got {rows:?}"
            );
            assert_eq!(
                next,
                Value::Null,
                "case {case}: an empty page is the last one, so it carries no nextToken, got \
                 {next}"
            );
        }
    }
}

#[tokio::test]
async fn a_listing_reports_the_resources_stored_under_the_id_it_names_and_no_other() {
    let router = emulator();

    // One collection holding one job and one stream, and a second holding neither: the page
    // is a window on the FIRST collection's own children.
    let (status, code, answer) = call(
        &router,
        "CreateCollection",
        json!({ "name": "ingest-listing-owner", "encryptionConfig": { "aWSOwnedKey": true } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup CreateCollection: expected 200, got {status} {code} with {answer}"
    );
    let owner = text(&answer, "createCollectionDetail.id");

    let (status, code, answer) = call(
        &router,
        "CreateCollection",
        json!({ "name": "ingest-listing-empty", "encryptionConfig": { "aWSOwnedKey": true } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup CreateCollection: expected 200, got {status} {code} with {answer}"
    );
    let bystander = text(&answer, "createCollectionDetail.id");

    let (status, code, answer) = call(
        &router,
        "CreateIngestionJob",
        json!({
            "collectionId": &owner,
            "ingestionJobName": "listed-job",
            "indexName": "orders",
            "source": { "s3": { "bucket": "listed-bucket" } },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup CreateIngestionJob: expected 200, got {status} {code} with {answer}"
    );
    let job = text(&answer, "ingestionJobDetail.ingestionJobId");

    let (status, code, answer) = call(
        &router,
        "CreateIngestionStream",
        json!({
            "collectionId": &owner,
            "ingestionStreamName": "listed-stream",
            "indexName": "orders",
            "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/OpenSearchIngestionRole"),
            "source": {
                "s3": {
                    "sqsArn": format!("arn:aws:sqs:us-east-1:{ACCOUNT}:listed-queue"),
                    "buckets": [{ "bucket": "listed-bucket" }],
                },
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup CreateIngestionStream: expected 200, got {status} {code} with {answer}"
    );
    let stream = text(&answer, "ingestionStreamDetail.ingestionStreamId");

    // The stored row is reported for the collection that holds it...
    for (operation, member, id_member, stored) in [
        ("ListIngestionJobs", "ingestionJobSummaries", "ingestionJobId", &job),
        (
            "ListIngestionStreams",
            "ingestionStreamSummaries",
            "ingestionStreamId",
            &stream,
        ),
    ] {
        let case = format!("{operation} of the collection that holds the resource");
        let (rows, _) = page(
            &router,
            &case,
            operation,
            member,
            json!({ "collectionId": &owner }),
        )
        .await;
        let listed: Vec<String> = rows.iter().map(|row| text(row, id_member)).collect();
        assert_eq!(
            listed,
            vec![stored.clone()],
            "case {case}: the page must report the stored resource, got {rows:?}"
        );

        // ... and a page bound narrower than the stored count is a window on that same row.
        let (bounded, _) = page(
            &router,
            &format!("{case} under maxResults=1"),
            operation,
            member,
            json!({ "collectionId": &owner, "maxResults": 1 }),
        )
        .await;
        assert_eq!(
            bounded.len(),
            1,
            "case {case} under maxResults=1: a page holds at most one row, got {bounded:?}"
        );

        // ... while the collection that holds none of them reports an empty page rather than
        // the other collection's rows.
        let (rows, next) = page(
            &router,
            &format!("{operation} of a collection holding no such resource"),
            operation,
            member,
            json!({ "collectionId": &bystander }),
        )
        .await;
        assert!(
            rows.is_empty() && next == Value::Null,
            "case {operation} of a collection holding no such resource: expected an empty \
             page, got {rows:?} with {next}"
        );
    }
}

#[tokio::test]
async fn the_listings_own_input_is_still_refused_when_it_is_invalid() {
    let router = emulator();

    for (operation, _) in LISTINGS {
        for (case, id) in refused_ids() {
            let (status, code, answer) =
                call(&router, operation, json!({ "collectionId": &id })).await;
            assert_eq!(
                (status, code.as_str()),
                (CLIENT_ERROR, "ValidationException"),
                "case {operation} of {case}: expected the request refused as invalid, got \
                 {status} {code} with {answer}"
            );
        }

        // The required member absent, and a page token this listing never issued: both are the
        // request being wrong, which is the only thing these listings refuse.
        let (status, code, answer) = call(&router, operation, json!({})).await;
        assert_eq!(
            (status, code.as_str()),
            (CLIENT_ERROR, "ValidationException"),
            "case {operation} without a collectionId: expected the request refused as invalid, \
             got {status} {code} with {answer}"
        );
        let (status, code, answer) = call(
            &router,
            operation,
            json!({ "collectionId": "a".repeat(20), "nextToken": "not-a-token-this-listing-issued" }),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (CLIENT_ERROR, "ValidationException"),
            "case {operation} with an unpaired nextToken: expected the request refused as \
             invalid, got {status} {code} with {answer}"
        );
    }
}
