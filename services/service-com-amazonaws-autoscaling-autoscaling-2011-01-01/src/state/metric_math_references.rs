// SPDX-License-Identifier: CC0-1.0

//! The ids a scaling policy's metric-math `Expression` refers to, and the refusal of a policy
//! whose expression names one its own metric specification does not define.
//!
//! # The rule this module implements
//!
//! A metric specification of a scaling policy may be METRIC MATH rather than one named series:
//! each entry of its array carries an `Id`, "a short name that identifies the object's results
//! […] If you are performing math expressions on this set of data, this name represents that
//! data and can serve as a variable in the mathematical expression", and either the data to
//! retrieve or an `Expression`, "the math expression to perform on the returned data […] This
//! expression can use the `Id` of the other metrics to refer to those metrics, and can also use
//! the `Id` of other expressions to use the result of those expressions"
//! (`smithy_query(query="shape",shape="MetricDataQuery")`; `TargetTrackingMetricDataQuery` states
//! the same two members for the other place a policy carries such an array).
//!
//! So the ids an expression may refer to are the ids of the queries of THE SAME metric
//! specification, and nothing else: an id no query of that array defines resolves to no data at
//! all, so the specification computes nothing and the policy could never scale on it. Such a put
//! is REFUSED — `ValidationError`, nothing stored, so no read of the group reports a policy whose
//! expression cannot be evaluated — rather than accepted as configuration that silently never
//! scales.
//!
//! The rule is about an ARRAY of metric data queries, so it holds wherever a policy carries one:
//! each of the three customized metric specifications of a predictive scaling policy
//! (`PredictiveScalingMetricSpecification`'s customized scaling, load and capacity metrics) and
//! the `Metrics` of a target-tracking policy's customized metric specification. One reading for
//! all of them, so two arrays of one request cannot be judged differently.
//!
//! # One reader of the language
//!
//! Which ids an expression refers to is read by the ONE parse of the metric math language this
//! workspace holds — the CloudWatch store's own
//! ([`cloudwatch::state::metric_math`]), the same one that EVALUATES such an
//! expression when the series behind the policy is resolved — so this crate grows no second
//! grammar and the two cannot disagree about what an expression names. The rule on top of it —
//! which reference of an expression the array does not define
//! ([`cloudwatch::state::metric_math::undefined_reference`]) — is that module's too, so the two
//! services that ask about one array read one answer.
//!
//! What each service REPORTS for such an array is its own: the service that owns the language
//! answers for the expression it was asked to evaluate, while this service refuses the PUT of a
//! policy with one sentence per metric specification ([`metric_data_query_problem_message`]) —
//! which specification could not be read, and the call to investigate it with, and nothing of what
//! the array stated.
//!
//! Two forms refer to no id of the array and are therefore not judged here: a Metrics Insights
//! query, which "can contain either a Metrics Insights query, or a metric math expression"
//! (`MetricDataQuery$Expression`) and names metrics by name rather than by the ids of other
//! queries, and an expression that parse cannot read at all — a value whose references are
//! unknown states no reference this service can resolve, so nothing is refused for it here and
//! the evaluation of the policy's series answers for it.
//!
//! # How much one request can ask for
//!
//! The work is one parse per query of one array, so the ARRAY is bounded before any of it is
//! parsed ([`MAX_METRIC_DATA_QUERIES`], the count the service that holds the metrics resolves such
//! an array under) and the ids are resolved through a set rather than by scanning the array per
//! reference — so the cost of a put is linear in what the request carries and bounded by that
//! count, and nothing of this service's state is locked while it is done (the caller checks this
//! before it takes the store's lock).

use std::collections::HashSet;

use ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801 as cloudwatch;

use crate::ops::types::{MetricDataQuery, TargetTrackingMetricDataQuery};

/// The most metric data queries ONE metric specification of a policy may carry.
///
/// The bound the SERIES behind the policy is resolved under by the service that holds the metrics
/// ([`cloudwatch::state::metric_query::MAX_RESOLVED_QUERIES`], the count that service's own reads
/// of such an array refuse past), so a specification carrying more queries than that names a
/// series no read of it could ever resolve. The member carries no modelled length, so the put
/// checks it — and it is checked BEFORE any query of the array is parsed, so how much work one
/// request can ask of this service is bounded by it.
pub const MAX_METRIC_DATA_QUERIES: usize =
    cloudwatch::state::metric_query::MAX_RESOLVED_QUERIES;

/// The sentence a put whose metric specification carries more than [`MAX_METRIC_DATA_QUERIES`]
/// queries is refused with: the one sentence this service states for a list member past the bound
/// it has to satisfy ([`super::too_many_items_message`]), naming the member by the wire path the
/// configuration carries it at.
#[must_use]
pub fn too_many_metric_data_queries_message(count: usize, member: &str) -> String {
    super::too_many_items_message(count, member, MAX_METRIC_DATA_QUERIES)
}

