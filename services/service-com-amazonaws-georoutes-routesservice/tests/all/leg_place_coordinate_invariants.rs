// SPDX-License-Identifier: CC0-1.0

//! The two coordinate members of a leg's place, over a DRAWN class of requests.
//!
//! `RouteVehiclePlace` and `RoutePedestrianPlace` carry two coordinates under different
//! contracts, and the model states both: `OriginalPosition` is "Position provided in the
//! request", and `Position` is the place's position in WGS 84 — the point of the road
//! network travel departs from or arrives at, beside `SideOfStreet` and
//! `AccessPointDetails`. One is therefore the caller's own double, reproduced; the other is
//! what the network resolved for it. The two are independent members: one cannot be a
//! perturbation of the other.
//!
//! The tables in `response_detail.rs` pin that rule on fixed positions. This suite DRAWS its
//! requests instead, so the invariant is asserted over coordinates, written precisions,
//! travel modes and hemispheres no table enumerates:
//!
//! * the echo is the submitted double bit for bit, whatever precision the caller wrote it at
//!   — a coordinate re-quantized onto any grid, however fine, differs from it in its bits;
//! * `Position` is a point of the network — it lies on a carriageway, it terminates the
//!   leg's own geometry, and it sits no further from the submitted coordinate than the
//!   network's roads are apart;
//! * the two members are independent: across the drawn cases the distance between them takes
//!   many distinct values, which no offset added to the echo can produce.
//!
//! Nothing is written to disk and nothing is timed: the generator's seed is fixed and
//! printed by every assertion, so a failing case is reproducible from the message alone.

use serde_json::json;

use crate::response_detail::{leg_details, leg_line, lies_on_the_grid};
use crate::road_graph_metrics::BLOCK_M;
use crate::routing::{great_circle_m, position, post, routes_service, ROUTES};

/// The generator's seed, 32 bytes as `TestRng::from_seed` takes it. It is fixed so that a
/// failure names a case that can be replayed, and printed by every assertion below.
const DRAWN_SEED: &str = "geo-routes leg place coordinates";

/// How many requests are drawn. Bounded by this constant and by nothing a case computes, so
/// the suite's cost is the same on every run.
const DRAWN_CASES: usize = 24;

/// Anchor positions of MAPPED TERRITORY the drawn requests sit near: inland points of eight
/// urban areas, spanning both hemispheres and both signs of longitude. Two of them are the
/// anchors the crate's other route suites use (`response_detail.rs`, `probe.rs`), which the
/// network already answers as covered.
///
/// Every latitude is inside the `|latitude| <= 49.5` the carriageway bow of
/// `road_graph_metrics` is stated for, so a coordinate read off a carriageway here is one
/// `lies_on_the_grid` recognises.
const ANCHORS: [[f64; 2]; 8] = [
    [-123.1, 49.28],
    [-122.3321, 47.6062],
    [-104.9903, 39.7392],
    [-96.797, 32.7767],
    [-46.6333, -23.5505],
    [-3.7038, 40.4168],
    [116.4074, 39.9042],
    [151.21, -33.87],
];

/// The travel modes a route of this service is computed for, as `RouteTravelMode` declares
/// them minus the two this handler declines (`Transit`, `Intermodal`). Which roads the
/// network lets the traveller use follows the mode, so the match does too.
const MODES: [&str; 4] = ["Car", "Truck", "Pedestrian", "Scooter"];

/// The furthest a match may move a position of the network's coverage: two blocks of the
/// grid. The nearest road is at most half a block away, and the nearest road the drawn
/// travel mode may TRAVEL at most a block beyond that — a car is barred from the footpaths
/// and a pedestrian from the numbered roads — so a `Position` further out than this is not
/// the submitted coordinate's own access point.
const FURTHEST_MATCH_M: f64 = 2.0 * BLOCK_M;

/// One drawn request: where it runs, for whom, and at what written precision.
#[derive(Debug, Clone, Copy)]
struct DrawnRoute {
    origin: [f64; 2],
    destination: [f64; 2],
    travel_mode: &'static str,
    /// Decimal places the request writes each coordinate to.
    decimals: u32,
}

/// `position` written on the grid of `decimals` decimal places, which is the precision the
/// request states it at.
///
/// A request is sent as JSON, so what the service receives is what the decimal form parses
/// back to; a coordinate on a grid of nine decimals or coarser is written and read without
/// loss, so an echo that differs from the submitted coordinate is the service rounding it
/// and never this suite's own number formatting.
fn at_decimals(position: [f64; 2], decimals: u32) -> [f64; 2] {
    let scale = 10_f64.powi(decimals as i32);
    position.map(|coordinate| (coordinate * scale).round() / scale)
}

