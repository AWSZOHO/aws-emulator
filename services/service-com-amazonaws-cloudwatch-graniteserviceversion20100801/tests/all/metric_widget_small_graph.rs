// SPDX-License-Identifier: CC0-1.0

//! What `GetMetricWidgetImage` answers with for a graph SMALLER than the strips its layout puts
//! around a plot: the title strip, the legend strip and the lettered axes.
//!
//! "The image of the graph, in the output format specified."
//! (`GetMetricWidgetImageOutput$MetricWidgetImage`) — the answer is the graph, at every size a
//! definition may name, so a graph too small for those strips is the plot drawn edge to edge
//! rather than a blank canvas of the right geometry. That is the class here: the rows are sizes
//! either side of each strip's own threshold, and every one of them must come back as an image
//! that carries drawn pixels.
//!
//! A dashboard widget read back with `GetDashboard` carries the grid units its body named
//! (`"width": 6, "height": 6`), and a client that hands those `properties` straight to
//! `GetMetricWidgetImage` asks for a graph of that many PIXELS — which is why the smallest rows
//! are the ones a real client hits.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, decoded, now_secs, ok, painted, rendered};

/// The namespace the series this suite graphs is published under.
const NAMESPACE: &str = "MyApp/SmallGraph";

/// The metric every row graphs.
const METRIC: &str = "Latency";

/// The granularity the graphs here are drawn at, in seconds, which is the default a definition
/// naming no `period` takes.
const PERIOD: i32 = 300;

/// The background a graph naming no `theme` is drawn on, which drawn pixels are told from.
const LIGHT_BACKGROUND: [u8; 3] = [0xff, 0xff, 0xff];

/// The size a row names, in pixels.
type Size = (u32, u32);

/// A period-aligned instant an hour before now, so the windows the datapoints fall in do not
/// depend on where in a period the suite runs.
fn base_time() -> f64 {
    let period = f64::from(PERIOD);
    (now_secs() / period).floor() * period - 12.0 * period
}

/// Publish `(offset in seconds from `base`, value)` into the series every row graphs.
async fn publish(router: &MultiServiceRouter, base: f64, points: &[(f64, f64)]) {
    let data: Vec<Value> = points
        .iter()
        .map(|(offset, value)| {
            json!({
                "MetricName": METRIC,
                "Value": value,
                "Timestamp": base + offset,
            })
        })
        .collect();
    ok(
        router,
        "PutMetricData",
        &json!({"Namespace": NAMESPACE, "MetricData": data}),
    )
    .await;
}

/// The definition the rows render, sized `width` x `height` pixels.
///
/// It carries a `title`, a `view` and a `period` as the widget `properties` of a dashboard
/// widget do, so the only thing a row changes is the geometry.
fn widget(width: u32, height: u32) -> Value {
    json!({
        "metrics": [[NAMESPACE, METRIC]],
        "period": PERIOD,
        "stat": "Average",
        "title": "Small Graph",
        "view": "timeSeries",
        "width": width,
        "height": height,
    })
}

/// How many pixels of `pixels` are not the graph's background, which is what tells an image
/// that carries the plot from a blank canvas of the right geometry.
fn drawn_pixels(pixels: &[u8]) -> usize {
    pixels.len() / 3 - painted(pixels, LIGHT_BACKGROUND)
}

/// Every graph big enough to have an inside carries the plot, whatever the strips around it
/// would have taken.
///
/// The rows are sizes either side of each threshold the layout has: the smallest image with an
/// inside at all, the dashboard grid units a client hands straight to the render, sizes under
/// and over the room the margin and the legend strip need, and sizes under and over the room
/// the lettered axes need. None of them may come back as the background alone.
#[tokio::test]
async fn every_graph_with_an_inside_carries_its_plot() {
    let router = build_router();
    let base = base_time();
    publish(&router, base, &[(150.0, 10.0), (450.0, 40.0), (750.0, 90.0)]).await;

    // (the case, the size the definition names)
    let rows: [(&str, Size); 7] = [
        ("the smallest graph with an inside", (2, 2)),
        ("a dashboard widget's grid units as pixels", (6, 6)),
        ("under the room the margin needs", (16, 16)),
        ("over the margin but under the legend strip", (24, 24)),
        ("under the room the lettered axes need", (48, 40)),
        ("over the room the lettered axes need", (120, 90)),
        ("a graph with room for every strip", (400, 200)),
    ];

    for (case, (width, height)) in rows {
        let image = rendered(&router, case, &widget(width, height)).await;
        let (drawn_width, drawn_height, pixels) = decoded(case, &image);
        assert_eq!(
            (drawn_width, drawn_height),
            (width, height),
            "case {case:?}: expected a {:?} image, got {:?}",
            (width, height),
            (drawn_width, drawn_height)
        );
        let drawn = drawn_pixels(&pixels);
        assert!(
            drawn > 0,
            "case {case:?}: expected the plot to be drawn into the image, got {drawn} drawn \
             pixels of {}",
            u64::from(width) * u64::from(height)
        );
    }
}

/// Two graphs that differ only in their size are different images, and each is drawn at the
/// size it named — including the sizes too small for the strips around the plot.
///
/// The pairs span the thresholds the layout degrades at, so a size change that crosses one is
/// asserted as well as one that does not.
#[tokio::test]
async fn a_size_change_renders_a_different_image() {
    let router = build_router();
    let base = base_time();
    publish(&router, base, &[(150.0, 10.0), (450.0, 40.0)]).await;

    // (the case, the first size, the second size)
    let pairs: [(&str, Size, Size); 4] = [
        ("across the whole layout", (6, 6), (400, 200)),
        ("two graphs with no strips at all", (6, 6), (12, 12)),
        ("across the legend strip", (24, 24), (64, 48)),
        ("across the lettered axes", (48, 40), (120, 90)),
    ];

    for (case, first, second) in pairs {
        let one = rendered(&router, case, &widget(first.0, first.1)).await;
        let other = rendered(&router, case, &widget(second.0, second.1)).await;
        assert_ne!(
            one, other,
            "case {case:?}: a graph of {first:?} and one of {second:?} must be different \
             images, got the same {} bytes",
            one.len()
        );
        for (size, image) in [(first, &one), (second, &other)] {
            let (width, height, _) = decoded(case, image);
            assert_eq!(
                (width, height),
                size,
                "case {case:?}: expected a {size:?} image, got {:?}",
                (width, height)
            );
        }
    }
}
