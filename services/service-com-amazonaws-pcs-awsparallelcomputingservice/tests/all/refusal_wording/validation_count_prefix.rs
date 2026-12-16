// SPDX-License-Identifier: CC0-1.0

//! The COUNT PREFIX a PCS constraint refusal is stated with, end to end over the awsJson1_0
//! wire (`POST /` with `X-Amz-Target: AWSParallelComputingService.<Operation>`) through the
//! same router the emulator serves from, on the harness [`crate::cluster_lifecycle`] builds.
//!
//! RULE under test: a refusal of values outside the bounds the MODEL declares states how many
//! member constraints the request broke and then the count word INFLECTED for that count —
//! `1 validation error detected: ` over one clause, `2 validation errors detected: ` over two
//! — so the count and the word both follow the request rather than being fixed text. The
//! count is the number of clauses the refusal reports, which is the number of `fieldList`
//! entries it carries, so the sentence and the modelled members cannot disagree about it.
//!
//! The other side of the rule: the refusal of a resource NAME outside the pattern
//! `ClusterName`, `QueueName` and `ComputeNodeGroupName` carry is a refusal this service
//! words itself and is recorded with the parenthesised plural written whatever the count is
//! (`crate::refusal_wording`'s table). The two prefixes are therefore NOT one rendering: the
//! last test here holds both at once on one emulator, so collapsing either class onto the
//! other's prefix fails it.
//!
//! The rows span what the rule generalises over: how many member constraints one request
//! broke (one, two and three), which constraint CLASS each broke (a `@length` floor and
//! ceiling on a map, a `@length` floor on a string and on a list, a `@range` floor and
//! ceiling on an integer), and the operation and member the request carried them in. The
//! bounds are read off the model
//! (`smithy_query(query="shape",shape="RequestTagMap,SBClientToken,MaxResults,SubnetIdList")`:
//! `RequestTagMap` is `@length(min: 1, max: 200)`, `SBClientToken` `@length(min: 8, max: 100)`,
//! `MaxResults` `@range(min: 1, max: 100)` and a cluster's `subnetIds` `@length(min: 1)`).
//!
//! A refused request also writes nothing: every row below is a refusal, and the listing at
//! the end of the first test reports no cluster at all.
//!
//! Each test builds its own engine, so the state one test writes is invisible to the others,
//! and nothing here waits on a clock: every row is refused before any record is written.

use serde_json::{json, Value};
use service_com_amazonaws_pcs_awsparallelcomputingservice::service::wire::CLIENT_ERROR_STATUS;

use crate::cluster_lifecycle::{call, create_cluster, emulator};

/// The modelled error every row of this suite is refused with.
const VALIDATION_ERROR: &str = "ValidationException";

/// The count prefix the refusal of a resource NAME carries: the parenthesised plural, which
/// this service's own name check records whatever the count is.
const FIXED_PLURAL_PREFIX: &str = "1 validation error(s) detected: ";

