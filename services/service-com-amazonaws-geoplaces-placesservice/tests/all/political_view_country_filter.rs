// SPDX-License-Identifier: CC0-1.0

//! Which country a `Filter.IncludeCountries` entry is matched against when the
//! request also asks for a `PoliticalView`.
//!
//! "A list of countries that all results must be in. Countries are represented by
//! either their alpha-2 or alpha-3 character codes"
//! (`AutocompleteFilter$IncludeCountries`, `SearchTextFilter$IncludeCountries`):
//! the country a result IS in is the country the response reports for it, and a
//! request's political view decides which attribution — and so which country — that
//! is ("the political view applies to the results of the request to represent
//! unresolved territorial claims through the point of view of the specified
//! country", `AutocompleteRequest$PoliticalView`). So a place a view reattributes
//! is admitted by a filter naming that view's country and dropped by one naming the
//! country its default attribution gives it, and no result is ever served under an
//! attribution whose country the filter did not name.
//!
//! Each test is a TABLE: the rows are every attribution the catalog's own data
//! holds (read out of the catalog, not named here) crossed with every operation
//! that declares `Filter.IncludeCountries`, both accepted code forms of a country,
//! and — as the contrast rows — the places no view reattributes.

use serde_json::{json, Value};
use service_com_amazonaws_geoplaces_placesservice::ComAmazonawsGeoplacesPlacesserviceState as Catalog;

use crate::places_catalog::{text, Emulator};

/// Political views to apply to a place no claim is unresolved over: alpha-3 codes
/// ISO 3166-1 assigns, which is the register the modeled `CountryCode` a
/// `PoliticalView` is draws from. The list spans a country that claims territory in
/// this catalog and countries that claim none.
const VIEWS: [&str; 3] = ["RUS", "USA", "FRA"];

/// One attribution the catalog's place data holds under a political view: the
/// place, the handle and the country codes of its default attribution, and the
/// handle and country codes that view gives it.
#[derive(Debug, Clone)]
struct Attributed {
    title: String,
    position: [f64; 2],
    default_place_id: String,
    /// `(alpha-2, alpha-3)`, the two forms a filter may name a country by.
    default_codes: (String, String),
    /// The view's alpha-3 country code, as the catalog keys an attribution by.
    view: String,
    view_place_id: String,
    view_codes: (String, String),
}

impl Attributed {
    /// Every handle this place may be reported under, whichever attribution serves
    /// it: the rows a "was this place reported?" assertion looks for.
    fn handles(&self) -> [&str; 2] {
        [&self.default_place_id, &self.view_place_id]
    }
}

/// Every attribution the catalog holds, one row per (place, political view).
///
/// The rows come out of the catalog itself, so a record the data starts or stops
/// reattributing changes the table rather than escaping it.
fn attributions() -> Vec<Attributed> {
    let catalog = Catalog::default();
    let rows: Vec<Attributed> = catalog
        .places
        .iter()
        .flat_map(|place| {
            place
                .political_attributions
                .iter()
                .map(move |(view, attribution)| Attributed {
                    title: place.title.clone(),
                    position: place.position,
                    default_place_id: place.place_id.clone(),
                    default_codes: (
                        place.address.country_code2.clone(),
                        place.address.country_code3.clone(),
                    ),
                    view: view.clone(),
                    view_place_id: attribution.place_id.clone(),
                    view_codes: (
                        attribution.address.country_code2.clone(),
                        attribution.address.country_code3.clone(),
                    ),
                })
        })
        .collect();
    assert!(
        !rows.is_empty(),
        "case fixture: the catalog must hold a place a political view reattributes, \
         or this rule is never tested"
    );
    for row in &rows {
        assert_ne!(
            row.default_codes, row.view_codes,
            "case {}-{}: the two attributions of a disputed place must name \
             different countries, got {:?}",
            row.title, row.view, row.view_codes
        );
    }
    rows
}

/// One place the catalog reattributes under NO view, per `PlaceType`: the contrast
/// rows, where a view changes nothing about which country the place is in.
fn undisputed() -> Vec<(String, [f64; 2], String, String)> {
    let catalog = Catalog::default();
    let mut by_type: std::collections::BTreeMap<String, (String, [f64; 2], String, String)> =
        std::collections::BTreeMap::new();
    for place in &catalog.places {
        if !place.political_attributions.is_empty() {
            continue;
        }
        by_type.entry(place.place_type.clone()).or_insert((
            place.title.clone(),
            place.position,
            place.place_id.clone(),
            place.address.country_code3.clone(),
        ));
    }
    by_type.into_values().collect()
}

