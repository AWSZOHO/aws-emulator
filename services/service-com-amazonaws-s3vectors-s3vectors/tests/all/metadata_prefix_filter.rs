// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `$startsWith` metadata filter operator of `QueryVectors`,
//! served over the real `restJson1` wire through the router production uses.
//!
//! The rule every row asserts: `$startsWith` is a string-prefix comparison in the
//! metadata filter language — a clause `{"<metadataKey>": {"$startsWith": "<prefix>"}}`
//! selects exactly the vectors whose metadata value for that key is a string beginning
//! with the operand, and the selection is applied BEFORE the nearest-neighbour ranking,
//! so `topK` cuts the filtered ranking rather than the whole index. A value of any other
//! kind, and a metadata key the vector does not carry, has no prefix and does not match;
//! only an operand that is not a string is a filter defect, which takes the one opaque
//! filter refusal the service words every filter defect with.
//!
//! The rows differ along what the rule generalises over: the length of the prefix (empty,
//! one character, a proper prefix, the whole value, one character past it), whether it
//! matches none, one or several vectors, its case, which metadata key it is asked about,
//! the kind of the stored value, the operator it is combined with (`$and`, `$or`, a
//! second operator in the same clause), and `topK` — swept from 1 past the matching set.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::vector_lifecycle::{
    call, error_code, field_list, keys_of, message_of, ok, with_index,
};

const BUCKET: &str = "prefix-filter-bucket";
const INDEX: &str = "prefix-filter-index";

/// The one opaque sentence the service refuses every metadata-filter defect with.
const INVALID_FILTER: &str = "Invalid filter";

/// The stored vectors, nearest first: a one-dimensional `euclidean` index puts them at
/// increasing distance from the query vector `[0.0]`, so the ranking of any subset is
/// these keys in this order and no two of them tie.
///
/// The metadata spans the kinds a `path`-like key can hold: strings sharing nested
/// prefixes, a number, and a vector that carries another key instead.
fn stored() -> Vec<Value> {
    vec![
        json!({ "key": "near-other", "data": { "float32": [1.0] },
                "metadata": { "path": "reports/2026/q1" } }),
        json!({ "key": "mid-wanted", "data": { "float32": [2.0] },
                "metadata": { "path": "manuals/eu/setup" } }),
        json!({ "key": "far-wanted", "data": { "float32": [3.0] },
                "metadata": { "path": "manuals/eu/repair" } }),
        json!({ "key": "far-sibling", "data": { "float32": [4.0] },
                "metadata": { "path": "manuals/us/setup" } }),
        json!({ "key": "numeric-path", "data": { "float32": [5.0] },
                "metadata": { "path": 2026 } }),
        json!({ "key": "other-key", "data": { "float32": [6.0] },
                "metadata": { "folder": "manuals/eu/archive" } }),
    ]
}

/// A fresh router holding the index with [`stored`] written into it.
async fn fixture() -> MultiServiceRouter {
    let router = with_index(BUCKET, INDEX, 1, "euclidean").await;
    ok(
        &router,
        "PutVectors",
        &json!({
            "vectorBucketName": BUCKET,
            "indexName": INDEX,
            "vectors": stored(),
        }),
    )
    .await;
    router
}

/// The keys `QueryVectors` reports for `filter` and `top_k`, in the order it reports them.
async fn query(
    router: &MultiServiceRouter,
    case: &str,
    filter: &Value,
    top_k: u32,
) -> Vec<String> {
    let (status, body) = call(
        router,
        "QueryVectors",
        &json!({
            "vectorBucketName": BUCKET,
            "indexName": INDEX,
            "topK": top_k,
            "queryVector": { "float32": [0.0] },
            "filter": filter,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a $startsWith query (topK={top_k}, filter {filter}) must succeed, \
         got {status} {body}"
    );
    keys_of(&body)
}

/// Owned expectations from literals.
fn expected(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|key| (*key).to_string()).collect()
}

/// `$startsWith` selects exactly the vectors whose metadata string value for the key
/// begins with the operand, reported nearest-first.
#[tokio::test]
async fn starts_with_selects_the_vectors_whose_metadata_value_carries_the_prefix() {
    let router = fixture().await;

    // (case, filter, the keys it must report, nearest first)
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "a nested prefix two vectors share",
            json!({ "path": { "$startsWith": "manuals/eu/" } }),
            vec!["mid-wanted", "far-wanted"],
        ),
        (
            "a shorter prefix three vectors share",
            json!({ "path": { "$startsWith": "manuals/" } }),
            vec!["mid-wanted", "far-wanted", "far-sibling"],
        ),
        (
            "a one-character prefix only one vector carries",
            json!({ "path": { "$startsWith": "r" } }),
            vec!["near-other"],
        ),
        (
            "the whole stored value as the prefix",
            json!({ "path": { "$startsWith": "manuals/eu/setup" } }),
            vec!["mid-wanted"],
        ),
        (
            "one character past the whole stored value",
            json!({ "path": { "$startsWith": "manuals/eu/setups" } }),
            vec![],
        ),
        (
            "the empty prefix, which every string value begins with",
            json!({ "path": { "$startsWith": "" } }),
            vec!["near-other", "mid-wanted", "far-wanted", "far-sibling"],
        ),
        (
            "a prefix no stored value begins with",
            json!({ "path": { "$startsWith": "invoices/" } }),
            vec![],
        ),
        (
            "a prefix that differs only in case, which does not match",
            json!({ "path": { "$startsWith": "Manuals/" } }),
            vec![],
        ),
        (
            "a prefix the stored value contains but does not begin with",
            json!({ "path": { "$startsWith": "eu/" } }),
            vec![],
        ),
        (
            "another metadata key",
            json!({ "folder": { "$startsWith": "manuals/" } }),
            vec!["other-key"],
        ),
        (
            "a key no vector carries",
            json!({ "missing": { "$startsWith": "manuals/" } }),
            vec![],
        ),
        (
            "$and with another operator on the same key",
            json!({ "$and": [
                { "path": { "$startsWith": "manuals/" } },
                { "path": { "$ne": "manuals/us/setup" } },
            ] }),
            vec!["mid-wanted", "far-wanted"],
        ),
        (
            "$or of two prefixes",
            json!({ "$or": [
                { "path": { "$startsWith": "reports/" } },
                { "path": { "$startsWith": "manuals/us/" } },
            ] }),
            vec!["near-other", "far-sibling"],
        ),
        (
            "a second operator in the same clause object, which is an AND",
            json!({ "path": { "$startsWith": "manuals/", "$ne": "manuals/eu/repair" } }),
            vec!["mid-wanted", "far-sibling"],
        ),
        (
            "an implicit AND with a clause on another key",
            json!({ "path": { "$startsWith": "manuals/" }, "folder": { "$exists": false } }),
            vec!["mid-wanted", "far-wanted", "far-sibling"],
        ),
    ];

    for (case, filter, want) in cases {
        let got = query(&router, case, &filter, 10).await;
        assert_eq!(
            got,
            expected(&want),
            "case {case:?}: filter {filter} must select {want:?}, got {got:?}"
        );
    }
}

