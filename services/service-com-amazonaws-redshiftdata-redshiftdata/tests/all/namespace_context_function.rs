// SPDX-License-Identifier: CC0-1.0

//! The leader-node CONTEXT function a statement asks which namespace it is
//! running in with, driven end-to-end over the wire.
//!
//! The rule under test: **a niladic Amazon Redshift context function naming the
//! warehouse's namespace resolves — written bare, in any case, and with or
//! without an empty argument list — to the identifier the control plane that
//! owns the warehouse publishes for the namespace holding its data, and is
//! answered as a single text value under the function's own name**, rather than
//! falling through to the engine's unknown-column resolution.
//!
//! The rows span what the rule generalises over: the SPELLING the statement
//! writes (bare, upper case, mixed case, called with an empty argument list,
//! read inside a larger expression, aliased), the kind of WAREHOUSE the
//! statement runs on (a provisioned cluster and a serverless workgroup, whose
//! namespaces are published by different control planes), and WHICH warehouse of
//! two in one emulator it runs on — so the value is the warehouse's own and not
//! one constant.

use serde_json::{json, Value};

use crate::emulator::Warehouses;
use crate::statement_status_change_events::wait_for_terminal;
use crate::warehouse_data_plane::{field_text, Harness, DATABASE};

/// The namespace identifier the ARN `namespace_arn` names: the token its
/// resource part ends with, which is what a context function reading the
/// namespace must answer.
fn identifier_of(case: &str, namespace_arn: &str) -> String {
    let identifier = namespace_arn
        .rsplit([':', '/'])
        .next()
        .unwrap_or_default()
        .to_string();
    assert!(
        !identifier.is_empty(),
        "case {case}: the namespace ARN {namespace_arn:?} must end in the namespace's identifier"
    );
    identifier
}

/// The text of the first `<tag>` element of an awsQuery body.
fn element(case: &str, body: &str, tag: &str) -> String {
    let opening = format!("<{tag}>");
    let closing = format!("</{tag}>");
    let start = body
        .find(&opening)
        .unwrap_or_else(|| panic!("case {case}: the answer must carry a {tag}: {body}"))
        + opening.len();
    let end = body[start..]
        .find(&closing)
        .unwrap_or_else(|| panic!("case {case}: the {tag} must be closed: {body}"))
        + start;
    body[start..end].to_string()
}

/// The namespace ARN Amazon Redshift publishes for the cluster `identifier`.
async fn cluster_namespace_arn(harness: &Harness, case: &str, identifier: &str) -> String {
    let body = harness
        .redshift_ok("DescribeClusters", &[("ClusterIdentifier", identifier)])
        .await;
    element(case, &body, "ClusterNamespaceArn")
}

/// Submit `sql` against `cluster`, require it to FINISH, and answer the one row
/// it produced together with the name its one column is answered under.
async fn one_cell(harness: &Harness, case: &str, cluster: &str, sql: &str) -> (String, String) {
    let described = harness.run_ok(case, cluster, sql).await;
    let fetched = harness
        .data_ok("GetStatementResult", &json!({"Id": described["Id"]}))
        .await;
    let records = fetched["Records"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        records.len(),
        1,
        "case {case}: {sql} must answer exactly one row, got {fetched}"
    );
    let cells = records[0].as_array().cloned().unwrap_or_default();
    assert_eq!(
        cells.len(),
        1,
        "case {case}: {sql} must answer exactly one value, got {fetched}"
    );
    let column = fetched["ColumnMetadata"]
        .as_array()
        .and_then(|columns| columns.first().cloned())
        .unwrap_or(Value::Null);
    let name = column["name"].as_str().unwrap_or_default().to_string();
    (field_text(&cells[0]), name)
}

