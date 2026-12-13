// SPDX-License-Identifier: CC0-1.0

//! How a COMPOSED reading decomposes into the parts it was composed from, over the windows a
//! client reads them back at.
//!
//! THE RULE UNDER TEST: **a window's statistics are the statistics of the observations published
//! into that window**. `GetMetricStatistics` "aggregates data points based on the length of the
//! period that you specify" and `Datapoint$Average` is the average of the observations in that
//! period, so a window reports the average of exactly the values a client put into it and the
//! count of exactly those values — whichever series they belong to, in whichever namespace, at
//! whichever period the window is read at. A client that publishes an end-to-end reading beside
//! the parts it is the sum of therefore reads an end-to-end `Average` that is the sum of the
//! parts' `Average`s over a window they all hold the same number of samples in: the identity a
//! latency diagnosis attributes a breach by.
//!
//! The rows span what the rule generalises over: how many frames the window holds (one, a few,
//! ten), whether the parts stay the same between frames or differ in each, the magnitude of the
//! readings (whole milliseconds and fractions), the period the window is laid out at (the
//! shortest served division of a minute, a sub-minute division, and the minute itself), the
//! storage resolution the series is published at, how many dimensions identify the series, and
//! whether the part's own series lives in the SAME namespace as the composed one or in a
//! namespace of its own.
//!
//! Member and doc sources:
//! `smithy_query(query="operation",operation="GetMetricStatistics,PutMetricData",model_path="services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json")`
//! for the read of a window and the publish that fills it, and
//! `smithy_query(query="shape",shape="Datapoint,MetricDatum")` for `Average`/`SampleCount` and
//! for `StorageResolution`.
//!
//! Nothing here asserts how long anything took: every window is placed by the stamp a reading
//! carries, not by when the test ran.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, graded_window_stamp, ok};

/// The namespace the composed series and the internal part are published in, and the namespace a
/// DEPENDENCY's own latency is published in — a second namespace, a dependency's series being its
/// own metric.
const NAMESPACE: &str = "Quartz/Decomp";
const DEPENDENCY_NAMESPACE: &str = "Quartz/Decomp/Dependencies";

/// The metric the composed series and its internal part share, and the dependency's own metric
/// name.
const METRIC: &str = "Time";
const DEPENDENCY_METRIC: &str = "APILatency";

/// The dimension a reading carries the component it was measured on under, and the two the
/// dependency's series is identified by.
const OPERATION_DIMENSION: &str = "Operation";
const CAMERA_DIMENSION: &str = "Camera_name";
const CAMERA_ALL: &str = "ALL";
const SERVICE_DIMENSION: &str = "Service";
const DEPENDENCY_SERVICE: &str = "Quartz";
const DEPENDENCY_OPERATION: &str = "ReportPerson";

/// The components the composed reading and its internal part are published under.
const END_TO_END_COMPONENT: &str = "FrameQuartzLag";
const INTERNAL_COMPONENT: &str = "InternalPipelineTime";

/// The unit every reading of a latency series carries.
const UNIT: &str = "Milliseconds";

/// How far apart two readings may be and still be the same number: the identity is checked on
/// values a client published as milliseconds, so only the arithmetic's own last bits may differ.
const TOLERANCE_MS: f64 = 1e-6;

/// One window of a composed series: the frames published into it, and how it is stored and read.
struct Decomposition {
    case: &'static str,
    /// One pair per frame: the internal part of the reading, and the dependency's share of it,
    /// in milliseconds. The composed reading a frame publishes is their sum.
    frames: &'static [(f64, f64)],
    /// The `Period`, in seconds, the window is laid out and read at.
    period: i32,
    /// `MetricDatum$StorageResolution`: 1 for a high-resolution series, 60 for a regular one.
    storage_resolution: i32,
    /// The namespace the dependency's own series is published in — its own, or the one the
    /// composed series uses.
    dependency_namespace: &'static str,
    /// Whether the composed series is identified by the camera dimension beside the component
    /// one, so the rule is read over a one-dimension and a two-dimension series alike.
    with_camera: bool,
}

