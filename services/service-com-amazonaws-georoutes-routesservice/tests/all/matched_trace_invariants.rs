// SPDX-License-Identifier: CC0-1.0

//! What a MATCHED TRACE is, for any trace `SnapToRoads` is given.
//!
//! The operation answers from the road network: each trace point is PROJECTED onto a
//! routable segment of it, the `Confidence` of a point measures that projection, and
//! `SnappedGeometry` is the matched path along the network through the projected points. So
//! three properties hold of every answer, whatever positions were submitted, and none of
//! them names a position:
//!
//! * a reported `SnappedPosition` is a point OF the network — it is a vertex of the line the
//!   answer reports, and submitting it again as a trace point leaves it where it is, because
//!   there is nothing left to project;
//! * the line runs ALONG the roads: every step of it holds one coordinate and moves the
//!   other, so a client drawing it never cuts across the block between two roads; and
//!   between two matched points the network offers a crossing road between, it does not
//!   travel past one of them and come back — it stays inside the box the two of them span;
//! * `Confidence` is on the modelled `0..1` and is the range's maximum exactly for a point
//!   the matcher had nothing to move.
//!
//! The rows span what the rule generalises over: where on the globe the trace runs (either
//! hemisphere, either side of the prime meridian), how many points it carries, which way it
//! heads (north-south, east-west, diagonal), which travel mode is matched for, and which
//! geometry format is asked for.

use serde_json::{json, Value};

use crate::road_graph_metrics::{between_roads, runs_along_one_road, CARRIAGEWAY_BOW_DEG, ROAD_SPACING_DEG};
use crate::routing::{decode_flexible_polyline, great_circle_m, position, post, routes_service, SNAP};

/// One submitted trace: where it runs, how it heads and who travels it.
struct Trace {
    case: &'static str,
    points: &'static [[f64; 2]],
    travel_mode: &'static str,
    /// `FlexiblePolyline` or `Simple` — the two `GeometryFormat` values the model declares.
    format: &'static str,
}

/// Traces spanning the globe, the trace lengths the model admits at its short end, the
/// headings the grid treats differently and the travel modes `RoadSnapTravelMode` declares
/// (`ROAD_SNAP_TRAVEL_MODE_VALUES` in `src/ops/types/shared_types.rs`).
const TRACES: &[Trace] = &[
    Trace {
        case: "two points, the shortest trace the model admits",
        points: &[[-122.34181, 47.60998], [-122.34277, 47.61098]],
        travel_mode: "Car",
        format: "FlexiblePolyline",
    },
    Trace {
        case: "four points heading north-east through a city",
        points: &[
            [-122.33652, 47.61002],
            [-122.33620, 47.61100],
            [-122.33590, 47.61210],
            [-122.33560, 47.61310],
        ],
        travel_mode: "Car",
        format: "Simple",
    },
    Trace {
        case: "due north, so every point sits on one road of the grid",
        points: &[
            [2.35220, 48.85660],
            [2.35220, 48.85760],
            [2.35220, 48.85860],
        ],
        travel_mode: "Truck",
        format: "Simple",
    },
    Trace {
        case: "due east on foot",
        points: &[
            [139.69170, 35.68950],
            [139.69270, 35.68950],
            [139.69370, 35.68950],
            [139.69470, 35.68950],
        ],
        travel_mode: "Pedestrian",
        format: "FlexiblePolyline",
    },
    Trace {
        case: "southern hemisphere, heading south-west on a scooter",
        points: &[
            [151.20930, -33.86880],
            [151.20830, -33.86980],
            [151.20730, -33.87080],
            [151.20630, -33.87180],
            [151.20530, -33.87280],
        ],
        travel_mode: "Scooter",
        format: "Simple",
    },
    Trace {
        case: "a long diagonal across several blocks",
        points: &[
            [-0.12760, 51.50730],
            [-0.12560, 51.50930],
            [-0.12360, 51.51130],
            [-0.12160, 51.51330],
            [-0.11960, 51.51530],
            [-0.11760, 51.51730],
        ],
        travel_mode: "Car",
        format: "FlexiblePolyline",
    },
];

