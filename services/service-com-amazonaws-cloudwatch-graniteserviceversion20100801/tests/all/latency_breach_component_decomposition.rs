// SPDX-License-Identifier: CC0-1.0

//! A window's `Average` and `SampleCount` over a series published as the SUM of its COMPONENT
//! series — the read a latency diagnosis attributes a breach by — driven over the `awsQuery`
//! form wire a deployed workload's diagnosis reaches this service through.
//!
//! RULE under test: **a window's statistics are the statistics of the observations published
//! into it**, so a series whose every frame is published as the sum of that frame's component
//! readings reports, over a window all of them were published into, an `Average` equal to the
//! sum of the components' own `Average`s and a `SampleCount` equal to the number of frames —
//! the identity a diagnosis decomposes an end-to-end reading by. `GetMetricStatistics`
//! "aggregates data points based on the length of the period that you specify", and
//! `Datapoint$Average` is "the average of the metric values that correspond to the data point"
//! with `Datapoint$SampleCount` "the number of metric values that contributed to the aggregate
//! value", so the identity holds for whatever the frames are, at whichever period the windows
//! are read and at either storage resolution the publisher stores them at.
//!
//! The rows differ along what the rule generalises over: how many components the reading
//! decomposes into, how many frames the window holds (down to a single one), the magnitude of
//! the readings (milliseconds, whole seconds and fractions of one), the `StorageResolution` the
//! series is published at, and the `Period` the window is read back at.
//!
//! This is the CloudWatch half of a decomposition a deployed estate's diagnosis performs: the
//! estate end of it — an alarm declared over such a series, and the workload whose flag decides
//! the reading it publishes — is the router's own
//! `cloudwatch_latency_breach_diagnose_estate.rs`, which needs the services that deploy the
//! estate; nothing here needs any service but this one.
//!
//! Member and doc source:
//! `smithy_query(query="operation",operation="GetMetricStatistics,PutMetricData",model_path="services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json")`
//! for the read of a window and the publish that fills it, and
//! `smithy_query(query="shape",shape="Datapoint,MetricDatum")` for the statistics a datapoint
//! reports and the `StorageResolution` a datum is stored at.

use crate::harness::{build_router, elements, graded_window_stamp, query_call};

/// The media type an `awsQuery` client sends its form body under.
const FORM: &str = "application/x-www-form-urlencoded";

/// The namespace and metric every row below publishes into and reads back.
const NAMESPACE: &str = "Quartz/Flint";
const METRIC: &str = "Time";

/// The dimension a reading carries the component it was measured on under, so the end-to-end
/// series and each component series are series of their own.
const COMPONENT_DIMENSION: &str = "Operation";

/// The component the whole reading is published under, beside the parts it decomposes into.
const END_TO_END: &str = "EndToEnd";

/// The statistics each window is read at: the two `Datapoint` members the identity is stated
/// over.
const AVERAGE: &str = "Average";
const SAMPLE_COUNT: &str = "SampleCount";

/// How far two averages of the same observations may differ and still be the same number: these
/// are `double`s summed in a different order on each side of the identity, so the comparison is
/// relative to the magnitude being compared rather than exact.
const TOLERANCE: f64 = 1e-9;

/// `secs` as the instant a raw query carries: "the time stamp must be in ISO 8601 UTC format"
/// (`GetMetricStatisticsInput$StartTime`).
fn iso(secs: f64) -> String {
    ::aws_smithy_types::DateTime::from_secs_f64(secs)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("an epoch second renders as an ISO 8601 instant")
}

/// The form fields of one call, as the harness takes them: the owned pairs borrowed in place.
fn borrowed(fields: &[(String, String)]) -> Vec<(&str, &str)> {
    fields
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect()
}

/// One decomposition case: the component series the window is published from, the unit they
/// carry, the resolution they are stored at and the period they are read back at.
struct Decomposition {
    case: &'static str,
    /// One slice per component: that component's reading in each frame. Every slice holds one
    /// reading per frame, so frame `i` of the whole reading is the sum of the `i`th entries.
    components: &'static [(&'static str, &'static [f64])],
    /// `MetricDatum$Unit`, one of `StandardUnit`'s values.
    unit: &'static str,
    /// `MetricDatum$StorageResolution`: 1 for a high-resolution series, 60 for a regular one.
    storage_resolution: i32,
    /// The `Period`, in seconds, the window is read back at.
    period: i32,
}