/// A metadata value that is not a string has no prefix, so `$startsWith` does not select
/// it — while the operators that do compare it still do, which is what tells a value of
/// the wrong kind apart from a filter the service refuses.
#[tokio::test]
async fn a_non_string_metadata_value_carries_no_prefix() {
    let router = fixture().await;

    for (case, filter, want) in [
        (
            "a numeric value against the digits it renders as",
            json!({ "path": { "$startsWith": "2026" } }),
            vec![],
        ),
        (
            "a numeric value against the empty prefix",
            json!({ "path": { "$startsWith": "" } }),
            vec!["near-other", "mid-wanted", "far-wanted", "far-sibling"],
        ),
        (
            "the same numeric value compared for equality, which does match",
            json!({ "path": { "$eq": 2026 } }),
            vec!["numeric-path"],
        ),
    ] {
        let got = query(&router, case, &filter, 10).await;
        assert_eq!(
            got,
            expected(&want),
            "case {case:?}: filter {filter} must select {want:?}, got {got:?}"
        );
    }
}

/// The filter is applied BEFORE the search: a `topK` smaller than the index cuts the
/// filtered ranking, so the nearest MATCHING vectors come back even though the globally
/// nearest vector does not carry the prefix.
#[tokio::test]
async fn the_prefix_filter_is_applied_before_the_top_k_cut() {
    let router = fixture().await;
    let filter = json!({ "path": { "$startsWith": "manuals/" } });
    // The whole matching ranking, nearest first; the globally nearest vector
    // (`near-other`) is not in it.
    let matching = ["mid-wanted", "far-wanted", "far-sibling"];

    // Swept from one past the matching set: each `topK` reports that prefix of the
    // matching ranking and nothing from outside it.
    let sweep = u32::try_from(matching.len()).unwrap_or(0) + 2;
    for top_k in 1..=sweep {
        let case = format!("topK {top_k} over the {} matching vectors", matching.len());
        let got = query(&router, &case, &filter, top_k).await;
        let taken = usize::try_from(top_k).unwrap_or(0).min(matching.len());
        let want = expected(&matching[..taken]);
        assert_eq!(
            got, want,
            "case {case:?}: the filtered ranking's first {top_k} must be {want:?}, got {got:?}"
        );
    }
}

/// An operand that is not a string is a filter defect, refused with the one opaque filter
/// sentence — and the refusal does not depend on what the index holds, so it is the same
/// against an index with no vectors at all.
#[tokio::test]
async fn a_non_string_operand_takes_the_one_filter_refusal() {
    let populated = fixture().await;
    let empty = with_index("prefix-empty-bucket", "prefix-empty-index", 1, "euclidean").await;

    for (case, operand) in [
        ("a number", json!(2026)),
        ("a boolean", json!(true)),
        ("a list of prefixes", json!(["manuals/", "reports/"])),
        ("an object", json!({ "prefix": "manuals/" })),
        ("null", Value::Null),
    ] {
        for (index_state, router, bucket, index) in [
            ("a populated index", &populated, BUCKET, INDEX),
            (
                "an empty index",
                &empty,
                "prefix-empty-bucket",
                "prefix-empty-index",
            ),
        ] {
            let (status, body) = call(
                router,
                "QueryVectors",
                &json!({
                    "vectorBucketName": bucket,
                    "indexName": index,
                    "topK": 10,
                    "queryVector": { "float32": [0.0] },
                    "filter": { "path": { "$startsWith": operand } },
                }),
            )
            .await;
            assert_eq!(
                (
                    status,
                    error_code(&body),
                    message_of(&body),
                    field_list(&body),
                ),
                (
                    400,
                    "ValidationException".to_string(),
                    INVALID_FILTER.to_string(),
                    vec![("filter".to_string(), INVALID_FILTER.to_string())],
                ),
                "case {case:?} on {index_state}: a non-string $startsWith operand must be \
                 refused as an invalid filter, got {status} {body}"
            );
        }
    }
}
