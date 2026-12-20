// SPDX-License-Identifier: CC0-1.0

//! Every id a scaling policy's metric-math `Expression` refers to has to be DEFINED by a metric
//! data query of the same metric specification.
//!
//! The RULE under test: a metric data query carries an `Id`, "a short name that identifies the
//! object's results […] If you are performing math expressions on this set of data, this name
//! represents that data and can serve as a variable in the mathematical expression", and an
//! `Expression`, "the math expression to perform on the returned data […] This expression can use
//! the `Id` of the other metrics to refer to those metrics, and can also use the `Id` of other
//! expressions to use the result of those expressions"
//! (`smithy_query(query="shape",shape="MetricDataQuery")`, and the same two members on
//! `TargetTrackingMetricDataQuery`). So an expression may name the ids of the queries of ITS OWN
//! specification and nothing else: a put whose expression refers to an id no query of that array
//! defines is refused with HTTP 400 `ValidationError` and NO policy is created, while one whose
//! references all resolve is served and reads back.
//!
//! The SENTENCE of that refusal is fixed text per metric specification: it names which
//! specification carried the array that could not be read and the CloudWatch call to investigate
//! it with, and no value the request wrote — not the `Id` of the query carrying the expression, and
//! not the id that expression could not resolve.
//!
//! Why it matters: an unresolvable expression can never be evaluated, so a policy accepted with
//! one is dead configuration that silently never scales — and a caller that relies on the refusal
//! to catch a typo in a metric id ships the typo.
//!
//! The rows span what the rule generalises over: WHICH array carries the expression (each of the
//! three customized metric specifications of a predictive scaling policy, and the `Metrics` of a
//! target-tracking policy's customized metric specification), what the expression refers to (a
//! retrieved metric, another expression's result, several ids at once, nothing at all) and
//! whether every reference resolves. Every refused row reads `DescribePolicies` back, so no row
//! can pass on a refusal that still wrote.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;
use service_com_amazonaws_cloudwatch_graniteserviceversion20100801 as cloudwatch_service;
use service_com_amazonaws_ec2_amazonec2 as ec2_service;

use crate::support::{
    borrowed, new_engine, p, query, seed_launch_templates, tag_value, tag_values, xml_unescape,
};

/// The launch template every group here is created from.
const LAUNCH_TEMPLATE: &str = "lt-metric-math";

/// Where every group here would place an instance.
const ZONE: (&str, &str) = ("AvailabilityZones.member.1", "us-west-2a");

/// A namespace and metric a client of its own publishes, which is what a CUSTOMIZED metric
/// specification names.
const CUSTOM_NAMESPACE: &str = "Emulator/MetricMath";
const CUSTOM_METRIC: &str = "QueueLength";

/// The `TargetValue` every specification here states.
const TARGET_VALUE: &str = "50.0";

