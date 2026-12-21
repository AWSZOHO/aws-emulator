// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `BatchGetTableOptimizer`, the BATCH read of the Glue table-optimizer
//! slice.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rule under test: the batch answers ONE result per REQUESTED entry, each entry resolved
//! on its own against the same state the single-optimizer read resolves — an entry that
//! resolves to a stored optimizer is reported under `TableOptimizers` with the catalog,
//! database and table it belongs to, and one that does not is reported under `Failures`, with
//! the address the entry was sent with and the code and the wording the single read of that
//! same address is refused with. So a per-entry refusal never fails the call, and the batch
//! and the single read never disagree about one address.
//!
//! The rows below differ along what the rule generalises over: which optimizer type an entry
//! names (every value of the modelled enum), which part of the address resolves to nothing,
//! whether the entry names a catalog at all, the case the table is spelled in, and whether the
//! same optimizer is asked for twice.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::ops::batch_get_table_optimizer::MAX_BATCH_ENTRIES;
use service_com_amazonaws_glue_awsglue::state::messages::{
    CATALOG_NOT_FOUND, TABLE_ENTITY_NOT_FOUND,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    assert_echoed, call, emulator, error_code, ok, ACCOUNT_ID, CALLER_PRINCIPAL, ERROR_DETAIL_TAG,
    REGION,
};

/// Every value of the modelled `TableOptimizerType` enum, which an entry's `type` is one of.
/// Source: `smithy_query shape=TableOptimizerType`.
const OPTIMIZER_TYPES: [&str; 3] = ["compaction", "retention", "orphan_file_deletion"];

/// The role an optimizer configuration passes to the service.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/glue-table-optimizer";

/// The database every table in this suite lives in.
const DATABASE: &str = "batch_optimizer_db";

/// The open-table-format table the optimizers of this suite are registered on: only such a
/// table can carry an optimizer, because an optimizer works on the data files of one.
const ICEBERG_TABLE: &str = "events";

/// A table of the SAME database whose type cannot be optimized, so no optimizer of any type
/// could belong to it.
const HIVE_TABLE: &str = "hive_events";

/// An account other than the one this emulator serves, whose Data Catalog is reachable only
/// through that catalog's own resource-based policy — so an entry naming it is refused.
const OTHER_ACCOUNT_ID: &str = "999999999999";

/// The sentence an entry naming another account's Data Catalog is refused with: the calling
/// principal, the IAM action the read performs and the ARN of the catalog the entry addressed.
///
/// Stated here rather than read back off the service, so a change to the wording is caught.
fn not_authorized_sentence() -> String {
    format!(
        "User: {CALLER_PRINCIPAL} is not authorized to perform: glue:BatchGetTableOptimizer on \
         resource: arn:aws:glue:{REGION}:{OTHER_ACCOUNT_ID}:catalog because no resource-based \
         policy allows the glue:BatchGetTableOptimizer action"
    )
}

/// Create the database and the two tables every test here reads through.
async fn seed(router: &MultiServiceRouter) {
    ok(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    ok(
        router,
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": {
                "Name": ICEBERG_TABLE,
                "StorageDescriptor": { "Location": "s3://lake/events/" }
            },
            "OpenTableFormatInput": { "IcebergInput": { "MetadataOperation": "CREATE" } }
        }),
    )
    .await;
    ok(
        router,
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": {
                "Name": HIVE_TABLE,
                "StorageDescriptor": { "Location": "s3://lake/hive_events/" }
            }
        }),
    )
    .await;
}

/// The configuration an optimizer of `optimizer_type` is registered with here: the role and
/// the enabled flag, plus the block that kind of optimization is configured through.
fn configuration_for(optimizer_type: &str) -> Value {
    match optimizer_type {
        "compaction" => json!({
            "roleArn": ROLE_ARN,
            "enabled": true,
            "compactionConfiguration": {
                "icebergConfiguration": { "strategy": "sort", "minInputFiles": 5 }
            }
        }),
        "retention" => json!({
            "roleArn": ROLE_ARN,
            "enabled": true,
            "retentionConfiguration": {
                "icebergConfiguration": {
                    "snapshotRetentionPeriodInDays": 7,
                    "cleanExpiredFiles": true,
                    "runRateInHours": 12
                }
            }
        }),
        _ => json!({
            "roleArn": ROLE_ARN,
            "enabled": false,
            "orphanFileDeletionConfiguration": {
                "icebergConfiguration": {
                    "orphanFileRetentionPeriodInDays": 2,
                    "location": "s3://lake/events/data/"
                }
            }
        }),
    }
}

