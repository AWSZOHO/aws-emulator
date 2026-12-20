// SPDX-License-Identifier: CC0-1.0

//! What a client that watches an Application Load Balancer's LATENCY reads back after driving
//! real traffic at the address that load balancer published.
//!
//! The rule under test: **`TargetResponseTime` is a MEASUREMENT of the call the load balancer
//! made to the target — one observation, in `Seconds`, for every request a target was called
//! for and none for a request the load balancer answered itself — so a `GetMetricStatistics`
//! read of that series answers, for each period window it covers, a `SampleCount` equal to the
//! number of such requests the window holds, a strictly positive `Average` that is exactly the
//! `Sum` of the spans divided by that count, bracketed by the `Minimum` and `Maximum` of the
//! spans themselves, under the load balancer's own dimension and under the `TargetGroup` +
//! `LoadBalancer` pair of the group that answered alike.**
//!
//! The grounds. `TargetResponseTime` is "the time elapsed, in seconds, after the request leaves
//! the load balancer until a response from the target is received", of the Application Load
//! Balancer's own namespace, dimensioned by the load balancer (`app/<name>/<id>`) and, for what
//! one group's targets did, by that group beside it (`targetgroup/<name>/<id>`); a span is
//! therefore reported for a request a target was CALLED for and for no other.
//! `GetMetricStatistics` "aggregates data points based on the length of the period that you
//! specify" and answers the statistics the call names
//! (`smithy_query(query="operation",operation="GetMetricStatistics",model_path="services/\
//! service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/\
//! com-amazonaws-cloudwatch-graniteserviceversion20100801.json")`), so the `Average` a watcher
//! reads is the mean of the spans that window aggregated and nothing else.
//!
//! What this suite adds beside its siblings. `alb_request_metrics` and
//! `published_address_feeds_metrics_and_access_logs` pin which series one request FEEDS, by the
//! `Sum` of the counters; `alb_target_metric_rate_alarms` grades those counters. None of them
//! reads the TIMING series as a watcher of latency does — by its `Average`, over a count of
//! observations, against the extremes of the spans it was computed from — which is what a client
//! that sizes capacity or alarms on target latency asks for, and what distinguishes a figure
//! MEASURED around each call from a constant handed back for every request. That is pinned here
//! twice: the mean identity holds on every window, and over the whole run the extremes DIFFER,
//! which no constant can do.
//!
//! The rows differ along what the rule generalises over: how many requests one batch drives (one,
//! two, three), the document asked for (the page the workload serves, one deeper inside it, a path
//! it holds nothing at), the status the TARGET answered (a success, its own `404`, its own `500`)
//! and whether a target was called at all — the batch answered by the listener's own default
//! action adds no observation, and the batch after it shows the series resuming. Every count is
//! asserted cumulatively after each batch, so a request timed twice fails as loudly as one timed
//! not at all.
//!
//! The server behind the registration is published where the service that RUNS a workload
//! publishes one (`service_common::served_http_addresses`), which is the seam the load balancer
//! resolves a registration through; every request is written on a REAL connection to the
//! published authority and every figure is read back through CloudWatch's own
//! `GetMetricStatistics` on the shared engine, so what a row asserts is what a client's own read
//! answers. Nothing is timed by the wall clock: the clock-owed moves are placed or polled for,
//! every wait looks for its CONDITION under one generous deadline, and no assertion is made on
//! how long anything took — only on the relations the statistics of a measured span must satisfy.

use std::collections::BTreeSet;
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
/// The series this suite reads and the unit it is published in — Elastic Load Balancing's own
/// metric identity for the Application Load Balancer family, spelled out here rather than
/// imported, so a wrong constant in the implementation cannot make this suite pass.
const TARGET_RESPONSE_TIME: &str = "TargetResponseTime";
const SECONDS_UNIT: &str = "Seconds";

/// Every statistic one read asks for: the four basic ones a measured span has, beside the count
/// of observations they were computed from (`GetMetricStatisticsInput$Statistics` carries up to
/// five).
const STATISTICS: [&str; 5] = ["SampleCount", "Average", "Sum", "Minimum", "Maximum"];

