// SPDX-License-Identifier: CC0-1.0

//! What a `GetMetricData` result carries for a query whose data could not be READ AT ALL,
//! whatever withheld it.
//!
//! Driven end to end over the wire through the real `MultiServiceRouter` with CloudWatch and AWS
//! Lambda on one engine, so what is asserted is what a client sees on the results of one answer.
//!
//! The RULE asserted: a `MetricDataResult` whose `StatusCode` is `Forbidden` — the one modelled
//! status that reports a read the caller was not allowed, where `Complete` and `PartialData` say
//! how much of the range came back and `InternalError` a failure to retry
//! (`smithy_query(query="shape",shape="StatusCode")`) — carries NO `Label`, because "the
//! human-readable label associated with the data"
//! (`smithy_query(query="shape",shape="MetricDataResult")`) is the name of data that was served
//! and a refused query served none. The result still carries the `Id` of the query it answers and
//! the `Messages` that say why, so a client can tell WHICH of its queries was refused and what to
//! repair.
//!
//! The rows span what the rule generalises over: WHAT withheld the data — a Lambda data source
//! this service may not invoke, and a query naming an account the caller's own is not linked to,
//! the two independent refusals a single result can report — and whether the request asked for a
//! `Label` of its own, plainly or as a dynamic label. The SERVED query of the same request is the
//! control: it carries the label its series came back under, so a refused result's missing label
//! is its own query's answer rather than something the whole request lost.

use serde_json::{json, Value};

use crate::lambda_alarm_actions::{emulator_with_lambda, until_active};
use crate::metric_data_source_queries::{base_time, create_connector, grant_data_source, read};

/// The modelled `StatusCode` a refused result carries.
const FORBIDDEN: &str = "Forbidden";

/// The modelled `StatusCode` the control result carries: "all data points in the requested time
/// range were returned".
const COMPLETE: &str = "Complete";

/// The label the shared connector fixture gives the series it serves for the `series` mode, which
/// is what the control query's result is reported under.
const SERVED_LABEL: &str = "connector series";

/// The namespace and metric the account-scoped row reads. Nothing is published under them: the
/// refusal is decided by the account the query names, before any series of it is read.
const NAMESPACE: &str = "Custom/RefusedResultLabel";
/// See [`NAMESPACE`].
const METRIC: &str = "Load";

/// An account id that is not this endpoint's own, so the query naming it reads an account the
/// caller's is not linked to.
const UNLINKED_ACCOUNT: &str = "111122223333";

/// WHAT withheld a query's data.
#[derive(Debug, Clone, Copy)]
enum Withheld {
    /// The Lambda data source a `LAMBDA()` call names grants this service's invocation nothing,
    /// so the connector is not invoked at all.
    Connector,
    /// The query names an account the caller's own is not linked to read.
    Account,
}

/// One refused query of the request.
#[derive(Debug)]
struct Row {
    /// What the row is called in the assertions it drives.
    case: &'static str,
    /// The `Id` the request gives the query, which is how its result is found.
    id: &'static str,
    /// The `Label` the request asks for, when the row asks for one.
    label: Option<&'static str>,
    /// What withheld this query's data.
    withheld: Withheld,
}

/// The rows, one per form the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a withheld connector, no label asked for",
            id: "sourceBare",
            label: None,
            withheld: Withheld::Connector,
        },
        Row {
            case: "a withheld connector, the request asking for a label of its own",
            id: "sourceLabelled",
            label: Some("orders per minute"),
            withheld: Withheld::Connector,
        },
        Row {
            case: "a withheld connector, the request asking for a dynamic label",
            id: "sourceDynamic",
            label: Some("${PROP('MetricName')} at ${MAX}"),
            withheld: Withheld::Connector,
        },
        Row {
            case: "an unlinked account, no label asked for",
            id: "accountBare",
            label: None,
            withheld: Withheld::Account,
        },
        Row {
            case: "an unlinked account, the request asking for a label of its own",
            id: "accountLabelled",
            label: Some("load elsewhere"),
            withheld: Withheld::Account,
        },
    ]
}

