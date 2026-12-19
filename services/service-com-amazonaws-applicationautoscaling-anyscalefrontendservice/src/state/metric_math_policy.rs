// SPDX-License-Identifier: CC0-1.0

//! The METRIC MATH a target-tracking policy may track instead of one named series.
//!
//! "The metrics to include in the target tracking scaling policy, as a metric data query.
//! This can include both raw metric and metric math expressions"
//! (`CustomizedMetricSpecification$Metrics`): such a specification names no single
//! namespace/metric-name series at all — it names a QUERY SET, whose final expression is the
//! signal the policy tracks.
//!
//! Three things follow from that, and all three live here so the one reading of a query set
//! serves them all:
//!
//! * the set has to name exactly one result. "If you use any math expressions, specify `true`
//!   for this value for only the final math expression that the metric specification is based
//!   on. You must specify `false` for `ReturnData` for all the other metrics and expressions
//!   used in the metric specification" (`TargetTrackingMetricDataQuery$ReturnData`, whose
//!   default is `true`) — a set with no returned query names no signal, and one with two names
//!   two, so neither can drive a control loop;
//! * the alarms the policy mints watch the QUERIES rather than a series: CloudWatch takes the
//!   same query set on the alarm it evaluates ("use the `Metrics` parameter to create an alarm
//!   based on a metric math expression"), so the pair is minted over those queries;
//! * what the returned query measures is already the quantity the policy's `TargetValue`
//!   names — an expression's value is whatever it computes, not a count of capacity units
//!   consumed over a period — so the capacity its control loop asks for is the inverse-
//!   proportional one (`super::target_tracking_capacity`).

use crate::ops::types::{
    CustomizedMetricSpecification, TargetTrackingMetricDataQuery,
    TargetTrackingScalingPolicyConfiguration,
};

/// The period, in seconds, the queries of a policy's alarms are evaluated on.
///
/// A query set states no period of its own (`TargetTrackingMetricStat` carries `Metric`,
/// `Stat` and `Unit` and no period), so the alarms watch it on CloudWatch's own standard
/// resolution, the same one a customised single-series specification is watched on.
pub const QUERY_PERIOD_SECS: i32 = 60;

/// The query set `config` tracks, or `None` for a configuration that tracks a named series
/// or nothing at all.
///
/// A customised specification carrying a non-empty `Metrics` list IS a metric-math
/// specification: `Metrics` and the `MetricName`/`Namespace` pair are two ways of describing
/// the signal, and the queries are what this service reads when the list is there.
pub fn tracked_queries(
    config: &TargetTrackingScalingPolicyConfiguration,
) -> Option<&[TargetTrackingMetricDataQuery]> {
    config
        .customized_metric_specification
        .as_ref()
        .and_then(queries_of)
}

/// The same reading, for the specification alone.
pub fn queries_of(
    specification: &CustomizedMetricSpecification,
) -> Option<&[TargetTrackingMetricDataQuery]> {
    specification
        .metrics
        .as_deref()
        .filter(|queries| !queries.is_empty())
}

/// Whether one query of a set RETURNS the data the specification is based on.
///
/// "If you are only retrieving metrics and not performing any math expressions, do not
/// specify anything for `ReturnData`. This sets it to its default (`true`)" — so a query that
/// says nothing returns data.
pub fn returns_data(query: &TargetTrackingMetricDataQuery) -> bool {
    query.return_data.unwrap_or(true)
}

/// How many queries of `queries` return data, which has to be exactly one.
pub fn returned_query_count(queries: &[TargetTrackingMetricDataQuery]) -> usize {
    queries.iter().filter(|query| returns_data(query)).count()
}

/// Whether a query set names exactly one signal, which is what a policy can track.
pub fn names_one_returned_query(queries: &[TargetTrackingMetricDataQuery]) -> bool {
    returned_query_count(queries) == 1
}

/// How the service states a query set that does not name exactly one signal.
///
/// The alarms a target-tracking policy IS cannot be created over such a set, so the refusal
/// is the one Application Auto Scaling relays when CloudWatch will not create them: the
/// policy it was creating alarms for, and CloudWatch's own reason.
pub fn alarm_creation_failed_message(policy_name: &str, reason: &str) -> String {
    format!("Unable to create alarms for scaling policy {policy_name} due to reason: {reason}")
}

