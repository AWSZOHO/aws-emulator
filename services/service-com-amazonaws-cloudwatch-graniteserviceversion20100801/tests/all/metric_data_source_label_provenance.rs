// SPDX-License-Identifier: CC0-1.0

//! WHICH `GetMetricData` results carry a `Label` and which carry none: the two ways a query can
//! come back with no values at all, told apart by WHO withheld them.
//!
//! Driven end to end over the wire through the real `MultiServiceRouter` with CloudWatch and AWS
//! Lambda on one engine, so what is asserted is what a client sees on the results of one answer.
//!
//! The RULE asserted: `Label` is "the human-readable label associated with the data"
//! (`smithy_query(query="shape",shape="MetricDataResult")`), so a result carries one exactly when
//! a data source RAN for its query — whatever that source then answered, data or an account of
//! its own — and carries none when CloudWatch refused the read itself and no source was ever
//! asked. Neither `Label` nor `StatusCode` is required by the model, and no modelled rule makes
//! the presence of one follow from the value of the other: a `Forbidden` result whose connector
//! was never invoked is unlabelled, while a `Forbidden` result a connector itself answered is
//! named like any other answer of that query.
//!
//! The rows differ along what the rule generalises over: WHO withheld the data (this service, for
//! a connector whose policy admits no invocation, a connector whose grant names another account,
//! or an account the caller's own is not linked to — against the connector's own `Error` answer,
//! its crash, and its data), the modelled status the result ends up carrying (`Forbidden`,
//! `InternalError`, `Complete`), the `Id` the request gave the query, and whether the request
//! asked for a `Label` of its own. Every row is read in ONE request, so a labelled and an
//! unlabelled result are the same answer's.

use serde_json::{json, Value};

use crate::lambda_alarm_actions::{emulator_with_lambda, until_active};
use crate::metric_data_source_queries::{base_time, create_connector, grant_data_source, read};

/// The namespace and metric the account-scoped row reads. Nothing is published under them: the
/// refusal is decided by the account the query names, before any series of it is read.
const NAMESPACE: &str = "Custom/LabelProvenance";
/// See [`NAMESPACE`].
const METRIC: &str = "Load";

/// An account id that is not this endpoint's own, so the query naming it reads an account the
/// caller's is not linked to.
const UNLINKED_ACCOUNT: &str = "111122223333";

