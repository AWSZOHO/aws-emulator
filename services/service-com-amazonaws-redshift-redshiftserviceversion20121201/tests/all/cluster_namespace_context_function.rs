// SPDX-License-Identifier: CC0-1.0

//! The namespace a session on a cluster asks the warehouse for: the leader-node
//! CONTEXT function that answers which namespace the statement is running in.
//!
//! The rule under test: **a niladic Amazon Redshift context function naming the
//! warehouse's namespace resolves — written bare, in any case, and with or
//! without an empty argument list — to the identifier this control plane
//! publishes for the namespace holding the cluster's data
//! (`Cluster$ClusterNamespaceArn`), on every front end of that cluster's
//! database**: a session on `Cluster$Endpoint` and a statement submitted through
//! the Redshift Data API are two front ends onto one database, so both answer the
//! one identifier the control plane published.
//!
//! The rows span the SPELLINGS a client may write the function with and the two
//! front ends the cluster's database is reached through; the client on the
//! endpoint is the one the sibling suites drive the wire with, written against
//! the protocol itself, and everything runs in ONE process.

use serde_json::{json, Value};

use crate::cluster_engine_endpoint::{Rows, MASTER_USER};
use crate::cluster_engine_sql_surface::{session_on, DATABASE};
use crate::cluster_lifecycle::Emulator;

/// The cluster every case below runs against.
const CLUSTER: &str = "namespace-context";

/// The patience a submitted statement is given: longer than the engine's own
/// execution bound, so what a case reads is the engine's verdict and never this
/// request running out of patience on a loaded host.
const WAIT_SECONDS: i32 = 30;

/// Run a statement on the endpoint that must be served.
async fn run(session: &mut crate::cluster_engine_endpoint::PostgresSession, case: &str, sql: &str) -> Rows {
    session
        .query(sql)
        .await
        .unwrap_or_else(|refusal| panic!("case {case:?}: {sql:?} must be served, got {refusal:?}"))
}

/// The `Records` the Data API answers `sql` with on the cluster's own database.
async fn submitted(emulator: &Emulator, case: &str, sql: &str) -> Value {
    let (status, body) = emulator
        .call_data_api(
            "ExecuteStatement",
            &json!({
                "ClusterIdentifier": CLUSTER,
                "Database": DATABASE,
                "DbUser": MASTER_USER,
                "Sql": sql,
                "WaitTimeSeconds": WAIT_SECONDS,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ExecuteStatement {sql:?} expected 200, got {status} with {body}"
    );
    assert_eq!(
        body["Status"],
        json!("FINISHED"),
        "case {case:?}: {sql:?} must finish, got {body}"
    );
    let (status, read) = emulator
        .call_data_api("GetStatementResult", &json!({"Id": body["Id"]}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetStatementResult expected 200, got {status} with {read}"
    );
    read["Records"].clone()
}

/// RULE: every spelling of the namespace context function answers the identifier
/// this control plane published for the cluster's namespace, on the endpoint and
/// through the Data API alike.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_namespace_context_function_answers_the_published_namespace() {
    let emulator = Emulator::with_data_api();
    let mut session = session_on(&emulator, CLUSTER).await;

    let described = emulator
        .call("DescribeClusters", &[("ClusterIdentifier", CLUSTER)])
        .await;
    let arn = described.text("ClusterNamespaceArn").unwrap_or_else(|| {
        panic!("a cluster publishes its namespace ARN, got body {}", described.body)
    });
    let expected = arn
        .rsplit(':')
        .next()
        .unwrap_or_default()
        .to_string();
    assert!(
        !expected.is_empty() && arn.ends_with(&format!(":namespace:{expected}")),
        "the published ARN must name the cluster's namespace, got {arn:?}"
    );

    // Each row differs in the SPELLING a client writes the function with, and in
    // what the surrounding statement does with the value it answers.
    for (case, sql, value) in [
        ("the bare name", "SELECT current_namespace", expected.clone()),
        (
            "the same name in upper case",
            "SELECT CURRENT_NAMESPACE",
            expected.clone(),
        ),
        (
            "mixed case, called with an empty argument list",
            "SELECT Current_Namespace()",
            expected.clone(),
        ),
        (
            "read inside a larger expression",
            "SELECT 'ns=' || current_namespace",
            format!("ns={expected}"),
        ),
        (
            "read over a relation of its own",
            "SELECT current_namespace FROM (SELECT 1 AS id) AS t",
            expected.clone(),
        ),
    ] {
        let answered = run(&mut session, case, sql).await;
        assert_eq!(
            answered.only(),
            Some(value.as_str()),
            "case {case:?}: expected {sql:?} to answer {value:?}, got {answered:?}"
        );
    }

    // A QUOTED name is a string literal spelled like the function, and reads no
    // namespace at all.
    let quoted = run(&mut session, "a quoted name", "SELECT 'current_namespace'").await;
    assert_eq!(
        quoted.only(),
        Some("current_namespace"),
        "case a quoted name: expected the literal, got {quoted:?}"
    );

    // The OTHER front end onto the same cluster's database answers the same
    // identifier: the namespace is the warehouse's, not the session's.
    let records = submitted(&emulator, "the data api front end", "SELECT current_namespace").await;
    assert_eq!(
        records,
        json!([[{"stringValue": expected}]]),
        "the Data API must answer the same published namespace {expected:?}, got {records}"
    );
}