/// The clause a member whose value broke a bound is refused with, which states the member
/// path and the requirement and no value.
fn clause(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// The count prefix a refusal over `clauses` clauses is stated with: the count, then the
/// count word inflected for it.
fn counted_prefix(clauses: usize) -> String {
    let word = if clauses == 1 { "error" } else { "errors" };
    format!("{clauses} validation {word} detected: ")
}

/// A tag map holding `entries` tags, each key distinct.
fn tags(entries: usize) -> Value {
    let mut map = serde_json::Map::new();
    for index in 0..entries {
        map.insert(format!("key-{index}"), json!("v"));
    }
    Value::Object(map)
}

/// A `clientToken` of `characters` characters, which is what its `@length` counts.
fn token_of(characters: usize) -> String {
    "t".repeat(characters)
}

/// The `(member path, clause)` pairs a refusal reports, read out of its `fieldList`.
fn reported_fields(refused: &Value) -> Vec<(String, String)> {
    refused["fieldList"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    (
                        entry["name"].as_str().unwrap_or_default().to_string(),
                        entry["message"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The clause for a tag map shorter than the fewest entries its member admits.
fn tag_floor_clause() -> String {
    clause("tags", "Member must have length greater than or equal to 1")
}

/// The clause for a client token shorter than the fewest characters its member admits.
fn token_floor_clause() -> String {
    clause(
        "clientToken",
        "Member must have length greater than or equal to 8",
    )
}

#[tokio::test]
async fn the_count_prefix_counts_the_clauses_and_inflects_the_count_word() {
    // (case, operation, request, the clauses the refusal has to report)
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "one broken bound: a tag map under the floor its length declares",
            "CreateCluster",
            {
                let mut body = create_cluster("count-prefix-cluster", "SMALL");
                body["tags"] = tags(0);
                body
            },
            vec![tag_floor_clause()],
        ),
        (
            "one broken bound: a tag map over the ceiling its length declares",
            "CreateCluster",
            {
                let mut body = create_cluster("count-prefix-cluster", "SMALL");
                body["tags"] = tags(201);
                body
            },
            vec![clause(
                "tags",
                "Member must have length less than or equal to 200",
            )],
        ),
        (
            "one broken bound: a page size under the floor its range declares",
            "ListComputeNodeGroups",
            json!({"clusterIdentifier": "count-prefix-cluster", "maxResults": 0}),
            vec![clause(
                "maxResults",
                "Member must have value greater than or equal to 1",
            )],
        ),
        (
            "one broken bound: a page size over the ceiling its range declares",
            "ListComputeNodeGroups",
            json!({"clusterIdentifier": "count-prefix-cluster", "maxResults": 101}),
            vec![clause(
                "maxResults",
                "Member must have value less than or equal to 100",
            )],
        ),
        (
            "two broken bounds in one request",
            "CreateCluster",
            {
                let mut body = create_cluster("count-prefix-cluster", "SMALL");
                body["tags"] = tags(0);
                body["clientToken"] = json!(token_of(7));
                body
            },
            vec![tag_floor_clause(), token_floor_clause()],
        ),
        (
            "three broken bounds in one request",
            "CreateCluster",
            {
                let mut body = create_cluster("count-prefix-cluster", "SMALL");
                body["tags"] = tags(0);
                body["clientToken"] = json!(token_of(7));
                body["networking"] = json!({"subnetIds": []});
                body
            },
            vec![
                tag_floor_clause(),
                token_floor_clause(),
                clause(
                    "networking.subnetIds",
                    "Member must have length greater than or equal to 1",
                ),
            ],
        ),
    ];

    let router = emulator();
    for (case, operation, request, clauses) in rows {
        let (status, refused) = call(&router, operation, &request).await;
        assert_eq!(
            (status, refused["__type"].as_str()),
            (CLIENT_ERROR_STATUS, Some(VALIDATION_ERROR)),
            "case {case:?}: expected the modelled validation refusal, got {status} with {refused}"
        );

        let message = refused["message"].as_str().unwrap_or_default().to_string();
        let expected_prefix = counted_prefix(clauses.len());
        assert!(
            message.starts_with(&expected_prefix),
            "case {case:?}: expected the sentence to open with {expected_prefix:?}, got \
             {message:?}"
        );
        for stated in &clauses {
            assert!(
                message.contains(stated.as_str()),
                "case {case:?}: expected the clause {stated:?} in {message:?}"
            );
        }

        // The count the sentence states is the number of clauses the refusal reports, not a
        // number of its own: the same clauses travel in `fieldList`, each beside the member
        // path it is about.
        let fields = reported_fields(&refused);
        assert_eq!(
            fields.len(),
            clauses.len(),
            "case {case:?}: expected {} fieldList entries, one per clause, got {fields:?}",
            clauses.len()
        );
        let mut stated_clauses: Vec<String> =
            fields.iter().map(|(_, message)| message.clone()).collect();
        stated_clauses.sort();
        let mut wanted = clauses.clone();
        wanted.sort();
        assert_eq!(
            stated_clauses, wanted,
            "case {case:?}: expected one fieldList entry per clause, got {fields:?}"
        );
        for (name, stated) in &fields {
            assert!(
                stated.contains(&format!("at '{name}'")),
                "case {case:?}: expected the entry for {name:?} to carry its own clause, got \
                 {fields:?}"
            );
        }
    }

    // Every row above was refused, so nothing was created along the way.
    let (status, listed) = call(&router, "ListClusters", &json!({})).await;
    assert_eq!(
        status, 200,
        "expected ListClusters to answer 200, got {status} {listed}"
    );
    assert_eq!(
        listed["clusters"].as_array().map(Vec::len),
        Some(0),
        "expected a refused create to have persisted no cluster, got {listed}"
    );
}

#[tokio::test]
async fn the_two_refusal_classes_keep_their_own_count_prefixes() {
    // One emulator answers both classes, so neither prefix can be the other's: a refusal of a
    // resource NAME keeps the parenthesised plural this service records for it, and a refusal
    // of a value outside a bound the model declares keeps the inflected count word with no
    // `(s)` in it anywhere.
    let router = emulator();

    let (status, refused) = call(
        &router,
        "CreateCluster",
        &create_cluster("pcs_reserved-name", "SMALL"),
    )
    .await;
    assert_eq!(
        (status, refused["__type"].as_str()),
        (CLIENT_ERROR_STATUS, Some(VALIDATION_ERROR)),
        "case \"a resource name outside the published pattern\": expected the modelled \
         validation refusal, got {status} with {refused}"
    );
    let named = refused["message"].as_str().unwrap_or_default().to_string();
    assert!(
        named.starts_with(FIXED_PLURAL_PREFIX),
        "case \"a resource name outside the published pattern\": expected the sentence to open \
         with {FIXED_PLURAL_PREFIX:?}, got {named:?}"
    );

    let mut request = create_cluster("count-prefix-cluster", "SMALL");
    request["tags"] = tags(0);
    let (status, refused) = call(&router, "CreateCluster", &request).await;
    assert_eq!(
        (status, refused["__type"].as_str()),
        (CLIENT_ERROR_STATUS, Some(VALIDATION_ERROR)),
        "case \"a value outside a bound the model declares\": expected the modelled validation \
         refusal, got {status} with {refused}"
    );
    let bounded = refused["message"].as_str().unwrap_or_default().to_string();
    let expected = format!("{}{}", counted_prefix(1), tag_floor_clause());
    assert_eq!(
        bounded, expected,
        "case \"a value outside a bound the model declares\": expected {expected:?}, got \
         {bounded:?}"
    );
    assert!(
        !bounded.contains("error(s)"),
        "case \"a value outside a bound the model declares\": expected the inflected count \
         word, got {bounded:?}"
    );
}