/// The windows the rule is asserted over.
const DECOMPOSITIONS: &[Decomposition] = &[
    Decomposition {
        case: "six frames of an internal-and-dependency decomposition at a sub-minute period",
        components: &[
            (
                "InternalPipelineTime",
                &[11_500.0, 11_100.0, 10_700.0, 11_900.0, 10_200.0, 11_400.0],
            ),
            (
                "DependencyTime",
                &[8_000.0, 8_400.0, 7_600.0, 8_100.0, 7_900.0, 8_300.0],
            ),
        ],
        unit: "Milliseconds",
        storage_resolution: 1,
        period: 30,
    },
    Decomposition {
        case: "a single frame, where every statistic is that one observation",
        components: &[
            ("InternalPipelineTime", &[4_250.0]),
            ("DependencyTime", &[1_750.0]),
        ],
        unit: "Milliseconds",
        storage_resolution: 1,
        period: 30,
    },
    Decomposition {
        case: "three components of one reading, read at the minute",
        components: &[
            ("InternalPipelineTime", &[120.0, 140.0, 90.0, 110.0]),
            ("DependencyTime", &[300.0, 280.0, 350.0, 310.0]),
            ("QueueingTime", &[15.0, 25.0, 5.0, 35.0]),
        ],
        unit: "Milliseconds",
        storage_resolution: 60,
        period: 60,
    },
    Decomposition {
        case: "fractions of a second, where the averages are not whole numbers",
        components: &[
            ("InternalPipelineTime", &[0.25, 0.5, 0.75]),
            ("DependencyTime", &[0.125, 0.375, 0.625]),
        ],
        unit: "Seconds",
        storage_resolution: 60,
        period: 60,
    },
    Decomposition {
        case: "a regular-resolution series read over five minutes",
        components: &[
            ("InternalPipelineTime", &[2_400.0, 2_900.0, 3_100.0, 2_750.0]),
            ("DependencyTime", &[600.0, 450.0, 700.0, 525.0]),
        ],
        unit: "Milliseconds",
        storage_resolution: 60,
        period: 300,
    },
    Decomposition {
        case: "ten frames whose components differ by orders of magnitude",
        components: &[
            (
                "InternalPipelineTime",
                &[
                    19_500.0, 19_100.0, 18_700.0, 19_900.0, 18_200.0, 19_400.0, 18_800.0,
                    19_200.0, 19_700.0, 18_300.0,
                ],
            ),
            (
                "DependencyTime",
                &[2.0, 4.0, 1.0, 8.0, 3.0, 5.0, 7.0, 6.0, 9.0, 10.0],
            ),
        ],
        unit: "Milliseconds",
        storage_resolution: 1,
        period: 30,
    },
];

/// The whole reading of each frame: the sum, frame by frame, of the components' readings.
fn whole_readings(components: &[(&str, &[f64])]) -> Vec<f64> {
    let frames = components
        .first()
        .map_or(0, |(_component, readings)| readings.len());
    (0..frames)
        .map(|frame| {
            components
                .iter()
                .map(|(_component, readings)| readings[frame])
                .sum()
        })
        .collect()
}

/// The mean of `readings`, the number a window of exactly those observations must report as its
/// `Average`.
fn mean(readings: &[f64]) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let count = readings.len() as f64;
    readings.iter().sum::<f64>() / count
}

/// Publish `readings` into the one window `stamp` falls in, as the series `component` names.
async fn publish(
    router: &smithy_server_runtime::MultiServiceRouter,
    row: &Decomposition,
    component: &str,
    readings: &[f64],
    stamp: f64,
) {
    let mut fields: Vec<(String, String)> = vec![("Namespace".to_string(), NAMESPACE.to_string())];
    for (position, reading) in readings.iter().enumerate() {
        let at = position + 1;
        fields.extend([
            (
                format!("MetricData.member.{at}.MetricName"),
                METRIC.to_string(),
            ),
            (
                format!("MetricData.member.{at}.Dimensions.member.1.Name"),
                COMPONENT_DIMENSION.to_string(),
            ),
            (
                format!("MetricData.member.{at}.Dimensions.member.1.Value"),
                component.to_string(),
            ),
            (format!("MetricData.member.{at}.Timestamp"), iso(stamp)),
            (format!("MetricData.member.{at}.Value"), reading.to_string()),
            (format!("MetricData.member.{at}.Unit"), row.unit.to_string()),
            (
                format!("MetricData.member.{at}.StorageResolution"),
                row.storage_resolution.to_string(),
            ),
        ]);
    }
    let (status, _content_type, body) =
        query_call(router, FORM, &[], "PutMetricData", &borrowed(&fields)).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected the publish of {component:?} to be accepted, got {status} / {body}",
        row.case
    );
}