/// Every `SnappedPosition` the answer reports is a vertex of the line it reports, every step
/// of that line runs along one road of the network, and between two matched points the
/// network offers a crossing road between the line stays inside the box those two points
/// span — it does not travel past one of them and come back.
#[tokio::test]
async fn the_matched_line_runs_along_the_roads_through_the_snapped_points() {
    let router = routes_service();

    for trace in TRACES {
        let case = trace.case;
        let answer = snap(&router, trace).await;
        let line = geometry(&answer, trace);
        assert!(
            line.len() >= 2,
            "case {case:?}: a matched trace of {} points reports a line, got {line:?}",
            trace.points.len()
        );

        // Where each matched point sits on the line. A point the matcher put on a road of its
        // own is an END of one of the stretches the line is built from, so it is a vertex of
        // it and not merely a place the line passes.
        let mut at: Vec<usize> = Vec::new();
        for (index, point) in snapped_positions(&answer, case).iter().enumerate() {
            let vertex = line
                .iter()
                .position(|vertex| great_circle_m(*vertex, *point) <= PUBLICATION_GRID_M)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: SnappedTracePoints[{index}] {point:?} must be a vertex of \
                         the reported line, got {line:?}"
                    )
                });
            at.push(vertex);
        }

        for (index, step) in line.windows(2).enumerate() {
            assert!(
                runs_along_one_road(step[0], step[1]),
                "case {case:?}: step {index} of the line goes {:?} -> {:?}, moving both \
                 coordinates, so it cuts across the block between two roads instead of \
                 running along one",
                step[0],
                step[1]
            );
        }

        for (index, pair) in at.windows(2).enumerate() {
            let (from, to) = (line[pair[0]], line[pair[1]]);
            // The crossing roads of the grid sit one spacing apart in each axis, so a pair of
            // matched points more than one spacing apart in BOTH axes has one between them
            // whichever way their own roads run. A closer pair can lie between one pair of
            // crossing roads, where the network leaves travel no way across between them.
            if (0..2).any(|axis| (from[axis] - to[axis]).abs() <= ROAD_SPACING_DEG) {
                continue;
            }
            for vertex in &line[pair[0]..=pair[1]] {
                for axis in 0..2 {
                    let (low, high) = (from[axis].min(to[axis]), from[axis].max(to[axis]));
                    assert!(
                        (low - OFF_THE_BOX_DEG..=high + OFF_THE_BOX_DEG).contains(&vertex[axis]),
                        "case {case:?}: the stretch from matched point {index} {from:?} to \
                         {} {to:?} reaches {vertex:?}, outside the box the two of them span, \
                         so travel went past one of them and came back",
                        index + 1
                    );
                }
            }
        }
    }
}

/// A position the matcher has already put on the network is already matched: submitting it
/// again as a trace point leaves it where it is — no further than the grid such a position
/// is published on — and reports the certain match the confidence range's maximum stands
/// for, because there is nothing left to project.
#[tokio::test]
async fn a_position_already_on_the_network_snaps_to_itself_with_full_confidence() {
    let router = routes_service();

    for trace in TRACES {
        let case = trace.case;
        let matched = snapped_positions(&snap(&router, trace).await, case);
        let answer = resnap(&router, trace, &matched, case).await;

        for (index, point) in snapped_positions(&answer, case).iter().enumerate() {
            let moved = great_circle_m(*point, matched[index]);
            assert!(
                moved <= PUBLICATION_GRID_M,
                "case {case:?}: point {index} was reported on the network at {:?}, so snapping it \
                 again must leave it there, got {point:?}, {moved:.2} m away",
                matched[index]
            );
        }
        for (index, confidence) in confidences(&answer, case).iter().enumerate() {
            assert!(
                (*confidence - 1.0).abs() < f64::EPSILON,
                "case {case:?}: point {index} was submitted ON the carriageway at {:?}, so the \
                 matcher had nothing to move and the match is the certain one, got {confidence}",
                matched[index]
            );
        }
    }
}