/// Every request form that declares `Filter.IncludeCountries` and accepts a
/// `PoliticalView`, as `(operation, path, body)`: the place reached by its name and
/// by its position.
fn searches(title: &str, position: [f64; 2]) -> Vec<(&'static str, &'static str, Value)> {
    let at = json!([position[0], position[1]]);
    vec![
        (
            "Geocode",
            "/v2/geocode",
            json!({"QueryText": title, "MaxResults": 100}),
        ),
        (
            "SearchText",
            "/v2/search-text",
            json!({"QueryText": title, "MaxResults": 100}),
        ),
        (
            "SearchNearby",
            "/v2/search-nearby",
            json!({"QueryPosition": at, "QueryRadius": 1, "MaxResults": 100}),
        ),
        (
            // `AutocompleteRequest$MaxResults` is `range(min 1, max 20)`.
            "Autocomplete",
            "/v2/autocomplete",
            json!({"QueryText": title, "MaxResults": 20}),
        ),
        (
            "Suggest",
            "/v2/suggest",
            json!({"QueryText": title, "MaxResults": 100}),
        ),
    ]
}

/// `body` with the countries results must be in, and the political view they are
/// attributed under where one is asked for.
fn asked(body: &Value, countries: &[&str], view: Option<&str>) -> Value {
    let mut body = body.clone();
    let object = body.as_object_mut().expect("a JSON object as the body");
    let filter = object.entry("Filter").or_insert_with(|| json!({}));
    filter
        .as_object_mut()
        .expect("a JSON object as the filter")
        .insert("IncludeCountries".to_string(), json!(countries));
    if let Some(view) = view {
        object.insert("PoliticalView".to_string(), json!(view));
    }
    body
}

/// One place a response reported: its handle and the country codes the response
/// reports it in (empty when the item carries no address, as a Suggest query
/// suggestion does).
#[derive(Debug, Clone)]
struct Reported {
    place_id: String,
    codes: Vec<String>,
}

/// Every place a response reported, whatever member nests it: a result item's own
/// place, or the place a suggestion names.
fn reported(value: &Value) -> Vec<Reported> {
    let mut found = Vec::new();
    collect_reported(value, &mut found);
    found
}

fn collect_reported(value: &Value, found: &mut Vec<Reported>) {
    match value {
        Value::Object(members) => {
            if let Some(place_id) = members.get("PlaceId").and_then(Value::as_str) {
                let country = members
                    .get("Address")
                    .and_then(|address| address.get("Country"));
                found.push(Reported {
                    place_id: place_id.to_string(),
                    codes: country
                        .map(|country| vec![text(country, "Code2"), text(country, "Code3")])
                        .unwrap_or_default(),
                });
            }
            for nested in members.values() {
                collect_reported(nested, found);
            }
        }
        Value::Array(values) => {
            for nested in values {
                collect_reported(nested, found);
            }
        }
        _ => {}
    }
}

/// The handles a response reported, in order.
fn handles_of(items: &[Reported]) -> Vec<String> {
    items.iter().map(|item| item.place_id.clone()).collect()
}

/// Every place a response reported is in one of the countries the filter named:
/// "a list of countries that all results must be in", read against the country the
/// response itself reports for the place.
fn assert_every_result_is_in_a_named_country(case: &str, items: &[Reported], countries: &[&str]) {
    for item in items {
        if item.codes.is_empty() {
            continue;
        }
        assert!(
            item.codes
                .iter()
                .any(|code| countries.iter().any(|named| named.eq_ignore_ascii_case(code))),
            "case {case}: every result must be in one of {countries:?}, got a result \
             in {:?}",
            item.codes
        );
    }
}

/// A place a political view reattributes is admitted by a country filter naming
/// THAT VIEW's country, in either code form, and reported under that view's
/// attribution.
///
/// The rows are every attribution the catalog holds, crossed with every operation
/// that declares `Filter.IncludeCountries`, both code forms of the view asked for
/// and both code forms of the country filtered on.
#[tokio::test]
async fn a_country_filter_admits_a_place_in_the_country_its_political_view_attributes() {
    let emulator = Emulator::new();
    for row in attributions() {
        // A claimant attributes the territory to ITSELF, so asking for the view by
        // its own alpha-2 code is the same view.
        for form in [row.view.as_str(), row.view_codes.0.as_str()] {
            for (operation, path, body) in searches(&row.title, row.position) {
                for code in [row.view_codes.0.as_str(), row.view_codes.1.as_str()] {
                    let case =
                        format!("{}-{}-{operation}-view-{form}-in-{code}", row.title, row.view);
                    let countries = [code];
                    let items = reported(
                        &emulator
                            .post_ok(&case, path, &asked(&body, &countries, Some(form)))
                            .await,
                    );
                    let handles = handles_of(&items);
                    assert!(
                        handles.contains(&row.view_place_id),
                        "case {case}: expected the place as this view attributes it \
                         ({:?}) among the results a filter on its own country admits, \
                         got {handles:?}",
                        row.view_place_id
                    );
                    assert_every_result_is_in_a_named_country(&case, &items, &countries);
                }
            }
        }
    }
}