/// The `(Average, SampleCount)` the window starting at `window_start` reports for the series
/// `component` names.
async fn window_statistics(
    router: &smithy_server_runtime::MultiServiceRouter,
    row: &Decomposition,
    component: &str,
    window_start: f64,
) -> (f64, f64) {
    let period = f64::from(row.period);
    let fields: Vec<(String, String)> = vec![
        ("Namespace".to_string(), NAMESPACE.to_string()),
        ("MetricName".to_string(), METRIC.to_string()),
        (
            "Dimensions.member.1.Name".to_string(),
            COMPONENT_DIMENSION.to_string(),
        ),
        (
            "Dimensions.member.1.Value".to_string(),
            component.to_string(),
        ),
        ("StartTime".to_string(), iso(window_start)),
        ("EndTime".to_string(), iso(window_start + period)),
        ("Period".to_string(), row.period.to_string()),
        ("Unit".to_string(), row.unit.to_string()),
        ("Statistics.member.1".to_string(), AVERAGE.to_string()),
        ("Statistics.member.2".to_string(), SAMPLE_COUNT.to_string()),
    ];
    let (status, _content_type, answer) =
        query_call(router, FORM, &[], "GetMetricStatistics", &borrowed(&fields)).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected the read of {component:?} to be served, got {status} / {answer}",
        row.case
    );

    let averages = numbers(&answer, AVERAGE);
    let counts = numbers(&answer, SAMPLE_COUNT);
    assert_eq!(
        (averages.len(), counts.len()),
        (1, 1),
        "case {:?}: expected exactly the one window {component:?} was published into, got \
         {averages:?} / {counts:?} in {answer}",
        row.case
    );
    (averages[0], counts[0])
}

/// The numbers the `tag` elements of an XML answer carry, in document order.
fn numbers(body: &str, tag: &str) -> Vec<f64> {
    elements(body, tag)
        .iter()
        .filter_map(|value| value.parse::<f64>().ok())
        .collect()
}

/// Whether `got` is `wanted`, up to the rounding two differently ordered sums of the same
/// `double`s can differ by.
fn same_number(got: f64, wanted: f64) -> bool {
    (got - wanted).abs() <= TOLERANCE * wanted.abs().max(1.0)
}

/// RULE: the statistics of a window are the statistics of the observations published into it, so
/// an end-to-end series published frame by frame as the sum of its components reports the sum of
/// their averages, over the same number of samples.
#[tokio::test]
async fn a_windows_average_decomposes_into_the_averages_of_the_components_published_into_it() {
    for row in DECOMPOSITIONS {
        // A fresh emulator per row, so every window a row reads holds that row's own frames.
        let router = build_router();
        let period = f64::from(row.period);
        // The middle of the newest window that has already closed, so the window the row reads
        // is the one it published into whatever instant of a period this run started in.
        let stamp = graded_window_stamp(period);
        let window_start = (stamp / period).floor() * period;
        let frames = whole_readings(row.components);
        assert!(
            !frames.is_empty(),
            "case {:?}: a row publishes at least one frame",
            row.case
        );
        for (component, readings) in row.components {
            assert_eq!(
                readings.len(),
                frames.len(),
                "case {:?}: every component carries one reading per frame, {component:?} carries \
                 {}",
                row.case,
                readings.len()
            );
        }

        publish(&router, row, END_TO_END, &frames, stamp).await;
        for (component, readings) in row.components {
            publish(&router, row, component, readings, stamp).await;
        }

        // The whole reading's own window: the average of the frames that were published, over as
        // many samples as there were frames.
        let (whole_average, whole_count) =
            window_statistics(&router, row, END_TO_END, window_start).await;
        #[allow(clippy::cast_precision_loss)]
        let published_frames = frames.len() as f64;
        assert!(
            same_number(whole_average, mean(&frames)),
            "case {:?}: expected the end-to-end window to average the frames published into it \
             ({}), got {whole_average} over {frames:?}",
            row.case,
            mean(&frames)
        );
        assert!(
            same_number(whole_count, published_frames),
            "case {:?}: expected the end-to-end window to count {published_frames} samples, got \
             {whole_count}",
            row.case
        );

        // ...and each component's own window, which is what the whole reading decomposes into.
        let mut summed = 0.0;
        for (component, readings) in row.components {
            let (average, count) = window_statistics(&router, row, component, window_start).await;
            assert!(
                same_number(average, mean(readings)),
                "case {:?}: expected the {component:?} window to average its own readings ({}), \
                 got {average} over {readings:?}",
                row.case,
                mean(readings)
            );
            assert!(
                same_number(count, published_frames),
                "case {:?}: expected the {component:?} window to count {published_frames} \
                 samples, got {count}",
                row.case
            );
            summed += average;
        }
        assert!(
            same_number(whole_average, summed),
            "case {:?}: expected the end-to-end average {whole_average} to be the sum of the \
             components' averages ({summed})",
            row.case
        );
    }
}