/// The query one row sends: the `LAMBDA()` call on the connector that grants nothing, or the
/// `MetricStat` naming the unlinked account, under the row's own `Id` and `Label`.
fn query_of(row: &Row, withheld_connector: &str) -> Value {
    let mut query = match row.withheld {
        Withheld::Connector => json!({
            "Id": row.id,
            "Expression": format!("LAMBDA('{withheld_connector}', 'series')"),
            "Period": 60,
            "ReturnData": true,
        }),
        Withheld::Account => json!({
            "Id": row.id,
            "AccountId": UNLINKED_ACCOUNT,
            "MetricStat": {
                "Metric": {"Namespace": NAMESPACE, "MetricName": METRIC},
                "Period": 60,
                "Stat": "Sum",
            },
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

/// The `Code`s one result's `Messages` carry, in the order the answer listed them.
fn message_codes(result: &Value) -> Vec<String> {
    result
        .get("Messages")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|message| {
            message
                .get("Code")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// RULE: a result that reports a refusal rather than data carries no `Label`, whatever withheld
/// that data, while the result of a query that WAS served carries the label its series came back
/// under.
#[tokio::test]
async fn a_refused_result_carries_no_label_whatever_withheld_its_data() {
    let emulator = emulator_with_lambda();
    let base = base_time();
    let own_account = ::emulator_server::emulator_account_id().to_string();

    // One connector granting this service's invocation nothing, and one granting it — read in
    // the same request, so the two answers are the same request's.
    let withheld = "refused-label-connector-withheld";
    create_connector(&emulator, "the withheld connector", withheld).await;
    until_active(&emulator, "the withheld connector", withheld).await;

    let granted = "refused-label-connector-granted";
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
    let mut queries: Vec<Value> = rows.iter().map(|row| query_of(row, withheld)).collect();
    queries.push(json!({
        "Id": "served",
        "Expression": format!("LAMBDA('{granted}', 'series')"),
        "Period": 60,
        "ReturnData": true,
    }));

    let (status, body) = read(&emulator, base, Value::Array(queries)).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from GetMetricData, got {status} with {body}"
    );

    for row in &rows {
        let refused = result_for(&body, row.id);
        assert_eq!(
            refused.get("StatusCode").and_then(Value::as_str),
            Some(FORBIDDEN),
            "case {:?}: expected the StatusCode {FORBIDDEN:?}, got {refused}",
            row.case
        );
        let labelled = refused.get("Label");
        assert!(
            labelled.is_none_or(Value::is_null),
            "case {:?}: a refused result carries no Label, got {labelled:?} in {refused}",
            row.case
        );
        for member in ["Timestamps", "Values"] {
            let listed = refused
                .get(member)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            assert!(
                listed.is_empty(),
                "case {:?}: a refused result carries no {member}, got {listed:?} in {refused}",
                row.case
            );
        }
        // WHY nothing was served is still reported, under the refusing status's own code, so the
        // missing label is not the only thing a client has to go on.
        let codes = message_codes(&refused);
        assert_eq!(
            codes,
            vec![FORBIDDEN.to_string()],
            "case {:?}: expected one message under the code {FORBIDDEN:?}, got {codes:?} in \
             {refused}",
            row.case
        );
    }

    // The control: the query whose connector admitted the invocation is answered, with the label
    // its series came back under.
    let served = result_for(&body, "served");
    assert_eq!(
        served.get("StatusCode").and_then(Value::as_str),
        Some(COMPLETE),
        "case \"the served query\": expected the StatusCode {COMPLETE:?}, got {served}"
    );
    assert_eq!(
        served.get("Label").and_then(Value::as_str),
        Some(SERVED_LABEL),
        "case \"the served query\": expected the Label {SERVED_LABEL:?}, got {served}"
    );
    assert_eq!(
        served.get("Values"),
        Some(&json!([1.0, 2.0])),
        "case \"the served query\": expected the series the connector served, got {served}"
    );
}