/// One entry of a metric data query array, reduced to the two members this rule reads: the `Id`
/// it defines, and the `Expression` it carries if it is metric math.
///
/// The two shapes a policy carries such an array in state the same two members, so both are read
/// through this ([`of_metric_data_queries`], [`of_target_tracking_queries`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NamedQuery<'a> {
    /// The `Id` this entry defines, which another entry's expression may refer to.
    pub id: &'a str,
    /// The `Expression` this entry performs, where it performs one.
    pub expression: Option<&'a str>,
}

/// One reference an expression makes that the array it belongs to does not define.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndefinedReference {
    /// The `Id` of the query whose expression made the reference.
    pub query_id: String,
    /// The id that expression referred to, which no query of the same array defines.
    pub referenced_id: String,
}

/// Every entry of a predictive scaling metric specification's array, as this rule reads one.
#[must_use]
pub fn of_metric_data_queries(queries: &[MetricDataQuery]) -> Vec<NamedQuery<'_>> {
    queries
        .iter()
        .map(|query| NamedQuery {
            id: query.id.as_str(),
            expression: query.expression.as_deref(),
        })
        .collect()
}

/// Every entry of a target-tracking customized metric specification's array, read the same way.
#[must_use]
pub fn of_target_tracking_queries(
    queries: &[TargetTrackingMetricDataQuery],
) -> Vec<NamedQuery<'_>> {
    queries
        .iter()
        .map(|query| NamedQuery {
            id: query.id.as_str(),
            expression: query.expression.as_deref(),
        })
        .collect()
}

/// The FIRST reference the expressions of `queries` make that no query of `queries` defines, or
/// `None` when every reference resolves inside the array.
///
/// The queries are read in the order the request wrote them, and WHICH ids one expression refers
/// to that the array does not define is the language's own reading of it
/// ([`cloudwatch::state::metric_math::undefined_reference`]) — the same reading the service that
/// owns the language asks of the array an alarm is built on — so a request carrying several faults
/// is told about the first one and no second rule is grown here.
#[must_use]
pub fn undefined_reference(queries: &[NamedQuery<'_>]) -> Option<UndefinedReference> {
    let defined: HashSet<&str> = queries.iter().map(|query| query.id).collect();
    for query in queries {
        let Some(expression) = query.expression else {
            continue;
        };
        // A Metrics Insights query refers to no id of the array; see this module's own
        // documentation.
        if cloudwatch::state::metric_math::is_metrics_insights_query(expression) {
            continue;
        }
        let Ok(parsed) = cloudwatch::state::metric_math::parse(expression) else {
            continue;
        };
        if let Some(referenced_id) =
            cloudwatch::state::metric_math::undefined_reference(&parsed, &defined)
        {
            return Some(UndefinedReference {
                query_id: query.id.to_string(),
                referenced_id,
            });
        }
    }
    None
}

/// WHICH metric specification of a policy an array of metric data queries belongs to, as the
/// sentence a refusal of that array names it.
///
/// This service words one sentence per metric specification, so the specification is what the
/// refusal carries rather than anything the request wrote
/// ([`metric_data_query_problem_message`]). Each name is the specification the model names
/// (`PredictiveScalingMetricSpecification`'s customized scaling, load and capacity metrics, and a
/// target-tracking configuration's customized metric), read without the trailing `specification`
/// the sentence leaves off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetricSpecification {
    /// A predictive policy's `CustomizedCapacityMetricSpecification`.
    CustomizedCapacity,
    /// Its `CustomizedLoadMetricSpecification`.
    CustomizedLoad,
    /// Its `CustomizedScalingMetricSpecification`.
    CustomizedScaling,
    /// A target-tracking configuration's `CustomizedMetricSpecification`.
    Customized,
}

impl MetricSpecification {
    /// The specification as the refusal of its array names it.
    #[must_use]
    pub const fn stated_name(self) -> &'static str {
        match self {
            Self::CustomizedCapacity => "customized capacity metric",
            Self::CustomizedLoad => "customized load metric",
            Self::CustomizedScaling => "customized scaling metric",
            Self::Customized => "customized metric",
        }
    }
}

