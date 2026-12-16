// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for what `GetCapacityManagerMetricData` MEASURES: "time-series data for
//! metrics like unused capacity, utilization rates, and costs across On-Demand, Spot, and
//! Capacity Reservations", driven over the wire the service speaks (`ec2Query`, through the
//! crate's shared [`super::ec2_query`] harness).
//!
//! The refusals of the read — Capacity Manager off, a window with no data behind it, a request
//! whose own members cannot be served, and `DryRun` — are pinned by
//! [`super::capacity_manager_metric_data`]; what this suite pins is the DATA an account that
//! holds capacity is served:
//!
//! 1. MEASURED FROM THE ACCOUNT'S OWN CAPACITY: a datapoint is one period of one dimension
//!    combination, and the value of each named metric is a measurement of the capacity
//!    resources the account holds in that period — the reservations counted, their capacity in
//!    instance- and vCPU-hours, the part of it nothing used, the utilization of it and what it
//!    cost. Each row asserts the RULE (a count is the resources, hours are the capacity over
//!    the period, the unused part is the capacity less the usage), never one run's number;
//! 2. THE GROUPING DECIDES THE COMBINATIONS: the datapoints of a period are the distinct
//!    projections of those resources onto the dimensions the request grouped by, and a request
//!    that groups by nothing measures the whole account in one datapoint carrying no dimension;
//! 3. `FilterBy` NARROWS the capacity measured, by `equals` and by `in`;
//! 4. EACH METRIC IS MEASURED OVER THE CAPACITY IT NAMES: a `reservation-…` metric over the
//!    account's Capacity Reservations and an `unreserved-…` metric over the instances no Spot
//!    request launched, so a combination that holds one kind of capacity reports no value for
//!    the other's metrics;
//! 5. A METRIC THIS EMULATOR MEASURES NOTHING FOR REPORTS NO VALUE, and a request naming only
//!    such metrics is refused rather than served a datapoint of zeroes;
//! 6. PAGES: `MaxResults` cuts the datapoints into pages in one stable order, each but the last
//!    followed by the token the next is asked for with, and a token minted for one query is not
//!    resumed inside another's;
//! 7. THE TWO READS AGREE: once the metric read serves data, `GetCapacityManagerAttributes`
//!    bounds that data with its earliest and latest datapoint, and reading the metrics twice
//!    reports the same datapoints — a read measures, it does not move anything.
//!
//! Every wait here is a POLL for the condition it waits on — the account's initial ingestion
//! completes on the service's own clock — so nothing depends on how fast the host runs.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant, SystemTime};

use ec2::ops::types::METRIC_VALUES;
use ec2::state::iso8601_utc;
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{as_timestamp, call, element, error_code, indexed};
use super::wire::document;

/// The Region every call here is signed for: a Capacity Reservation reserves capacity in one
/// Availability Zone of it, and an instance launches into one.
const REGION: &str = "us-east-1";

/// An hour in seconds — the shortest `Period` the model admits (`Period`, range 3600..) and the
/// granularity every window below is written in.
const HOUR: i64 = 60 * 60;

/// How long a poll waits for the account's initial ingestion to complete before a case fails.
/// Far past the service's own transition span: all it bounds is a hang, since the poll returns
/// as soon as the condition holds.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between looks. Not a timeout: the loop's exit is the CONDITION.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The refusal an account with no data for the window asked about is answered with.
const NO_DATA_CODE: &str = "CapacityManager.DataNotAvailable";

/// One form field.
fn p(name: &str, value: impl Into<String>) -> (String, String) {
    (name.to_string(), value.into())
}

fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// A metric name of the modelled `Metric` catalog
/// (`smithy_query(query="shape",shape="Metric")`, the generated
/// [`ec2::ops::types::METRIC_VALUES`]), so a case can never name a metric the model does not
/// hold.
fn metric(name: &'static str) -> &'static str {
    assert!(
        METRIC_VALUES.contains(&name),
        "{name:?} must be one of the modelled Metric catalog's names"
    );
    name
}

/// `base` shifted by `seconds`, as the ISO 8601 UTC timestamp the wire carries a timestamp as —
/// so the two ends of one window come from ONE reading of the clock.
fn timestamp_from(base: SystemTime, seconds: i64) -> String {
    let shift = Duration::from_secs(seconds.unsigned_abs());
    iso8601_utc(if seconds < 0 { base - shift } else { base + shift })
}

/// The window every case asks about, from one reading of the clock: the two hours before it and
/// the hour after, by the hour.
///
/// Three periods, of which only the one holding `base` can have data: the capacity the cases
/// create starts when they create it, and "if the end time is beyond the latest ingested data,
/// it will be automatically adjusted to the latest available data point" (`EndTime`) keeps the
/// period after this instant out of the answer.
struct Window {
    start: String,
    end: String,
    /// The instant the period with data starts, in whole seconds since the epoch: the timestamp
    /// the datapoint of that period must carry.
    measured_period: f64,
}

fn window(base: SystemTime) -> Window {
    let start = timestamp_from(base, -2 * HOUR);
    let measured_period = as_timestamp(&start)
        .expect("the window's start must be a timestamp")
        .floor()
        + 2.0 * HOUR as f64;
    Window {
        start,
        end: timestamp_from(base, HOUR),
        measured_period,
    }
}

/// The form fields of one metric read over `window`: the metrics named, the window and the
/// granularity.
fn query(metrics: &[&str], window: &Window) -> Vec<(String, String)> {
    let mut params = indexed("MetricName", metrics);
    params.push(p("StartTime", window.start.clone()));
    params.push(p("EndTime", window.end.clone()));
    params.push(p("Period", HOUR.to_string()));
    params
}

/// One `GetCapacityManagerMetricData` call.
async fn metric_data(router: &MultiServiceRouter, params: &[(String, String)]) -> (u16, String) {
    call(router, REGION, "GetCapacityManagerMetricData", params).await
}

/// Turn Capacity Manager on for the account.
async fn enable(router: &MultiServiceRouter, case: &str) {
    let (status, body) = call(router, REGION, "EnableCapacityManager", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: EnableCapacityManager must succeed, got {status} with body {body}"
    );
}

/// What one seeded Capacity Reservation is: where its capacity is, what it is of, and how much
/// of it there is.
struct Reserved {
    zone: &'static str,
    zone_id: &'static str,
    instance_type: &'static str,
    family: &'static str,
    instances: i64,
    /// The vCPUs one instance of that type runs on, which is what turns an instance-counted
    /// metric into its `-vcpu` counterpart. Read back off `DescribeInstanceTypes` by
    /// [`published_vcpus`] rather than trusted from here.
    vcpus: i64,
}

/// The reservations the rules are asserted over: two in one zone sharing a family, one in
/// another zone with its own family — so a grouping folds some together and keeps others
/// apart — and three different sizes, so a measurement is never a constant.
const RESERVED: [Reserved; 3] = [
    Reserved {
        zone: "us-east-1a",
        zone_id: "use1-az1",
        instance_type: "m5.large",
        family: "m5",
        instances: 2,
        vcpus: 2,
    },
    Reserved {
        zone: "us-east-1a",
        zone_id: "use1-az1",
        instance_type: "m5.xlarge",
        family: "m5",
        instances: 3,
        vcpus: 4,
    },
    Reserved {
        zone: "us-east-1b",
        zone_id: "use1-az2",
        instance_type: "c5.2xlarge",
        family: "c5",
        instances: 1,
        vcpus: 8,
    },
];

/// The vCPUs `DescribeInstanceTypes` publishes for `instance_type`: the fixtures' own vCPU
/// counts are checked against the catalog, so a `-vcpu` assertion is made against the facts
/// this service publishes rather than against a number written twice.
async fn published_vcpus(router: &MultiServiceRouter, instance_type: &str) -> i64 {
    let params = vec![p("InstanceType.1", instance_type)];
    let (status, body) = call(router, REGION, "DescribeInstanceTypes", &params).await;
    assert_eq!(
        status, 200,
        "DescribeInstanceTypes for {instance_type} must succeed, got {status} with body {body}"
    );
    element(&body, "defaultVCpus")
        .and_then(|text| text.parse::<i64>().ok())
        .unwrap_or_else(|| panic!("the published type must report its vCPUs: {body}"))
}

/// Reserve the capacity one fixture names.
async fn reserve(router: &MultiServiceRouter, fixture: &Reserved) {
    let params = vec![
        p("AvailabilityZone", fixture.zone),
        p("InstanceType", fixture.instance_type),
        p("InstancePlatform", "Linux/UNIX"),
        p("InstanceCount", fixture.instances.to_string()),
    ];
    let (status, body) = call(router, REGION, "CreateCapacityReservation", &params).await;
    assert_eq!(
        status, 200,
        "CreateCapacityReservation for {} must succeed, got {status} with body {body}",
        fixture.instance_type
    );
}

/// An emulator with Capacity Manager on and every [`RESERVED`] fixture reserved, and the
/// [`Window`] a case over that capacity asks about.
///
/// The window is read from the clock BEFORE any capacity is created, so every second of capacity
/// the account holds falls inside the window's measured period however long the setup takes. A
/// window read AFTERWARDS starts its measured period at that reading, which leaves the capacity
/// created before it in the period before the measured one — a datapoint of its own, reported as
/// soon as a whole second of capacity fell in that earlier period. What the read then answers
/// would depend on how fast the host ran the setup rather than on the capacity the account holds.
async fn account_with_reservations(case: &str) -> (MultiServiceRouter, Window) {
    let window = window(SystemTime::now());
    let router = emulator();
    enable(&router, case).await;
    for fixture in &RESERVED {
        reserve(&router, fixture).await;
    }
    (router, window)
}

/// Launch one on-demand instance of `instance_type`, answering its id.
async fn launch(router: &MultiServiceRouter, instance_type: &str, zone: &str) -> String {
    let image_id = catalog_image();
    let params = vec![
        p("ImageId", image_id),
        p("MinCount", "1"),
        p("MaxCount", "1"),
        p("InstanceType", instance_type),
        p("Placement.AvailabilityZone", zone),
    ];
    let (status, body) = call(router, REGION, "RunInstances", &params).await;
    assert_eq!(
        status, 200,
        "RunInstances must succeed, got {status} with body {body}"
    );
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("RunInstances must report the instance it minted: {body}"))
}