/// RULE: every spelling of the namespace context function answers the identifier
/// the cluster's own control plane publishes, under the function's own name.
#[tokio::test]
async fn the_namespace_context_function_answers_the_clusters_published_namespace() {
    let harness = Harness::new();
    harness.create_cluster("namespace-reader").await;
    let arn = cluster_namespace_arn(&harness, "the created cluster", "namespace-reader").await;
    let expected = identifier_of("the created cluster", &arn);
    assert!(
        arn.ends_with(&format!(":namespace:{expected}")),
        "the cluster's namespace ARN must name its namespace, got {arn:?}"
    );

    // Each row differs in the SPELLING the statement writes the function with,
    // and in what the surrounding statement does with the value. `column` is the
    // name the one column must be answered under, and `None` where the column
    // takes its name from the expression the caller wrote rather than from the
    // function the warehouse names a bare read after.
    for (case, sql, value, column) in [
        (
            "the bare name",
            "SELECT current_namespace",
            expected.clone(),
            Some("current_namespace"),
        ),
        (
            "the same name in upper case",
            "SELECT CURRENT_NAMESPACE",
            expected.clone(),
            Some("current_namespace"),
        ),
        (
            "mixed case, called with an empty argument list",
            "SELECT Current_Namespace()",
            expected.clone(),
            None,
        ),
        (
            "read inside a larger expression",
            "SELECT 'ns=' || current_namespace",
            format!("ns={expected}"),
            None,
        ),
        (
            "aliased by the caller",
            "SELECT current_namespace AS owning_namespace",
            expected.clone(),
            Some("owning_namespace"),
        ),
        (
            "read over a relation of its own",
            "SELECT current_namespace FROM (SELECT 1 AS id) AS t",
            expected.clone(),
            Some("current_namespace"),
        ),
    ] {
        let (answered, name) = one_cell(&harness, case, "namespace-reader", sql).await;
        assert_eq!(
            answered, value,
            "case {case}: expected {sql} to answer {value:?}, got {answered:?}"
        );
        match column {
            Some(column) => assert_eq!(
                name, column,
                "case {case}: expected the column {column:?}, got {name:?}"
            ),
            None => assert_ne!(
                name, "current_namespace",
                "case {case}: the expression the caller wrote names that column, got {name:?}"
            ),
        }
    }

    // A QUOTED name is a string literal spelled like the function, and reads no
    // namespace at all.
    let (quoted, _name) = one_cell(
        &harness,
        "a quoted name",
        "namespace-reader",
        "SELECT 'current_namespace'",
    )
    .await;
    assert_eq!(
        quoted, "current_namespace",
        "case a quoted name: the literal is the value, got {quoted:?}"
    );

    // A SECOND cluster of the same emulator answers ITS namespace: the value is
    // the warehouse's own and not one constant.
    harness.create_cluster("namespace-reader-two").await;
    let other = identifier_of(
        "the second cluster",
        &cluster_namespace_arn(&harness, "the second cluster", "namespace-reader-two").await,
    );
    assert_ne!(
        other, expected,
        "two clusters hold two namespaces, got {other:?} for both"
    );
    let (answered, _name) = one_cell(
        &harness,
        "the second cluster",
        "namespace-reader-two",
        "SELECT current_namespace",
    )
    .await;
    assert_eq!(
        answered, other,
        "case the second cluster: expected {other:?}, got {answered:?}"
    );
}

/// RULE, on the other kind of warehouse: a statement submitted against a
/// SERVERLESS workgroup reads the identifier Amazon Redshift Serverless
/// published for the namespace that workgroup is the compute of.
#[tokio::test]
async fn the_namespace_context_function_answers_the_workgroups_namespace_identifier() {
    let emulator = Warehouses::new();
    emulator.create_workgroup("namespace-workgroup").await;
    let (status, read) = emulator
        .json(
            "redshift-serverless",
            "RedshiftServerless",
            "GetNamespace",
            &json!({"namespaceName": "namespace-workgroup-ns"}),
        )
        .await;
    assert_eq!(
        status, 200,
        "the workgroup's namespace must be readable, got {status} {read}"
    );
    let expected = read["namespace"]["namespaceId"]
        .as_str()
        .unwrap_or_else(|| panic!("a namespace carries its own identifier: {read}"))
        .to_string();

    let submitted = emulator
        .data_ok(
            "ExecuteStatement",
            &json!({
                "WorkgroupName": "namespace-workgroup",
                "Database": DATABASE,
                "DbUser": "awsuser",
                "Sql": "SELECT current_namespace",
                "WaitTimeSeconds": 30,
            }),
        )
        .await;
    let id = submitted["Id"].as_str().unwrap_or_default().to_string();
    let described = wait_for_terminal(&emulator, "a workgroup statement", &id).await;
    assert_eq!(
        described["Status"], "FINISHED",
        "a statement reading the namespace must finish, got {described}"
    );
    let fetched = emulator
        .data_ok("GetStatementResult", &json!({"Id": id}))
        .await;
    assert_eq!(
        fetched["Records"],
        json!([[{"stringValue": expected}]]),
        "the statement must answer the namespace the workgroup's own control plane published \
         ({expected:?}), got {fetched}"
    );
}