/// What a row expects of the result's `Label`.
#[derive(Debug, Clone, Copy)]
enum Labelled {
    /// No `Label` member at all: no data source ran for this query, so nothing served data for a
    /// label to be the name of.
    Not,
    /// The label the answer resolves for the query, spelled out.
    As(&'static str),
}

/// WHAT this row's query reads, and so who decides whether anything is served.
#[derive(Debug, Clone, Copy)]
enum Reads {
    /// A connector this service may not invoke at all: it grants the data source nothing.
    UngrantedConnector,
    /// A connector whose grant names another account, so this service's invocation is decided
    /// against before anything is asked of it.
    ConnectorGrantedElsewhere,
    /// An account the caller's own is not linked to read, which no data source is involved in.
    UnlinkedAccount,
    /// The granted connector, asked to answer in the mode these arguments select: the `Error`
    /// object under a code of the row's choosing, a crash, or its series.
    GrantedConnector(&'static str),
}

/// One query of the request.
#[derive(Debug)]
struct Row {
    /// What the row is called in the assertions it drives.
    case: &'static str,
    /// The `Id` the request gives the query, which is how its result is found.
    id: &'static str,
    /// The `Label` the request asks for, when the row asks for one.
    label: Option<&'static str>,
    /// What the query reads.
    reads: Reads,
    /// The modelled `StatusCode` its result carries.
    status: &'static str,
    /// What its `Label` comes back as.
    expected: Labelled,
}

/// The rows, one per form the rule generalises over.
///
/// `connector <mode>` is the label the shared connector fixture gives the series it serves
/// (`crate::metric_data_source_queries`); a query whose expression produced the series itself is
/// labelled with the query's own `Id`, the default CloudWatch generates for an expression.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a connector granting the data source nothing",
            id: "q1",
            label: None,
            reads: Reads::UngrantedConnector,
            status: "Forbidden",
            expected: Labelled::Not,
        },
        Row {
            case: "a connector granting nothing, under another query id",
            id: "ungrantedElsewhere",
            label: None,
            reads: Reads::UngrantedConnector,
            status: "Forbidden",
            expected: Labelled::Not,
        },
        Row {
            case: "a connector granting nothing, the request asking for a label of its own",
            id: "ungrantedLabelled",
            label: Some("orders per minute"),
            reads: Reads::UngrantedConnector,
            status: "Forbidden",
            expected: Labelled::Not,
        },
        Row {
            case: "a connector whose grant names another account",
            id: "scoped",
            label: None,
            reads: Reads::ConnectorGrantedElsewhere,
            status: "Forbidden",
            expected: Labelled::Not,
        },
        Row {
            case: "an account the caller's own is not linked to",
            id: "account",
            label: Some("load elsewhere"),
            reads: Reads::UnlinkedAccount,
            status: "Forbidden",
            expected: Labelled::Not,
        },
        Row {
            // The source RAN and answered a refusal of its own: its result is that query's
            // answer, so it is named like any other answer of it even though it carries the same
            // modelled status as the rows above.
            case: "a connector answering the Forbidden code itself",
            id: "src",
            label: None,
            reads: Reads::GrantedConnector("'error', 'Forbidden', 'one'"),
            status: "Forbidden",
            expected: Labelled::As("src"),
        },
        Row {
            case: "a connector answering the Forbidden code, the request asking for a label",
            id: "srcLabelled",
            label: Some("orders per minute"),
            reads: Reads::GrantedConnector("'error', 'Forbidden', 'two'"),
            status: "Forbidden",
            expected: Labelled::As("orders per minute"),
        },
        Row {
            case: "a connector answering a fault code of its own",
            id: "c1",
            label: None,
            reads: Reads::GrantedConnector("'error', 'UpstreamUnreachable', 'three'"),
            status: "InternalError",
            expected: Labelled::As("c1"),
        },
        Row {
            case: "a connector that crashed",
            id: "crashed",
            label: None,
            reads: Reads::GrantedConnector("'raise'"),
            status: "InternalError",
            expected: Labelled::As("crashed"),
        },
        Row {
            case: "a connector serving its series",
            id: "served",
            label: None,
            reads: Reads::GrantedConnector("'series'"),
            status: "Complete",
            expected: Labelled::As("connector series"),
        },
    ]
}

/// The query one row sends.
fn query_of(row: &Row, ungranted: &str, elsewhere: &str, granted: &str) -> Value {
    let mut query = match row.reads {
        Reads::UnlinkedAccount => json!({
            "Id": row.id,
            "AccountId": UNLINKED_ACCOUNT,
            "MetricStat": {
                "Metric": {"Namespace": NAMESPACE, "MetricName": METRIC},
                "Period": 60,
                "Stat": "Sum",
            },
            "ReturnData": true,
        }),
        Reads::UngrantedConnector | Reads::ConnectorGrantedElsewhere => {
            let function = match row.reads {
                Reads::ConnectorGrantedElsewhere => elsewhere,
                _ => ungranted,
            };
            json!({
                "Id": row.id,
                "Expression": format!("LAMBDA('{function}', 'series')"),
                "Period": 60,
                "ReturnData": true,
            })
        }
        Reads::GrantedConnector(arguments) => json!({
            "Id": row.id,
            "Expression": format!("LAMBDA('{granted}', {arguments})"),
            "Period": 60,
            "ReturnData": true,
        }),
    };
    if let (Some(label), Value::Object(members)) = (row.label, &mut query) {
        members.insert("Label".to_string(), json!(label));
    }
    query
}

