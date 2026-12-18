// SPDX-License-Identifier: CC0-1.0

//! Which REQUEST ENTRY each leg place stands for, and that its `Position` is that entry
//! resolved by the service's one road matcher.
//!
//! A leg place carries two members whose contracts the model states: `OriginalPosition` is
//! "Position provided in the request" and `WaypointIndex` is the "Index of the waypoint in
//! the request", while `Position` is the place's point "in World Geodetic System (WGS 84)
//! format" — the point on the road network travel departs from or arrives at, beside
//! `SideOfStreet` and `AccessPointDetails`. Together the first two name the entry of the
//! request a returned leg endpoint answers for, which is how a client keys a leg back to the
//! stop it asked for, and the third is what the matcher resolved for that same entry.
//!
//! The sibling suites pin the echo and the match for the endpoints of a route whose stops are
//! its `Origin` and its `Destination` (`response_detail.rs`,
//! `leg_place_coordinate_invariants.rs`). This suite pins the CORRELATION across a request
//! whose stop sequence is not its waypoint list: a waypoint the request passes through does
//! not split the route, so the index a place reports is its index in the request's own
//! `Waypoints` list and never the ordinal of the leg it terminates, and the same entry read
//! twice — as one leg's arrival and the next leg's departure — reports one echo and one
//! matched point.
//!
//! Rows span what the rule generalises over: how many waypoints the request carries, which of
//! them are passed through (so the offset between a waypoint's index and its leg's ordinal),
//! the travel mode (so both leg-detail shapes and which roads the matcher may use), whether
//! the submitted coordinates lie on the roads or between them, the hemisphere, and the
//! precision the request wrote.

use serde_json::{json, Value};

use crate::response_detail::{leg_details, leg_line, lies_on_the_grid, SNAP_AGREEMENT_EPSILON_DEG};
use crate::road_graph_metrics::{between_roads, on_a_road, off_the_road_by};
use crate::routing::{int, position, post, routes_service, ROUTES, SNAP};

/// One waypoint of a drawn request: where it is, and whether the route only passes through
/// it ("If yes, the waypoint is passed through and doesn't split the route into different
/// legs").
#[derive(Debug, Clone, Copy)]
struct Waypoint {
    position: [f64; 2],
    pass_through: bool,
}

/// A stop waypoint: one that splits the route, so it terminates a leg and opens the next.
fn stop(position: [f64; 2]) -> Waypoint {
    Waypoint {
        position,
        pass_through: false,
    }
}

/// A waypoint the route is only passed through: a place of the leg it falls inside.
fn through(position: [f64; 2]) -> Waypoint {
    Waypoint {
        position,
        pass_through: true,
    }
}

/// What a leg endpoint stands for: the index of the request's waypoint it is, or `None` for
/// the route's own origin or destination, which are no waypoint of the request.
type EntryIndex = Option<usize>;

/// The stops of a route, in travel order: the origin, every waypoint the request did not
/// mark as passed through, and the destination — each with the request entry it is. One leg
/// runs between each consecutive pair.
fn stops(origin: [f64; 2], waypoints: &[Waypoint], destination: [f64; 2]) -> Vec<(EntryIndex, [f64; 2])> {
    let mut stops: Vec<(EntryIndex, [f64; 2])> = vec![(None, origin)];
    for (index, waypoint) in waypoints.iter().enumerate() {
        if !waypoint.pass_through {
            stops.push((Some(index), waypoint.position));
        }
    }
    stops.push((None, destination));
    stops
}

/// The echo of a place: `OriginalPosition`, the "Position provided in the request".
fn echo(place: &Value, case: &str) -> [f64; 2] {
    position(&place["OriginalPosition"], case)
}

/// Assert that `place` reports the request entry `entry` — the echo is that entry's
/// coordinate as the request wrote it, and `WaypointIndex` names it where the entry is a
/// waypoint and is reported by nothing else.
fn assert_names_the_entry(place: &Value, entry: EntryIndex, submitted: [f64; 2], case: &str) {
    let original = echo(place, case);
    for (axis, name) in [(0, "longitude"), (1, "latitude")] {
        assert_eq!(
            original[axis].to_bits(),
            submitted[axis].to_bits(),
            "case {case:?}: OriginalPosition is the {name} this entry was provided with in the \
             request, bit for bit, got {:?} against {:?}",
            original[axis],
            submitted[axis]
        );
    }
    match entry {
        Some(index) => assert_eq!(
            int(place, "WaypointIndex", case),
            index as i64,
            "case {case:?}: WaypointIndex is the index of the waypoint IN THE REQUEST, got {place:?}"
        ),
        None => assert!(
            place["WaypointIndex"].is_null(),
            "case {case:?}: the route's own origin and destination are no waypoint of the \
             request, so no index names them, got {place:?}"
        ),
    }
}

