// SPDX-License-Identifier: CC0-1.0

//! A target-tracking policy whose customized metric specification is a metric-math QUERY SET.
//!
//! "The metrics to include in the target tracking scaling policy, as a metric data query. This
//! can include both raw metric and metric math expressions"
//! (`CustomizedMetricSpecification$Metrics`): such a specification names its signal as a set of
//! queries rather than as one namespace/metric-name series, and exactly one of those queries
//! returns the data the policy is based on — "specify `true` for this value for only the final
//! math expression that the metric specification is based on. You must specify `false` for
//! `ReturnData` for all the other metrics and expressions", with the default for a query that
//! says nothing being `true` (`TargetTrackingMetricDataQuery$ReturnData`).
//!
//! So a set naming exactly one result is ACCEPTED and mints the policy's pair of alarms over
//! those same queries, and a set naming none or several is refused: the alarms a
//! target-tracking policy IS cannot be created over it, which is the modelled
//! `FailedResourceAccessException` (client, HTTP 400).
//!
//! The rows span the shapes a query set takes — one raw metric, a raw metric with an
//! expression over it, several raw metrics with one expression — and both ways the returned
//! count can be wrong.

use serde_json::{json, Value};

use super::emulator::{alarm_kinds, error_code, error_message, Emulator};

/// A customized metric is a signal a service scales from only where its capacity can be driven
/// by an arbitrary series; an ECS service is such a resource.
const DIMENSION: &str = "ecs:service:DesiredCount";

/// The customer's own series the queries read.
const NAMESPACE: &str = "sim2real/behavioral";

/// The period, in seconds, each query of a policy's alarms is evaluated on.
const QUERY_PERIOD: i64 = 60;

/// One query of a set, as the request carries it.
fn metric_query(id: &str, metric_name: &str, return_data: Option<bool>) -> Value {
    let mut query = json!({
        "Id": id,
        "MetricStat": {
            "Metric": {
                "Namespace": NAMESPACE,
                "MetricName": metric_name,
                "Dimensions": [{"Name": "Queue", "Value": "orders"}],
            },
            "Stat": "Sum",
        },
    });
    if let Some(returns) = return_data {
        query["ReturnData"] = json!(returns);
    }
    query
}

/// One expression query, which computes over the queries named by id.
fn expression_query(id: &str, expression: &str, return_data: Option<bool>) -> Value {
    let mut query = json!({"Id": id, "Expression": expression});
    if let Some(returns) = return_data {
        query["ReturnData"] = json!(returns);
    }
    query
}

/// One row of the query-set table.
struct QueryRow {
    case: &'static str,
    /// The policy name the row puts, which is what the refusal names.
    policy_name: &'static str,
    /// The `Metrics` list, built per row.
    queries: fn() -> Vec<Value>,
    /// Whether the set names exactly one result, and so is accepted.
    accepted: bool,
}

/// The table: the shapes a query set takes, and both ways its returned count can be wrong.
const QUERY_TABLE: &[QueryRow] = &[
    QueryRow {
        case: "one raw metric that says nothing about ReturnData",
        policy_name: "raw-default",
        queries: || vec![metric_query("m1", "Backlog", None)],
        accepted: true,
    },
    QueryRow {
        case: "one raw metric that returns data explicitly",
        policy_name: "raw-explicit",
        queries: || vec![metric_query("m1", "Backlog", Some(true))],
        accepted: true,
    },
    QueryRow {
        case: "a raw metric with the expression over it returning",
        policy_name: "expression-over-one",
        queries: || {
            vec![
                metric_query("m1", "Backlog", Some(false)),
                expression_query("e1", "m1 / 2", Some(true)),
            ]
        },
        accepted: true,
    },
    QueryRow {
        case: "two raw metrics joined by one returned expression",
        policy_name: "expression-over-two",
        queries: || {
            vec![
                metric_query("m1", "Backlog", Some(false)),
                metric_query("m2", "Workers", Some(false)),
                expression_query("e1", "m1 / m2", Some(true)),
            ]
        },
        accepted: true,
    },
    QueryRow {
        case: "no query returning data at all",
        policy_name: "none-returned",
        queries: || {
            vec![
                metric_query("m1", "Backlog", Some(false)),
                expression_query("e1", "m1 / 2", Some(false)),
            ]
        },
        accepted: false,
    },
    QueryRow {
        case: "two queries returning data",
        policy_name: "two-returned",
        queries: || {
            vec![
                metric_query("m1", "Backlog", Some(true)),
                expression_query("e1", "m1 / 2", Some(true)),
            ]
        },
        accepted: false,
    },
    QueryRow {
        case: "two raw metrics neither of which withholds its data",
        policy_name: "two-defaults",
        queries: || {
            vec![
                metric_query("m1", "Backlog", None),
                metric_query("m2", "Workers", None),
            ]
        },
        accepted: false,
    },
];

/// How the service states a query set the policy's alarms cannot be created over: fixed text,
/// with the policy name taken from the request and CloudWatch's own reason behind it.
fn alarm_creation_failure(policy_name: &str) -> String {
    format!(
        "Unable to create alarms for scaling policy {policy_name} due to reason: Exactly one \
         element of the metrics list should return data."
    )
}