/// An AMI of the published catalog a fresh account can already see, read out of the service's
/// own state: a launch must name an image the account can resolve, so no id is invented here.
fn catalog_image() -> String {
    let state = ec2::state::ComAmazonawsEc2Amazonec2State::default();
    state
        .images
        .iter()
        .find(|(_, image)| image.platform.is_none())
        .map(|(image_id, _)| image_id.clone())
        .expect("a fresh account must publish a Linux AMI")
}

/// One reported datapoint: the period it measures, the combination it belongs to and the value
/// of each metric it carries.
#[derive(Debug, Clone)]
struct Point {
    timestamp: f64,
    dimensions: BTreeMap<String, String>,
    values: BTreeMap<String, f64>,
    /// Whether the datapoint carried a `<dimension>` at all: a request that groups by nothing
    /// identifies its datapoint by no dimension value.
    has_dimension: bool,
}

impl Point {
    /// The value the datapoint reports for `metric`, or `None` when it reports none.
    fn value(&self, metric: &str) -> Option<f64> {
        self.values.get(metric).copied()
    }

    /// The value the datapoint must report for `metric`, or a panic naming the case.
    fn required(&self, case: &str, metric: &str) -> f64 {
        self.value(metric).unwrap_or_else(|| {
            panic!("case {case:?}: expected a value for {metric}, got {self:?}")
        })
    }
}