#[tokio::test]
async fn a_leg_place_names_the_request_entry_it_answers_for() {
    let router = routes_service();
    /// name, origin, waypoints, destination, travel mode.
    type CorrelationCase = (&'static str, [f64; 2], Vec<Waypoint>, [f64; 2], &'static str);
    let cases: [CorrelationCase; 6] = [
        (
            "one stop waypoint between the roads",
            [between_roads(-123.1), between_roads(49.28)],
            vec![stop([between_roads(-123.11), between_roads(49.27)])],
            [between_roads(-123.12), between_roads(49.26)],
            "Car",
        ),
        (
            // The route is split by the second waypoint alone, so the place that terminates
            // leg 0 carries index 1: an index taken from the leg's own ordinal would say 0.
            "a waypoint passed through before a stop",
            [between_roads(-123.1), between_roads(49.28)],
            vec![
                through([between_roads(-123.104), between_roads(49.276)]),
                stop([between_roads(-123.11), between_roads(49.27)]),
            ],
            [between_roads(-123.12), between_roads(49.26)],
            "Car",
        ),
        (
            // Two stops with a pass-through between them: the second stop is the request's
            // waypoint 2 and terminates leg 1.
            "stops either side of a waypoint passed through",
            [off_the_road_by(-123.1, 0.25), off_the_road_by(49.28, 0.25)],
            vec![
                stop([off_the_road_by(-123.104, 0.25), off_the_road_by(49.276, 0.25)]),
                through([off_the_road_by(-123.108, 0.25), off_the_road_by(49.272, 0.25)]),
                stop([off_the_road_by(-123.112, 0.25), off_the_road_by(49.268, 0.25)]),
            ],
            [off_the_road_by(-123.12, 0.25), off_the_road_by(49.26, 0.25)],
            "Truck",
        ),
        (
            // A pedestrian route, so the places are a `RoutePedestrianPlace` and the matcher
            // may use the ways a pedestrian travels rather than the ones a vehicle does.
            "a pedestrian route through two stops",
            [between_roads(-123.1), between_roads(49.28)],
            vec![
                stop([between_roads(-123.101), between_roads(49.279)]),
                stop([between_roads(-123.102), between_roads(49.278)]),
            ],
            [between_roads(-123.103), between_roads(49.277)],
            "Pedestrian",
        ),
        (
            // South of the equator and east of the meridian, written to nine decimal places —
            // finer than the ten-millionth of a degree this service reports a computed
            // position on, so a re-derived echo drops digits the request carried.
            "nine decimals, south of the equator",
            [between_roads(151.21) + 0.000_000_789, between_roads(-33.87) + 0.000_000_321],
            vec![
                through([between_roads(151.208) + 0.000_000_123, between_roads(-33.866) + 0.000_000_987]),
                stop([between_roads(151.206) + 0.000_000_456, between_roads(-33.864) + 0.000_000_654]),
            ],
            [between_roads(151.204) + 0.000_000_987, between_roads(-33.862) + 0.000_000_123],
            "Scooter",
        ),
        (
            // Stops written ON the roads of the network: the entry a place names is the same
            // question whether or not the matcher has to move the coordinate.
            "stops on the roads",
            [on_a_road(-123.1), on_a_road(49.28)],
            vec![
                stop([on_a_road(-123.11), on_a_road(49.27)]),
                through([on_a_road(-123.115), on_a_road(49.265)]),
            ],
            [on_a_road(-123.12), on_a_road(49.26)],
            "Car",
        ),
    ];

    for (case, origin, waypoints, destination, travel_mode) in cases {
        let body = json!({
            "Origin": origin,
            "Destination": destination,
            "Waypoints": waypoints
                .iter()
                .map(|waypoint| json!({
                    "Position": waypoint.position,
                    "PassThrough": waypoint.pass_through,
                }))
                .collect::<Vec<Value>>(),
            "TravelMode": travel_mode,
            "LegGeometryFormat": "Simple",
        });
        let (status, answer, _) = post(&router, ROUTES, &body).await;
        assert_eq!(status, 200, "case {case:?}: expected 200, got {status} with {answer:?}");

        // The same coordinates matched by the operation whose whole job is the match, at a
        // radius wide enough that none of them can go unmatched: a leg place's `Position` is
        // what that same matcher resolved for the entry the place names.
        let submitted: Vec<[f64; 2]> = std::iter::once(origin)
            .chain(waypoints.iter().map(|waypoint| waypoint.position))
            .chain(std::iter::once(destination))
            .collect();
        let (snap_status, snapped, _) = post(
            &router,
            SNAP,
            &json!({
                "TracePoints": submitted
                    .iter()
                    .map(|point| json!({ "Position": point }))
                    .collect::<Vec<Value>>(),
                "TravelMode": travel_mode,
                "SnapRadius": 10_000,
            }),
        )
        .await;
        assert_eq!(
            snap_status, 200,
            "case {case:?}: expected 200 from SnapToRoads, got {snap_status} with {snapped:?}"
        );
        let matched: Vec<[f64; 2]> = snapped["SnappedTracePoints"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: SnappedTracePoints is required, got {snapped:?}"))
            .iter()
            .map(|point| position(&point["SnappedPosition"], case))
            .collect();
        assert_eq!(
            matched.len(),
            submitted.len(),
            "case {case:?}: every submitted coordinate is matched, got {matched:?}"
        );
        // The match of the coordinate at `index` of `submitted`, by its place in the request.
        let match_of = |index: usize| matched[index];

        let stops = stops(origin, &waypoints, destination);
        let legs = answer["Routes"][0]["Legs"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: Legs is required, got {answer:?}"))
            .clone();
        assert_eq!(
            legs.len(),
            stops.len() - 1,
            "case {case:?}: a waypoint passed through does not split the route, so the legs run \
             between the {} stops of the request, got {} legs",
            stops.len(),
            legs.len()
        );

        // What each leg reported for its departure and for its arrival, as
        // (matched point, echo), so the two readings of a stop shared by consecutive legs can
        // be compared with each other.
        let mut departures: Vec<([f64; 2], [f64; 2])> = Vec::new();
        let mut arrivals: Vec<([f64; 2], [f64; 2])> = Vec::new();
        // Every pass-through place the answer carried, as (index in the request, echo).
        let mut passed_through: Vec<(i64, [f64; 2])> = Vec::new();

        for (leg_index, leg) in legs.iter().enumerate() {
            let details = leg_details(leg, case);
            let line = leg_line(leg, case);
            for (which, stop_index, terminus) in [
                ("Departure", leg_index, line.first().copied()),
                ("Arrival", leg_index + 1, line.last().copied()),
            ] {
                let (entry, submitted_position) = stops[stop_index];
                let case = &format!("{case} / leg {leg_index} / {which}");
                let place = &details[which]["Place"];
                assert_names_the_entry(place, entry, submitted_position, case);

                let resolved = position(&place["Position"], case);
                let terminus = terminus
                    .unwrap_or_else(|| panic!("case {case:?}: the leg's line carries vertices, got {line:?}"));
                assert_eq!(
                    resolved, terminus,
                    "case {case:?}: Position is where the leg's geometry {}, got {resolved:?} \
                     against {terminus:?}",
                    if which == "Departure" { "begins" } else { "ends" }
                );
                assert!(
                    lies_on_the_grid(resolved),
                    "case {case:?}: Position is a point of the road network, got {resolved:?}"
                );

                // The matcher resolved THIS entry, so the place reports that entry's own match
                // and not the one of a neighbouring stop. A waypoint sits one place further
                // into the request than its own index, after the origin.
                let expected = match entry {
                    Some(index) => match_of(index + 1),
                    None if stop_index == 0 => match_of(0),
                    None => match_of(submitted.len() - 1),
                };
                assert!(
                    (resolved[0] - expected[0]).abs() <= SNAP_AGREEMENT_EPSILON_DEG
                        && (resolved[1] - expected[1]).abs() <= SNAP_AGREEMENT_EPSILON_DEG,
                    "case {case:?}: Position is the point the road matcher resolved for this \
                     entry, which SnapToRoads reports as {expected:?}, got {resolved:?}"
                );

                let reading = (resolved, echo(place, case));
                if which == "Departure" {
                    departures.push(reading);
                } else {
                    arrivals.push(reading);
                }
            }

            for waypoint in details["PassThroughWaypoints"].as_array().into_iter().flatten() {
                let place = &waypoint["Place"];
                let case = &format!("{case} / leg {leg_index} / pass-through");
                let index = int(place, "WaypointIndex", case);
                passed_through.push((index, echo(place, case)));
                let submitted_position = waypoints
                    .get(usize::try_from(index).unwrap_or(usize::MAX))
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: WaypointIndex {index} names a waypoint of the request, got {place:?}")
                    })
                    .position;
                assert_names_the_entry(place, Some(index as usize), submitted_position, case);
            }
        }

        // A stop shared by two legs is ONE entry of the request, so the arrival of a leg and
        // the departure of the next report the same echo and the same matched point.
        for boundary in 1..legs.len() {
            let case = &format!("{case} / stop {boundary}");
            let arrival = arrivals[boundary - 1];
            let departure = departures[boundary];
            assert_eq!(
                arrival.1, departure.1,
                "case {case:?}: the stop is one entry of the request, so both legs echo one \
                 coordinate for it, got {:?} arriving and {:?} departing",
                arrival.1, departure.1
            );
            assert_eq!(
                arrival.0, departure.0,
                "case {case:?}: the stop is matched once, so both legs report one point for it, \
                 got {:?} arriving and {:?} departing",
                arrival.0, departure.0
            );
        }

        // Every waypoint the request asked to pass through is reported once, under its own
        // index, by the leg it falls inside.
        let mut expected_through: Vec<i64> = waypoints
            .iter()
            .enumerate()
            .filter(|(_, waypoint)| waypoint.pass_through)
            .map(|(index, _)| index as i64)
            .collect();
        let mut seen: Vec<i64> = passed_through.iter().map(|(index, _)| *index).collect();
        expected_through.sort_unstable();
        seen.sort_unstable();
        assert_eq!(
            seen, expected_through,
            "case {case:?}: each waypoint passed through is reported by the leg it falls inside, \
             under its index in the request, got {passed_through:?}"
        );
    }
}
