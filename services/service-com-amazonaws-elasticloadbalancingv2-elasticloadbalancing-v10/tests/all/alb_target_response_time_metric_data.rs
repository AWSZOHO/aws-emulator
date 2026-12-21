// SPDX-License-Identifier: CC0-1.0

//! The measured target-response series of an Application Load Balancer, read back the way a
//! dashboard, an alarm and an autoscaling policy read a series: as `GetMetricData` queries over
//! it.
//!
//! The rule under test: **a series a load balancer publishes lives ONCE in the one metric store,
//! so a `GetMetricData` `MetricStat` query over `TargetResponseTime` answers — for the same
//! window, period and dimension set — exactly what the per-period statistic reader answers for
//! each statistic the stat grammar admits (the basic five and a percentile over the measured
//! spans), under the load balancer's own dimension and under the `TargetGroup` + `LoadBalancer`
//! pair of the group that answered alike; and a query that asks for a unit the series is not
//! published in, or whose dimensions name a group that answered nothing, reports no value at all
//! rather than a figure nothing measured.**
//!
//! The grounds. `TargetResponseTime` is "the time elapsed, in seconds, after the request leaves
//! the load balancer until a response from the target is received", of the Application Load
//! Balancer's own namespace, dimensioned by the load balancer (`app/<name>/<id>`) and, for what
//! one group's targets did, by that group beside it (`targetgroup/<name>/<id>`). What a reader
//! then does with it is CloudWatch's own: a `MetricStat` is "the metric to be returned, along
//! with statistics, period, and units" and its `Stat` "can include any CloudWatch statistic or
//! extended statistic"
//! (`smithy_query(query="doc",shape="MetricStat",member="Stat",model_path="services/\
//! service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/\
//! com-amazonaws-cloudwatch-graniteserviceversion20100801.json")`), while `MetricStat$Unit`
//! selects the datapoints published in that unit — so a query naming another unit selects none of
//! this series. A result reports `Complete` when "all data points in the requested time range
//! were returned" (`smithy_query(query="doc",shape="MetricDataResult",member="StatusCode")`).
//!
//! What this suite adds beside its siblings. `alb_target_response_time_statistics` pins the same
//! measured spans through `GetMetricStatistics`, and `alb_target_metric_rate_alarms` reads the
//! COUNTER series through `GetMetricData` to derive a rate from them. Neither reads the TIMING
//! series the way the metric-data reader reads it — one query per statistic over one window,
//! which is the shape a dashboard, a metric-math expression and an autoscaling policy all send —
//! so nothing yet holds the two readers of that series to answering the same figures, which is
//! exactly what a client that alarms on target latency depends on.
//!
//! The rows differ along what the rule generalises over: how many requests one batch drives (one,
//! two, three), the document asked for and the status the TARGET answered for it (a success, a
//! `404` of its own, a `500` of its own), the STATISTIC the query asks for (the basic five, a
//! middle percentile and the greatest of the spans), the resource the series is read ABOUT (the
//! load balancer, the group that answered, a group of the same load balancer that answered
//! nothing) and the UNIT the query selects (the one the series is published in, and another). The
//! counts are asserted cumulatively after every batch, so a request timed twice fails as loudly as
//! one timed not at all.
//!
//! The server behind the registration is published where the service that RUNS a workload
//! publishes one (`service_common::served_http_addresses`), every request is written on a REAL
//! connection to the authority the load balancer published, and every figure is read back through
//! CloudWatch's own API on the shared engine. Nothing is timed by the wall clock: the clock-owed
//! moves are placed or polled for, every wait looks for its CONDITION under one generous deadline,
//! and no assertion is made on how long anything took.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ::service_common::served_http_addresses::{AddressAnswer, ServedAddresses, ServesHttp};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::alb_data_plane::{
    add_rule, create_listener, create_load_balancer, forward_to, health_reaching, ip_target_group,
    path_pattern, register_address, seed_workload_interface, settle, WORKLOAD_ADDRESS,
    WORKLOAD_VPC,
};
use crate::alb_lambda_target_published_address::exchange;
use crate::alb_target_metric_rate_alarms::{
    cloudwatch_ok, load_balancer_dimension, now_secs, target_group_dimension,
    APPLICATION_NAMESPACE, LOAD_BALANCER_DIMENSION, PERIOD, PERIOD_SECS, TARGET_GROUP_DIMENSION,
    TOLERANCE,
};

