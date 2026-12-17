// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the RESOLUTION of a crawler's Amazon DynamoDB targets.
//!
//! The rule under test: **a crawler-definition write resolves every `DynamoDBTarget$Path` it
//! would leave behind in the store that owns the table — `Path` is "the name of the DynamoDB
//! table to crawl" — so a path that store resolves to no table in the Region the request is
//! served in refuses the write with the operation's modelled `InvalidInputException` and leaves
//! the definition as it was**. Glue states its OWN sentence for that refusal, naming the target
//! kind and the path the request supplied, so a client reads the same wording whatever the store
//! answered the read with.
//!
//! Nothing is remembered about an earlier answer: the resolution is made AT CALL TIME, so the
//! identical request repeated once the table has been created is admitted.
//!
//! Glue and Amazon DynamoDB are mounted on ONE engine the way `core/router/src/lib.rs` mounts
//! them, and every table is created through the OWNING service's own API — so what a write is
//! judged against is what that store persisted and never anything this suite handed Glue.
//!
//! The rows differ along what the rule generalises over: whether the store holds the table, how
//! many targets the write names and which of them is the unresolved one, whether a target names
//! a table at all, whether the table is held in the Region the request is served in or in another
//! one, and which write carries the targets (`CreateCrawler`, `UpdateCrawler`).
//!
//! Nothing here sleeps for a span: the only wait is the shared table helper's, which looks again
//! at the status the store reports until it serves the table.

use aws_sdk_dynamodb::types::{KeyType, ScalarAttributeType};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::crawler_runs::{
    dynamodb_in, emulator_with_dynamodb, given_database, given_dynamodb_table, DATABASE, ROLE,
};
use crate::wire::{call, call_in_region, error_code, error_message, ACCOUNT_ID, REGION};

/// The key schema every table this suite creates carries: one string partition key, which is the
/// smallest table `CreateTable` serves.
const KEYS: [(&str, KeyType, ScalarAttributeType); 1] =
    [("id", KeyType::Hash, ScalarAttributeType::S)];

/// The error the crawler writes refuse an input they cannot serve with: "The input provided was
/// not valid."
const INVALID_INPUT: &str = "InvalidInputException";

/// The error a read answers for a crawler this account holds none of.
const ENTITY_NOT_FOUND: &str = "EntityNotFoundException";

/// Another Region, so a row can hold a table where the request is NOT served and the write still
/// resolves nothing: a table is a resource of one Region.
const OTHER_REGION: &str = "eu-west-1";

/// The whole message such a refusal carries: Glue's own sentence about a target it could not
/// resolve — the target KIND, the path the request supplied, and that no such target is there.
///
/// Written out here rather than taken from the crate, so a wrong constant in the implementation
/// cannot make this suite pass. The one variable part is that path, which is why a row whose
/// path differs only in case is refused naming the path IT sent.
fn unresolved_target(path: &str) -> String {
    format!("DynamoDB target {path} does not exist.")
}

/// The `CreateCrawler` body for a crawler whose targets are `dynamodb_targets`.
fn create_request(name: &str, dynamodb_targets: Value) -> Value {
    json!({
        "Name": name,
        "Role": ROLE,
        "DatabaseName": DATABASE,
        "Targets": { "DynamoDBTargets": dynamodb_targets },
    })
}

/// One row of the create table: what the case is, the tables the store holds in the Region the
/// request is served in, the `DynamoDBTargets` the write names, and the table the write must
/// fail to resolve — `None` for a write the rule admits.
struct CreateRow {
    case: &'static str,
    held: &'static [&'static str],
    targets: fn() -> Value,
    unresolved: Option<&'static str>,
}

/// The rows of the create.
fn create_rows() -> Vec<CreateRow> {
    vec![
        CreateRow {
            case: "the one target names a table the store holds",
            held: &["ddbr_held"],
            targets: || json!([{ "Path": "ddbr_held" }]),
            unresolved: None,
        },
        CreateRow {
            case: "the one target names a table the store holds nothing under",
            held: &[],
            targets: || json!([{ "Path": "ddbr_absent" }]),
            unresolved: Some("ddbr_absent"),
        },
        CreateRow {
            case: "the SECOND of two targets is the unresolved one",
            held: &["ddbr_first"],
            targets: || json!([{ "Path": "ddbr_first" }, { "Path": "ddbr_second" }]),
            unresolved: Some("ddbr_second"),
        },
        CreateRow {
            case: "both targets name tables the store holds",
            held: &["ddbr_one", "ddbr_two"],
            targets: || json!([{ "Path": "ddbr_one" }, { "Path": "ddbr_two" }]),
            unresolved: None,
        },
        CreateRow {
            case: "the same held table named by two targets is resolved once",
            held: &["ddbr_twice"],
            targets: || json!([{ "Path": "ddbr_twice" }, { "Path": "ddbr_twice", "scanAll": false }]),
            unresolved: None,
        },
        CreateRow {
            case: "a target naming no table at all resolves nothing",
            held: &[],
            targets: || json!([{ "Path": "" }]),
            unresolved: None,
        },
        CreateRow {
            case: "a target whose name differs from the held table only in case",
            held: &["ddbr_case"],
            targets: || json!([{ "Path": "DDBR_CASE" }]),
            unresolved: Some("DDBR_CASE"),
        },
    ]
}

