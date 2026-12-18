// SPDX-License-Identifier: CC0-1.0

//! The ORDER a refusal of a value outside an enumerated type lists that type's
//! admissible values in, driven over the wire.
//!
//! RULE: the Data API holds each enumerated type's admissible values in a table
//! keyed on each value's own text and lists them by walking THAT table, so the
//! `Member must satisfy enum value set: [ … ]` clause states the values in
//! ascending bucket of the value's string hash — never in the order the model
//! declares them, and never sorted. The order is derived from the values alone, so
//! it belongs to the enumerated TYPE: every member of every operation targeting
//! one enum is listed alike.
//!
//! The rows below span what the rule generalises over: the enum's SIZE (two, three
//! and seven values), the operation the member belongs to (a submit, a batch
//! submit, two listings), the member itself (`resultFormat`, `executionMode`,
//! `status`) and the VALUE the caller sent (a plausible other format, a
//! differently-cased spelling of an admitted value, a status name of another API).
//! The listed sets are written out here, independently of the code under test; the
//! declared value sets they are derived from come from
//! `smithy_query(query="shape",shape="ResultFormatString,ExecutionMode,StatusString,SessionStatusString")`.

use serde_json::{json, Value};

use super::emulator::{error_code, Emulator};

/// `ResultFormatString`, declared `JSON`, `CSV`.
const RESULT_FORMAT_SET: &str = "[CSV, JSON]";
/// `ExecutionMode`, declared `TRANSACTION`, `AUTO_COMMIT`.
const EXECUTION_MODE_SET: &str = "[AUTO_COMMIT, TRANSACTION]";
/// `StatusString`, declared `SUBMITTED`, `PICKED`, `STARTED`, `FINISHED`,
/// `ABORTED`, `FAILED`, `ALL`.
const STATEMENT_FILTER_SET: &str = "[PICKED, ALL, STARTED, ABORTED, FINISHED, SUBMITTED, FAILED]";
/// `SessionStatusString`, declared `AVAILABLE`, `BUSY`, `CLOSED`.
const SESSION_FILTER_SET: &str = "[AVAILABLE, CLOSED, BUSY]";

/// One row: the operation, the request, the member path the clause names, the
/// value it quotes back and the value set it lists.
struct Listed {
    case: &'static str,
    operation: &'static str,
    request: Value,
    path: &'static str,
    submitted: &'static str,
    listed: &'static str,
}