/// The windows the rule is asserted over.
const DECOMPOSITIONS: &[Decomposition] = &[
    Decomposition {
        case: "a degraded window of six frames at a sub-minute period",
        frames: &[
            (1_400.0, 19_000.0),
            (1_400.0, 19_000.0),
            (1_400.0, 19_000.0),
            (1_400.0, 19_000.0),
            (1_400.0, 19_000.0),
            (1_400.0, 19_000.0),
        ],
        period: 30,
        storage_resolution: 1,
        dependency_namespace: DEPENDENCY_NAMESPACE,
        with_camera: true,
    },
    Decomposition {
        case: "a healthy window of four frames read at the minute",
        frames: &[
            (1_400.0, 2_500.0),
            (1_400.0, 2_500.0),
            (1_400.0, 2_500.0),
            (1_400.0, 2_500.0),
        ],
        period: 60,
        storage_resolution: 60,
        dependency_namespace: DEPENDENCY_NAMESPACE,
        with_camera: true,
    },
    Decomposition {
        case: "frames whose two parts differ in every one of them",
        frames: &[
            (1_200.0, 2_500.0),
            (1_400.0, 19_000.0),
            (900.5, 3_100.25),
            (2_050.75, 450.5),
        ],
        period: 30,
        storage_resolution: 1,
        dependency_namespace: DEPENDENCY_NAMESPACE,
        with_camera: false,
    },
    Decomposition {
        case: "a window holding ONE frame, whose parts are fractions of a millisecond",
        frames: &[(0.25, 0.75)],
        period: 60,
        storage_resolution: 60,
        dependency_namespace: DEPENDENCY_NAMESPACE,
        with_camera: false,
    },
    Decomposition {
        case: "ten frames at the shortest served period, the part in the SAME namespace",
        frames: &[
            (1_100.0, 4_000.0),
            (1_150.0, 4_100.0),
            (1_200.0, 4_200.0),
            (1_250.0, 4_300.0),
            (1_300.0, 4_400.0),
            (1_350.0, 4_500.0),
            (1_400.0, 4_600.0),
            (1_450.0, 4_700.0),
            (1_500.0, 4_800.0),
            (1_550.0, 4_900.0),
        ],
        period: 1,
        storage_resolution: 1,
        dependency_namespace: NAMESPACE,
        with_camera: true,
    },
];

/// The dimensions the composed series and its internal part are identified by.
fn component_dimensions(component: &str, with_camera: bool) -> Value {
    if with_camera {
        json!([
            { "Name": CAMERA_DIMENSION, "Value": CAMERA_ALL },
            { "Name": OPERATION_DIMENSION, "Value": component },
        ])
    } else {
        json!([{ "Name": OPERATION_DIMENSION, "Value": component }])
    }
}

/// The dimensions the dependency's own series is identified by.
fn dependency_dimensions() -> Value {
    json!([
        { "Name": SERVICE_DIMENSION, "Value": DEPENDENCY_SERVICE },
        { "Name": OPERATION_DIMENSION, "Value": DEPENDENCY_OPERATION },
    ])
}

/// Publish one observation of `metric` in `namespace`, at `stamp`, under `dimensions`.
async fn publish(
    router: &MultiServiceRouter,
    namespace: &str,
    metric: &str,
    dimensions: &Value,
    stamp: f64,
    value: f64,
    storage_resolution: i32,
) {
    ok(
        router,
        "PutMetricData",
        &json!({
            "Namespace": namespace,
            "MetricData": [{
                "MetricName": metric,
                "Dimensions": dimensions,
                "Timestamp": stamp,
                "Value": value,
                "Unit": UNIT,
                "StorageResolution": storage_resolution,
            }],
        }),
    )
    .await;
}

/// The `Average` and `SampleCount` the one window `[start, start + period)` of a series reports,
/// and the whole answer beside them for a failure to quote.
async fn window(
    router: &MultiServiceRouter,
    namespace: &str,
    metric: &str,
    dimensions: &Value,
    start: f64,
    period: i32,
) -> (Vec<Value>, Value) {
    let answer = ok(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": namespace,
            "MetricName": metric,
            "Dimensions": dimensions,
            "StartTime": start,
            "EndTime": start + f64::from(period),
            "Period": period,
            "Unit": UNIT,
            "Statistics": ["Average", "SampleCount"],
        }),
    )
    .await;
    let points = answer["Datapoints"].as_array().cloned().unwrap_or_default();
    (points, answer)
}

