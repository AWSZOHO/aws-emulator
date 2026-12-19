// SPDX-License-Identifier: CC0-1.0

//! What a request asks for that the seeded catalog holds no data to answer with.
//!
//! The rule: a request member, or an `AdditionalFeatures` value, whose answer would
//! have to come from data no record of this catalog holds is a no-op the service
//! still accepts — it is validated against the enumeration it targets, every value
//! of it answers the same places in the same order, and the member it would have
//! reported stays absent. Nothing is invented to make such a value look answered.
//!
//! Two dimensions of this service fall under it:
//!
//! * `TravelMode` ("used to improve the relevance of search results") would rank
//!   results by a road network, which the catalog does not hold, so every mode
//!   answers alike. The first table crosses the two operations whose request
//!   declares the member (`SearchTextRequest$TravelMode`,
//!   `SuggestRequest$TravelMode`) with query forms spanning what a query can name —
//!   a place by its own name, an address, an administrative area and a category
//!   term — and with every value of the enumeration plus the request that names no
//!   mode at all.
//! * The `AdditionalFeatures` values `Phonemes` (a transcription of the address
//!   components) and `CrossReferences` (another data source's id for the place) ask
//!   for data no record holds. The second table crosses the four operations whose
//!   own `*AdditionalFeature` enum declares those values with the feature sets a
//!   request can ask them in — each alone, both together, and both beside the
//!   recorded features the same operations declare, which must still be reported.
//!
//! A value OUTSIDE either enumeration is refused rather than ignored, which
//! [`crate::catalog_coverage_and_position_resolution`] pins for every enumerated
//! member of every operation.
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};

use crate::places_catalog::{items, Emulator, Place};

/// The routes of this crate's `OPERATIONS.md`.
const SEARCH_TEXT: &str = "/v2/search-text";
/// See [`SEARCH_TEXT`].
const SUGGEST: &str = "/v2/suggest";
/// See [`SEARCH_TEXT`].
const SEARCH_NEARBY: &str = "/v2/search-nearby";
/// See [`SEARCH_TEXT`].
const PLACE: &str = "/v2/place";

/// Every value a travel mode may take, from `com.amazonaws.geoplaces#\
/// SearchTextTravelMode` and `com.amazonaws.geoplaces#SuggestTravelMode`, which
/// declare the same three (`SEARCH_TEXT_TRAVEL_MODE_VALUES` and
/// `SUGGEST_TRAVEL_MODE_VALUES` in `ops::types::shared_types` state each of them).
const TRAVEL_MODES: [&str; 3] = ["Car", "Scooter", "Truck"];

/// The `AdditionalFeatures` values no record of this catalog holds the data for,
/// from `SearchTextAdditionalFeature` (TimeZone | Phonemes | Access | Contact |
/// CrossReferences) and the `GetPlaceAdditionalFeature`,
/// `SearchNearbyAdditionalFeature` and `SuggestAdditionalFeature` enums that
/// declare them too.
const PHONEMES: &str = "Phonemes";
/// See [`PHONEMES`].
const CROSS_REFERENCES: &str = "CrossReferences";

/// The reported members those two values ask for
/// (`SearchTextResultItem$Phonemes`, `SearchTextResultItem$CrossReferences`).
const UNRECORDED_MEMBERS: [&str; 2] = ["Phonemes", "CrossReferences"];

/// Two `AdditionalFeatures` values the catalog DOES hold data for, declared by all
/// four operations of the second table: the control that proves a feature set
/// reached the projection at all.
const TIME_ZONE: &str = "TimeZone";
/// See [`TIME_ZONE`].
const ACCESS: &str = "Access";

/// The members [`TIME_ZONE`] and [`ACCESS`] report for a place that records them.
const RECORDED_MEMBERS: [&str; 2] = ["TimeZone", "AccessPoints"];

/// The query forms the travel-mode table spans: a point of interest by its own
/// name, a street address, an administrative area, and a category term that names
/// no record's text at all.
const QUERIES: [&str; 4] = ["Space Needle", "400 Broad St", "Washington", "coffee"];

/// Whether `value` carries a member named `name` anywhere inside it — a reported
/// member nests differently per operation (the GetPlace response itself, a search
/// result item, the `Place` a suggestion nests), and the rule is that it is
/// nowhere.
fn carries(value: &Value, name: &str) -> bool {
    match value {
        Value::Object(members) => {
            members.contains_key(name)
                || members.values().any(|nested| carries(nested, name))
        }
        Value::Array(values) => values.iter().any(|nested| carries(nested, name)),
        _ => false,
    }
}

/// The catalog record `name` names, read out of the engine's own state.
fn seeded(emulator: &Emulator, name: &str) -> Place {
    emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == name)
        .unwrap_or_else(|| panic!("the catalog seeds {name:?}"))
}

/// Every mode a request may name, the request that names none first.
fn travel_modes() -> Vec<Option<&'static str>> {
    std::iter::once(None)
        .chain(TRAVEL_MODES.iter().copied().map(Some))
        .collect()
}