/// Register the optimizer of `optimizer_type` on the open-table-format table.
async fn create_optimizer(router: &MultiServiceRouter, optimizer_type: &str) {
    ok(
        router,
        "CreateTableOptimizer",
        &json!({
            "CatalogId": ACCOUNT_ID,
            "DatabaseName": DATABASE,
            "TableName": ICEBERG_TABLE,
            "Type": optimizer_type,
            "TableOptimizerConfiguration": configuration_for(optimizer_type)
        }),
    )
    .await;
}

/// One batch read of `entries`, answering the HTTP status and body.
async fn batch_get(router: &MultiServiceRouter, entries: Vec<Value>) -> (u16, Value) {
    call(
        router,
        "BatchGetTableOptimizer",
        &json!({ "Entries": entries }),
    )
    .await
}

/// The SENTENCE a refusal states, without the diagnostic clause this service appends to one
/// (` (Service: ...; Status Code: ...; Error Code: ...; Request ID: ...; Proxy: null)`).
///
/// The clause carries a request id minted per call, so what two refusals can be compared on is
/// the sentence in front of it — which is exactly the part that states WHY the call was
/// refused.
fn sentence(message: &str) -> &str {
    message
        .split_once(" (Service:")
        .map_or(message, |(sentence, _)| sentence)
}

/// The `Message` of a failure document, or of a per-entry `ErrorDetail`'s `ErrorMessage`.
fn failure_sentence(entry: &Value) -> String {
    sentence(
        entry["error"]["ErrorMessage"]
            .as_str()
            .unwrap_or_else(|| panic!("every failure carries an ErrorMessage, got {entry}")),
    )
    .to_string()
}