/// Every datapoint one successful answer carries, and the `NextToken` it carries.
fn reported(case: &str, body: &str) -> (Vec<Point>, Option<String>) {
    let parsed = document(case, body);
    let root = parsed.root_element();
    let points = root
        .children()
        .filter(|node| node.is_element() && node.tag_name().name() == "metricDataResultSet")
        .flat_map(|set| {
            set.children()
                .filter(|node| node.is_element())
                .map(|item| {
                    let dimension = item
                        .children()
                        .find(|node| node.is_element() && node.tag_name().name() == "dimension");
                    Point {
                        timestamp: item
                            .children()
                            .find(|node| {
                                node.is_element() && node.tag_name().name() == "timestamp"
                            })
                            .and_then(|node| as_timestamp(node.text().unwrap_or_default()))
                            .unwrap_or_else(|| {
                                panic!("case {case:?}: every datapoint must carry a timestamp: {body}")
                            }),
                        dimensions: dimension
                            .map(|dimension| {
                                dimension
                                    .children()
                                    .filter(|node| node.is_element())
                                    .map(|node| {
                                        (
                                            node.tag_name().name().to_string(),
                                            node.text().unwrap_or_default().to_string(),
                                        )
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                        has_dimension: dimension.is_some(),
                        values: item
                            .children()
                            .filter(|node| {
                                node.is_element() && node.tag_name().name() == "metricValueSet"
                            })
                            .flat_map(|set| set.children().filter(|node| node.is_element()))
                            .map(|value| {
                                let name = value
                                    .children()
                                    .find(|node| {
                                        node.is_element() && node.tag_name().name() == "metric"
                                    })
                                    .map(|node| node.text().unwrap_or_default().to_string())
                                    .unwrap_or_else(|| {
                                        panic!(
                                            "case {case:?}: every metric value must name its \
                                             metric: {body}"
                                        )
                                    });
                                let number = value
                                    .children()
                                    .find(|node| {
                                        node.is_element() && node.tag_name().name() == "value"
                                    })
                                    .and_then(|node| node.text().unwrap_or_default().parse().ok())
                                    .unwrap_or_else(|| {
                                        panic!(
                                            "case {case:?}: every metric value must be a number: \
                                             {body}"
                                        )
                                    });
                                (name, number)
                            })
                            .collect(),
                    }
                })
                .collect::<Vec<Point>>()
        })
        .collect();
    (points, element(body, "nextToken"))
}

/// Ask the metric read until it is SERVED, or a deadline far past the service's own transition
/// span passes: the account's initial ingestion completes on the service's clock, and until it
/// has there is no data to measure ("initial ingestion may take several hours after enabling
/// Capacity Manager"). The capacity created just before the call also has to have been held for
/// a whole second of the period before it measures one.
///
/// A poll, not a wait: it returns as soon as the read answers, and all the deadline bounds is a
/// hang.
async fn served(
    router: &MultiServiceRouter,
    case: &str,
    params: &[(String, String)],
) -> (Vec<Point>, Option<String>) {
    let deadline = Instant::now() + POLL_DEADLINE;
    let mut last = (0u16, String::new());
    while Instant::now() < deadline {
        let (status, body) = metric_data(router, params).await;
        if status == 200 {
            return reported(case, &body);
        }
        assert_eq!(
            error_code(&body),
            NO_DATA_CODE,
            "case {case:?}: while no data was available the read must be refused \
             {NO_DATA_CODE}, got {status} with body {body}"
        );
        last = (status, body);
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case {case:?}: the read must be served once the account's ingestion has completed, \
         last answer was {} with body {}",
        last.0, last.1
    );
}

/// [`served`], looked at again until the answer HOLDS what the case is about (`holds`), or the
/// same generous [`POLL_DEADLINE`] passes.
///
/// Capacity measures a period only once it has been held for a whole second OF that period, and
/// each read measures the account against the instant it is made, so the first answer a read is
/// served can still be missing capacity the case created an instant before it — which would
/// leave the case decided by how fast the host ran the setup. The wait is therefore on the
/// CONDITION rather than on a span: a loaded host only looks more times, and a measurement that
/// never comes to hold it fails naming what the last answer carried.
async fn served_holding(
    router: &MultiServiceRouter,
    case: &str,
    params: &[(String, String)],
    holds: impl Fn(&[Point]) -> bool,
) -> (Vec<Point>, Option<String>) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let answered = served(router, case, params).await;
        if holds(&answered.0) {
            return answered;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the measurement must come to hold the capacity the case created, \
             last answer carried {:?}",
            answered.0
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// [`served_holding`] for the commonest form of that condition: the answer reports a datapoint
/// for the combination whose `instanceType` is `instance_type`.
///
/// A datapoint measures the capacity a period HELD, counted in whole seconds, so capacity
/// created in the same second as the read has been held for none of the period yet and is
/// measured from the next second on. The read is served as soon as ANY of the account's
/// capacity has been held for a second, which need not be the YOUNGEST resource — so a case
/// about the youngest polls for ITS datapoint rather than for the first served answer.
async fn served_measuring(
    router: &MultiServiceRouter,
    case: &str,
    params: &[(String, String)],
    instance_type: &str,
) -> (Vec<Point>, Option<String>) {
    served_holding(router, case, params, |points| {
        points.iter().any(|point| {
            point.dimensions.get("instanceType").map(String::as_str) == Some(instance_type)
        })
    })
    .await
}

/// [`served_holding`] for the condition every case that measures the account's WHOLE reserved
/// capacity waits on: the answer counts every one of the [`RESERVED`] fixtures, whatever
/// combinations the request's grouping folds them into.
///
/// The reservations are created an instant apart, and a datapoint measures the capacity a period
/// HELD, counted in whole seconds, so the read is served as soon as the FIRST of them has been
/// held for a second of the period — an answer that can still be missing the youngest. A case
/// about all of the account's capacity therefore polls for all of it rather than being decided by
/// how fast the host ran the setup. The request must name `reservation-total-count`, which is the
/// metric the condition is read off.
async fn served_counting_every_reservation(
    router: &MultiServiceRouter,
    case: &str,
    params: &[(String, String)],
) -> (Vec<Point>, Option<String>) {
    served_holding(router, case, params, |points| {
        points
            .iter()
            .filter_map(|point| point.value("reservation-total-count"))
            .sum::<f64>()
            >= RESERVED.len() as f64
    })
    .await
}

// ---------------------------------------------------------------------------
// RULE 1: a datapoint is a measurement of the account's own capacity
// ---------------------------------------------------------------------------

/// Each datapoint of the measured period reports, for the combination it belongs to, the
/// capacity that combination's reservations hold: counted, in instance- and vCPU-hours, split
/// into the part in use and the part not, and priced.
#[tokio::test]
async fn each_metric_value_is_a_measurement_of_the_capacity_the_combination_holds() {
    let case = "three reservations grouped by instance type";
    let (router, window) = account_with_reservations(case).await;

    let metrics = [
        metric("reservation-total-count"),
        metric("reservation-total-capacity-hrs-inst"),
        metric("reservation-total-capacity-hrs-vcpu"),
        metric("reservation-unused-total-capacity-hrs-inst"),
        metric("reservation-max-size-inst"),
        metric("reservation-min-size-inst"),
        metric("reservation-avg-utilization-inst"),
        metric("reservation-total-estimated-cost"),
    ];
    let mut params = query(&metrics, &window);
    params.extend(indexed("GroupBy", &["instance-type"]));

    // Every reserved combination measures the period before the rows below are read: the
    // reservations were created an instant apart, so what is waited for is all three measuring.
    let (points, next_token) =
        served_holding(&router, case, &params, |points| points.len() == RESERVED.len()).await;
    assert_eq!(
        next_token, None,
        "case {case:?}: a page holding every datapoint must carry no token, got {next_token:?}"
    );
    assert_eq!(
        points.len(),
        RESERVED.len(),
        "case {case:?}: expected one datapoint per reserved instance type, got {points:?}"
    );

    for fixture in &RESERVED {
        let point = points
            .iter()
            .find(|point| {
                point.dimensions.get("instanceType").map(String::as_str)
                    == Some(fixture.instance_type)
            })
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a datapoint for {}, got {points:?}",
                    fixture.instance_type
                )
            });
        let case = format!("{case}, {}", fixture.instance_type);
        // The published facts of the type, not a number written twice.
        let vcpus = published_vcpus(&router, fixture.instance_type).await;
        assert_eq!(
            vcpus, fixture.vcpus,
            "case {case:?}: the fixture's vCPUs must be the ones the service publishes"
        );

        // The datapoint measures the period of the window that holds the capacity.
        assert!(
            (point.timestamp - window.measured_period).abs() < 1.0,
            "case {case:?}: expected the datapoint of the period starting at {}, got {}",
            window.measured_period,
            point.timestamp
        );
        // One reservation holds the combination's capacity, so the count is one and the two
        // extremes are both that reservation's size.
        let count = point.required(&case, "reservation-total-count");
        assert_eq!(
            count, 1.0,
            "case {case:?}: expected the one reservation of the combination counted, got {count}"
        );
        for extreme in ["reservation-max-size-inst", "reservation-min-size-inst"] {
            let size = point.required(&case, extreme);
            assert_eq!(
                size, fixture.instances as f64,
                "case {case:?}: expected {extreme} to be the reservation's instances, got {size}"
            );
        }
        // The capacity-hours are that capacity over the part of the period it was held for, so
        // they are above nothing and at most the whole period's worth.
        let instance_hours = point.required(&case, "reservation-total-capacity-hrs-inst");
        assert!(
            instance_hours > 0.0 && instance_hours <= fixture.instances as f64,
            "case {case:?}: expected instance-hours in (0, {}], got {instance_hours}",
            fixture.instances
        );
        let vcpu_hours = point.required(&case, "reservation-total-capacity-hrs-vcpu");
        assert!(
            (vcpu_hours - instance_hours * vcpus as f64).abs() < 1e-9,
            "case {case:?}: expected the vCPU-hours to be the instance-hours of a {vcpus}-vCPU \
             type, got {vcpu_hours} against {instance_hours}"
        );
        // Nothing is using the reserved capacity, so all of it is unused and its utilization
        // is nothing — the usage is what the capacity less the unused part leaves.
        let unused = point.required(&case, "reservation-unused-total-capacity-hrs-inst");
        assert!(
            (unused - instance_hours).abs() < 1e-9,
            "case {case:?}: expected every capacity-hour unused while no instance uses the \
             reservation, got {unused} of {instance_hours}"
        );
        let utilization = point.required(&case, "reservation-avg-utilization-inst");
        assert_eq!(
            utilization, 0.0,
            "case {case:?}: expected no utilization of an unused reservation, got {utilization}"
        );
        // Reserved capacity is paid for whether or not it is used, so its cost is above
        // nothing and grows with the capacity-hours it is charged on.
        let cost = point.required(&case, "reservation-total-estimated-cost");
        assert!(
            cost > 0.0,
            "case {case:?}: expected the reserved capacity to cost something, got {cost}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE 2: the grouping decides which combinations are measured
// ---------------------------------------------------------------------------

/// The datapoints of the measured period are the distinct projections of the account's
/// reservations onto the dimensions the request grouped by: each row groups by something else,
/// and the combinations — and the reservations counted under each — follow from the fixtures
/// rather than from a list written beside them.
#[tokio::test]
async fn the_grouping_decides_which_combinations_are_measured() {
    /// The dimension value one reservation carries for the grouping of a row.
    type GroupedBy = fn(&Reserved) -> &'static str;

    // (case, the dimensions grouped by, the member read back, the value a fixture carries)
    let rows: [(&str, &[&str], &str, GroupedBy); 4] = [
        (
            "grouped by instance type",
            &["instance-type"],
            "instanceType",
            |fixture| fixture.instance_type,
        ),
        (
            "grouped by instance family",
            &["instance-family"],
            "instanceFamily",
            |fixture| fixture.family,
        ),
        (
            "grouped by zone",
            &["availability-zone-id"],
            "availabilityZoneId",
            |fixture| fixture.zone_id,
        ),
        (
            "grouped by the Region the capacity is in",
            &["resource-region"],
            "resourceRegion",
            // Every zone the fixtures reserve capacity in is a zone of the one Region.
            |_| REGION,
        ),
    ];

    for (case, group_by, member, grouped_by) in rows {
        let (router, window) = account_with_reservations(case).await;
        let mut params = query(&[metric("reservation-total-count")], &window);
        params.extend(indexed("GroupBy", group_by));

        // Every reservation of the account measures the period before the combinations are
        // read: they were created an instant apart, so what is waited for is the account's own
        // count holding them all.
        let (points, _) = served_counting_every_reservation(&router, case, &params).await;
        let measured: BTreeMap<String, f64> = points
            .iter()
            .map(|point| {
                (
                    point
                        .dimensions
                        .get(member)
                        .cloned()
                        .unwrap_or_else(|| panic!("case {case:?}: expected a {member}: {point:?}")),
                    point.required(case, "reservation-total-count"),
                )
            })
            .collect();
        let wanted: BTreeMap<String, f64> =
            RESERVED.iter().fold(BTreeMap::new(), |mut counted, fixture| {
                *counted.entry(grouped_by(fixture).to_string()).or_insert(0.0) += 1.0;
                counted
            });
        assert_eq!(
            measured, wanted,
            "case {case:?}: expected the reservations counted per combination to be {wanted:?}, \
             got {measured:?}"
        );
        // A combination carries exactly the dimensions the request grouped by.
        for point in &points {
            let members: BTreeSet<&str> = point.dimensions.keys().map(String::as_str).collect();
            assert_eq!(
                members,
                BTreeSet::from([member]),
                "case {case:?}: expected a combination of exactly the grouped dimensions, got \
                 {point:?}"
            );
        }
    }

    // A request that groups by nothing measures the whole account in one datapoint, which no
    // dimension value identifies.
    let case = "grouped by nothing";
    let (router, window) = account_with_reservations(case).await;
    let params = query(&[metric("reservation-total-count")], &window);
    // Every reservation of the account measures the period before the count is read: they were
    // created an instant apart, so what is waited for is the account's own count holding them.
    let (points, _) = served_counting_every_reservation(&router, case, &params).await;
    assert_eq!(
        points.len(),
        1,
        "case {case:?}: expected the account measured in one datapoint, got {points:?}"
    );
    assert!(
        !points[0].has_dimension,
        "case {case:?}: expected no dimension to identify an ungrouped datapoint, got {:?}",
        points[0]
    );
    let count = points[0].required(case, "reservation-total-count");
    assert_eq!(
        count,
        RESERVED.len() as f64,
        "case {case:?}: expected every reservation of the account counted, got {count}"
    );
}

// ---------------------------------------------------------------------------
// RULE 3: a filter condition narrows the capacity measured
// ---------------------------------------------------------------------------

/// A condition keeps the capacity whose dimension it names — the first value for `equals`, any
/// of them for `in` — so the datapoints are those of the capacity that remains.
#[tokio::test]
async fn a_filter_condition_narrows_the_capacity_measured() {
    // (case, the comparison, the values it compares against, the types measured)
    let rows: [(&str, &str, &[&str], &[&str]); 4] = [
        (
            "equals one reserved type",
            "equals",
            &["m5.large"],
            &["m5.large"],
        ),
        (
            "equals reads only the first value",
            "equals",
            &["c5.2xlarge", "m5.large"],
            &["c5.2xlarge"],
        ),
        (
            "in two of the reserved types",
            "in",
            &["m5.xlarge", "c5.2xlarge"],
            &["m5.xlarge", "c5.2xlarge"],
        ),
        (
            "in a type the account reserved none of",
            "in",
            &["r6g.medium"],
            &[],
        ),
    ];

    for (case, comparison, values, expected) in rows {
        let (router, window) = account_with_reservations(case).await;
        let mut params = query(&[metric("reservation-total-count")], &window);
        params.extend(indexed("GroupBy", &["instance-type"]));
        params.push(p("FilterBy.1.DimensionCondition.Dimension", "instance-type"));
        params.push(p("FilterBy.1.DimensionCondition.Comparison", comparison));
        params.extend(indexed("FilterBy.1.DimensionCondition.Value", values));

        // A condition that selects no capacity leaves nothing to measure, which is the
        // account's "no data for what you asked about" rather than an empty 200.
        if expected.is_empty() {
            let (status, body) = metric_data(&router, &params).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the read refused when the filter selects no capacity, \
                 got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                NO_DATA_CODE,
                "case {case:?}: expected {NO_DATA_CODE}, got {body}"
            );
            continue;
        }

        // The capacity the filter KEEPS measures the period before the rows are read: the
        // reservations were created an instant apart, so what is waited for is a datapoint for
        // each type the condition selects.
        let (points, _) = served_holding(&router, case, &params, |points| {
            expected.iter().all(|value| {
                points.iter().any(|point| {
                    point.dimensions.get("instanceType").map(String::as_str) == Some(*value)
                })
            })
        })
        .await;
        let measured: BTreeSet<String> = points
            .iter()
            .filter_map(|point| point.dimensions.get("instanceType").cloned())
            .collect();
        let wanted: BTreeSet<String> = expected.iter().map(|value| (*value).to_string()).collect();
        assert_eq!(
            measured, wanted,
            "case {case:?}: expected the capacity of {wanted:?} measured, got {measured:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE 4: each metric is measured over the capacity it names
// ---------------------------------------------------------------------------

/// A `reservation-…` metric is measured over the account's Capacity Reservations and an
/// `unreserved-…` metric over the instances no Spot request launched, so a combination holding
/// one kind of capacity reports no value for the other kind's metrics.
#[tokio::test]
async fn each_metric_is_measured_over_the_capacity_it_names() {
    let case = "a reservation and an on-demand instance of another type";
    let (router, window) = account_with_reservations(case).await;
    // An instance of a type the account reserved none of, so the two kinds of capacity never
    // share a combination.
    let instance_type = "t3.micro";
    launch(&router, instance_type, "us-east-1a").await;

    let reservation_metric = metric("reservation-total-count");
    let usage_metric = metric("unreserved-total-usage-hrs-inst");
    let mut params = query(&[reservation_metric, usage_metric], &window);
    params.extend(indexed("GroupBy", &["instance-type"]));

    // The instance is the youngest capacity of the account, so the read is polled until ITS
    // datapoint is reported rather than until the read is first served.
    let (points, _) = served_measuring(&router, case, &params, instance_type).await;
    let by_type: BTreeMap<String, Point> = points
        .iter()
        .map(|point| {
            (
                point
                    .dimensions
                    .get("instanceType")
                    .cloned()
                    .unwrap_or_default(),
                point.clone(),
            )
        })
        .collect();

    // The reserved capacity reports the reservation metric and no instance usage: no instance
    // of that type is running.
    let reserved = by_type
        .get(RESERVED[0].instance_type)
        .unwrap_or_else(|| panic!("case {case:?}: expected a datapoint for the reservation: {points:?}"));
    assert_eq!(
        reserved.value(reservation_metric),
        Some(1.0),
        "case {case:?}: expected the reservation counted, got {reserved:?}"
    );
    assert_eq!(
        reserved.value(usage_metric),
        None,
        "case {case:?}: expected no unreserved usage where no instance runs, got {reserved:?}"
    );

    // The instance reports the usage metric and no reservation: it is capacity no reservation
    // of the account covers.
    let running = by_type
        .get(instance_type)
        .unwrap_or_else(|| panic!("case {case:?}: expected a datapoint for the instance: {points:?}"));
    let usage = running.required(case, usage_metric);
    assert!(
        usage > 0.0 && usage <= 1.0,
        "case {case:?}: expected the instance's usage-hours in (0, 1], got {usage}"
    );
    assert_eq!(
        running.value(reservation_metric),
        None,
        "case {case:?}: expected no reservation counted for instance capacity, got {running:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE 5: a metric nothing here measures reports no value
// ---------------------------------------------------------------------------

/// A metric whose quantity this emulator holds nothing to measure reports NO value beside the
/// metrics it does measure — and a request naming only such metrics is refused rather than
/// served a datapoint of zeroes.
#[tokio::test]
async fn a_metric_this_emulator_measures_nothing_for_reports_no_value() {
    let case = "measured and unmeasurable metrics in one request";
    let (router, window) = account_with_reservations(case).await;

    // Each names a quantity nothing in this emulator holds: the capacity a fleet asked for and
    // how much of it was fulfilled, the interruptions of a Spot instance, and a reservation's
    // future or committed term.
    let unmeasurable = [
        metric("capacity-total-requested-vcpu"),
        metric("spot-total-interruptions-inst"),
        metric("reservation-avg-future-size-inst"),
    ];
    let measured = metric("reservation-total-count");

    let mut named = vec![measured];
    named.extend(unmeasurable);
    let mut params = query(&named, &window);
    params.extend(indexed("GroupBy", &["instance-type"]));
    let (points, _) = served(&router, case, &params).await;
    for point in &points {
        assert_eq!(
            point.values.keys().cloned().collect::<Vec<String>>(),
            vec![measured.to_string()],
            "case {case:?}: expected only the metric this emulator measures reported, got \
             {point:?}"
        );
    }

    // Nothing measurable was asked for at all: the account has no data for that question.
    let params = query(&unmeasurable, &window);
    let (status, body) = metric_data(&router, &params).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a read of only unmeasurable metrics refused, got {status} with \
         body {body}"
    );
    assert_eq!(
        error_code(&body),
        NO_DATA_CODE,
        "case {case:?}: expected {NO_DATA_CODE}, got {body}"
    );
}

// ---------------------------------------------------------------------------
// RULE 6: the datapoints are paged in one stable order
// ---------------------------------------------------------------------------

/// `MaxResults` cuts the datapoints into pages followed by the token the next page is asked for
/// with, the walk reports every datapoint exactly once, and a token minted for one query is
/// refused for another.
#[tokio::test]
async fn the_datapoints_are_paged_in_one_stable_order() {
    let case = "a page of one datapoint at a time";
    let (router, window) = account_with_reservations(case).await;
    let mut params = query(&[metric("reservation-total-count")], &window);
    params.extend(indexed("GroupBy", &["instance-type"]));

    // What the walk below is asserted against is the account's whole reserved capacity, so the
    // datapoints to page over have to be measured before the paging starts: the unpaged read is
    // polled until every reservation is counted, and only then is the page size asked for.
    served_counting_every_reservation(&router, case, &params).await;
    params.push(p("MaxResults", "1"));

    // The first page is asked for until the account's ingestion has completed; the rest follow
    // its token.
    let (page, mut token) = served(&router, case, &params).await;
    assert_eq!(
        page.len(),
        1,
        "case {case:?}: expected the page size asked for, got {page:?}"
    );
    let mut walked: Vec<String> = page
        .iter()
        .filter_map(|point| point.dimensions.get("instanceType").cloned())
        .collect();
    let mut pages = 1;
    while let Some(next) = token.clone() {
        pages += 1;
        assert!(
            pages <= RESERVED.len() + 1,
            "case {case:?}: a walk of {} datapoints must not take {pages} pages",
            RESERVED.len()
        );
        let mut asked = params.clone();
        asked.push(p("NextToken", next));
        let (status, body) = metric_data(&router, &asked).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a page the token names must be served, got {status} with body {body}"
        );
        let (page, next_token) = reported(case, &body);
        walked.extend(
            page.iter()
                .filter_map(|point| point.dimensions.get("instanceType").cloned()),
        );
        token = next_token;
    }
    assert_eq!(
        pages,
        RESERVED.len(),
        "case {case:?}: expected one page per datapoint, got {pages}"
    );
    let distinct: BTreeSet<&String> = walked.iter().collect();
    assert_eq!(
        distinct.len(),
        walked.len(),
        "case {case:?}: expected every datapoint reported once, got {walked:?}"
    );
    assert_eq!(
        distinct.len(),
        RESERVED.len(),
        "case {case:?}: expected the walk to report every datapoint, got {walked:?}"
    );

    // A token names a position in the order of ONE query, so another query refuses it.
    let (_, token) = served(&router, case, &params).await;
    let token = token.unwrap_or_else(|| panic!("case {case:?}: a cut page must carry a token"));
    let mut other = query(&[metric("reservation-total-capacity-hrs-inst")], &window);
    other.extend(indexed("GroupBy", &["instance-type"]));
    other.push(p("MaxResults", "1"));
    other.push(p("NextToken", token));
    let (status, body) = metric_data(&router, &other).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a token of another query refused, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidPaginationToken",
        "case {case:?}: expected InvalidPaginationToken, got {body}"
    );
}

// ---------------------------------------------------------------------------
// RULE 7: the report of what data exists and the read of it agree
// ---------------------------------------------------------------------------

/// Once the metric read serves data, the attributes read bounds that data with its earliest and
/// latest datapoint — and reading the metrics again reports the same datapoints: a read
/// measures, it moves nothing.
#[tokio::test]
async fn the_attributes_read_bounds_the_data_the_metric_read_answers_from() {
    let case = "an account whose capacity has been measured";
    let (router, window) = account_with_reservations(case).await;
    let mut params = query(&[metric("reservation-total-count")], &window);
    params.extend(indexed("GroupBy", &["instance-type"]));

    // The two reads are compared with each other, so the first has to measure the account's whole
    // reserved capacity: otherwise the youngest reservation could be missing from the first
    // answer and present in the second, which is the setup's timing rather than a read moving
    // anything.
    let (first, _) = served_counting_every_reservation(&router, case, &params).await;

    let (status, body) = call(&router, REGION, "GetCapacityManagerAttributes", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the attributes read must be served, got {status} with body {body}"
    );
    let earliest = element(&body, "earliestDatapointTimestamp")
        .and_then(|text| as_timestamp(&text))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the earliest datapoint of measured data: {body}")
        });
    let latest = element(&body, "latestDatapointTimestamp")
        .and_then(|text| as_timestamp(&text))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the latest datapoint of measured data: {body}")
        });
    assert!(
        earliest <= latest,
        "case {case:?}: expected the earliest datapoint at or before the latest, got {earliest} \
         and {latest}"
    );
    // The data the metric read answered from lies in that window: the period it measured
    // starts before the latest datapoint, and the capacity measured began at the earliest.
    for point in &first {
        assert!(
            point.timestamp <= latest + 1.0,
            "case {case:?}: expected every measured period to start by the latest datapoint \
             {latest}, got {}",
            point.timestamp
        );
    }

    // Asking again measures the same capacity: the same combinations, each still holding its
    // one reservation.
    let (status, body) = metric_data(&router, &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the second read must be served too, got {status} with body {body}"
    );
    let (again, _) = reported(case, &body);
    let combinations = |points: &[Point]| -> BTreeMap<String, f64> {
        points
            .iter()
            .map(|point| {
                (
                    point
                        .dimensions
                        .get("instanceType")
                        .cloned()
                        .unwrap_or_default(),
                    point.value("reservation-total-count").unwrap_or_default(),
                )
            })
            .collect()
    };
    assert_eq!(
        combinations(&again),
        combinations(&first),
        "case {case:?}: expected the same datapoints on a second read, got {again:?} after \
         {first:?}"
    );
}
