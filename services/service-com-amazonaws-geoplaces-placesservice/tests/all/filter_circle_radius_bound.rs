// SPDX-License-Identifier: CC0-1.0

//! The METRES a search circle's radius may name, on every operation whose filter
//! declares one.
//!
//! `FilterCircle$Radius` is modelled `range 1..21000000` over `DistanceMeters` and
//! is `@required` beside the `Center` it belongs to, so a circle is held to BOTH of
//! its members: a radius outside those metres names no area to search in and is
//! refused with the modelled `ValidationException` (HTTP 400) naming
//! `Filter.Circle.Radius` — never answered with whatever the containment test
//! happens to keep.
//!
//! The rows differ along what the rule generalises over: the OPERATION the circle
//! arrived at (each of the three whose filter declares one), the direction and
//! distance the radius left the range by (each published bound by one step and far
//! past it), and, for the served rows, each published bound itself and values in
//! between.
//!
//! SOURCE of the bounds: `FilterCircle$Radius` (`smithy_query` query="shape"
//! shape="FilterCircle"), whose `range` is what the constants below restate.

use serde_json::{json, Value};

use crate::places_catalog::{assert_member_refusal, assert_success, Emulator};

/// The inclusive bottom of `FilterCircle$Radius` (`range 1..21000000`).
const RADIUS_MIN: i64 = 1;

/// The inclusive top of `FilterCircle$Radius` (`range 1..21000000`).
const RADIUS_MAX: i64 = 21_000_000;

/// The member a refusal about the radius names, as the model spells the path to it
/// (`AutocompleteFilter$Circle` -> `FilterCircle$Radius`).
const RADIUS_MEMBER: &str = "Filter.Circle.Radius";

/// A centre inside the WGS 84 range, in a city the catalog covers, so the rows
/// break the radius rule and nothing else.
const CENTER: [f64; 2] = [-122.330_062, 47.603_832];

/// Every operation whose filter declares a `Circle`: `(case, path, query member,
/// query)`. Autocomplete and Suggest complete a partial query; SearchText matches a
/// whole one.
const CIRCLE_OPERATIONS: [(&str, &str, &str); 3] = [
    ("autocomplete", "/v2/autocomplete", "Seattl"),
    ("suggest", "/v2/suggest", "Seattl"),
    ("search-text", "/v2/search-text", "Seattle"),
];

/// The request that asks one operation for its query inside the circle `radius`
/// names around [`CENTER`].
fn request(query: &str, radius: i64) -> Value {
    json!({
        "QueryText": query,
        "Filter": {"Circle": {"Center": CENTER, "Radius": radius}},
    })
}

/// A radius outside the modelled range is REFUSED, naming the radius member and the
/// bound it broke — the same answer the centre beside it earns when it is no
/// coordinate, instead of a success over an area the service kept nothing from.
#[tokio::test]
async fn a_circle_radius_outside_the_modeled_range_is_refused() {
    let emulator = Emulator::new();
    let below = format!("'{RADIUS_MEMBER}' must not be less than {RADIUS_MIN}");
    let above = format!("'{RADIUS_MEMBER}' must not be greater than {RADIUS_MAX}");
    // One step past each published bound, and far past each. A value below the
    // TARGET shape's own floor (`DistanceMeters` is `range 0..4294967295`) breaks
    // that shape's rule rather than this member's, so no row names one.
    for (case, radius, rule) in [
        ("one-below-the-floor", RADIUS_MIN - 1, &below),
        ("one-above-the-ceiling", RADIUS_MAX + 1, &above),
        ("far-above-the-ceiling", RADIUS_MAX * 2, &above),
        ("a-whole-earth-of-metres", 4_294_967_295, &above),
    ] {
        for (operation, path, query) in CIRCLE_OPERATIONS {
            let case = format!("{case}-{operation}");
            let call = emulator.post(path, &request(query, radius)).await;
            assert_member_refusal(&case, &call, RADIUS_MEMBER, rule);
        }
    }
}

/// A radius INSIDE the modelled range is served, at each published bound and in
/// between, so the refusals above are that range and nothing wider.
#[tokio::test]
async fn a_circle_radius_inside_the_modeled_range_is_served() {
    let emulator = Emulator::new();
    for radius in [RADIUS_MIN, 2, 5_000, 1_000_000, RADIUS_MAX] {
        for (operation, path, query) in CIRCLE_OPERATIONS {
            let case = format!("radius-{radius}-{operation}");
            let call = emulator.post(path, &request(query, radius)).await;
            assert_success(&case, &call);
            if radius == RADIUS_MAX {
                // The widest radius the member admits reaches every place on the
                // planet, so the served row answers the query rather than merely
                // passing the check.
                let served = crate::places_catalog::items(&call.json()).len();
                assert!(
                    served > 0,
                    "case {case}: a radius of {RADIUS_MAX} m must admit the places the \
                     query names, got none"
                );
            }
        }
    }
}

/// The widest radius the member admits reaches the whole planet, and the narrowest
/// admits only what sits on the centre: the served bounds really filter, so the
/// rows above are not passing on a circle that selects nothing either way.
#[tokio::test]
async fn the_published_bounds_still_select_the_places_inside_the_circle() {
    let emulator = Emulator::new();
    for (operation, path, query) in CIRCLE_OPERATIONS {
        let widest = emulator
            .post_ok(
                &format!("widest-{operation}"),
                path,
                &request(query, RADIUS_MAX),
            )
            .await;
        let narrowest = emulator
            .post_ok(
                &format!("narrowest-{operation}"),
                path,
                &request(query, RADIUS_MIN),
            )
            .await;
        let widest = crate::places_catalog::items(&widest).len();
        let narrowest = crate::places_catalog::items(&narrowest).len();
        assert!(
            widest > narrowest,
            "case {operation}: a radius of {RADIUS_MAX} m must admit more places than one \
             of {RADIUS_MIN} m, got {widest} and {narrowest}"
        );
    }
}