/// The load balancer and the `ip` target group its one `forward` rule reaches.
const LOAD_BALANCER: &str = "alb-latency-watched";
const TARGET_GROUP: &str = "alb-latency-served";

/// The port the registration receives traffic on, which is the port the workload's server is
/// published at.
const TARGET_PORT: i32 = 80;

/// The pattern the one `forward` rule matches, and the paths the rows ask for: the page the
/// workload serves, one deeper inside it, a path it holds nothing at, one it fails, and one no
/// rule matches at all.
const SERVED_PATTERN: &str = "/served/*";
const SERVED_PATH: &str = "/served/page";
const DEEP_PATH: &str = "/served/deeper/page.html";
const MISSING_PATH: &str = "/served/missing";
const BROKEN_PATH: &str = "/served/broken";
const UNMATCHED_PATH: &str = "/nothing-matches-this";

/// How the workload's own server answers: the LAST segment of the path asks for the status, and
/// anything else — the `/` of the load balancer's own health check among it — is a success, so
/// the registration is one the load balancer sends requests to.
const MISSING_SEGMENT: &str = "missing";
const BROKEN_SEGMENT: &str = "broken";

/// The state a registration the load balancer may send requests to reads
/// (`TargetHealthStateEnum`), which the run waits for before it dials anything.
const HEALTHY: &str = "healthy";

/// How long a wait gives the condition it looks for, how long between two looks, and how many
/// times an unchanged count is looked at again. Generous on purpose: everything waited for
/// happens in this process, the deadline is only here so a failure is a failure rather than a
/// hang, and nothing below asserts on elapsed time.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(50);
const QUIET_LOOKS: usize = 4;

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
/// answered with, how many requests it drives, and whether a TARGET was called for them.
struct Row {
    case: &'static str,
    path: &'static str,
    status: u16,
    requests: usize,
    /// Whether the load balancer called a target for each request of this batch, which is what
    /// gives the series one observation per request. False for a batch the load balancer
    /// answered itself.
    timed: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "one request the target answers with a success",
        path: SERVED_PATH,
        status: 200,
        requests: 1,
        timed: true,
    },
    Row {
        case: "three more requests of the same document",
        path: SERVED_PATH,
        status: 200,
        requests: 3,
        timed: true,
    },
    Row {
        case: "a document deeper inside what the workload serves",
        path: DEEP_PATH,
        status: 200,
        requests: 1,
        timed: true,
    },
    Row {
        case: "two requests for a path the target holds nothing at, which it answers itself",
        path: MISSING_PATH,
        status: 404,
        requests: 2,
        timed: true,
    },
    Row {
        case: "a request the target fails with a server error of its own",
        path: BROKEN_PATH,
        status: 500,
        requests: 1,
        timed: true,
    },
    Row {
        case: "two requests no rule matches, answered by the listener's own default action",
        path: UNMATCHED_PATH,
        status: 404,
        requests: 2,
        timed: false,
    },
    Row {
        case: "one request forwarded again, after the batch no target was called for",
        path: SERVED_PATH,
        status: 200,
        requests: 1,
        timed: true,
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

/// One statistic of one datapoint, or `None` where the read reported none.
fn figure(point: &Value, statistic: &str) -> Option<f64> {
    point[statistic].as_f64()
}

/// The `statistic` of `point`, which a datapoint of this series must carry.
fn required(case: &str, point: &Value, statistic: &str) -> f64 {
    figure(point, statistic).unwrap_or_else(|| {
        panic!("case {case:?}: expected {statistic} in the datapoint, got {point}")
    })
}

/// Every datapoint a `GetMetricStatistics` read of the timing series over `dimensions` answers,
/// asking for the statistics the rule is about — over a window wide enough on either side that
/// no datapoint of this run can fall outside it, however the periods happen to be anchored
/// around it.
async fn datapoints(
    router: &MultiServiceRouter,
    dimensions: &Value,
    start: f64,
    statistics: &[&str],
) -> Vec<Value> {
    let body = cloudwatch_ok(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": APPLICATION_NAMESPACE,
            "MetricName": TARGET_RESPONSE_TIME,
            "Dimensions": dimensions,
            "StartTime": start,
            "EndTime": now_secs() + 2.0 * PERIOD,
            "Period": PERIOD_SECS,
            "Statistics": statistics,
        }),
    )
    .await;
    body["Datapoints"].as_array().cloned().unwrap_or_default()
}