/// The `message` the boundary constraint envelope carries.
fn constraint_message(response: &Value) -> String {
    response["message"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// RULE: a value outside an enumerated type's value set is refused with the
/// constraint envelope listing that type's values in the order the table of them is
/// walked, for every enum-typed member of every operation.
#[tokio::test]
async fn an_enum_refusal_lists_the_value_set_in_the_order_the_table_is_walked() {
    let emulator = Emulator::new();

    let rows: [Listed; 8] = [
        Listed {
            case: "a submit asking for a format no result is served in",
            operation: "ExecuteStatement",
            request: json!({
                "ClusterIdentifier": "my-cluster",
                "Database": "dev",
                "Sql": "SELECT 1",
                "ResultFormat": "XML",
            }),
            path: "resultFormat",
            submitted: "XML",
            listed: RESULT_FORMAT_SET,
        },
        Listed {
            case: "a submit asking for an admitted format in another case",
            operation: "ExecuteStatement",
            request: json!({
                "ClusterIdentifier": "my-cluster",
                "Database": "dev",
                "Sql": "SELECT 1",
                "ResultFormat": "csv",
            }),
            path: "resultFormat",
            submitted: "csv",
            listed: RESULT_FORMAT_SET,
        },
        Listed {
            case: "a batch submit asking for a format no result is served in",
            operation: "BatchExecuteStatement",
            request: json!({
                "ClusterIdentifier": "my-cluster",
                "Database": "dev",
                "Sqls": ["SELECT 1"],
                "ResultFormat": "PARQUET",
            }),
            path: "resultFormat",
            submitted: "PARQUET",
            listed: RESULT_FORMAT_SET,
        },
        Listed {
            case: "a batch submit naming an execution mode of its own",
            operation: "BatchExecuteStatement",
            request: json!({
                "ClusterIdentifier": "my-cluster",
                "Database": "dev",
                "Sqls": ["SELECT 1"],
                "ExecutionMode": "AUTOCOMMIT",
            }),
            path: "executionMode",
            submitted: "AUTOCOMMIT",
            listed: EXECUTION_MODE_SET,
        },
        Listed {
            case: "a batch submit naming a lower-case execution mode",
            operation: "BatchExecuteStatement",
            request: json!({
                "ClusterIdentifier": "my-cluster",
                "Database": "dev",
                "Sqls": ["SELECT 1"],
                "ExecutionMode": "transaction",
            }),
            path: "executionMode",
            submitted: "transaction",
            listed: EXECUTION_MODE_SET,
        },
        Listed {
            case: "a statement listing filtered on a status of another API",
            operation: "ListStatements",
            request: json!({"Status": "COMPLETED"}),
            path: "status",
            submitted: "COMPLETED",
            listed: STATEMENT_FILTER_SET,
        },
        Listed {
            case: "a statement listing filtered on a lower-case status",
            operation: "ListStatements",
            request: json!({"Status": "finished"}),
            path: "status",
            submitted: "finished",
            listed: STATEMENT_FILTER_SET,
        },
        Listed {
            case: "a session listing filtered on a status sessions do not carry",
            operation: "ListSessions",
            request: json!({"Status": "ACTIVE"}),
            path: "status",
            submitted: "ACTIVE",
            listed: SESSION_FILTER_SET,
        },
    ];

    for row in &rows {
        let (status, response) = emulator.call(row.operation, &row.request).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected 400, got {status} {response}",
            row.case
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {:?}: expected ValidationException, got {response}",
            row.case
        );
        let expected = format!(
            "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: \
             Member must satisfy enum value set: {}",
            row.submitted, row.path, row.listed
        );
        let stated = constraint_message(&response);
        assert_eq!(
            stated, expected,
            "case {:?}: expected {expected:?}, got {stated:?}",
            row.case
        );
    }
}

/// RULE (the same one, stated as what the order is NOT): the listed set is the
/// table's walk, so for a type whose values do not happen to agree with either it
/// is neither the model's declaration order nor a sorted one.
#[tokio::test]
async fn the_listed_value_set_is_neither_declared_nor_sorted_order() {
    let emulator = Emulator::new();

    // Each row: the clause's listed set, the same values as the model DECLARES
    // them, and the same values SORTED — both of which the walk must differ from.
    let rows: [(&str, Value, &str, &str, &str); 2] = [
        (
            "the statement filter's seven values",
            json!({"Status": "COMPLETED"}),
            STATEMENT_FILTER_SET,
            "[SUBMITTED, PICKED, STARTED, FINISHED, ABORTED, FAILED, ALL]",
            "[ABORTED, ALL, FAILED, FINISHED, PICKED, STARTED, SUBMITTED]",
        ),
        (
            "the session filter's three values",
            json!({"Status": "ACTIVE"}),
            SESSION_FILTER_SET,
            "[AVAILABLE, BUSY, CLOSED]",
            "[AVAILABLE, BUSY, CLOSED]",
        ),
    ];

    for (case, request, listed, declared, sorted) in &rows {
        let operation = if case.contains("statement") {
            "ListStatements"
        } else {
            "ListSessions"
        };
        let (status, response) = emulator.call(operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {response}"
        );
        let stated = constraint_message(&response);
        assert!(
            stated.ends_with(listed),
            "case {case:?}: expected the set listed {listed}, got {stated:?}"
        );
        assert!(
            !stated.ends_with(declared),
            "case {case:?}: expected an order other than the model's {declared}, got {stated:?}"
        );
        assert!(
            !stated.ends_with(sorted),
            "case {case:?}: expected an order other than the sorted {sorted}, got {stated:?}"
        );
    }
}

/// The control: a value the enumerated type ADMITS is not refused that way at all,
/// so the clause above is about the value being outside the set and never about the
/// member having been supplied.
#[tokio::test]
async fn a_value_the_type_admits_is_not_refused_as_outside_the_set() {
    let emulator = Emulator::new();

    let rows: [(&str, &str, Value); 6] = [
        (
            "a submit asking for JSON",
            "ExecuteStatement",
            json!({
                "ClusterIdentifier": "my-cluster",
                "Database": "dev",
                "Sql": "SELECT 1",
                "ResultFormat": "JSON",
            }),
        ),
        (
            "a submit asking for CSV",
            "ExecuteStatement",
            json!({
                "ClusterIdentifier": "my-cluster",
                "Database": "dev",
                "Sql": "SELECT 1",
                "ResultFormat": "CSV",
            }),
        ),
        (
            "a batch submit running in one transaction",
            "BatchExecuteStatement",
            json!({
                "ClusterIdentifier": "my-cluster",
                "Database": "dev",
                "Sqls": ["SELECT 1"],
                "ExecutionMode": "TRANSACTION",
            }),
        ),
        (
            "a batch submit committing each statement",
            "BatchExecuteStatement",
            json!({
                "ClusterIdentifier": "my-cluster",
                "Database": "dev",
                "Sqls": ["SELECT 1"],
                "ExecutionMode": "AUTO_COMMIT",
            }),
        ),
        (
            "a statement listing filtered on every status",
            "ListStatements",
            json!({"Status": "ALL"}),
        ),
        (
            "a session listing filtered on the available ones",
            "ListSessions",
            json!({"Status": "AVAILABLE"}),
        ),
    ];

    for (case, operation, request) in &rows {
        let (_, response) = emulator.call(operation, request).await;
        let stated = constraint_message(&response);
        assert!(
            !stated.contains("enum value set"),
            "case {case:?}: an admitted value states no value-set clause, got {stated:?}"
        );
    }
}