/// One emulator with Amazon EC2 Auto Scaling, Amazon EC2 and CloudWatch on ONE engine: a policy's
/// alarms live in CloudWatch's own store, so the put reaches the store that holds them.
fn emulator() -> MultiServiceRouter {
    let engine = new_engine();
    seed_launch_templates(&engine, &[LAUNCH_TEMPLATE]);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(autoscaling::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(ec2_service::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(cloudwatch_service::EmulatedService::new(Arc::clone(&engine)));
    router
}

/// Create one empty group, so nothing settles on the clock while the policies are written.
async fn create_group(router: &MultiServiceRouter, name: &str) {
    let (status, body) = query(
        router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", name),
            ("LaunchTemplate.LaunchTemplateName", LAUNCH_TEMPLATE),
            ("MinSize", "0"),
            ("MaxSize", "4"),
            ("DesiredCapacity", "0"),
            ZONE,
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "creating {name:?} must succeed, got {status} with {body:?}"
    );
}

/// Post one `PutScalingPolicy` and answer its status, wire error code, message and `PolicyARN`.
async fn put_policy(
    router: &MultiServiceRouter,
    group: &str,
    policy: &str,
    policy_type: &str,
    extra: &[(String, String)],
) -> (u16, String, String, String) {
    let mut params = vec![
        p("AutoScalingGroupName", group),
        p("PolicyName", policy),
        p("PolicyType", policy_type),
    ];
    params.extend_from_slice(extra);
    let (status, body) = query(router, "PutScalingPolicy", &borrowed(&params)).await;
    (
        status,
        tag_value(&body, "Code"),
        xml_unescape(&tag_value(&body, "Message")),
        tag_value(&body, "PolicyARN"),
    )
}

/// The names `DescribePolicies` reports for `group`.
async fn described_policies(router: &MultiServiceRouter, group: &str) -> Vec<String> {
    let (status, body) = query(
        router,
        "DescribePolicies",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribePolicies({group:?}) must succeed, got {status} with {body:?}"
    );
    tag_values(&body, "PolicyName")
}

/// The whole message a put whose metric math does not resolve is refused with: fixed text naming
/// the metric SPECIFICATION whose array could not be read, with nothing of the request in it.
/// Spelled out here rather than taken from the crate, so the assertion does not take the handler's
/// own word for the sentence.
fn metric_data_query_problem_message(specification: &str) -> String {
    format!(
        "The MetricDataQuery object for the {specification} has a problem or incorrect syntax. \
         Verify that the object is valid by using the CloudWatch GetMetricData API to investigate \
         the issue and try again."
    )
}

/// One metric data query that RETRIEVES a series, written at `prefix` with the member names the
/// array uses (`MetricStat` for a predictive query, the same for a target-tracking one).
fn retrieved_query(prefix: &str, id: &str, group: &str) -> Vec<(String, String)> {
    vec![
        p(&format!("{prefix}.Id"), id),
        p(
            &format!("{prefix}.MetricStat.Metric.Namespace"),
            CUSTOM_NAMESPACE,
        ),
        p(
            &format!("{prefix}.MetricStat.Metric.MetricName"),
            CUSTOM_METRIC,
        ),
        p(
            &format!("{prefix}.MetricStat.Metric.Dimensions.member.1.Name"),
            "AutoScalingGroupName",
        ),
        p(
            &format!("{prefix}.MetricStat.Metric.Dimensions.member.1.Value"),
            group,
        ),
        p(&format!("{prefix}.MetricStat.Stat"), "Sum"),
        p(&format!("{prefix}.ReturnData"), "false"),
    ]
}

/// One metric data query that performs `expression`.
fn computed_query(prefix: &str, id: &str, expression: &str) -> Vec<(String, String)> {
    vec![
        p(&format!("{prefix}.Id"), id),
        p(&format!("{prefix}.Expression"), expression),
        p(&format!("{prefix}.ReturnData"), "true"),
    ]
}

/// Which array of metric data queries a row writes its expression into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Array {
    /// A predictive policy's customized CAPACITY metric specification.
    PredictiveCapacity,
    /// Its customized LOAD metric specification.
    PredictiveLoad,
    /// Its customized SCALING metric specification.
    PredictiveScaling,
    /// A target-tracking policy's customized metric specification `Metrics`.
    TargetTracking,
}

impl Array {
    /// The metric specification a refusal of this array names.
    fn stated_specification(self) -> &'static str {
        match self {
            Self::PredictiveCapacity => "customized capacity metric",
            Self::PredictiveLoad => "customized load metric",
            Self::PredictiveScaling => "customized scaling metric",
            Self::TargetTracking => "customized metric",
        }
    }

    /// The policy type a policy carrying this array is put as.
    fn policy_type(self) -> &'static str {
        match self {
            Self::TargetTracking => "TargetTrackingScaling",
            _ => "PredictiveScaling",
        }
    }

    /// The wire prefix the array itself is written at.
    fn queries_prefix(self) -> &'static str {
        match self {
            Self::PredictiveCapacity => {
                "PredictiveScalingConfiguration.MetricSpecifications.member.1\
                 .CustomizedCapacityMetricSpecification.MetricDataQueries"
            }
            Self::PredictiveLoad => {
                "PredictiveScalingConfiguration.MetricSpecifications.member.1\
                 .CustomizedLoadMetricSpecification.MetricDataQueries"
            }
            Self::PredictiveScaling => {
                "PredictiveScalingConfiguration.MetricSpecifications.member.1\
                 .CustomizedScalingMetricSpecification.MetricDataQueries"
            }
            Self::TargetTracking => {
                "TargetTrackingConfiguration.CustomizedMetricSpecification.Metrics"
            }
        }
    }

    /// The members the configuration states BESIDE the array: the target value each form names it
    /// by.
    fn target_value(self) -> Vec<(String, String)> {
        match self {
            Self::TargetTracking => vec![p("TargetTrackingConfiguration.TargetValue", TARGET_VALUE)],
            _ => vec![p(
                "PredictiveScalingConfiguration.MetricSpecifications.member.1.TargetValue",
                TARGET_VALUE,
            )],
        }
    }
}