/// How many observations the datapoints of a read stand for, summed over the windows it covered.
fn observations(points: &[Value]) -> f64 {
    points
        .iter()
        .filter_map(|point| figure(point, "SampleCount"))
        .sum()
}

/// The total of the spans those observations measured.
fn total(points: &[Value]) -> f64 {
    points.iter().filter_map(|point| figure(point, "Sum")).sum()
}

/// Look at the series until it reports exactly `expected` observations, and answer the datapoints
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
) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let points = datapoints(router, dimensions, start, &STATISTICS).await;
        let held = observations(&points);
        if (held - expected).abs() < TOLERANCE || Instant::now() >= deadline {
            assert!(
                (held - expected).abs() < TOLERANCE,
                "case {case:?}: expected {TARGET_RESPONSE_TIME} to hold one observation for each \
                 of the {expected} requests a target was called for, got {held} over {points:?}"
            );
            return points;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// Hold the series at `expected` observations, looked at again and again over a window far
/// longer than the spacing a publisher catching up writes at — so what is asserted is a count
/// that HELD rather than one read before a lagging write.
async fn stays_at(
    router: &MultiServiceRouter,
    case: &str,
    dimensions: &Value,
    start: f64,
    expected: f64,
) {
    for look in 0..QUIET_LOOKS {
        let points = datapoints(router, dimensions, start, &STATISTICS).await;
        let held = observations(&points);
        assert!(
            (held - expected).abs() < TOLERANCE,
            "case {case:?}: look {look}: the load balancer called no target for that batch, so \
             {TARGET_RESPONSE_TIME} still stands at {expected} observations, got {held} over \
             {points:?}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// Hold every datapoint of one read to the relations the statistics of a MEASURED span satisfy:
/// published in seconds, a strictly positive mean that is exactly the total over the count, and
/// extremes that bracket that mean. Answers the extremes it saw, as `(minimum, maximum)`.
fn measured(case: &str, points: &[Value]) -> (f64, f64) {
    let mut least = f64::INFINITY;
    let mut most = f64::NEG_INFINITY;
    for point in points {
        let units: BTreeSet<String> = [point["Unit"].as_str().unwrap_or_default().to_string()]
            .into_iter()
            .collect();
        assert_eq!(
            units,
            BTreeSet::from([SECONDS_UNIT.to_string()]),
            "case {case:?}: a response time is published in {SECONDS_UNIT}, got {point}"
        );
        let samples = required(case, point, "SampleCount");
        let sum = required(case, point, "Sum");
        let average = required(case, point, "Average");
        let minimum = required(case, point, "Minimum");
        let maximum = required(case, point, "Maximum");
        assert!(
            samples >= 1.0,
            "case {case:?}: a datapoint stands for the observations it aggregated, got {samples} \
             in {point}"
        );
        assert!(
            minimum > 0.0,
            "case {case:?}: a {TARGET_RESPONSE_TIME} is the span the call to the target took, so \
             every observation of it is positive, got {minimum} in {point}"
        );
        assert!(
            (average - sum / samples).abs() < TOLERANCE,
            "case {case:?}: the Average is the Sum of the spans over the number of them, so \
             {sum}/{samples} = {}, got {average} in {point}",
            sum / samples
        );
        assert!(
            minimum <= average && average <= maximum,
            "case {case:?}: the mean of the spans lies between the least and the greatest of \
             them, got {minimum} <= {average} <= {maximum} in {point}"
        );
        least = least.min(minimum);
        most = most.max(maximum);
    }
    (least, most)
}

/// RULE: see the module docs — the timing series is a measurement of the call the load balancer
/// made to the target, read back by its `Average` over a count of observations.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_target_response_time_a_watcher_reads_is_the_mean_of_the_measured_spans() {
    let (router, engine) = emulator();
    // The address the registration names belongs to an interface of the account, so a check of
    // it is one this emulator holds something behind.
    seed_workload_interface(&engine);

    // The load balancer, the listener whose DEFAULT action is a fixed response of its own, the
    // `ip` target group the one `forward` rule reaches, and that rule — every one of them
    // through the control plane's own operations.
    let (lb_arn, published) = create_load_balancer(&router, LOAD_BALANCER).await;
    let listener_arn = create_listener(&router, &lb_arn).await;
    let group = ip_target_group(&router, TARGET_GROUP, WORKLOAD_VPC).await;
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

    // The two identities the series is keyed by: the load balancer's own, and the narrowing to
    // the group whose targets answered.
    let own = json!([
        { "Name": LOAD_BALANCER_DIMENSION, "Value": load_balancer_dimension(&lb_arn) },
    ]);
    let narrowed = json!([
        { "Name": TARGET_GROUP_DIMENSION, "Value": target_group_dimension(&group) },
        { "Name": LOAD_BALANCER_DIMENSION, "Value": load_balancer_dimension(&lb_arn) },
    ]);

    // The window every read below folds, laid before any client traffic.
    let start = now_secs() - 2.0 * PERIOD;
    let before = datapoints(&router, &own, start, &STATISTICS).await;
    assert!(
        before.is_empty(),
        "before any client traffic: a load balancer that has called no target has timed nothing, \
         got {before:?}"
    );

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
        if !row.timed {
            // A request the load balancer answered itself called no target, so there is no span
            // to report for it: the count stands where the forwarded batches left it.
            stays_at(&router, case, &own, start, timed).await;
            continue;
        }

        #[allow(clippy::cast_precision_loss)]
        let requests = row.requests as f64;
        timed += requests;
        let points = observed(&router, case, &own, start, timed).await;
        let (row_least, row_most) = measured(case, &points);
        least = least.min(row_least);
        most = most.max(row_most);

        // The same observations under the group that answered: the narrowing a reader windows one
        // group's share of the load balancer's latency by.
        let narrowed_points = observed(&router, case, &narrowed, start, timed).await;
        measured(case, &narrowed_points);
        let (own_total, group_total) = (total(&points), total(&narrowed_points));
        assert!(
            (own_total - group_total).abs() < TOLERANCE,
            "case {case:?}: the spans the group's targets took are the spans the load balancer \
             timed, got {own_total} against {group_total}"
        );
    }

    // What no constant can satisfy: the spans DIFFER from one another, because each is the span
    // the call it was measured around really took.
    assert!(
        most > least,
        "expected the spans measured around {timed} separate calls to a target to differ, got \
         every one of them at {least} (a value handed back for every request rather than one \
         measured around each)"
    );

    // The read a latency watcher makes, naming the one statistic it wants: the mean is answered,
    // it is positive, and the statistics it did not ask for are not reported.
    let averages = datapoints(&router, &own, start, &["Average"]).await;
    assert!(
        !averages.is_empty(),
        "expected an Average of {TARGET_RESPONSE_TIME} for the {timed} requests a target \
         answered, got no datapoint at all"
    );
    for point in &averages {
        let average = required("the Average alone", point, "Average");
        assert!(
            average > 0.0,
            "expected the mean of measured spans to be positive, got {average} in {point}"
        );
        assert!(
            average >= least && average <= most,
            "expected the mean to lie between the extremes of the spans it was computed from \
             ({least} and {most}), got {average} in {point}"
        );
        for unasked in ["SampleCount", "Sum", "Minimum", "Maximum"] {
            assert!(
                figure(point, unasked).is_none(),
                "a read reports the statistics it asked for, so {unasked} is not among them, got \
                 {point}"
            );
        }
    }

    // Reading the series moved nothing of the load balancer: the registration still reads the
    // state that made it one requests were forwarded to.
    let reported = health_reaching(&router, "after the reads", &group, HEALTHY).await;
    assert!(
        !reported.is_empty() && reported.iter().all(|state| state == HEALTHY),
        "after the reads: expected the registration to still read {HEALTHY}, got {reported:?}"
    );
}