/// `TravelMode` would rank results by a road network the catalog does not hold, so
/// each operation that declares it answers the same places, in the same order and
/// with the same page token, whichever mode a request names — and whether or not it
/// names one.
#[tokio::test]
async fn every_travel_mode_answers_the_same_places() {
    let emulator = Emulator::new();
    for (operation, path) in [("SearchText", SEARCH_TEXT), ("Suggest", SUGGEST)] {
        for query in QUERIES {
            let mut baseline: Option<Value> = None;
            for mode in travel_modes() {
                let case = format!("{operation}/{query}/{}", mode.unwrap_or("no-mode"));
                let mut body = json!({"QueryText": query, "MaxResults": 100});
                if let Some(mode) = mode {
                    body["TravelMode"] = json!(mode);
                }
                let response = emulator.post_ok(&case, path, &body).await;
                assert!(
                    !items(&response).is_empty(),
                    "case {case}: the query must answer with at least one result, \
                     got {response:?}"
                );
                match &baseline {
                    None => baseline = Some(response),
                    Some(expected) => assert_eq!(
                        &response, expected,
                        "case {case}: no mode of mobility reaches a record the others \
                         do not, so this mode must answer as the others do"
                    ),
                }
            }
        }
    }
}

/// The feature sets the second table asks for: each unrecorded value alone, both
/// together, and both beside the recorded features — with the recorded features
/// alone as the answer each row is measured against.
const ASKED: [&[&str]; 3] = [
    &[PHONEMES],
    &[CROSS_REFERENCES],
    &[PHONEMES, CROSS_REFERENCES],
];

/// One operation of the second table: the four whose own `*AdditionalFeature` enum
/// declares both [`PHONEMES`] and [`CROSS_REFERENCES`].
struct Projection {
    operation: &'static str,
    path: &'static str,
}

/// See [`Projection`].
const PROJECTIONS: [Projection; 4] = [
    Projection {
        operation: "GetPlace",
        path: PLACE,
    },
    Projection {
        operation: "SearchText",
        path: SEARCH_TEXT,
    },
    Projection {
        operation: "SearchNearby",
        path: SEARCH_NEARBY,
    },
    Projection {
        operation: "Suggest",
        path: SUGGEST,
    },
];

/// The request one operation asks `asked` in, for one place: `(path, body)`, with
/// no `AdditionalFeatures` at all when nothing is asked for (the member is modeled
/// `len 1..5`). GetPlace binds the list to the query string
/// (`@httpQuery("additional-features")`), so it carries no body.
fn request(projection: &Projection, place: &Place, asked: &[&str]) -> (String, Option<Value>) {
    if projection.operation == "GetPlace" {
        let mut path = format!("{}/{}", projection.path, place.place_id);
        for (index, feature) in asked.iter().enumerate() {
            let separator = if index == 0 { '?' } else { '&' };
            path.push_str(&format!("{separator}additional-features={feature}"));
        }
        return (path, None);
    }
    let mut body = match projection.operation {
        "SearchNearby" => json!({
            "QueryPosition": [place.position[0], place.position[1]],
            "QueryRadius": 1,
            "MaxResults": 100,
        }),
        _ => json!({"QueryText": place.title, "MaxResults": 100}),
    };
    if !asked.is_empty() {
        body["AdditionalFeatures"] = json!(asked);
    }
    (projection.path.to_string(), Some(body))
}

/// Send one request of the second table, requiring a success.
async fn answered(emulator: &Emulator, case: &str, path: &str, body: Option<&Value>) -> Value {
    match body {
        Some(body) => emulator.post_ok(case, path, body).await,
        None => emulator.get_ok(case, path).await,
    }
}

/// An `AdditionalFeatures` value that asks for data no record holds reports
/// nothing: the member it stands for is absent wherever the response reports a
/// place, and the rest of the answer is exactly what the same request asking only
/// for the RECORDED features comes back with.
#[tokio::test]
async fn features_the_catalog_records_nothing_for_report_nothing() {
    let emulator = Emulator::new();
    // A place whose record holds both of the recorded features, so the control row
    // below has something to report.
    let place = seeded(&emulator, "Space Needle");

    for projection in &PROJECTIONS {
        for asked in ASKED {
            // The same request, asking only for the features the catalog records.
            let recorded: Vec<&str> = vec![TIME_ZONE, ACCESS];
            let (path, body) = request(projection, &place, &recorded);
            let control = format!("{}/recorded-only", projection.operation);
            let expected = answered(&emulator, &control, &path, body.as_ref()).await;
            for member in RECORDED_MEMBERS {
                assert!(
                    carries(&expected, member),
                    "case {control}: a request that asks for the recorded features must \
                     report {member} for a place that records it, got {expected:?}"
                );
            }

            // The same request again, asking for the unrecorded values as well.
            let asked_with_recorded: Vec<&str> =
                recorded.iter().copied().chain(asked.iter().copied()).collect();
            for (label, features) in [("alone", asked), ("beside-recorded", &asked_with_recorded[..])]
            {
                let case = format!("{}/{}/{label}", projection.operation, features.join("+"));
                let (path, body) = request(projection, &place, features);
                let response = answered(&emulator, &case, &path, body.as_ref()).await;
                for member in UNRECORDED_MEMBERS {
                    assert!(
                        !carries(&response, member),
                        "case {case}: no record holds the data {member} reports, so it \
                         must stay absent, got {response:?}"
                    );
                }
                if label == "beside-recorded" {
                    assert_eq!(
                        response, expected,
                        "case {case}: asking for a value the catalog records nothing for \
                         must change nothing about the answer"
                    );
                }
            }
        }
    }
}