#[tokio::test]
async fn a_metric_math_policy_needs_exactly_one_returned_query() {
    for row in QUERY_TABLE {
        let case = row.case;
        let emulator = Emulator::empty();
        let target = emulator.given_target(DIMENSION, 1, 20).await;
        let queries = (row.queries)();

        let mut request = target.clone();
        request["PolicyName"] = json!(row.policy_name);
        request["PolicyType"] = json!("TargetTrackingScaling");
        request["TargetTrackingScalingPolicyConfiguration"] = json!({
            "TargetValue": 100.0,
            "CustomizedMetricSpecification": {"Metrics": queries.clone()},
        });
        let (status, body) = emulator.call("PutScalingPolicy", request).await;

        if !row.accepted {
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "FailedResourceAccessException",
                "case {case:?}: expected a FailedResourceAccessException, got {body:?}"
            );
            let expected = alarm_creation_failure(row.policy_name);
            let message = error_message(&body);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            // A refused policy is not stored, so the target carries none and no alarm was
            // minted for one.
            let (status, listed) = emulator
                .call("DescribeScalingPolicies", target.clone())
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected DescribeScalingPolicies to answer 200, got {listed:?}"
            );
            assert_eq!(
                listed["ScalingPolicies"].as_array().map(Vec::len),
                Some(0),
                "case {case:?}: expected a refused policy to be stored nowhere, got {listed:?}"
            );
            assert!(
                emulator.target_tracking_alarms().await.is_empty(),
                "case {case:?}: expected a refused policy to mint no alarm"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} {body:?}"
        );
        // A query set is already the quantity the target names, so there is no
        // provisioned-capacity pair: one alarm per scaling direction, over the same queries.
        let alarms = emulator.target_tracking_alarms().await;
        assert_eq!(
            alarm_kinds(&alarms),
            vec!["AlarmHigh".to_string(), "AlarmLow".to_string()],
            "case {case:?}: expected a high and a low alarm, got {alarms:?}"
        );
        assert_eq!(
            body["Alarms"].as_array().map(Vec::len),
            Some(2),
            "case {case:?}: expected the answer to report both alarms, got {body:?}"
        );
        for alarm in &alarms {
            let reported = alarm["Metrics"].as_array().cloned().unwrap_or_default();
            assert_eq!(
                reported.len(),
                queries.len(),
                "case {case:?}: expected the alarm to watch every query, got {alarm:?}"
            );
            for (query, carried) in queries.iter().zip(reported.iter()) {
                assert_eq!(
                    carried["Id"], query["Id"],
                    "case {case:?}: expected the query ids in order, got {reported:?}"
                );
                assert_eq!(
                    carried["Expression"], query["Expression"],
                    "case {case:?}: expected the query's expression, got {carried:?}"
                );
                assert_eq!(
                    carried["ReturnData"], query["ReturnData"],
                    "case {case:?}: expected the query's ReturnData, got {carried:?}"
                );
                if let Some(stat) = query["MetricStat"].as_object() {
                    assert_eq!(
                        carried["MetricStat"]["Metric"], stat["Metric"],
                        "case {case:?}: expected the query's series, got {carried:?}"
                    );
                    assert_eq!(
                        carried["MetricStat"]["Stat"], stat["Stat"],
                        "case {case:?}: expected the query's statistic, got {carried:?}"
                    );
                    assert_eq!(
                        carried["MetricStat"]["Period"].as_i64(),
                        Some(QUERY_PERIOD),
                        "case {case:?}: expected each series to be read at {QUERY_PERIOD}s, got \
                         {carried:?}"
                    );
                }
            }
            // An alarm over a query set names no single series of its own.
            for absent in ["Namespace", "MetricName", "Statistic"] {
                assert!(
                    alarm[absent].is_null(),
                    "case {case:?}: expected no {absent} on a query-set alarm, got {alarm:?}"
                );
            }
        }

        // And the policy reads back with the query set it was put with.
        let (status, listed) = emulator
            .call("DescribeScalingPolicies", target.clone())
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeScalingPolicies to answer 200, got {listed:?}"
        );
        let policies = listed["ScalingPolicies"].as_array().cloned().unwrap_or_default();
        let stored = policies
            .iter()
            .find(|policy| policy["PolicyName"] == json!(row.policy_name))
            .unwrap_or_else(|| panic!("case {case:?}: expected the policy to be reported: {listed:?}"));
        assert_eq!(
            stored["TargetTrackingScalingPolicyConfiguration"]["CustomizedMetricSpecification"]
                ["Metrics"],
            json!(queries),
            "case {case:?}: expected the stored query set to read back, got {stored:?}"
        );
        assert_eq!(
            stored["Alarms"].as_array().map(Vec::len),
            Some(2),
            "case {case:?}: expected the policy to report its two alarms, got {stored:?}"
        );
    }
}

#[tokio::test]
async fn two_policies_may_track_two_different_query_sets_on_one_target() {
    let emulator = Emulator::empty();
    let target = emulator.given_target(DIMENSION, 1, 20).await;

    // Two policies whose query sets compute DIFFERENT signals are two metrics, so both stand;
    // a second policy over the SAME set would be a second policy on one metric.
    for (case, policy_name, metric_name, expected_status) in [
        ("the first query set", "backlog", "Backlog", 200),
        ("another query set", "latency", "Latency", 200),
        ("the first query set again", "backlog-again", "Backlog", 400),
    ] {
        let mut request = target.clone();
        request["PolicyName"] = json!(policy_name);
        request["PolicyType"] = json!("TargetTrackingScaling");
        request["TargetTrackingScalingPolicyConfiguration"] = json!({
            "TargetValue": 100.0,
            "CustomizedMetricSpecification": {
                "Metrics": [metric_query("m1", metric_name, None)],
            },
        });
        let (status, body) = emulator.call("PutScalingPolicy", request).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} {body:?}"
        );
    }
}
