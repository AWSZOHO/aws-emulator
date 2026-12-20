// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `ListTableOptimizerRuns`, the listing of ONE table optimizer's run
//! history.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rule under test: a run is a run OF an optimizer, and an optimizer is addressed by its
//! table and its `TableOptimizerType` — so the whole address is resolved before any history is
//! reported, exactly as the read of the optimizer itself resolves it. A database or a table
//! the catalog does not hold is a miss (`EntityNotFoundException`), a table whose type cannot
//! be optimized is a refused request (`InvalidInputException`), and a type that table holds no
//! optimizer of is a miss too: there is no run history of an optimizer that does not exist.
//! For an optimizer that does exist the history reported is the one that optimizer recorded,
//! which is EMPTY — nothing here compacts data files, expires snapshots or deletes orphan
//! files, so no run is ever performed — and the same state is what the read of the optimizer
//! reports its `lastRun` from, so the two reads can never disagree. A `NextToken` is honoured
//! only where this store issued it for this very listing.
//!
//! The rows below differ along what the rule generalises over: which optimizer type is in play
//! (every value of the modelled enum), which part of the address resolves to nothing, how the
//! address is spelled, which page size is asked for, and which continuation token is submitted.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages::INVALID_TOKEN_VALUE;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, error_code, error_message, ok, ACCOUNT_ID};

/// Every value of the modelled `TableOptimizerType` enum, which `Type` is one of. Source:
/// `smithy_query shape=TableOptimizerType`.
const OPTIMIZER_TYPES: [&str; 3] = ["compaction", "retention", "orphan_file_deletion"];

/// The role an optimizer configuration passes to the service.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/glue-table-optimizer";

/// Create `database` holding `table`. Only an open-table-format table can carry an optimizer,
/// because an optimizer works on the data files of one; `open_table_format` is false for the
/// table that cannot.
async fn seed(router: &MultiServiceRouter, database: &str, table: &str, open_table_format: bool) {
    ok(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": database } }),
    )
    .await;
    let mut body = json!({
        "DatabaseName": database,
        "TableInput": {
            "Name": table,
            "StorageDescriptor": { "Location": "s3://lake/events/" }
        }
    });
    if open_table_format {
        body["OpenTableFormatInput"] = json!({ "IcebergInput": { "MetadataOperation": "CREATE" } });
    }
    ok(router, "CreateTable", &body).await;
}

/// Register one optimizer of `optimizer_type` on `table`.
async fn given_optimizer(
    router: &MultiServiceRouter,
    database: &str,
    table: &str,
    optimizer_type: &str,
) {
    ok(
        router,
        "CreateTableOptimizer",
        &json!({
            "CatalogId": ACCOUNT_ID,
            "DatabaseName": database,
            "TableName": table,
            "Type": optimizer_type,
            "TableOptimizerConfiguration": { "roleArn": ROLE_ARN, "enabled": true }
        }),
    )
    .await;
}

/// One run listing, answering the HTTP status and body. `page` is the `MaxResults` the request
/// asks for, where it asks for one at all.
async fn list_runs(
    router: &MultiServiceRouter,
    database: &str,
    table: &str,
    optimizer_type: &str,
    page: Option<i64>,
) -> (u16, Value) {
    let mut body = json!({
        "CatalogId": ACCOUNT_ID,
        "DatabaseName": database,
        "TableName": table,
        "Type": optimizer_type
    });
    if let Some(page) = page {
        body["MaxResults"] = json!(page);
    }
    call(router, "ListTableOptimizerRuns", &body).await
}

// ---------------------------------------------------------------------------
// A registered optimizer has run nothing, so its history is empty
// ---------------------------------------------------------------------------