/// What one submitted entry is expected to answer.
enum Expect {
    /// The entry resolves to the optimizer of this type, on the table it is stored under.
    Found(&'static str),
    /// The entry resolves to nothing: the `ErrorDetail$ErrorCode` and the sentence it is
    /// refused with.
    Failed(&'static str, String),
}

// ---------------------------------------------------------------------------
// One answer per requested entry
// ---------------------------------------------------------------------------

/// A single batch call answers every entry it was sent: the ones that resolve under
/// `TableOptimizers`, in the order they were sent, and the ones that do not under `Failures`,
/// each naming the address it was sent with.
///
/// The rows differ along which optimizer type the entry names (every value of the modelled
/// enum), which part of the address resolves to nothing (the type, the table, the database,
/// the catalog), whether the table's type can be optimized at all, whether the entry names a
/// catalog, which case the table is spelled in, and whether the same optimizer is asked for
/// twice.
#[tokio::test]
async fn a_batch_read_answers_one_result_per_requested_entry() {
    let router = emulator();
    seed(&router).await;
    // Two of the three types are registered, so the third is an address that resolves to
    // nothing on a table that exists.
    create_optimizer(&router, "compaction").await;
    create_optimizer(&router, "orphan_file_deletion").await;

    // (case, the entry as sent, what it must answer)
    let rows: Vec<(&str, Value, Expect)> = vec![
        (
            "a registered compaction optimizer",
            json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "tableName": ICEBERG_TABLE,
                "type": "compaction"
            }),
            Expect::Found("compaction"),
        ),
        (
            "a type the table carries no optimizer of",
            json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "tableName": ICEBERG_TABLE,
                "type": "retention"
            }),
            Expect::Failed(
                "EntityNotFoundException",
                format!("No optimizer of type retention found for the table: {ICEBERG_TABLE}"),
            ),
        ),
        (
            "a registered orphan file deletion optimizer",
            json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "tableName": ICEBERG_TABLE,
                "type": "orphan_file_deletion"
            }),
            Expect::Found("orphan_file_deletion"),
        ),
        (
            "the same optimizer a second time in the one call",
            json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "tableName": ICEBERG_TABLE,
                "type": "compaction"
            }),
            Expect::Found("compaction"),
        ),
        (
            "no catalog named at all, which is the account's own",
            json!({
                "databaseName": DATABASE,
                "tableName": ICEBERG_TABLE,
                "type": "compaction"
            }),
            Expect::Found("compaction"),
        ),
        (
            "the table spelled in another case",
            json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "tableName": ICEBERG_TABLE.to_uppercase(),
                "type": "compaction"
            }),
            Expect::Found("compaction"),
        ),
        (
            "a table the database does not hold",
            json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "tableName": "no_such_table",
                "type": "compaction"
            }),
            Expect::Failed("EntityNotFoundException", TABLE_ENTITY_NOT_FOUND.to_string()),
        ),
        (
            "a database the catalog does not hold",
            json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": "no_such_db",
                "tableName": ICEBERG_TABLE,
                "type": "compaction"
            }),
            Expect::Failed("EntityNotFoundException", TABLE_ENTITY_NOT_FOUND.to_string()),
        ),
        (
            "a table whose type cannot be optimized",
            json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "tableName": HIVE_TABLE,
                "type": "compaction"
            }),
            Expect::Failed(
                "InvalidInputException",
                "Request Validation Failed: Unsupported Table type".to_string(),
            ),
        ),
        (
            "a well-formed catalog id this account holds no catalog under",
            json!({
                "catalogId": "no-such-catalog",
                "databaseName": DATABASE,
                "tableName": ICEBERG_TABLE,
                "type": "compaction"
            }),
            Expect::Failed("EntityNotFoundException", CATALOG_NOT_FOUND.to_string()),
        ),
        (
            "the Data Catalog of another account",
            json!({
                "catalogId": OTHER_ACCOUNT_ID,
                "databaseName": DATABASE,
                "tableName": ICEBERG_TABLE,
                "type": "compaction"
            }),
            Expect::Failed("AccessDeniedException", not_authorized_sentence()),
        ),
        (
            "an entry that names no table",
            json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "type": "compaction"
            }),
            Expect::Failed(
                "InvalidInputException",
                "tableName is required for BatchGetTableOptimizer".to_string(),
            ),
        ),
    ];

    let (status, body) = batch_get(
        &router,
        rows.iter().map(|(_, entry, _)| entry.clone()).collect(),
    )
    .await;
    assert_eq!(
        status, 200,
        "a per-entry refusal must not fail the batch, got {status} with {body}"
    );

    let found = body["TableOptimizers"]
        .as_array()
        .unwrap_or_else(|| panic!("the answer must report TableOptimizers, got {body}"));
    let failures = body["Failures"]
        .as_array()
        .unwrap_or_else(|| panic!("the answer must report Failures, got {body}"));

    let mut found_index = 0usize;
    let mut failed_index = 0usize;
    for (case, entry, expectation) in &rows {
        match expectation {
            Expect::Found(optimizer_type) => {
                let answer = found.get(found_index).unwrap_or_else(|| {
                    panic!("case {case}: expected a result at TableOptimizers[{found_index}], got {body}")
                });
                found_index += 1;
                assert_eq!(
                    answer["catalogId"].as_str(),
                    Some(ACCOUNT_ID),
                    "case {case}: expected the optimizer attributed to catalog {ACCOUNT_ID}, got \
                     {answer}"
                );
                assert_eq!(
                    answer["databaseName"].as_str(),
                    Some(DATABASE),
                    "case {case}: expected the optimizer attributed to database {DATABASE}, got \
                     {answer}"
                );
                // The STORED table name, not the spelling the entry happened to use.
                assert_eq!(
                    answer["tableName"].as_str(),
                    Some(ICEBERG_TABLE),
                    "case {case}: expected the optimizer attributed to table {ICEBERG_TABLE}, got \
                     {answer}"
                );
                assert_eq!(
                    answer["tableOptimizer"]["type"].as_str(),
                    Some(*optimizer_type),
                    "case {case}: expected the optimizer of type {optimizer_type}, got {answer}"
                );
                assert_echoed(
                    case,
                    &configuration_for(optimizer_type),
                    &answer["tableOptimizer"]["configuration"],
                );
                assert!(
                    answer["tableOptimizer"]["lastRun"].is_null(),
                    "case {case}: nothing ran the optimizer, so no run may be reported, got \
                     {answer}"
                );
            }
            Expect::Failed(code, expected) => {
                let answer = failures.get(failed_index).unwrap_or_else(|| {
                    panic!("case {case}: expected a failure at Failures[{failed_index}], got {body}")
                });
                failed_index += 1;
                assert_eq!(
                    answer["error"]["ErrorCode"].as_str(),
                    Some(*code),
                    "case {case}: expected error code {code}, got {answer}"
                );
                let actual = failure_sentence(answer);
                assert_eq!(
                    &actual, expected,
                    "case {case}: expected the refusal {expected:?}, got {actual:?}"
                );
                // The failure names the address the ENTRY was sent with, so a client can tell
                // which of its entries failed.
                for member in ["catalogId", "databaseName", "tableName", "type"] {
                    assert_eq!(
                        answer.get(member),
                        entry.get(member),
                        "case {case}: expected the failure to name the {member} it was sent, got \
                         {answer}"
                    );
                }
                assert_eq!(
                    answer["error"]["__type"].as_str(),
                    Some(ERROR_DETAIL_TAG),
                    "case {case}: expected the per-entry error tagged as an ErrorDetail, got \
                     {answer}"
                );
            }
        }
    }

    assert_eq!(
        found.len(),
        found_index,
        "the batch must report exactly one result per resolving entry, got {body}"
    );
    assert_eq!(
        failures.len(),
        failed_index,
        "the batch must report exactly one failure per entry that resolves to nothing, got {body}"
    );
}