/// `Confidence` measures the MATCH: it stays inside the modelled `0..1` for every trace, and
/// a point in the middle of a block — as far from every road as an observation gets — scores
/// below the certain match the same point on the carriageway reports.
#[tokio::test]
async fn confidence_is_the_measure_of_the_match_and_not_of_the_point_index() {
    let router = routes_service();

    for trace in TRACES {
        let case = trace.case;
        let on_network = snapped_positions(&snap(&router, trace).await, case);
        // The point midway between the roads each matched point lies between, in each axis:
        // as far from every road as a position inside the network's coverage can be
        // (`crate::road_graph_metrics::between_roads`), so the worst match the matcher ever
        // has to report.
        let displaced: Vec<[f64; 2]> = on_network
            .iter()
            .map(|point| [between_roads(point[0]), between_roads(point[1])])
            .collect();

        let certain = confidences(&resnap(&router, trace, &on_network, case).await, case);
        let answer = resnap(&router, trace, &displaced, case).await;

        for (index, confidence) in confidences(&answer, case).iter().enumerate() {
            assert!(
                (0.0..=1.0).contains(confidence),
                "case {case:?}: Confidence is a 0..1 double, got {confidence} at point {index}"
            );
            assert!(
                *confidence < certain[index],
                "case {case:?}: point {index} was submitted in the middle of a block at {:?}, as \
                 far from every road as an observation gets, so its match is less certain than \
                 the {} the same point on the carriageway scores, got {confidence}",
                displaced[index],
                certain[index]
            );
        }
    }
}

/// How far outside the box two matched points span a vertex of the stretch between them can
/// sit without travel having gone past either of them: each of the three positions lies
/// within its own road's bow of that road's grid line
/// ([`crate::road_graph_metrics::CARRIAGEWAY_BOW_DEG`]) and each is published on the
/// road-snap grid, which is a twentieth of the detour past an end the network's spacing
/// would make.
const OFF_THE_BOX_DEG: f64 = 2.0 * CARRIAGEWAY_BOW_DEG + 1e-5;

/// How far apart two positions this API publishes can be and still be one place: the grid a
/// road-snap position is reported on is five decimal places (`SNAP_POSITION_PRECISION` in
/// `src/state.rs`), which is ~1.1 m of latitude.
const PUBLICATION_GRID_M: f64 = 1.5;

/// Post `trace` to `SnapToRoads` and return the parsed answer.
async fn snap(router: &smithy_server_runtime::MultiServiceRouter, trace: &Trace) -> Value {
    let (status, answer, _) = post(
        router,
        SNAP,
        &json!({
            "TracePoints": trace.points.iter().map(|point| json!({ "Position": point })).collect::<Vec<_>>(),
            "TravelMode": trace.travel_mode,
            "SnappedGeometryFormat": trace.format,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: expected 200, got {status} with {answer:?}",
        trace.case
    );
    answer
}

/// Post `points` as a trace of their own, with the same travel mode and geometry format as
/// `trace`, and return the parsed answer.
async fn resnap(
    router: &smithy_server_runtime::MultiServiceRouter,
    trace: &Trace,
    points: &[[f64; 2]],
    case: &str,
) -> Value {
    let (status, answer, _) = post(
        router,
        SNAP,
        &json!({
            "TracePoints": points.iter().map(|point| json!({ "Position": point })).collect::<Vec<_>>(),
            "TravelMode": trace.travel_mode,
            "SnappedGeometryFormat": trace.format,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: {points:?} is a trace of its own, got {status} with {answer:?}"
    );
    answer
}

/// The `SnappedPosition` of every reported trace point, in order.
fn snapped_positions(answer: &Value, case: &str) -> Vec<[f64; 2]> {
    answer["SnappedTracePoints"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: SnappedTracePoints is required, got {answer:?}"))
        .iter()
        .map(|point| position(&point["SnappedPosition"], case))
        .collect()
}

/// The `Confidence` of every reported trace point, in order.
fn confidences(answer: &Value, case: &str) -> Vec<f64> {
    answer["SnappedTracePoints"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: SnappedTracePoints is required, got {answer:?}"))
        .iter()
        .map(|point| {
            point["Confidence"]
                .as_f64()
                .unwrap_or_else(|| panic!("case {case:?}: Confidence is a required double, got {point:?}"))
        })
        .collect()
}

/// The reported `SnappedGeometry` as a list of positions, whichever format it was asked for.
fn geometry(answer: &Value, trace: &Trace) -> Vec<[f64; 2]> {
    let case = trace.case;
    let geometry = &answer["SnappedGeometry"];
    if trace.format == "Simple" {
        return geometry["LineString"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: a Simple geometry is a LineString, got {geometry:?}"))
            .iter()
            .map(|vertex| position(vertex, case))
            .collect();
    }
    let encoded = geometry["Polyline"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a FlexiblePolyline geometry is a Polyline, got {geometry:?}"));
    decode_flexible_polyline(encoded)
        .unwrap_or_else(|| panic!("case {case:?}: the reported polyline must decode, got {encoded:?}"))
        .into_iter()
        .map(|(latitude, longitude)| [longitude, latitude])
        .collect()
}