/// One row: which array carries the queries, how the array is written, and the refusal it must
/// earn — `None` for a row the rule admits.
struct Row {
    case: &'static str,
    array: Array,
    /// `(id, expression)` for each computed query, and the ids the array also retrieves.
    computed: &'static [(&'static str, &'static str)],
    retrieved: &'static [&'static str],
    /// `(the query that carries the expression, the id it could not resolve)`.
    undefined: Option<(&'static str, &'static str)>,
}

/// The rows, spanning which array carries the expression and what it refers to.
const ROWS: &[Row] = &[
    Row {
        case: "a capacity expression referring to an id no query defines",
        array: Array::PredictiveCapacity,
        computed: &[("e1", "m1 / m2")],
        retrieved: &["m1"],
        undefined: Some(("e1", "m2")),
    },
    Row {
        case: "the same expression with every id it names defined",
        array: Array::PredictiveCapacity,
        computed: &[("e1", "m1 / m2")],
        retrieved: &["m1", "m2"],
        undefined: None,
    },
    Row {
        case: "a load expression referring to an id no query defines",
        array: Array::PredictiveLoad,
        computed: &[("e1", "SUM([m1,m2])")],
        retrieved: &["m1"],
        undefined: Some(("e1", "m2")),
    },
    Row {
        case: "a load expression over the two ids it names",
        array: Array::PredictiveLoad,
        computed: &[("e1", "SUM([m1,m2])")],
        retrieved: &["m1", "m2"],
        undefined: None,
    },
    Row {
        case: "a scaling expression referring to another expression that is not defined",
        array: Array::PredictiveScaling,
        computed: &[("e2", "e1 / 4")],
        retrieved: &["m1"],
        undefined: Some(("e2", "e1")),
    },
    Row {
        case: "a scaling expression referring to an expression that IS defined",
        array: Array::PredictiveScaling,
        computed: &[("e2", "e1 / 4"), ("e1", "m1 * 2")],
        retrieved: &["m1"],
        undefined: None,
    },
    Row {
        case: "a target-tracking expression referring to an id no query defines",
        array: Array::TargetTracking,
        computed: &[("e1", "m1 / typo")],
        retrieved: &["m1"],
        undefined: Some(("e1", "typo")),
    },
    Row {
        case: "a target-tracking expression whose one reference resolves",
        array: Array::TargetTracking,
        computed: &[("e1", "m1 / 60")],
        retrieved: &["m1"],
        undefined: None,
    },
    Row {
        case: "an expression that refers to no id at all",
        array: Array::PredictiveLoad,
        computed: &[("e1", "SUM(METRICS())")],
        retrieved: &[],
        undefined: None,
    },
];

/// RULE: a put is served exactly when every id its metric math refers to is defined by a metric
/// data query of the same metric specification, and refused — `ValidationError`, naming the metric
/// specification whose array could not be read and no value of the request, with no policy created
/// — when one is not.
#[tokio::test]
async fn a_metric_math_expression_resolves_against_its_own_specification() {
    let router = emulator();

    for (index, row) in ROWS.iter().enumerate() {
        let group = format!("metric-math-group-{index}");
        create_group(&router, &group).await;
        let prefix = row.array.queries_prefix();
        let mut members = row.array.target_value();
        let mut member = 0;
        for (id, expression) in row.computed {
            member += 1;
            members.extend(computed_query(
                &format!("{prefix}.member.{member}"),
                id,
                expression,
            ));
        }
        for id in row.retrieved {
            member += 1;
            members.extend(retrieved_query(
                &format!("{prefix}.member.{member}"),
                id,
                &group,
            ));
        }
        let policy = "queue-backlog";
        let (status, code, message, arn) = put_policy(
            &router,
            &group,
            policy,
            row.array.policy_type(),
            &members,
        )
        .await;
        let listed = described_policies(&router, &group).await;
        match row.undefined {
            Some((query_id, referenced_id)) => {
                assert_eq!(
                    (status, code.as_str()),
                    (400, "ValidationError"),
                    "case {:?}: expected a 400 ValidationError, got {status} {code:?}: \
                     {message:?}",
                    row.case
                );
                assert_eq!(
                    message,
                    metric_data_query_problem_message(row.array.stated_specification()),
                    "case {:?}: expected the MetricDataQuery sentence for the {} \
                     specification, got {message:?}",
                    row.case,
                    row.array.stated_specification()
                );
                // The sentence carries nothing the array stated: neither the query that made
                // the reference nor the id it could not resolve.
                for written in [query_id, referenced_id] {
                    assert!(
                        !message.contains(written),
                        "case {:?}: the refusal must name no value of the request, but it \
                         carries {written:?}: {message:?}",
                        row.case
                    );
                }
                assert!(
                    arn.is_empty(),
                    "case {:?}: a refused put must answer no PolicyARN, got {arn:?}",
                    row.case
                );
                assert!(
                    listed.is_empty(),
                    "case {:?}: a refused put must create no policy, got {listed:?}",
                    row.case
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected 200, got {status} {code:?}: {message:?}",
                    row.case
                );
                assert!(
                    !arn.is_empty(),
                    "case {:?}: a served put must answer a PolicyARN, got {arn:?}",
                    row.case
                );
                assert_eq!(
                    listed,
                    vec![policy.to_string()],
                    "case {:?}: the stored policy must read back on the group, got {listed:?}",
                    row.case
                );
            }
        }
    }
}