/// The series this suite reads, the unit it is published in and a unit it is not — Elastic Load
/// Balancing's own metric identity for the Application Load Balancer family, spelled out here
/// rather than imported, so a wrong constant in the implementation cannot make this suite pass.
const TARGET_RESPONSE_TIME: &str = "TargetResponseTime";
const SECONDS_UNIT: &str = "Seconds";
const COUNT_UNIT: &str = "Count";

/// The `StatusCode` a result carries when "all data points in the requested time range were
/// returned".
const STATUS_COMPLETE: &str = "Complete";

/// Every statistic one read asks the series for, each under the id its own query carries: the
/// basic five a measured span has, the middle of the spans and the greatest of them.
///
/// The two percentiles are what distinguishes a read of a DISTRIBUTION from a read of an
/// aggregate: they are places in the spans themselves, so they can only be answered where each
/// span was stored as the observation it was.
const READS: [(&str, &str); 7] = [
    ("samples", "SampleCount"),
    ("total", "Sum"),
    ("mean", "Average"),
    ("least", "Minimum"),
    ("most", "Maximum"),
    ("middle", "p50"),
    ("greatest", "p100"),
];

/// The statistic ids above, by the name of the statistic they ask for.
const SAMPLES: &str = "SampleCount";
const SUM: &str = "Sum";
const AVERAGE: &str = "Average";
const MINIMUM: &str = "Minimum";
const MAXIMUM: &str = "Maximum";
const MIDDLE_PERCENTILE: &str = "p50";
const GREATEST_PERCENTILE: &str = "p100";

/// The load balancer, the `ip` target group its one `forward` rule reaches, and a second group of
/// the same load balancer that no request reaches.
const LOAD_BALANCER: &str = "alb-latency-queried";
const TARGET_GROUP: &str = "alb-latency-queried-served";
const IDLE_GROUP: &str = "alb-latency-queried-idle";

/// The port the registration receives traffic on, which is the port the workload's server is
/// published at.
const TARGET_PORT: i32 = 80;

/// The pattern the one `forward` rule matches, and the paths the rows ask for: the page the
/// workload serves, a path it holds nothing at, and one it fails.
const SERVED_PATTERN: &str = "/queried/*";
const SERVED_PATH: &str = "/queried/page";
const MISSING_PATH: &str = "/queried/missing";
const BROKEN_PATH: &str = "/queried/broken";

/// How the workload's own server answers: the LAST segment of the path asks for the status, and
/// anything else — the `/` of the load balancer's own health check among it — is a success, so
/// the registration is one the load balancer sends requests to.
const MISSING_SEGMENT: &str = "missing";
const BROKEN_SEGMENT: &str = "broken";

/// The state a registration the load balancer may send requests to reads
/// (`TargetHealthStateEnum`), which the run waits for before it dials anything.
const HEALTHY: &str = "healthy";

/// How long a wait gives the condition it looks for, how long between two looks, and how many
/// times an unchanged read is looked at again. Generous on purpose: everything waited for happens
/// in this process, the deadline is only here so a failure is a failure rather than a hang, and
/// nothing below asserts on elapsed time.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(50);
const QUIET_LOOKS: usize = 3;

/// The server the workload behind the registered address listens with, published exactly where
/// the service running such a workload publishes one.
#[derive(Debug)]
struct Workload;

impl ServesHttp for Workload {
    fn serve(&self, _method: &str, path: &str) -> Option<AddressAnswer> {
        let status = match path.rsplit('/').next().unwrap_or_default() {
            MISSING_SEGMENT => 404,
            BROKEN_SEGMENT => 500,
            _ => 200,
        };
        Some(AddressAnswer {
            status,
            content_type: Some("text/plain".to_string()),
            body: format!("served-by-the-workload-with-{status}").into_bytes(),
        })
    }
}