/// The listing of a registered optimizer's runs answers the EMPTY history, attributed to the
/// catalog, database and table the optimizer belongs to, and hands out no continuation token —
/// and the read of that same optimizer reports no `lastRun`, because both answer from the one
/// recorded history.
///
/// The rows differ along the optimizer type (every value of the modelled enum), along the page
/// size asked for (none, the modelled default of 0, one entry, many) and along the case the
/// address is spelled in — the catalog addresses a table without regard to case, and the answer
/// carries the STORED spelling.
#[tokio::test]
async fn the_run_history_of_a_registered_optimizer_is_empty() {
    // (case, the page size asked for, whether the address is spelled in another case)
    let pages: [(&str, Option<i64>, bool); 5] = [
        ("no page size at all", None, false),
        ("the modelled default page size", Some(0), false),
        ("a page of one run", Some(1), false),
        ("a page of many runs", Some(50), false),
        ("the address spelled in another case", None, true),
    ];

    for optimizer_type in OPTIMIZER_TYPES {
        let router = emulator_with_optimizer(optimizer_type).await;
        for (case, page, other_case) in pages {
            let case = format!("{case}, type {optimizer_type}");
            let (database, table) = if other_case {
                ("RUNS_DB".to_string(), "EVENTS".to_string())
            } else {
                ("runs_db".to_string(), "events".to_string())
            };

            let (status, body) = list_runs(&router, &database, &table, optimizer_type, page).await;
            assert_eq!(
                status, 200,
                "case {case}: a registered optimizer's runs must be listable, got {status} with \
                 {body}"
            );
            assert_eq!(
                body["TableOptimizerRuns"].as_array().map(Vec::len),
                Some(0),
                "case {case}: nothing performed a run, so the history must be the empty list, \
                 got {body}"
            );
            assert!(
                body["NextToken"].is_null(),
                "case {case}: an empty history is the last segment of the list, so no \
                 continuation token may be handed out, got {body}"
            );
            assert_eq!(
                body["CatalogId"].as_str(),
                Some(ACCOUNT_ID),
                "case {case}: the history must be attributed to its catalog, got {body}"
            );
            assert_eq!(
                body["DatabaseName"].as_str(),
                Some("runs_db"),
                "case {case}: the history must be attributed to the stored database, got {body}"
            );
            assert_eq!(
                body["TableName"].as_str(),
                Some("events"),
                "case {case}: the history must be attributed to the stored table, got {body}"
            );

            // The optimizer's own read answers from the same recorded history, so it reports a
            // last run exactly while the listing reports one.
            let read = ok(
                &router,
                "GetTableOptimizer",
                &json!({
                    "CatalogId": ACCOUNT_ID,
                    "DatabaseName": database,
                    "TableName": table,
                    "Type": optimizer_type
                }),
            )
            .await;
            assert!(
                read["TableOptimizer"]["lastRun"].is_null(),
                "case {case}: the listing reports no run, so the optimizer must report no \
                 lastRun either, got {read}"
            );
        }
    }
}

/// An emulator holding `runs_db.events` as an open-table-format table with one optimizer of
/// `optimizer_type` registered on it.
async fn emulator_with_optimizer(optimizer_type: &str) -> MultiServiceRouter {
    let router = crate::wire::emulator();
    seed(&router, "runs_db", "events", true).await;
    given_optimizer(&router, "runs_db", "events", optimizer_type).await;
    router
}

// ---------------------------------------------------------------------------
// The whole address is resolved first
// ---------------------------------------------------------------------------

/// A listing whose address does not resolve to an optimizer reports that, rather than an empty
/// history: a database or a table the catalog does not hold, and a type the table holds no
/// optimizer of (including after the optimizer was deleted), are
/// `EntityNotFoundException`.
///
/// The rows differ along which part of the address resolves to nothing and along the optimizer
/// type asked for — every value of the modelled enum.
#[tokio::test]
async fn a_run_listing_whose_optimizer_does_not_exist_is_a_miss() {
    for optimizer_type in OPTIMIZER_TYPES {
        let router = emulator_with_optimizer(optimizer_type).await;
        // Another type of the SAME table holds no optimizer, so its history is a miss too.
        let other_types: Vec<&str> = OPTIMIZER_TYPES
            .iter()
            .copied()
            .filter(|other| *other != optimizer_type)
            .collect();

        // (case, the database, the table, the type)
        let mut misses: Vec<(String, &str, &str, &str)> = vec![
            (
                format!("a database the catalog does not hold, type {optimizer_type}"),
                "no_such_db",
                "events",
                optimizer_type,
            ),
            (
                format!("a table the database does not hold, type {optimizer_type}"),
                "runs_db",
                "no_such_table",
                optimizer_type,
            ),
        ];
        for other in &other_types {
            misses.push((
                format!("type {other}, which the table holds no optimizer of"),
                "runs_db",
                "events",
                other,
            ));
        }

        for (case, database, table, asked_for) in &misses {
            let (status, body) = list_runs(&router, database, table, asked_for, None).await;
            assert_eq!(
                status, 400,
                "case {case}: an optimizer that does not exist has no run history, got {status} \
                 with {body}"
            );
            assert!(
                error_code(&body).ends_with("EntityNotFoundException"),
                "case {case}: expected EntityNotFoundException, got {} in {body}",
                error_code(&body)
            );
        }

        // A type the table HOLDS no optimizer of is named in the refusal, together with the
        // table it was asked about.
        if let Some(other) = other_types.first() {
            let (_status, body) = list_runs(&router, "runs_db", "events", other, None).await;
            let message = error_message(&body);
            assert!(
                message.contains(*other) && message.contains("events"),
                "case type {other}: the refusal must name the type and the table it was asked \
                 about, got {message:?}"
            );
        }

        // The delete returns the type to being a miss, so the history goes with the optimizer.
        ok(
            &router,
            "DeleteTableOptimizer",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": "runs_db",
                "TableName": "events",
                "Type": optimizer_type
            }),
        )
        .await;
        let (status, body) = list_runs(&router, "runs_db", "events", optimizer_type, None).await;
        assert_eq!(
            status, 400,
            "case type {optimizer_type}: the deleted optimizer has no run history, got {status} \
             with {body}"
        );
        assert!(
            error_code(&body).ends_with("EntityNotFoundException"),
            "case type {optimizer_type}: expected EntityNotFoundException after the delete, got {}",
            error_code(&body)
        );
    }
}