/// A place a political view reattributes is DROPPED by a country filter naming the
/// country its DEFAULT attribution gives it: under that view the place is not in
/// that country, so a result the filter admitted could not be served under it.
///
/// The rows are every attribution the catalog holds, crossed with every operation
/// that declares `Filter.IncludeCountries` and both code forms of the view.
#[tokio::test]
async fn a_country_filter_drops_a_place_the_view_attributes_to_another_country() {
    let emulator = Emulator::new();
    for row in attributions() {
        for form in [row.view.as_str(), row.view_codes.0.as_str()] {
            for (operation, path, body) in searches(&row.title, row.position) {
                let countries = [row.default_codes.0.as_str(), row.default_codes.1.as_str()];
                let case = format!(
                    "{}-{}-{operation}-view-{form}-in-default-{:?}",
                    row.title, row.view, countries
                );
                let items = reported(
                    &emulator
                        .post_ok(&case, path, &asked(&body, &countries, Some(form)))
                        .await,
                );
                let handles = handles_of(&items);
                for handle in row.handles() {
                    assert!(
                        !handles.iter().any(|reported| reported == handle),
                        "case {case}: the view attributes this place to {:?}, so a \
                         filter naming {countries:?} must not report it, got \
                         {handles:?}",
                        row.view_codes
                    );
                }
                assert_every_result_is_in_a_named_country(&case, &items, &countries);
            }
        }
    }
}

/// With no political view asked for, the DEFAULT attribution is the one the filter
/// reads: the place is admitted by its default country and dropped by the country a
/// view would have attributed it to.
///
/// The rows are every attribution the catalog holds, crossed with every operation
/// that declares `Filter.IncludeCountries` and both code forms of each country.
#[tokio::test]
async fn with_no_political_view_the_default_attribution_is_the_one_filtered_on() {
    let emulator = Emulator::new();
    for row in attributions() {
        for (operation, path, body) in searches(&row.title, row.position) {
            for code in [row.default_codes.0.as_str(), row.default_codes.1.as_str()] {
                let case = format!("{}-{}-{operation}-no-view-in-{code}", row.title, row.view);
                let countries = [code];
                let items = reported(
                    &emulator
                        .post_ok(&case, path, &asked(&body, &countries, None))
                        .await,
                );
                let handles = handles_of(&items);
                assert!(
                    handles.contains(&row.default_place_id),
                    "case {case}: with no view asked for, a filter on the default \
                     attribution's country admits the place ({:?}), got {handles:?}",
                    row.default_place_id
                );
                assert_every_result_is_in_a_named_country(&case, &items, &countries);
            }
            for code in [row.view_codes.0.as_str(), row.view_codes.1.as_str()] {
                let case =
                    format!("{}-{}-{operation}-no-view-in-view-{code}", row.title, row.view);
                let countries = [code];
                let items = reported(
                    &emulator
                        .post_ok(&case, path, &asked(&body, &countries, None))
                        .await,
                );
                let handles = handles_of(&items);
                for handle in row.handles() {
                    assert!(
                        !handles.iter().any(|reported| reported == handle),
                        "case {case}: with no view asked for the place is in {:?}, so \
                         a filter naming {countries:?} must not report it, got \
                         {handles:?}",
                        row.default_codes
                    );
                }
                assert_every_result_is_in_a_named_country(&case, &items, &countries);
            }
        }
    }
}

/// A view that reattributes NOTHING changes nothing about which places a country
/// filter admits: an undisputed place answers the same filtered query under every
/// view and under none, reported in the same country.
///
/// The rows are a place of every `PlaceType` the catalog holds undisputed records
/// at, crossed with every operation that declares `Filter.IncludeCountries` and
/// views of a country that claims territory in this catalog and countries that
/// claim none.
#[tokio::test]
async fn an_undisputed_place_answers_a_country_filter_alike_under_every_view() {
    let emulator = Emulator::new();
    let rows = undisputed();
    assert!(
        rows.len() >= 5,
        "case granularities: expected undisputed places at several granularities, got {}",
        rows.len()
    );
    for (title, position, place_id, country) in rows {
        for (operation, path, body) in searches(&title, position) {
            let countries = [country.as_str()];
            let case = format!("{title}-{operation}-no-view");
            let plain = reported(
                &emulator
                    .post_ok(&case, path, &asked(&body, &countries, None))
                    .await,
            );
            let plain_handles = handles_of(&plain);
            assert!(
                plain_handles.contains(&place_id),
                "case {case}: expected the place ({place_id:?}) among the results a \
                 filter on its own country admits, got {plain_handles:?}"
            );
            assert_every_result_is_in_a_named_country(&case, &plain, &countries);
            for view in VIEWS {
                let case = format!("{title}-{operation}-{view}");
                let under_view = reported(
                    &emulator
                        .post_ok(&case, path, &asked(&body, &countries, Some(view)))
                        .await,
                );
                assert_eq!(
                    (handles_of(&under_view), countries_of(&under_view)),
                    (plain_handles.clone(), countries_of(&plain)),
                    "case {case}: no view reattributes this place, so the filtered \
                     query answers alike, got {:?} against {:?}",
                    handles_of(&under_view),
                    plain_handles
                );
            }
        }
    }
}

/// The country codes a response reported, per place, in order.
fn countries_of(items: &[Reported]) -> Vec<Vec<String>> {
    items.iter().map(|item| item.codes.clone()).collect()
}