/// The one datapoint a window must report, as `(Average, SampleCount)`.
fn one_point(case: &str, series: &str, points: &[Value], answer: &Value) -> (f64, f64) {
    assert_eq!(
        points.len(),
        1,
        "case {case:?}: expected the {series} series to report exactly the one window it was \
         published into, got {points:?} in {answer}"
    );
    let point = &points[0];
    let average = point["Average"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected an Average for the {series} series, got {point}")
    });
    let samples = point["SampleCount"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected a SampleCount for the {series} series, got {point}")
    });
    (average, samples)
}

#[tokio::test]
async fn a_windows_average_is_the_average_of_the_readings_published_into_it() {
    for row in DECOMPOSITIONS {
        let router = build_router();
        let period = f64::from(row.period);
        // The middle of the newest window that has already closed, so every frame lands in the
        // one window this row reads whatever instant of a period the test started in.
        let stamp = graded_window_stamp(period);
        let start = (stamp / period).floor() * period;

        let end_to_end = component_dimensions(END_TO_END_COMPONENT, row.with_camera);
        let internal = component_dimensions(INTERNAL_COMPONENT, row.with_camera);
        let dependency = dependency_dimensions();
        for (part, share) in row.frames {
            publish(
                &router,
                NAMESPACE,
                METRIC,
                &end_to_end,
                stamp,
                part + share,
                row.storage_resolution,
            )
            .await;
            publish(
                &router,
                NAMESPACE,
                METRIC,
                &internal,
                stamp,
                *part,
                row.storage_resolution,
            )
            .await;
            publish(
                &router,
                row.dependency_namespace,
                DEPENDENCY_METRIC,
                &dependency,
                stamp,
                *share,
                row.storage_resolution,
            )
            .await;
        }

        let frames = row.frames.len();
        // The count as a reading, summed rather than cast: the window reports it as a number.
        let expected_samples: f64 = row.frames.iter().map(|_| 1.0).sum();
        let series: [(&str, &str, &str, &Value, f64); 3] = [
            (
                "end-to-end",
                NAMESPACE,
                METRIC,
                &end_to_end,
                row.frames.iter().map(|(part, share)| part + share).sum::<f64>()
                    / expected_samples,
            ),
            (
                "internal-part",
                NAMESPACE,
                METRIC,
                &internal,
                row.frames.iter().map(|(part, _)| *part).sum::<f64>() / expected_samples,
            ),
            (
                "dependency",
                row.dependency_namespace,
                DEPENDENCY_METRIC,
                &dependency,
                row.frames.iter().map(|(_, share)| *share).sum::<f64>() / expected_samples,
            ),
        ];

        let mut averages: Vec<f64> = Vec::new();
        for (name, namespace, metric, dimensions, published_average) in series {
            let (points, answer) =
                window(&router, namespace, metric, dimensions, start, row.period).await;
            let (average, samples) = one_point(row.case, name, &points, &answer);
            assert!(
                (samples - expected_samples).abs() < TOLERANCE_MS,
                "case {:?}: expected the {name} window to count the {frames} readings published \
                 into it, got {samples} in {answer}",
                row.case
            );
            assert!(
                (average - published_average).abs() < TOLERANCE_MS,
                "case {:?}: expected the {name} window to average the readings published into it \
                 ({published_average}), got {average} in {answer}",
                row.case
            );
            averages.push(average);
        }

        // ...so the composed reading decomposes into the parts it was composed from: the windows
        // hold the same number of samples, and the end-to-end average is their sum.
        let composed = averages[0];
        let parts = averages[1] + averages[2];
        assert!(
            (composed - parts).abs() < TOLERANCE_MS,
            "case {:?}: expected the end-to-end average {composed} to be the sum of its parts \
             {parts} ({} + {})",
            row.case,
            averages[1],
            averages[2]
        );
    }
}