/// A table whose type cannot be optimized is a refused REQUEST, not a miss: no optimizer of any
/// type — and so no run of one — could ever belong to it.
///
/// The rows differ along the optimizer type asked for, every value of the modelled enum.
#[tokio::test]
async fn a_run_listing_on_a_table_that_cannot_be_optimized_is_invalid() {
    let router = crate::wire::emulator();
    seed(&router, "runs_db", "plain_events", false).await;

    for optimizer_type in OPTIMIZER_TYPES {
        let (status, body) = list_runs(&router, "runs_db", "plain_events", optimizer_type, None)
            .await;
        assert_eq!(
            status, 400,
            "case type {optimizer_type}: a table that cannot be optimized is refused, got \
             {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case type {optimizer_type}: expected InvalidInputException, got {} in {body}",
            error_code(&body)
        );
    }
}

// ---------------------------------------------------------------------------
// Continuation
// ---------------------------------------------------------------------------

/// A `NextToken` this store did not issue for THIS listing names no position at all, so it is
/// refused with the listing's own `InvalidInputException` rather than resolved against some
/// other enumeration's position or silently restarting the walk.
///
/// The rows differ along what the submitted token is: values a caller could assemble (a plain
/// name, the empty value, a value of a token's own shape) and a token this store really did
/// issue — for ANOTHER listing.
#[tokio::test]
async fn a_continuation_token_this_listing_did_not_issue_is_refused() {
    let router = emulator_with_optimizer("compaction").await;
    // A second table, so the catalog's own table listing has a page to continue from — the
    // token it hands out is a real token of this store, issued for another listing.
    ok(
        &router,
        "CreateTable",
        &json!({
            "DatabaseName": "runs_db",
            "TableInput": { "Name": "orders" }
        }),
    )
    .await;
    let page = ok(
        &router,
        "GetTables",
        &json!({ "DatabaseName": "runs_db", "MaxResults": 1 }),
    )
    .await;
    let issued_elsewhere = page["NextToken"]
        .as_str()
        .expect("the catalog's table listing must hand out a continuation token")
        .to_string();

    let forged: [(&str, String); 5] = [
        ("a plain name", "events".to_string()),
        ("the empty value", String::new()),
        ("not a handle at all", "!!!!".to_string()),
        (
            "the shape of a handle, all zero",
            "0".repeat(issued_elsewhere.chars().count()),
        ),
        (
            "a token this store issued for another listing",
            issued_elsewhere,
        ),
    ];

    for (case, token) in &forged {
        let (status, body) = call(
            &router,
            "ListTableOptimizerRuns",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": "runs_db",
                "TableName": "events",
                "Type": "compaction",
                "NextToken": token
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: a token this listing did not issue names no position, got {status} \
             with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            INVALID_TOKEN_VALUE,
            "case {case}: the refusal must not reflect the submitted token, got {body}"
        );
    }
}