/// One batch of client traffic: the document it asks for, the status every request of it is
/// answered with, and how many requests it drives.
struct Row {
    case: &'static str,
    path: &'static str,
    status: u16,
    requests: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "one request the target answers with a success",
        path: SERVED_PATH,
        status: 200,
        requests: 1,
    },
    Row {
        case: "two requests for a path the target holds nothing at, which it answers itself",
        path: MISSING_PATH,
        status: 404,
        requests: 2,
    },
    Row {
        case: "three requests the target fails with a server error of its own",
        path: BROKEN_PATH,
        status: 500,
        requests: 3,
    },
];

/// This service and CloudWatch over ONE shared engine, as `core/router/src/lib.rs` mounts them:
/// the metric store the load balancer publishes its request series into is the store CloudWatch's
/// own readers answer from, so the figures below are the ones a client's own read computes.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

/// One series as a metric-data result reports it: the instants its windows start at, beside the
/// value each window answered.
#[derive(Debug, Default, Clone)]
struct Series {
    timestamps: Vec<f64>,
    values: Vec<f64>,
}

impl Series {
    /// Every value this series holds, summed: what a count or a total answers over the whole
    /// window, however the periods it was folded into are anchored.
    fn total(&self) -> f64 {
        self.values.iter().sum()
    }

    /// The least and the greatest value any of its windows answered.
    fn extremes(&self) -> (f64, f64) {
        (
            self.values.iter().copied().fold(f64::INFINITY, f64::min),
            self.values
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max),
        )
    }
}

/// The window every read below folds, as `(start, end)`: wide enough on either side that no
/// datapoint of this run can fall outside it, however the periods happen to be anchored around
/// it.
fn window(start: f64) -> (f64, f64) {
    (start, now_secs() + 2.0 * PERIOD)
}

/// The query array one read sends: one `MetricStat` query per statistic of [`READS`], every one
/// of them over the same metric, dimensions, period and unit selection.
fn queries(dimensions: &Value, unit: Option<&str>) -> Value {
    let read = |id: &str, stat: &str| {
        let mut metric_stat = json!({
            "Metric": {
                "Namespace": APPLICATION_NAMESPACE,
                "MetricName": TARGET_RESPONSE_TIME,
                "Dimensions": dimensions,
            },
            "Period": PERIOD_SECS,
            "Stat": stat,
        });
        if let Some(unit) = unit {
            metric_stat["Unit"] = json!(unit);
        }
        json!({ "Id": id, "ReturnData": true, "MetricStat": metric_stat })
    };
    json!(READS
        .iter()
        .map(|(id, stat)| read(id, stat))
        .collect::<Vec<Value>>())
}

/// Every statistic of the timing series a `GetMetricData` read answers over `[start, end)`,
/// oldest window first, keyed by the STATISTIC its query asked for.
///
/// Each result is held to reporting the whole of the range it was asked for, and to answering one
/// value per instant it reports.
async fn metric_data(
    router: &MultiServiceRouter,
    case: &str,
    dimensions: &Value,
    unit: Option<&str>,
    start: f64,
) -> BTreeMap<String, Series> {
    let (from, to) = window(start);
    let body = cloudwatch_ok(
        router,
        "GetMetricData",
        &json!({
            "MetricDataQueries": queries(dimensions, unit),
            "StartTime": from,
            "EndTime": to,
            "ScanBy": "TimestampAscending",
        }),
    )
    .await;
    let results = body["MetricDataResults"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut answered = BTreeMap::new();
    for (id, stat) in READS {
        let result = results
            .iter()
            .find(|result| result["Id"].as_str() == Some(id))
            .unwrap_or_else(|| {
                panic!("case {case:?}: no result for the {stat} query in {body}")
            });
        assert_eq!(
            result["StatusCode"].as_str(),
            Some(STATUS_COMPLETE),
            "case {case:?}: the {stat} query asked for a range this store holds in full, so its \
             result is {STATUS_COMPLETE}, got {result}"
        );
        let series = Series {
            timestamps: numbers(&result["Timestamps"]),
            values: numbers(&result["Values"]),
        };
        assert_eq!(
            series.timestamps.len(),
            series.values.len(),
            "case {case:?}: the {stat} query answers one value per instant it reports, got \
             {result}"
        );
        answered.insert(stat.to_string(), series);
    }
    answered
}

/// The numbers of a reported array, in the order it reported them.
fn numbers(reported: &Value) -> Vec<f64> {
    reported
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|value| value.as_f64().unwrap_or_default())
        .collect()
}