/// A create whose DynamoDB target the store resolves to no table is refused with that store's
/// own answer and stores no crawler; one whose every target resolves is created, and a read
/// reports the targets it was written with.
#[tokio::test]
async fn a_create_resolves_every_dynamodb_target_it_would_store() {
    for row in create_rows() {
        let case = row.case;
        let (router, _engine) = emulator_with_dynamodb();
        let client = dynamodb_in(&router, REGION);
        for table in row.held {
            given_dynamodb_table(&client, table, &KEYS).await;
        }
        given_database(&router, DATABASE).await;

        let request = create_request("ddbr-crawler", (row.targets)());
        let (status, body) = call(&router, "CreateCrawler", &request).await;

        let Some(unresolved) = row.unresolved else {
            assert_eq!(
                status, 200,
                "case {case:?}: every target resolves, so the create must answer 200, got \
                 {status} with {body}"
            );
            let read = read_crawler(&router, "ddbr-crawler").await;
            assert_eq!(
                target_paths(&read),
                requested_paths(&(row.targets)()),
                "case {case:?}: the stored crawler must carry the targets it was written with, \
                 got {read}"
            );
            continue;
        };

        assert_eq!(
            status, 400,
            "case {case:?}: an unresolved target refuses the create, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with(INVALID_INPUT),
            "case {case:?}: expected {INVALID_INPUT}, got {}",
            error_code(&body)
        );
        let message = error_message(&body);
        assert_eq!(
            message,
            unresolved_target(unresolved),
            "case {case:?}: expected the write's own sentence about the target it could not \
             resolve, got {message:?}"
        );

        let read = call(&router, "GetCrawler", &json!({ "Name": "ddbr-crawler" })).await;
        assert!(
            error_code(&read.1).ends_with(ENTITY_NOT_FOUND),
            "case {case:?}: a refused create stores no crawler, got {} with {}",
            read.0,
            read.1
        );
    }
}

/// A table is a resource of ONE Region: a write served where the store holds no such table
/// resolves nothing, however many other Regions hold one under that name — and the same request
/// served where the table IS held is admitted.
#[tokio::test]
async fn a_dynamodb_target_is_resolved_in_the_region_the_write_is_served_in() {
    let (router, _engine) = emulator_with_dynamodb();
    let table = "ddbr_regional";
    given_dynamodb_table(&dynamodb_in(&router, OTHER_REGION), table, &KEYS).await;

    // The database the crawler writes into is created in each Region the create is served in,
    // because a Data Catalog database is a resource of one Region too.
    for region in [REGION, OTHER_REGION] {
        let (status, body) = call_in_region(
            &router,
            region,
            "CreateDatabase",
            &json!({ "DatabaseInput": { "Name": DATABASE } }),
        )
        .await;
        assert!(
            status == 200 || error_code(&body).ends_with("AlreadyExistsException"),
            "setup: CreateDatabase must be served in {region}, got {status} with {body}"
        );
    }

    let request = create_request("ddbr-regional-crawler", json!([{ "Path": table }]));
    let case = "the Region the request is served in holds no such table";
    let (status, body) = call_in_region(&router, REGION, "CreateCrawler", &request).await;
    assert_eq!(
        status, 400,
        "case {case:?}: the create must be refused where the table is not, got {status} with \
         {body}"
    );
    assert_eq!(
        error_message(&body),
        unresolved_target(table),
        "case {case:?}: expected the write's own sentence about the target, got {body}"
    );

    let case = "the Region the request is served in holds the table";
    let (status, body) = call_in_region(&router, OTHER_REGION, "CreateCrawler", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the identical request must be served where the table is, got {status} \
         with {body}"
    );
}