/// RULE: the metric math a request carries is a rule about the REQUEST alone, so it is resolved
/// before the group the request names — a put naming no stored group and an unresolvable
/// expression is answered for the expression, the way this service answers every other member rule
/// it states before resolving the group.
#[tokio::test]
async fn the_expression_is_resolved_before_the_group_is() {
    let router = emulator();
    let group = "metric-math-never-created";
    let prefix = Array::PredictiveLoad.queries_prefix();
    let mut members = Array::PredictiveLoad.target_value();
    members.extend(computed_query(
        &format!("{prefix}.member.1"),
        "e1",
        "m1 / m2",
    ));
    members.extend(retrieved_query(&format!("{prefix}.member.2"), "m1", group));
    let (status, code, message, arn) = put_policy(
        &router,
        group,
        "before-the-group",
        "PredictiveScaling",
        &members,
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationError"),
        "case \"an absent group and an unresolvable expression\": expected a 400 \
         ValidationError, got {status} {code:?}: {message:?}"
    );
    assert_eq!(
        message,
        metric_data_query_problem_message(Array::PredictiveLoad.stated_specification()),
        "case \"an absent group and an unresolvable expression\": expected the MetricDataQuery \
         sentence rather than the absent-group one, got {message:?}"
    );
    assert!(
        arn.is_empty(),
        "case \"an absent group and an unresolvable expression\": a refused put must answer no \
         PolicyARN, got {arn:?}"
    );
}

/// RULE: the reference is resolved against the queries of the SAME metric specification, so an id
/// defined in another specification of the same policy resolves to nothing.
#[tokio::test]
async fn an_id_defined_in_another_specification_resolves_to_nothing() {
    let router = emulator();
    let group = "metric-math-cross-specification";
    create_group(&router, group).await;

    let load = "PredictiveScalingConfiguration.MetricSpecifications.member.1\
                .CustomizedLoadMetricSpecification.MetricDataQueries";
    let capacity = "PredictiveScalingConfiguration.MetricSpecifications.member.1\
                    .CustomizedCapacityMetricSpecification.MetricDataQueries";
    let mut members = vec![p(
        "PredictiveScalingConfiguration.MetricSpecifications.member.1.TargetValue",
        TARGET_VALUE,
    )];
    // The load specification defines `m1` and the capacity specification's expression refers to
    // it: two arrays, so the reference resolves to nothing.
    members.extend(retrieved_query(&format!("{load}.member.1"), "m1", group));
    members.extend(computed_query(
        &format!("{capacity}.member.1"),
        "e1",
        "m1 / 2",
    ));
    let (status, code, message, arn) = put_policy(
        &router,
        group,
        "cross-specification",
        "PredictiveScaling",
        &members,
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationError"),
        "case \"an id defined in another specification\": expected a 400 ValidationError, got \
         {status} {code:?}: {message:?}"
    );
    assert_eq!(
        message,
        metric_data_query_problem_message(Array::PredictiveCapacity.stated_specification()),
        "case \"an id defined in another specification\": expected the MetricDataQuery sentence \
         for the capacity specification, got {message:?}"
    );
    assert!(
        arn.is_empty(),
        "case \"an id defined in another specification\": a refused put must answer no PolicyARN, \
         got {arn:?}"
    );
    let listed = described_policies(&router, group).await;
    assert!(
        listed.is_empty(),
        "case \"an id defined in another specification\": a refused put must create no policy, \
         got {listed:?}"
    );
}