/// The sentence a put whose metric math does not resolve against its own specification is refused
/// with: WHICH specification carried the array that could not be read, and the call the caller
/// investigates it with.
///
/// Fixed text around nothing of the request: what the array stated — the `Id` of the query whose
/// expression made the reference, and the id it could not resolve — is deliberately NOT named, so
/// a caller keying on the refusal reads one sentence per specification however the array was
/// written. The language this service reads such an array with is CloudWatch's own, and so is the
/// call this sentence hands the caller to resolve the array with.
#[must_use]
pub fn metric_data_query_problem_message(specification: MetricSpecification) -> String {
    format!(
        "The MetricDataQuery object for the {} has a problem or incorrect syntax. Verify that the \
         object is valid by using the CloudWatch GetMetricData API to investigate the issue and \
         try again.",
        specification.stated_name()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One query that retrieves a metric: the entry an expression refers to.
    fn retrieved(id: &str) -> MetricDataQuery {
        MetricDataQuery {
            id: id.to_string(),
            expression: None,
            metric_stat: None,
            label: None,
            return_data: Some(false),
        }
    }

    /// One query that performs `expression`.
    fn computed(id: &str, expression: &str) -> MetricDataQuery {
        MetricDataQuery {
            id: id.to_string(),
            expression: Some(expression.to_string()),
            metric_stat: None,
            label: None,
            return_data: Some(true),
        }
    }

    /// RULE: every id an `Expression` refers to has to be defined by a query of the SAME array;
    /// one that is not is reported, naming the query that referred to it.
    ///
    /// The rows differ along what the array states: a reference that resolves, one that does
    /// not, an expression over several ids, a chain of expressions referring to each other, an
    /// expression that refers to nothing at all, and the two forms this rule does not read (a
    /// Metrics Insights query and an expression the parse cannot read).
    #[test]
    fn every_id_an_expression_refers_to_has_to_be_defined_beside_it() {
        /// One row: the case, the array as the request wrote it, and the reference it leaves
        /// undefined — the query that carries the expression and the id it could not resolve.
        type Row = (&'static str, Vec<MetricDataQuery>, Option<(&'static str, &'static str)>);

        let rows: Vec<Row> = vec![
            (
                "a reference that resolves to a retrieved metric",
                vec![retrieved("m1"), computed("e1", "m1 / 60")],
                None,
            ),
            (
                "a reference to an id no query defines",
                vec![retrieved("m1"), computed("e1", "m1 / m2")],
                Some(("e1", "m2")),
            ),
            (
                "an expression over several defined ids",
                vec![
                    retrieved("m1"),
                    retrieved("m2"),
                    computed("e1", "SUM([m1,m2])"),
                ],
                None,
            ),
            (
                "an expression referring to another expression's result",
                vec![
                    retrieved("m1"),
                    computed("e1", "m1 * 2"),
                    computed("e2", "e1 / 4"),
                ],
                None,
            ),
            (
                "an expression referring to an undefined expression result",
                vec![retrieved("m1"), computed("e2", "e1 / 4")],
                Some(("e2", "e1")),
            ),
            (
                "an expression that refers to no id at all",
                vec![computed("e1", "1 + 1")],
                None,
            ),
            (
                "an array that performs no expression",
                vec![retrieved("m1")],
                None,
            ),
            (
                "a Metrics Insights query, which names metrics rather than ids",
                vec![computed(
                    "q1",
                    "SELECT AVG(CPUUtilization) FROM \"AWS/EC2\"",
                )],
                None,
            ),
            (
                "an expression the one reader of the language cannot read",
                vec![retrieved("m1"), computed("e1", "m1 /")],
                None,
            ),
        ];
        for (case, queries, expected) in rows {
            let read = of_metric_data_queries(&queries);
            let actual = undefined_reference(&read);
            let expected = expected.map(|(query_id, referenced_id)| UndefinedReference {
                query_id: query_id.to_string(),
                referenced_id: referenced_id.to_string(),
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a target-tracking array is read by the same rule, so one spelling of a metric data
    /// query is not judged differently from the other.
    #[test]
    fn a_target_tracking_array_is_read_by_the_same_rule() {
        let queries = vec![
            TargetTrackingMetricDataQuery {
                id: "m1".to_string(),
                expression: None,
                metric_stat: None,
                label: None,
                period: None,
                return_data: Some(false),
            },
            TargetTrackingMetricDataQuery {
                id: "e1".to_string(),
                expression: Some("m1 / mystery".to_string()),
                metric_stat: None,
                label: None,
                period: None,
                return_data: Some(true),
            },
        ];
        let read = of_target_tracking_queries(&queries);
        let actual = undefined_reference(&read);
        assert_eq!(
            actual,
            Some(UndefinedReference {
                query_id: "e1".to_string(),
                referenced_id: "mystery".to_string(),
            }),
            "case \"a target-tracking expression naming an undefined id\": expected the \
             undefined reference, got {actual:?}"
        );
    }

    /// RULE: the refusal names WHICH metric specification carried the array that could not be
    /// read, and nothing the request wrote — one fixed sentence per specification.
    ///
    /// The rows are every specification a policy carries such an array in.
    #[test]
    fn the_refusal_names_the_specification_and_no_value_of_the_request() {
        let rows = [
            (MetricSpecification::CustomizedCapacity, "customized capacity metric"),
            (MetricSpecification::CustomizedLoad, "customized load metric"),
            (MetricSpecification::CustomizedScaling, "customized scaling metric"),
            (MetricSpecification::Customized, "customized metric"),
        ];
        for (specification, stated) in rows {
            let message = metric_data_query_problem_message(specification);
            assert_eq!(
                message,
                format!(
                    "The MetricDataQuery object for the {stated} has a problem or incorrect \
                     syntax. Verify that the object is valid by using the CloudWatch GetMetricData \
                     API to investigate the issue and try again."
                ),
                "case {specification:?}: unexpected refusal sentence, got {message:?}"
            );
            // Nothing of the array that was refused: not the id of the query carrying the
            // expression, and not the id it could not resolve.
            for written in ["backlog_per_instance", "instance_count", "e1", "m2"] {
                assert!(
                    !message.contains(written),
                    "case {specification:?}: the sentence must name no value of the request, but \
                     it carries {written:?}: {message:?}"
                );
            }
        }
    }
}