/// The resolution is made AT CALL TIME: the identical request a missing table refused is
/// admitted once that table has been created, with nothing remembered about the earlier answer.
#[tokio::test]
async fn the_same_create_is_admitted_once_the_table_has_been_created() {
    let (router, _engine) = emulator_with_dynamodb();
    let table = "ddbr_arrives_later";
    given_database(&router, DATABASE).await;
    let request = create_request("ddbr-later-crawler", json!([{ "Path": table }]));

    let case = "before the table is created";
    let (status, body) = call(&router, "CreateCrawler", &request).await;
    assert_eq!(
        status, 400,
        "case {case:?}: the create must be refused, got {status} with {body}"
    );
    assert_eq!(
        error_message(&body),
        unresolved_target(table),
        "case {case:?}: expected the write's own sentence about the target, got {body}"
    );

    given_dynamodb_table(&dynamodb_in(&router, REGION), table, &KEYS).await;

    let case = "once the table is there";
    let (status, body) = call(&router, "CreateCrawler", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the identical request must now be served, got {status} with {body}"
    );
    let read = read_crawler(&router, "ddbr-later-crawler").await;
    assert_eq!(
        read.pointer("/Crawler/Targets/DynamoDBTargets/0/Path")
            .and_then(Value::as_str),
        Some(table),
        "case {case:?}: the stored crawler must carry the target it was written with, got {read}"
    );
}

/// The write that REPLACES a crawler's targets resolves them the same way: an unresolved target
/// refuses the update and leaves the stored targets where they were, while one that resolves is
/// applied and reported by the next read.
#[tokio::test]
async fn an_update_resolves_the_dynamodb_targets_it_would_leave_behind() {
    let (router, _engine) = emulator_with_dynamodb();
    let client = dynamodb_in(&router, REGION);
    let stored = "ddbr_update_first";
    let replacement = "ddbr_update_second";
    for table in [stored, replacement] {
        given_dynamodb_table(&client, table, &KEYS).await;
    }
    given_database(&router, DATABASE).await;
    let (status, body) = call(
        &router,
        "CreateCrawler",
        &create_request("ddbr-update-crawler", json!([{ "Path": stored }])),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the crawler must be created, got {status} with {body}"
    );

    let case = "the update names a table the store holds nothing under";
    let (status, body) = call(
        &router,
        "UpdateCrawler",
        &json!({
            "Name": "ddbr-update-crawler",
            "Targets": { "DynamoDBTargets": [{ "Path": "ddbr_update_absent" }] },
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: an unresolved target refuses the update, got {status} with {body}"
    );
    assert!(
        error_code(&body).ends_with(INVALID_INPUT),
        "case {case:?}: expected {INVALID_INPUT}, got {}",
        error_code(&body)
    );
    assert_eq!(
        error_message(&body),
        unresolved_target("ddbr_update_absent"),
        "case {case:?}: expected the write's own sentence about the target, got {body}"
    );
    let read = read_crawler(&router, "ddbr-update-crawler").await;
    assert_eq!(
        read.pointer("/Crawler/Targets/DynamoDBTargets/0/Path")
            .and_then(Value::as_str),
        Some(stored),
        "case {case:?}: a refused update leaves the stored targets where they were, got {read}"
    );

    let case = "the update names a table the store holds";
    let (status, body) = call(
        &router,
        "UpdateCrawler",
        &json!({
            "Name": "ddbr-update-crawler",
            "Targets": { "DynamoDBTargets": [{ "Path": replacement }] },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a resolved target is applied, got {status} with {body}"
    );
    let read = read_crawler(&router, "ddbr-update-crawler").await;
    assert_eq!(
        read.pointer("/Crawler/Targets/DynamoDBTargets/0/Path")
            .and_then(Value::as_str),
        Some(replacement),
        "case {case:?}: the applied update must be what the next read reports, got {read}"
    );
}

/// Read one crawler back, which must be served.
async fn read_crawler(router: &MultiServiceRouter, name: &str) -> Value {
    let (status, body) = call(router, "GetCrawler", &json!({ "Name": name })).await;
    assert_eq!(
        status, 200,
        "GetCrawler must report the crawler {name} in account {ACCOUNT_ID}, got {status} with \
         {body}"
    );
    body
}

/// The `Path` of every DynamoDB target a READ of a crawler reports, in order.
fn target_paths(read: &Value) -> Vec<String> {
    read.pointer("/Crawler/Targets/DynamoDBTargets")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the read must report the crawler's DynamoDB targets, got {read}"))
        .iter()
        .map(|target| {
            target
                .get("Path")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The same, off the `DynamoDBTargets` a request asked for.
fn requested_paths(targets: &Value) -> Vec<String> {
    targets
        .as_array()
        .unwrap_or_else(|| panic!("a row's targets are a list, got {targets}"))
        .iter()
        .map(|target| {
            target
                .get("Path")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}