/// The statistic `stat` of one read, which every read of this series answers.
fn read_of<'a>(case: &str, read: &'a BTreeMap<String, Series>, stat: &str) -> &'a Series {
    read.get(stat)
        .unwrap_or_else(|| panic!("case {case:?}: the read answered no {stat} at all: {read:?}"))
}

/// Look at the series until its count of observations is exactly `expected`, and answer the read
/// it then holds.
///
/// Polls the CONDITION rather than waiting a fixed time: the publisher writes a datapoint as a
/// side effect of answering, so what this waits for is that write and not a span of the clock.
async fn observed(
    router: &MultiServiceRouter,
    case: &str,
    dimensions: &Value,
    start: f64,
    expected: f64,
) -> BTreeMap<String, Series> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = metric_data(router, case, dimensions, None, start).await;
        let held = read_of(case, &read, SAMPLES).total();
        if (held - expected).abs() < TOLERANCE || Instant::now() >= deadline {
            assert!(
                (held - expected).abs() < TOLERANCE,
                "case {case:?}: expected {TARGET_RESPONSE_TIME} to hold one observation for each \
                 of the {expected} requests a target was called for, got {held} over {read:?}"
            );
            return read;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// Hold every window of one read to the relations the statistics of a MEASURED span satisfy: a
/// positive least span, a mean that is exactly the window's total over its count, extremes that
/// bracket it, and percentiles that are places among the spans themselves — the greatest of them
/// being the greatest span. Answers the extremes it saw, as `(least, greatest)`.
fn measured(case: &str, read: &BTreeMap<String, Series>) -> (f64, f64) {
    let samples = read_of(case, read, SAMPLES);
    let total = read_of(case, read, SUM);
    let mean = read_of(case, read, AVERAGE);
    let least = read_of(case, read, MINIMUM);
    let most = read_of(case, read, MAXIMUM);
    let middle = read_of(case, read, MIDDLE_PERCENTILE);
    let greatest = read_of(case, read, GREATEST_PERCENTILE);
    for other in [total, mean, least, most, middle, greatest] {
        assert_eq!(
            other.timestamps, samples.timestamps,
            "case {case:?}: every statistic of one series is folded into the same windows, got \
             {:?} against {:?}",
            other.timestamps, samples.timestamps
        );
    }
    for window in 0..samples.values.len() {
        let (count, sum) = (samples.values[window], total.values[window]);
        let (average, minimum, maximum) =
            (mean.values[window], least.values[window], most.values[window]);
        assert!(
            count >= 1.0,
            "case {case:?}: window {window}: a datapoint stands for the observations it \
             aggregated, got {count}"
        );
        assert!(
            minimum > 0.0,
            "case {case:?}: window {window}: a {TARGET_RESPONSE_TIME} is the span the call to the \
             target took, so every observation of it is positive, got {minimum}"
        );
        assert!(
            (average - sum / count).abs() < TOLERANCE,
            "case {case:?}: window {window}: the Average is the Sum of the spans over the number \
             of them, so {sum}/{count} = {}, got {average}",
            sum / count
        );
        assert!(
            minimum <= average && average <= maximum,
            "case {case:?}: window {window}: the mean of the spans lies between the least and the \
             greatest of them, got {minimum} <= {average} <= {maximum}"
        );
        let (half, top) = (middle.values[window], greatest.values[window]);
        assert!(
            minimum <= half && half <= maximum,
            "case {case:?}: window {window}: a percentile is a place among the spans themselves, \
             so it lies between the least and the greatest of them, got {minimum} <= {half} <= \
             {maximum}"
        );
        assert!(
            (top - maximum).abs() < TOLERANCE,
            "case {case:?}: window {window}: the hundredth percentile of the spans is the \
             greatest of them, got {top} against {maximum}"
        );
    }
    let (least_span, _) = least.extremes();
    let (_, greatest_span) = most.extremes();
    (least_span, greatest_span)
}

/// Hold the metric-data read and the per-period statistic read of the SAME series to the same
/// figures over the same window: one series has one set of values, whichever reader folds it.
async fn both_readers_agree(
    router: &MultiServiceRouter,
    case: &str,
    dimensions: &Value,
    start: f64,
    read: &BTreeMap<String, Series>,
) {
    let (from, to) = window(start);
    let body = cloudwatch_ok(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": APPLICATION_NAMESPACE,
            "MetricName": TARGET_RESPONSE_TIME,
            "Dimensions": dimensions,
            "StartTime": from,
            "EndTime": to,
            "Period": PERIOD_SECS,
            "Statistics": [SAMPLES, SUM, MINIMUM, MAXIMUM],
        }),
    )
    .await;
    let points = body["Datapoints"].as_array().cloned().unwrap_or_default();
    let folded = |statistic: &str| -> Vec<f64> {
        points
            .iter()
            .filter_map(|point| point[statistic].as_f64())
            .collect()
    };
    for point in &points {
        assert_eq!(
            point["Unit"].as_str(),
            Some(SECONDS_UNIT),
            "case {case:?}: a response time is published in {SECONDS_UNIT}, got {point}"
        );
    }
    let agreed: [(&str, f64, f64); 4] = [
        (
            SAMPLES,
            read_of(case, read, SAMPLES).total(),
            folded(SAMPLES).iter().sum(),
        ),
        (
            SUM,
            read_of(case, read, SUM).total(),
            folded(SUM).iter().sum(),
        ),
        (
            MINIMUM,
            read_of(case, read, MINIMUM).extremes().0,
            folded(MINIMUM).iter().copied().fold(f64::INFINITY, f64::min),
        ),
        (
            MAXIMUM,
            read_of(case, read, MAXIMUM).extremes().1,
            folded(MAXIMUM)
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max),
        ),
    ];
    for (statistic, queried, folded) in agreed {
        assert!(
            (queried - folded).abs() < TOLERANCE,
            "case {case:?}: both readers fold the one {TARGET_RESPONSE_TIME} series, so the \
             {statistic} a metric-data query answers is the {statistic} the statistic reader \
             answers, got {queried} against {folded}"
        );
    }
}