// ---------------------------------------------------------------------------
// The batch and the single read agree, and both lists are always reported
// ---------------------------------------------------------------------------

/// For every value of the modelled type enum, the batch reports what the single read reports —
/// the same optimizer for a registered type, the same code and the same sentence for one that
/// is not — and an answer carries both lists even when one of them is empty.
#[tokio::test]
async fn the_batch_read_and_the_single_read_agree_on_every_type() {
    let router = emulator();
    seed(&router).await;
    create_optimizer(&router, "retention").await;

    for optimizer_type in OPTIMIZER_TYPES {
        let single = call(
            &router,
            "GetTableOptimizer",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "TableName": ICEBERG_TABLE,
                "Type": optimizer_type
            }),
        )
        .await;
        let (status, body) = batch_get(
            &router,
            vec![json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "tableName": ICEBERG_TABLE,
                "type": optimizer_type
            })],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {optimizer_type}: the batch answers 200 whatever its entries resolve to, got \
             {status} with {body}"
        );
        // Both lists are reported whatever the entries resolved to: "none failed" has to be
        // distinguishable from "not answered".
        let found = body["TableOptimizers"].as_array().unwrap_or_else(|| {
            panic!("case {optimizer_type}: the answer must report TableOptimizers, got {body}")
        });
        let failures = body["Failures"].as_array().unwrap_or_else(|| {
            panic!("case {optimizer_type}: the answer must report Failures, got {body}")
        });

        let (single_status, single_body) = single;
        if single_status == 200 {
            assert!(
                failures.is_empty(),
                "case {optimizer_type}: the single read found the optimizer, so the batch must \
                 report no failure, got {body}"
            );
            assert_eq!(
                found.len(),
                1,
                "case {optimizer_type}: expected the one optimizer the single read reports, got \
                 {body}"
            );
            assert_eq!(
                found[0]["tableOptimizer"],
                single_body["TableOptimizer"],
                "case {optimizer_type}: expected the optimizer the single read reports \
                 ({single_body}), got {body}"
            );
            continue;
        }

        assert!(
            found.is_empty(),
            "case {optimizer_type}: the single read was refused, so the batch must report no \
             optimizer, got {body}"
        );
        assert_eq!(
            failures.len(),
            1,
            "case {optimizer_type}: expected one failure for the one entry, got {body}"
        );
        // The single read's code travels in the document's `__type`, which may carry a
        // namespace; the batch reports it as the per-entry `ErrorCode`.
        let single_code = single_body["__type"]
            .as_str()
            .unwrap_or_else(|| panic!("case {optimizer_type}: expected a refusal, got {single_body}"));
        let batch_code = failures[0]["error"]["ErrorCode"]
            .as_str()
            .unwrap_or_else(|| panic!("case {optimizer_type}: expected an ErrorCode, got {body}"));
        assert!(
            single_code.ends_with(batch_code),
            "case {optimizer_type}: expected the code the single read answers ({single_code}), got \
             {batch_code}"
        );
        let expected = sentence(
            single_body["Message"]
                .as_str()
                .unwrap_or_else(|| panic!("case {optimizer_type}: expected a Message, got {single_body}")),
        )
        .to_string();
        let actual = failure_sentence(&failures[0]);
        assert_eq!(
            actual, expected,
            "case {optimizer_type}: expected the sentence the single read states ({expected:?}), \
             got {actual:?}"
        );
    }
}