/// CloudWatch's reason for refusing an alarm whose query set does not return exactly one
/// series: the alarm grades ONE value, so the set has to compute one.
pub const ONE_RETURNED_QUERY_REASON: &str =
    "Exactly one element of the metrics list should return data.";

/// The query set as a comparable key, for telling two policies' tracked signals apart
/// ([`super::metric_signature`]).
///
/// Every part of a query that decides WHICH signal it computes is in the key — its id, the
/// expression or the series and statistic it names, and whether it is the returned one — so
/// two policies tracking the same query set collide and two tracking different ones do not.
/// The queries are keyed in the order the request carried them, since an expression refers to
/// the others by id rather than by position.
pub fn queries_signature(queries: &[TargetTrackingMetricDataQuery]) -> String {
    queries
        .iter()
        .map(|query| {
            let stat = query.metric_stat.as_ref();
            let metric = stat.map(|stat| &stat.metric);
            let dimensions: Vec<String> = metric
                .and_then(|metric| metric.dimensions.as_deref())
                .unwrap_or_default()
                .iter()
                .map(|dimension| format!("{}={}", dimension.name, dimension.value))
                .collect();
            format!(
                "{}={}|{}|{}|{}|{}|{}",
                query.id,
                query.expression.as_deref().unwrap_or_default(),
                metric
                    .and_then(|metric| metric.namespace.as_deref())
                    .unwrap_or_default(),
                metric
                    .and_then(|metric| metric.metric_name.as_deref())
                    .unwrap_or_default(),
                stat.map(|stat| stat.stat.as_str()).unwrap_or_default(),
                dimensions.join(","),
                returns_data(query)
            )
        })
        .collect::<Vec<String>>()
        .join("\u{1e}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{TargetTrackingMetric, TargetTrackingMetricStat};

    /// A query of `id` that returns data when `return_data` says so.
    fn query(id: &str, return_data: Option<bool>) -> TargetTrackingMetricDataQuery {
        TargetTrackingMetricDataQuery {
            id: id.to_string(),
            expression: None,
            label: None,
            metric_stat: Some(TargetTrackingMetricStat {
                metric: TargetTrackingMetric {
                    namespace: Some("my-namespace".to_string()),
                    metric_name: Some("Requests".to_string()),
                    dimensions: None,
                },
                stat: "Average".to_string(),
                unit: None,
            }),
            return_data,
        }
    }

    /// RULE: a query set names one signal exactly when ONE of its queries returns data, and a
    /// query that says nothing about `ReturnData` returns it.
    #[test]
    fn a_query_set_names_one_signal_when_one_query_returns_data() {
        /// (case, the `ReturnData` of each query, how many return data)
        type Row<'a> = (&'a str, &'a [Option<bool>], usize);
        let rows: &[Row<'_>] = &[
            ("one query saying nothing", &[None], 1),
            ("one query returning data", &[Some(true)], 1),
            ("one query returning none", &[Some(false)], 0),
            ("a query and an expression", &[Some(false), Some(true)], 1),
            ("two returned queries", &[Some(true), Some(true)], 2),
            ("two queries saying nothing", &[None, None], 2),
            ("no returned query at all", &[Some(false), Some(false)], 0),
            ("an empty set", &[], 0),
        ];
        for (case, flags, expected) in rows {
            let queries: Vec<TargetTrackingMetricDataQuery> = flags
                .iter()
                .enumerate()
                .map(|(index, flag)| query(&format!("m{index}"), *flag))
                .collect();
            let actual = returned_query_count(&queries);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected} returned queries, got {actual}"
            );
            assert_eq!(
                names_one_returned_query(&queries),
                *expected == 1,
                "case {case:?}: expected one-signal {}, got {}",
                *expected == 1,
                names_one_returned_query(&queries)
            );
        }
    }

    /// RULE: two query sets have the same signature exactly when they compute the same signal.
    #[test]
    fn a_query_sets_signature_is_the_signal_it_computes() {
        let one = vec![query("m1", None)];
        let same = vec![query("m1", None)];
        let renamed = vec![query("m2", None)];
        let withheld = vec![query("m1", Some(false))];
        assert_eq!(
            queries_signature(&one),
            queries_signature(&same),
            "case \"the same set twice\": expected one signature"
        );
        for (case, other) in [("a renamed query", renamed), ("a withheld query", withheld)] {
            assert_ne!(
                queries_signature(&one),
                queries_signature(&other),
                "case {case:?}: expected a different signature"
            );
        }
    }
}