/// Hold a read to reporting NO value at all, looked at again and again over a window far longer
/// than the spacing a publisher catching up writes at — so what is asserted is a series that
/// stayed empty rather than one read before a lagging write.
async fn reports_nothing(
    router: &MultiServiceRouter,
    case: &str,
    dimensions: &Value,
    unit: Option<&str>,
    start: f64,
) {
    for look in 0..QUIET_LOOKS {
        let read = metric_data(router, case, dimensions, unit, start).await;
        for (_, stat) in READS {
            let series = read_of(case, &read, stat);
            assert!(
                series.values.is_empty(),
                "case {case:?}: look {look}: expected the {stat} query to report no value at all, \
                 got {series:?}"
            );
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// RULE: see the module docs — the measured timing series answers the same figures to a
/// `GetMetricData` query as to the per-period statistic reader, for every statistic and every
/// identity it is keyed by, and reports nothing for a unit it is not published in or a group that
/// answered nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_measured_spans_are_answered_to_a_metric_data_query_as_to_a_statistic_read() {
    let (router, engine) = emulator();
    // The address the registration names belongs to an interface of the account, so a check of
    // it is one this emulator holds something behind.
    seed_workload_interface(&engine);

    // The load balancer, the listener whose DEFAULT action is a fixed response of its own, the
    // `ip` target group the one `forward` rule reaches, the rule itself, and a second group of
    // the same load balancer that no rule sends anything to — every one of them through the
    // control plane's own operations.
    let (lb_arn, published) = create_load_balancer(&router, LOAD_BALANCER).await;
    let listener_arn = create_listener(&router, &lb_arn).await;
    let group = ip_target_group(&router, TARGET_GROUP, WORKLOAD_VPC).await;
    let idle = ip_target_group(&router, IDLE_GROUP, WORKLOAD_VPC).await;
    register_address(&router, "the served group", &group, WORKLOAD_ADDRESS).await;
    let mut rule_fields = path_pattern(SERVED_PATTERN);
    rule_fields.extend(forward_to(&group));
    add_rule(&router, "the forward", &listener_arn, 10, &rule_fields).await;

    // The move to `active` the clock owes the load balancer, placed rather than slept for.
    settle(&engine, &lb_arn, SystemTime::now() - Duration::from_secs(1));

    // The workload's own server, listening for the whole run: published before the health is
    // waited for, so the registration is one the load balancer chooses a target among.
    let addresses = ServedAddresses::of(&*engine).expect("the shared engine vends the records");
    let _listening = addresses.publish(WORKLOAD_ADDRESS, TARGET_PORT, Arc::new(Workload));
    health_reaching(&router, "the served group", &group, HEALTHY).await;

    // The identities the series is read about: the load balancer's own, the narrowing to the
    // group whose targets answered, and the group of the same load balancer that answered
    // nothing.
    let own = json!([
        { "Name": LOAD_BALANCER_DIMENSION, "Value": load_balancer_dimension(&lb_arn) },
    ]);
    let narrowed = json!([
        { "Name": TARGET_GROUP_DIMENSION, "Value": target_group_dimension(&group) },
        { "Name": LOAD_BALANCER_DIMENSION, "Value": load_balancer_dimension(&lb_arn) },
    ]);
    let unreached = json!([
        { "Name": TARGET_GROUP_DIMENSION, "Value": target_group_dimension(&idle) },
        { "Name": LOAD_BALANCER_DIMENSION, "Value": load_balancer_dimension(&lb_arn) },
    ]);

    // The window every read below folds, laid before any client traffic.
    let start = now_secs() - 2.0 * PERIOD;
    reports_nothing(&router, "before any client traffic", &own, None, start).await;

    let mut timed = 0.0;
    let mut least = f64::INFINITY;
    let mut most = f64::NEG_INFINITY;
    for row in ROWS {
        let case = row.case;
        for request in 0..row.requests {
            let answered = exchange(case, &published, row.path).await;
            assert_eq!(
                answered.status, row.status,
                "case {case:?}: request {request}: expected HTTP {} from the published address, \
                 got {} in {:?}",
                row.status, answered.status, answered.raw
            );
        }

        #[allow(clippy::cast_precision_loss)]
        let requests = row.requests as f64;
        timed += requests;

        // The load balancer's own identity, and the narrowing to the group that answered: the
        // same observations under both.
        for (about, dimensions) in [("the load balancer", &own), ("the group", &narrowed)] {
            let case = &format!("{case} read about {about}");
            let read = observed(&router, case, dimensions, start, timed).await;
            let (row_least, row_most) = measured(case, &read);
            least = least.min(row_least);
            most = most.max(row_most);
            both_readers_agree(&router, case, dimensions, start, &read).await;
        }

        // A group of the same load balancer no rule sends anything to: its targets answered
        // nothing, so there is no span of theirs to report.
        reports_nothing(
            &router,
            &format!("{case}, read about the group that answered nothing"),
            &unreached,
            None,
            start,
        )
        .await;
    }

    // What no constant can satisfy: the spans DIFFER from one another, because each is the span
    // the call it was measured around really took.
    assert!(
        most > least,
        "expected the spans measured around {timed} separate calls to a target to differ, got \
         every one of them at {least} (a value handed back for every request rather than one \
         measured around each)"
    );

    // A query naming a unit the series is not published in selects none of its datapoints, while
    // the unit it IS published in selects every one of them.
    reports_nothing(
        &router,
        "a query asking for counts",
        &own,
        Some(COUNT_UNIT),
        start,
    )
    .await;
    let in_seconds = "a query asking for seconds";
    let selected = metric_data(&router, in_seconds, &own, Some(SECONDS_UNIT), start).await;
    let selected = read_of(in_seconds, &selected, SAMPLES).total();
    assert!(
        (selected - timed).abs() < TOLERANCE,
        "a query naming the unit the series is published in selects every observation of it, so \
         it reports the {timed} the traffic left, got {selected}"
    );

    // Reading the series moved nothing of it: the counts stand where the traffic left them.
    let after = observed(&router, "after the reads", &own, start, timed).await;
    measured("after the reads", &after);
}