/// The drawn requests.
///
/// Each is an anchor of [`ANCHORS`] with a drawn displacement — under a kilometre, so the
/// pair stays inside the territory the anchor sits in — a drawn separation between its two
/// ends, a drawn travel mode and a drawn written precision from three decimal places (the
/// network's own block scale) to nine (a tenth of a millimetre, finer than anything this
/// service reports).
fn drawn_routes() -> Vec<DrawnRoute> {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    assert_eq!(
        DRAWN_SEED.len(),
        32,
        "seed {DRAWN_SEED:?}: the generator's seed is 32 bytes, got {}",
        DRAWN_SEED.len()
    );
    let mut runner = TestRunner::new_with_rng(
        Config {
            // The case count is this function's own; what the configuration contributes is
            // that no failure is persisted to disk.
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, DRAWN_SEED.as_bytes()),
    );

    // Displacements are drawn in millionths of a degree, which is finer than the finest
    // precision a case writes.
    let strategy = (
        0usize..ANCHORS.len(),
        -1_500i64..=1_500,
        -1_500i64..=1_500,
        2_000i64..=4_500,
        2_000i64..=4_500,
        proptest::bool::ANY,
        proptest::bool::ANY,
        0usize..MODES.len(),
        3u32..=9,
    );
    (0..DRAWN_CASES)
        .map(|case| {
            let (anchor, lon, lat, apart_lon, apart_lat, east, north, mode, decimals) = strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {DRAWN_SEED:?}: case {case} could not be generated: {error}")
                })
                .current();
            let anchor = ANCHORS[anchor];
            let origin = [
                anchor[0] + lon as f64 / 1e6,
                anchor[1] + lat as f64 / 1e6,
            ];
            let destination = [
                origin[0] + if east { apart_lon } else { -apart_lon } as f64 / 1e6,
                origin[1] + if north { apart_lat } else { -apart_lat } as f64 / 1e6,
            ];
            DrawnRoute {
                origin: at_decimals(origin, decimals),
                destination: at_decimals(destination, decimals),
                travel_mode: MODES[mode],
                decimals,
            }
        })
        .collect()
}

#[tokio::test]
async fn a_drawn_leg_echoes_its_request_and_resolves_its_places_onto_the_network() {
    let router = routes_service();
    // How far each place's `Position` sits from its own echo, in millimetres, over every
    // drawn case: the match is read off the roads near the submitted coordinate, so these
    // differ — an offset added to the echo would make them one value.
    let mut offsets_mm: Vec<i64> = Vec::new();

    for (index, drawn) in drawn_routes().into_iter().enumerate() {
        let DrawnRoute {
            origin,
            destination,
            travel_mode,
            decimals,
        } = drawn;
        let case = format!(
            "seed {DRAWN_SEED:?} / case {index}: {travel_mode} from {origin:?} to \
             {destination:?} at {decimals} decimals"
        );
        let (status, answer, _) = post(
            &router,
            ROUTES,
            &json!({
                "Origin": origin,
                "Destination": destination,
                "TravelMode": travel_mode,
                "LegGeometryFormat": "Simple",
            }),
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: expected 200, got {status} with {answer:?}");

        let leg = &answer["Routes"][0]["Legs"][0];
        let details = leg_details(leg, &case);
        let line = leg_line(leg, &case);
        for (which, submitted, terminus) in [
            ("Departure", origin, line.first().copied()),
            ("Arrival", destination, line.last().copied()),
        ] {
            let case = format!("{case} / {which}");
            let place = &details[which]["Place"];
            let original = position(&place["OriginalPosition"], &case);
            let reported = position(&place["Position"], &case);
            let terminus = terminus
                .unwrap_or_else(|| panic!("case {case:?}: the leg's line carries vertices, got {line:?}"));

            // "Position provided in the request": the submitted double ITSELF. A value put
            // back onto any grid — even the ten-millionth of a degree this service reports
            // its own computed positions on — differs from it in its bits.
            for (axis, name) in [(0, "longitude"), (1, "latitude")] {
                assert_eq!(
                    original[axis].to_bits(),
                    submitted[axis].to_bits(),
                    "case {case:?}: OriginalPosition is the {name} provided in the request, \
                     bit for bit, got {:?} against {:?}",
                    original[axis],
                    submitted[axis]
                );
            }

            // `Position` is where the network put the place, so it is a point OF the
            // network and the point the leg's own line runs from or to.
            assert!(
                lies_on_the_grid(reported),
                "case {case:?}: Position is a point of the road network, got {reported:?}"
            );
            assert_eq!(
                reported, terminus,
                "case {case:?}: Position is where the leg's geometry {}, got {reported:?} \
                 against {terminus:?}",
                if which == "Departure" { "begins" } else { "ends" }
            );

            let offset_m = great_circle_m(original, reported);
            assert!(
                offset_m <= FURTHEST_MATCH_M,
                "case {case:?}: a position inside the network's coverage is resolved onto a \
                 road near it, at most {FURTHEST_MATCH_M:.1} m away, got {offset_m:.3} m to \
                 {reported:?}"
            );
            offsets_mm.push((offset_m * 1_000.0).round() as i64);
        }
    }

    // The two members are INDEPENDENT: the echo is the request's own coordinate and
    // `Position` is read off the roads near it, so how far apart they sit is a property of
    // the network and takes many values across the drawn cases. A `Position` synthesized
    // from the echo — that coordinate plus a delta, or that coordinate requantized — would
    // put them one fixed distance apart, and one that never exceeds the quantum.
    //
    // Both thresholds are read off the network's own scale rather than chosen: a match moves
    // a position by up to half a block ([`BLOCK_M`], ~55 m, so tens of metres of spread
    // across the drawn cases), and a metre is two orders of magnitude above the
    // ten-millionth of a degree the service reports a computed position on. A change to the
    // grid's spacing moves both, so they are stated in terms of it here.
    let mut distinct = offsets_mm.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert!(
        distinct.len() >= 8,
        "seed {DRAWN_SEED:?}: the echo-to-match distance is read off the network, so the \
         {} drawn places take many values, got {} distinct: {distinct:?}",
        offsets_mm.len(),
        distinct.len()
    );
    let furthest = offsets_mm.iter().copied().max().unwrap_or(0);
    assert!(
        furthest > 1_000,
        "seed {DRAWN_SEED:?}: a position written off the carriageways is moved onto one, so \
         some drawn place is matched more than a metre, got {furthest} mm at most"
    );
}