/// One result of an answer, by the `Id` of the query that asked for it.
fn result_for(body: &Value, id: &str) -> Value {
    body.get("MetricDataResults")
        .and_then(Value::as_array)
        .and_then(|results| {
            results
                .iter()
                .find(|result| result.get("Id").and_then(Value::as_str) == Some(id))
        })
        .cloned()
        .unwrap_or_else(|| panic!("expected a result for the query {id:?}, got {body}"))
}

/// RULE: a result is labelled exactly when a data source ran for its query, and unlabelled when
/// this service refused the read itself — whatever modelled status either result ends up
/// carrying.
#[tokio::test]
async fn a_result_is_labelled_exactly_when_a_source_ran_for_its_query() {
    let emulator = emulator_with_lambda();
    let base = base_time();
    let own_account = ::emulator_server::emulator_account_id().to_string();

    // One connector per way the invocation is decided, all read by the same request.
    let ungranted = "label-provenance-ungranted";
    create_connector(&emulator, "the ungranted connector", ungranted).await;
    until_active(&emulator, "the ungranted connector", ungranted).await;

    let elsewhere = "label-provenance-granted-elsewhere";
    create_connector(&emulator, "the connector granted elsewhere", elsewhere).await;
    grant_data_source(
        &emulator,
        "the connector granted elsewhere",
        elsewhere,
        Some("210987654321"),
    )
    .await;
    until_active(&emulator, "the connector granted elsewhere", elsewhere).await;

    let granted = "label-provenance-granted";
    create_connector(&emulator, "the granted connector", granted).await;
    grant_data_source(
        &emulator,
        "the granted connector",
        granted,
        Some(own_account.as_str()),
    )
    .await;
    until_active(&emulator, "the granted connector", granted).await;

    let rows = rows();
    let queries: Vec<Value> = rows
        .iter()
        .map(|row| query_of(row, ungranted, elsewhere, granted))
        .collect();
    let (status, body) = read(&emulator, base, Value::Array(queries)).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from GetMetricData, got {status} with {body}"
    );

    for row in &rows {
        let result = result_for(&body, row.id);
        assert_eq!(
            result.get("StatusCode").and_then(Value::as_str),
            Some(row.status),
            "case {:?}: expected the StatusCode {:?}, got {result}",
            row.case,
            row.status
        );
        let found = result.get("Label");
        match row.expected {
            Labelled::Not => assert!(
                found.is_none_or(Value::is_null),
                "case {:?}: a result no data source ran for carries no Label, got {found:?} in \
                 {result}",
                row.case
            ),
            Labelled::As(label) => assert_eq!(
                found.and_then(Value::as_str),
                Some(label),
                "case {:?}: expected the Label {label:?}, got {found:?} in {result}",
                row.case
            ),
        }
        // Only the row that was served carries values at all: every other row reports a query
        // whose data never came back, labelled or not, so the label is not standing in for data.
        let values = result
            .get("Values")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let expected_values = if row.status == "Complete" {
            vec![json!(1.0), json!(2.0)]
        } else {
            Vec::new()
        };
        assert_eq!(
            values, expected_values,
            "case {:?}: expected the values {expected_values:?}, got {values:?} in {result}",
            row.case
        );
    }

    // A read only reports: the same request answers the same the second time.
    let repeated: Vec<Value> = rows
        .iter()
        .map(|row| query_of(row, ungranted, elsewhere, granted))
        .collect();
    let (again_status, again) = read(&emulator, base, Value::Array(repeated)).await;
    assert_eq!(
        again_status, 200,
        "expected HTTP 200 on the second read, got {again_status} with {again}"
    );
    for row in &rows {
        assert_eq!(
            result_for(&again, row.id),
            result_for(&body, row.id),
            "case {:?}: a read answers the same twice, got {again}",
            row.case
        );
    }
}
