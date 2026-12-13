// SPDX-License-Identifier: CC0-1.0

//! What a window's statistics are made of: the frames published into it.
//!
//! RULE under test: **`GetMetricStatistics` "aggregates data points based on the length of the
//! period that you specify", and `Datapoint$Average` is the average of the observations in that
//! period — so over a window in which an end-to-end series and the component series it is
//! composed of hold the same `SampleCount`, the end-to-end `Average` is the SUM of the component
//! averages.** That identity is what a diagnosis attributes a breach by: a client that reads a
//! raised end-to-end latency and the component series beside it accounts for the whole of the
//! reading, rather than for a part of it. It is a property of the aggregation, so it holds at
//! every period a read may ask for and whatever the frames were published by.
//!
//! This is the CloudWatch half of the rule the router's retired
//! `zz_probe_latency_breach` suite drove over a stack-deployed publisher: the aggregation is this
//! service's own, so the rule is read here, through this service's own `PutMetricData` and
//! `GetMetricStatistics`, rather than in the assembled router's one test binary.
//!
//! The rows differ along what the rule generalises over: how many frames a window holds, how the
//! end-to-end reading of each frame SPLITS between its two components (evenly, lopsidedly, with a
//! component contributing nothing at all, and over fractional milliseconds), and the period the
//! window is read at.
//!
//! Member and doc source: `smithy_query(query="operation", operation="GetMetricStatistics")` for
//! the read and its `Average`/`SampleCount`, and
//! `smithy_query(query="shape", shape="MetricDatum")` for the published frame.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, now_secs, ok};

/// The namespace every series of this suite is published under.
const NAMESPACE: &str = "MyApp/LatencyDecomposition";

/// The periods a window is read at: the sub-minute division a diagnosis watches and the minute
/// itself. The identity is the aggregation's, so it must hold at either.
const PERIODS: [i64; 2] = [10, 60];

/// How close the sum of the component averages must come to the end-to-end average. The values
/// are doubles on the wire, so the comparison allows for the last bits of a float rather than
/// demanding bit equality.
const TOLERANCE: f64 = 1e-6;

/// One frame of a publisher's report: how long the internal pipeline took and how long the
/// dependency took, in milliseconds. The end-to-end reading of the frame is their sum, which is
/// what makes the published series decomposable at all.
type Frame = (f64, f64);

/// Publish one frame into the three series, all three observations carrying the SAME time stamp,
/// so each of them lands in the same window.
async fn publish_frame(
    router: &MultiServiceRouter,
    suffix: &str,
    timestamp: f64,
    (internal, dependency): Frame,
) {
    // Stored at high resolution, so the sub-minute window a diagnosis watches resolves the
    // frames at all: `MetricDatum$StorageResolution` is "valid values are 1 and 60 … high
    // resolution … with one-second granularity".
    let datum = |name: &str, value: f64| {
        json!({
            "MetricName": format!("{name}{suffix}"),
            "Value": value,
            "Unit": "Milliseconds",
            "Timestamp": timestamp,
            "StorageResolution": 1,
        })
    };
    ok(
        router,
        "PutMetricData",
        &json!({
            "Namespace": NAMESPACE,
            "MetricData": [
                datum("EndToEndLatency", internal + dependency),
                datum("InternalPipelineLatency", internal),
                datum("DependencyLatency", dependency),
            ],
        }),
    )
    .await;
}

/// The `(Average, SampleCount)` of the ONE window `[start, start + period)` holds for `metric`.
async fn window_statistics(
    router: &MultiServiceRouter,
    case: &str,
    metric: &str,
    start: f64,
    period: i64,
) -> (f64, f64) {
    let body = ok(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": NAMESPACE,
            "MetricName": metric,
            "Dimensions": [],
            "StartTime": start,
            "EndTime": start + f64::from(i32::try_from(period).unwrap_or(60)),
            "Period": period,
            "Statistics": ["Average", "SampleCount"],
        }),
    )
    .await;
    let points = body["Datapoints"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        points.len(),
        1,
        "case {case}: expected one window of {metric} over [{start}, +{period}), got {body}"
    );
    let point = &points[0];
    (
        point["Average"].as_f64().unwrap_or(f64::NAN),
        point["SampleCount"].as_f64().unwrap_or(f64::NAN),
    )
}

/// RULE: the end-to-end average of a window is the sum of the averages of the components the
/// frames of that window were composed from, at every period the window is read at.
#[tokio::test]
async fn an_end_to_end_window_average_is_the_sum_of_its_component_averages() {
    let router = build_router();

    // (case, the frames one window holds). Each row's end-to-end reading is the sum of its own
    // two components, and the rows differ in how many frames there are and how each splits.
    let rows: [(&str, &[Frame]); 5] = [
        ("one frame split evenly", &[(50.0, 50.0)]),
        (
            "two frames split lopsidedly",
            &[(10.0, 190.0), (150.0, 50.0)],
        ),
        (
            "three frames, one with no dependency time at all",
            &[(120.0, 0.0), (80.0, 40.0), (20.0, 300.0)],
        ),
        (
            "fractional milliseconds",
            &[(0.5, 0.25), (1.125, 2.875)],
        ),
        (
            "frames whose components are equal to each other",
            &[(7.0, 7.0), (7.0, 7.0), (7.0, 7.0), (7.0, 7.0)],
        ),
    ];

    for (index, (case, frames)) in rows.iter().enumerate() {
        for period in PERIODS {
            let span = f64::from(i32::try_from(period).unwrap_or(60));
            // A window the clock has already left, so the read asks about a window whose
            // frames are all in it: the window a datapoint belongs to is fixed by its own
            // time stamp, and stamping two periods back cannot fall on the boundary the
            // reader is standing on.
            let window_start = ((now_secs() - 2.0 * span) / span).floor() * span;
            let stamp = window_start + 1.0;
            // One series per row and period, so no two cases share a window.
            let suffix = format!("-{index}-{period}");
            for frame in frames.iter() {
                publish_frame(&router, &suffix, stamp, *frame).await;
            }

            let case = format!("{case}, read at a period of {period}");
            let end_to_end = window_statistics(
                &router,
                &case,
                &format!("EndToEndLatency{suffix}"),
                window_start,
                period,
            )
            .await;
            let internal = window_statistics(
                &router,
                &case,
                &format!("InternalPipelineLatency{suffix}"),
                window_start,
                period,
            )
            .await;
            let dependency = window_statistics(
                &router,
                &case,
                &format!("DependencyLatency{suffix}"),
                window_start,
                period,
            )
            .await;

            // The identity is only the identity while the three series hold the same number of
            // observations, so the sample counts are asserted first.
            let expected_samples = frames.len() as f64;
            for (name, (_, samples)) in [
                ("EndToEndLatency", end_to_end),
                ("InternalPipelineLatency", internal),
                ("DependencyLatency", dependency),
            ] {
                assert!(
                    (samples - expected_samples).abs() < TOLERANCE,
                    "case {case}: expected {expected_samples} samples of {name} in the window, \
                     got {samples}"
                );
            }

            let summed = internal.0 + dependency.0;
            assert!(
                (end_to_end.0 - summed).abs() < TOLERANCE,
                "case {case}: expected the end-to-end average {} to be the sum of the component \
                 averages ({} + {} = {summed}), got a difference of {}",
                end_to_end.0,
                internal.0,
                dependency.0,
                end_to_end.0 - summed
            );
        }
    }
}