/// A batch carrying no entry at all answers both lists, empty: nothing was asked for, so
/// nothing resolved and nothing failed.
#[tokio::test]
async fn a_batch_read_of_no_entries_answers_two_empty_lists() {
    let router = emulator();
    seed(&router).await;

    let (status, body) = batch_get(&router, Vec::new()).await;
    assert_eq!(
        status, 200,
        "an empty batch is a well-formed request, got {status} with {body}"
    );
    assert_eq!(
        body["TableOptimizers"].as_array().map(Vec::len),
        Some(0),
        "expected an empty TableOptimizers list, got {body}"
    );
    assert_eq!(
        body["Failures"].as_array().map(Vec::len),
        Some(0),
        "expected an empty Failures list, got {body}"
    );
}

/// The answer carries one whole result per entry the request lists, so the request itself is
/// bounded: a batch at the bound is served and one past it is refused with
/// `InvalidInputException`, having resolved nothing.
///
/// The rows differ along the entry count either side of the bound, and the served rows along
/// whether their entries resolve — the bound is on how many entries one request may carry, not
/// on how many of them resolve.
#[tokio::test]
async fn a_batch_read_of_more_entries_than_the_bound_is_refused() {
    let router = emulator();
    seed(&router).await;
    create_optimizer(&router, "compaction").await;

    let entry = json!({
        "catalogId": ACCOUNT_ID,
        "databaseName": DATABASE,
        "tableName": ICEBERG_TABLE,
        "type": "compaction"
    });
    let missing = json!({
        "catalogId": ACCOUNT_ID,
        "databaseName": DATABASE,
        "tableName": "no_such_table",
        "type": "compaction"
    });

    // (case, how many entries, which entry they are, whether the batch is served)
    let rows: [(&str, usize, &Value, bool); 4] = [
        ("one entry under the bound", MAX_BATCH_ENTRIES - 1, &entry, true),
        ("entries exactly at the bound", MAX_BATCH_ENTRIES, &entry, true),
        (
            "entries at the bound that resolve to nothing",
            MAX_BATCH_ENTRIES,
            &missing,
            true,
        ),
        ("one entry past the bound", MAX_BATCH_ENTRIES + 1, &entry, false),
    ];

    for (case, count, row, served) in rows {
        let (status, body) = batch_get(&router, vec![row.clone(); count]).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case}: a batch of {count} entries must be served, got {status} with {body}"
            );
            let answered = body["TableOptimizers"].as_array().map(Vec::len).unwrap_or(0)
                + body["Failures"].as_array().map(Vec::len).unwrap_or(0);
            assert_eq!(
                answered, count,
                "case {case}: expected one answer per requested entry, got {answered} in {body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case}: a batch of {count} entries must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {} in {body}",
            error_code(&body)
        );
        let message = crate::wire::error_message(&body);
        assert!(
            message.contains(&MAX_BATCH_ENTRIES.to_string()),
            "case {case}: the refusal must report the bound {MAX_BATCH_ENTRIES}, got {message:?}"
        );
    }
}
