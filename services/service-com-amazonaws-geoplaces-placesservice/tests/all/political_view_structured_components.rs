// SPDX-License-Identifier: CC0-1.0

//! Which attribution a STRUCTURED geocode query is matched against, and which one
//! its match is explained by, when the request also asks for a `PoliticalView`.
//!
//! "A structured free text query allows you to search for places by the name or
//! text representation of specific properties of the place"
//! (`GeocodeQueryComponents`), and "the political view applies to the results of
//! the request to represent unresolved territorial claims through the point of view
//! of the specified country" (`GeocodeRequest$PoliticalView`): the text a place HAS
//! for an address component is the text the response reports for it, which is the
//! text of the attribution the request's view selects. So a structured component
//! selects the places whose REPORTED address holds it — a place a view reattributes
//! answers that view's own text for every component the view changes and stops
//! answering the text its default attribution gives it — and the match a result
//! explains (`MatchScores`, `ParsedQuery`) is the match against the address that
//! same result reports.
//!
//! Each test is a TABLE: the rows are every attribution the catalog's own data
//! holds crossed with every `GeocodeQueryComponents` member whose text that view
//! changes (both read out of the catalog, not named here), both code forms a
//! political view may be asked for, and — as the contrast rows — the places no view
//! reattributes. A query made of components ALONE, carrying no free-form text at
//! all, is selected the same way, so the last table asks for each attribution with
//! nothing but the components it holds.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_geoplaces_placesservice::state::{
    AddressNames, AddressRecord, COMPONENT_GRANULARITY,
};
use service_com_amazonaws_geoplaces_placesservice::ComAmazonawsGeoplacesPlacesserviceState as Catalog;

use crate::places_catalog::{items, place_ids, text, Emulator};

/// `Geocode`, the operation that declares `QueryComponents`.
const GEOCODE: &str = "/v2/geocode";

/// `GeocodeRequest$MaxResults` is `range(min 1, max 100)`, so this asks for every
/// place the catalog can answer with.
const MAX_RESULTS: i64 = 100;

/// Political views to apply to a place no claim is unresolved over: alpha-3 codes
/// ISO 3166-1 assigns, which is the register the modeled `CountryCode` a
/// `PoliticalView` is drawn from. The list spans a country that claims territory in
/// this catalog and countries that claim none.
const VIEWS: [&str; 3] = ["RUS", "USA", "FRA"];

/// One `GeocodeQueryComponents` member, in one of the forms its text may be written
/// in, with where a result reports that text.
struct Component {
    /// The member name, which is also the `ParsedQuery.Address` key and the
    /// `MatchScores.Components.Address` key for that component.
    member: &'static str,
    /// The text ONE attribution of a place holds for the component.
    text: fn(&AddressRecord) -> String,
    /// The `Address` member path a result reports that text at.
    reported: &'static [&'static str],
    /// Does `AddressComponentMatchScores` declare a score member of this name? It
    /// declares one for every component below except `Street`, so a street query is
    /// parsed but not scored.
    scored: bool,
}

/// Every `GeocodeQueryComponents` member, in each of the forms its text may be
/// written in (a country by either code or by name, a region by code or by name).
///
/// SOURCE: `com.amazonaws.geoplaces#GeocodeQueryComponents` and
/// `com.amazonaws.geoplaces#AddressComponentMatchScores`
/// (`smithy_query(query="shape", shape="GeocodeQueryComponents")`).
const COMPONENTS: [Component; 11] = [
    Component {
        member: "Country",
        text: |address| address.country_code2.clone(),
        reported: &["Country", "Code2"],
        scored: true,
    },
    Component {
        member: "Country",
        text: |address| address.country_code3.clone(),
        reported: &["Country", "Code3"],
        scored: true,
    },
    Component {
        member: "Country",
        text: |address| address.country_name.clone(),
        reported: &["Country", "Name"],
        scored: true,
    },
    Component {
        member: "Region",
        text: |address| address.region_code.clone(),
        reported: &["Region", "Code"],
        scored: true,
    },
    Component {
        member: "Region",
        text: |address| address.region_name.clone(),
        reported: &["Region", "Name"],
        scored: true,
    },
    Component {
        member: "SubRegion",
        text: |address| address.sub_region_name.clone(),
        reported: &["SubRegion", "Name"],
        scored: true,
    },
    Component {
        member: "Locality",
        text: |address| address.locality.clone(),
        reported: &["Locality"],
        scored: true,
    },
    Component {
        member: "District",
        text: |address| address.district.clone().unwrap_or_default(),
        reported: &["District"],
        scored: true,
    },
    Component {
        member: "PostalCode",
        text: |address| address.postal_code.clone(),
        reported: &["PostalCode"],
        scored: true,
    },
    Component {
        member: "Street",
        text: |address| address.street.clone().unwrap_or_default(),
        reported: &["Street"],
        scored: false,
    },
    Component {
        member: "AddressNumber",
        text: |address| address.address_number.clone().unwrap_or_default(),
        reported: &["AddressNumber"],
        scored: true,
    },
];

/// The `GeocodeQueryComponents` member whose own granularity is this `PlaceType`:
/// the finest component a structured query may name while still resolving at the
/// level the catalog holds such a place at.
///
/// SOURCE: `state::COMPONENT_GRANULARITY`, the crate's mapping from a component to
/// the `PlaceType`s a query ending at that component answers with.
fn component_for_place_type(place_type: &str) -> Option<&'static str> {
    COMPONENT_GRANULARITY
        .iter()
        .find(|(_, place_types)| place_types.contains(&place_type))
        .map(|(member, _)| *member)
}

/// The `GeocodeQueryComponents` members, each named once.
fn members() -> BTreeSet<&'static str> {
    COMPONENTS.iter().map(|spec| spec.member).collect()
}

/// The text one language variant of an address writes for a component, where that
/// language renames it ([`AddressNames`] holds the name-valued components alone —
/// a code, a postal code and an address number read the same in every language).
fn localized(names: &AddressNames, member: &str) -> Option<String> {
    match member {
        "Country" => names.country_name.clone(),
        "Region" => names.region_name.clone(),
        "SubRegion" => names.sub_region_name.clone(),
        "Locality" => names.locality.clone(),
        "District" => names.district.clone(),
        "Street" => names.street.clone(),
        _ => None,
    }
}

/// EVERY text one attribution holds for a component: the record's own, in each form
/// the component may be written in, plus the text each language the record is held
/// in writes for it, plus — for the sub-region — the display name its division word
/// makes. These are the texts a query can be recognized against
/// (`AddressRecord::component_texts` reads the same set), so they are the texts a
/// parsed span of that component may spell.
fn attributed_texts(address: &AddressRecord, member: &str) -> Vec<String> {
    let mut texts: Vec<String> = COMPONENTS
        .iter()
        .filter(|spec| spec.member == member)
        .map(|spec| (spec.text)(address))
        .collect();
    for names in address.names_by_language.values() {
        texts.extend(localized(names, member));
    }
    if member == "SubRegion" {
        texts.push(address.sub_region_display());
    }
    texts.retain(|text| !text.is_empty());
    texts
}

/// One place the catalog holds two attributions of: its two handles, the view that
/// reattributes it, and the address record each attribution gives it.
#[derive(Debug, Clone)]
struct Attribution {
    title: String,
    /// The `PlaceType` the catalog holds the place at, which is the granularity a
    /// structured query has to name to ask for it.
    place_type: String,
    default_place_id: String,
    view_place_id: String,
    /// The view's alpha-3 code, as the catalog keys an attribution by.
    view: String,
    default_address: AddressRecord,
    view_address: AddressRecord,
}

impl Attribution {
    /// Every handle this place may be reported under, whichever attribution serves
    /// it: the rows a "was this place reported?" assertion looks for.
    fn handles(&self) -> [&str; 2] {
        [&self.default_place_id, &self.view_place_id]
    }

    /// `(alpha-2, alpha-3)`, the two forms a country may be named by.
    fn default_codes(&self) -> (String, String) {
        (
            self.default_address.country_code2.clone(),
            self.default_address.country_code3.clone(),
        )
    }

    fn view_codes(&self) -> (String, String) {
        (
            self.view_address.country_code2.clone(),
            self.view_address.country_code3.clone(),
        )
    }

    /// Every code form THIS VIEW may be asked for by: its own alpha-3 key, plus the
    /// alpha-2 of the country it attributes the place to, but only where that
    /// country IS the view — a claimant attributing the territory to ITSELF, which
    /// makes the two code forms name one view. A view that files the place under a
    /// third country contributes its alpha-3 key alone, so the table stays a table
    /// of views rather than of countries.
    fn view_forms(&self) -> Vec<String> {
        let (alpha2, alpha3) = self.view_codes();
        let mut forms = vec![self.view.clone()];
        if alpha3 == self.view && !alpha2.is_empty() {
            forms.push(alpha2);
        }
        forms
    }
}

/// Every attribution the catalog's own place data holds, one row per (place,
/// political view) — so a record the data starts or stops reattributing changes the
/// table rather than escaping it.
fn attributions() -> Vec<Attribution> {
    let catalog = Catalog::default();
    let rows: Vec<Attribution> = catalog
        .places
        .iter()
        .flat_map(|place| {
            place
                .political_attributions
                .iter()
                .map(move |(view, attribution)| Attribution {
                    title: place.title.clone(),
                    place_type: place.place_type.clone(),
                    default_place_id: place.place_id.clone(),
                    view_place_id: attribution.place_id.clone(),
                    view: view.clone(),
                    default_address: place.address.clone(),
                    view_address: attribution.address.clone(),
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
            row.default_codes(),
            row.view_codes(),
            "case {}-{}: the two attributions of a disputed place must name different \
             countries, got {:?}",
            row.title,
            row.view,
            row.view_codes()
        );
    }
    rows
}

/// One address component a political view CHANGES for one place: the attribution it
/// belongs to, the component, and the text each attribution holds for it.
#[derive(Debug, Clone)]
struct Reattributed {
    attribution: Attribution,
    /// Index into [`COMPONENTS`].
    component: usize,
    default_text: String,
    view_text: String,
}

impl Reattributed {
    fn component(&self) -> &'static Component {
        &COMPONENTS[self.component]
    }
}

/// Every (place, political view, address component) the catalog's own data
/// reattributes.
fn reattributed() -> Vec<Reattributed> {
    let mut rows = Vec::new();
    for attribution in attributions() {
        for (component, spec) in COMPONENTS.iter().enumerate() {
            let default_text = (spec.text)(&attribution.default_address);
            let view_text = (spec.text)(&attribution.view_address);
            if view_text.is_empty() || view_text == default_text {
                continue;
            }
            rows.push(Reattributed {
                attribution: attribution.clone(),
                component,
                default_text,
                view_text,
            });
        }
    }
    let changed: BTreeSet<&str> = rows.iter().map(|row| row.component().member).collect();
    assert!(
        changed.len() >= 3,
        "case fixture: the catalog must hold a place whose political view changes \
         several address components, or this rule is barely tested, got {changed:?}"
    );
    rows
}

/// One place the catalog reattributes under NO view, per `PlaceType`, with the
/// alpha-3 code of the one country it is in: the contrast rows, where a view changes
/// nothing about the text a component holds.
fn undisputed() -> Vec<(String, String, String)> {
    let catalog = Catalog::default();
    let mut by_type: std::collections::BTreeMap<String, (String, String, String)> =
        std::collections::BTreeMap::new();
    for place in &catalog.places {
        if !place.political_attributions.is_empty() {
            continue;
        }
        by_type.entry(place.place_type.clone()).or_insert((
            place.title.clone(),
            place.place_id.clone(),
            place.address.country_code3.clone(),
        ));
    }
    by_type.into_values().collect()
}

/// A Geocode request naming a place by text and ONE structured component, under the
/// political view it asks for, if any.
///
/// The free-form text names the place, so the query is not restricted to the
/// granularity its finest component names; the component is the member under test.
fn structured(title: &str, member: &str, value: &str, view: Option<&str>) -> Value {
    let mut body = json!({
        "QueryText": title,
        "MaxResults": MAX_RESULTS,
        "QueryComponents": { member: value },
    });
    if let Some(view) = view {
        body["PoliticalView"] = json!(view);
    }
    body
}

/// The result item reporting one handle, or `None` when the page does not hold it.
fn item_with(body: &Value, place_id: &str) -> Option<Value> {
    items(body)
        .into_iter()
        .find(|item| text(item, "PlaceId") == place_id)
}

/// The text a result reports at one `Address` member path.
fn reported_text(item: &Value, path: &[&str]) -> String {
    let mut value = item.get("Address");
    for member in path {
        value = value.and_then(|value| value.get(*member));
    }
    value
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// `MatchScores.Components.Address.<member>`, which carries a modeled `@default` of
/// 0, so an absent member reads as "no tokens were matched".
fn component_score(item: &Value, member: &str) -> f64 {
    item.get("MatchScores")
        .and_then(|scores| scores.get("Components"))
        .and_then(|components| components.get("Address"))
        .and_then(|address| address.get(member))
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
}

/// The `ParsedQuery.Address.<member>` span values a result reports.
fn parsed_values(item: &Value, member: &str) -> Vec<String> {
    item.get("ParsedQuery")
        .and_then(|parsed| parsed.get("Address"))
        .and_then(|address| address.get(member))
        .and_then(Value::as_array)
        .map(|spans| spans.iter().map(|span| text(span, "Value")).collect())
        .unwrap_or_default()
}

/// The words of a piece of text, lowercased.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// Is every word of `span` a word one of `texts` is written with, in full or from a
/// leading part — the way a query word answers a piece of a place's text?
fn named_by(span: &str, texts: &[String]) -> bool {
    let spelled: Vec<String> = texts.iter().flat_map(|text| words(text)).collect();
    let span_words = words(span);
    !span_words.is_empty()
        && span_words
            .iter()
            .all(|word| spelled.iter().any(|term| term.starts_with(word)))
}

/// Does a result report a country the supplied code NAMES — one its code or name is
/// written with, in full or from a leading part, which is how a component value
/// answers an address's own text?
fn names_country(item: &Value, code: &str) -> bool {
    let wanted = code.to_lowercase();
    ["Code2", "Code3", "Name"]
        .into_iter()
        .map(|member| reported_text(item, &["Country", member]).to_lowercase())
        .any(|reported| !reported.is_empty() && reported.starts_with(&wanted))
}

/// A structured component matches the text the request's political view attributes
/// to the place, and the result reports that same text: the component is matched
/// against the address the result is served under.
///
/// The rows are every address component every attribution the catalog holds
/// changes, crossed with both code forms the view may be asked for.
#[tokio::test]
async fn a_structured_component_matches_the_attribution_the_political_view_selects() {
    let emulator = Emulator::new();
    for row in reattributed() {
        let spec = row.component();
        let place = &row.attribution;
        // Every code form this view may be asked for by ([`Attribution::view_forms`]).
        for form in place.view_forms() {
            let case = format!(
                "{}-{}-view-{form}-{}-{}",
                place.title, place.view, spec.member, row.view_text
            );
            let body = emulator
                .post_ok(
                    &case,
                    GEOCODE,
                    &structured(&place.title, spec.member, &row.view_text, Some(&form)),
                )
                .await;
            let Some(item) = item_with(&body, &place.view_place_id) else {
                panic!(
                    "case {case}: expected the place as this view attributes it \
                     ({:?}) among the results of a structured query naming that \
                     attribution's {} ({:?}), got {:?}",
                    place.view_place_id,
                    spec.member,
                    row.view_text,
                    place_ids(&body)
                );
            };
            assert_eq!(
                reported_text(&item, spec.reported),
                row.view_text,
                "case {case}: the component the query matched on must be the one the \
                 result reports, got {:?}",
                reported_text(&item, spec.reported)
            );
            if spec.scored {
                assert_eq!(
                    component_score(&item, spec.member),
                    1.0,
                    "case {case}: a component supplied in full scores 1, got {}",
                    component_score(&item, spec.member)
                );
            }
            assert!(
                parsed_values(&item, spec.member).contains(&row.view_text),
                "case {case}: expected the supplied component among the parsed spans, \
                 got {:?}",
                parsed_values(&item, spec.member)
            );
        }
    }
}

/// With no political view asked for, a structured component matches the DEFAULT
/// attribution's text, and the result reports that text.
///
/// The rows are every address component every attribution the catalog holds changes
/// and whose default attribution holds a text of its own.
#[tokio::test]
async fn with_no_political_view_a_structured_component_matches_the_default_attribution() {
    let emulator = Emulator::new();
    for row in reattributed() {
        if row.default_text.is_empty() {
            continue;
        }
        let spec = row.component();
        let place = &row.attribution;
        let case = format!(
            "{}-{}-no-view-{}-{}",
            place.title, place.view, spec.member, row.default_text
        );
        let body = emulator
            .post_ok(
                &case,
                GEOCODE,
                &structured(&place.title, spec.member, &row.default_text, None),
            )
            .await;
        let Some(item) = item_with(&body, &place.default_place_id) else {
            panic!(
                "case {case}: with no view asked for, a structured query naming the \
                 default attribution's {} ({:?}) must report the place ({:?}), got \
                 {:?}",
                spec.member,
                row.default_text,
                place.default_place_id,
                place_ids(&body)
            );
        };
        assert_eq!(
            reported_text(&item, spec.reported),
            row.default_text,
            "case {case}: the component the query matched on must be the one the \
             result reports, got {:?}",
            reported_text(&item, spec.reported)
        );
    }
}

/// A structured `Country` component is read against the country the request's view
/// attributes the place to, in BOTH directions: under that view the place no longer
/// answers the country its default attribution names, and with no view it does not
/// answer the country the view would have given it.
///
/// The rows are every attribution the catalog holds crossed with both accepted
/// country code forms.
#[tokio::test]
async fn a_structured_country_component_is_read_against_the_country_a_view_reports() {
    let emulator = Emulator::new();
    for place in attributions() {
        let (default_alpha2, default_alpha3) = place.default_codes();
        let (view_alpha2, view_alpha3) = place.view_codes();
        let asked: [(&str, Option<&str>, &str); 4] = [
            (&default_alpha2, Some(&place.view), "default-alpha2-under-view"),
            (&default_alpha3, Some(&place.view), "default-alpha3-under-view"),
            (&view_alpha2, None, "view-alpha2-no-view"),
            (&view_alpha3, None, "view-alpha3-no-view"),
        ];
        for (code, view, label) in asked {
            let case = format!("{}-{}-{label}-{code}", place.title, place.view);
            let body = emulator
                .post_ok(
                    &case,
                    GEOCODE,
                    &structured(&place.title, "Country", code, view),
                )
                .await;
            let reported = place_ids(&body);
            for handle in place.handles() {
                assert!(
                    !reported.iter().any(|found| found == handle),
                    "case {case}: this request reports the place in {:?}, so a \
                     structured query naming {code:?} must not report it, got \
                     {reported:?}",
                    if view.is_some() {
                        place.view_codes()
                    } else {
                        place.default_codes()
                    }
                );
            }
            for item in items(&body) {
                assert!(
                    names_country(&item, code),
                    "case {case}: every result must report a country the supplied \
                     {code:?} names, got {:?}",
                    item.get("Address").and_then(|address| address.get("Country"))
                );
            }
        }
    }
}

/// Every span a result's `ParsedQuery` reports is text of the attribution that
/// result is SERVED under: the parse explains the match against the address the
/// response carries, never against text only the other attribution holds.
///
/// The rows are every attribution the catalog holds, queried by the place's own
/// name under its view and under none, so the same query is explained against each
/// of the two attributions in turn.
#[tokio::test]
async fn a_parsed_span_is_text_of_the_attribution_the_result_is_served_under() {
    let emulator = Emulator::new();
    for place in attributions() {
        let (_, view_alpha3) = place.view_codes();
        let (_, default_alpha3) = place.default_codes();
        let served: [(Option<&str>, &str, &str, &AddressRecord); 2] = [
            (
                Some(&place.view),
                &view_alpha3,
                &place.view_place_id,
                &place.view_address,
            ),
            (
                None,
                &default_alpha3,
                &place.default_place_id,
                &place.default_address,
            ),
        ];
        for (view, country, place_id, address) in served {
            let case = format!(
                "{}-{}-served-{}",
                place.title,
                place.view,
                view.unwrap_or("no-view")
            );
            let body = emulator
                .post_ok(
                    &case,
                    GEOCODE,
                    &structured(&place.title, "Country", country, view),
                )
                .await;
            let Some(item) = item_with(&body, place_id) else {
                panic!(
                    "case {case}: expected the place ({place_id:?}) among the results, \
                     got {:?}",
                    place_ids(&body)
                );
            };
            for member in members() {
                let texts = attributed_texts(address, member);
                for span in parsed_values(&item, member) {
                    assert!(
                        named_by(&span, &texts),
                        "case {case}: the parsed {member} span {span:?} must be text \
                         this result's own attribution holds, which is {texts:?}"
                    );
                }
            }
        }
    }
}

/// A view that reattributes NOTHING changes nothing about which places a structured
/// component matches: an undisputed place answers the same structured query under
/// every view and under none, reported with the same page.
///
/// The rows are a place of every `PlaceType` the catalog holds undisputed records
/// at, crossed with views of a country that claims territory in this catalog and
/// countries that claim none.
#[tokio::test]
async fn an_undisputed_place_answers_a_structured_component_alike_under_every_view() {
    let rows = undisputed();
    assert!(
        rows.len() >= 5,
        "case granularities: expected undisputed places at several granularities, got {}",
        rows.len()
    );
    let emulator = Emulator::new();
    for (title, place_id, country) in rows {
        let case = format!("{title}-no-view");
        let plain = emulator
            .post_ok(
                &case,
                GEOCODE,
                &structured(&title, "Country", &country, None),
            )
            .await;
        let plain_ids = place_ids(&plain);
        assert!(
            plain_ids.contains(&place_id),
            "case {case}: expected the place ({place_id:?}) among the results of a \
             structured query naming its own country ({country:?}), got {plain_ids:?}"
        );
        for view in VIEWS {
            let case = format!("{title}-{view}");
            let under_view = emulator
                .post_ok(
                    &case,
                    GEOCODE,
                    &structured(&title, "Country", &country, Some(view)),
                )
                .await;
            assert_eq!(
                place_ids(&under_view),
                plain_ids,
                "case {case}: no view reattributes this place, so the structured \
                 query answers alike, got {:?} against {plain_ids:?}",
                place_ids(&under_view)
            );
        }
    }
}

/// A Geocode request naming a place by STRUCTURED COMPONENTS ALONE — no free-form
/// text at all — under the political view it asks for, if any.
///
/// It names the country ONE attribution files the place under and the component
/// under test, which is the finest component the query carries and so the
/// granularity the query resolves at ([`component_for_place_type`]).
fn components_only(member: &str, value: &str, country: &str, view: Option<&str>) -> Value {
    let mut components = serde_json::Map::new();
    components.insert("Country".to_string(), json!(country));
    components.insert(member.to_string(), json!(value));
    let mut body = json!({
        "MaxResults": MAX_RESULTS,
        "QueryComponents": Value::Object(components),
    });
    if let Some(view) = view {
        body["PoliticalView"] = json!(view);
    }
    body
}

/// A query made of STRUCTURED COMPONENTS ALONE is selected on the attribution the
/// request's political view gives a place, exactly as one carrying free-form text
/// is: the place answers the components of the attribution it is SERVED under —
/// reported with that attribution's handle, country and component text — and
/// answers neither the components of the attribution the request's view does not
/// select.
///
/// The rows are every (place, political view, address component) the catalog's own
/// data reattributes AT the granularity the place itself is held at, crossed with
/// each of the two attributions and both code forms of that attribution's country.
#[tokio::test]
async fn a_structured_query_without_text_selects_on_the_attribution_the_view_gives() {
    let rows: Vec<Reattributed> = reattributed()
        .into_iter()
        .filter(|row| {
            component_for_place_type(&row.attribution.place_type) == Some(row.component().member)
        })
        .collect();
    assert!(
        !rows.is_empty(),
        "case fixture: the catalog must reattribute a component at the granularity \
         the place is held at, or this rule is never tested"
    );
    let emulator = Emulator::new();
    for row in rows {
        let spec = row.component();
        let place = &row.attribution;
        // Each of the place's two attributions as a request names it: the country
        // it files the place under (in both code forms), the text it holds for the
        // component, the view that serves it, and the handle it is served under.
        let attributions: [(Vec<String>, &str, Option<&str>, &str); 2] = [
            (
                vec![place.view_codes().0, place.view_codes().1],
                row.view_text.as_str(),
                Some(place.view.as_str()),
                place.view_place_id.as_str(),
            ),
            (
                vec![place.default_codes().0, place.default_codes().1],
                row.default_text.as_str(),
                None,
                place.default_place_id.as_str(),
            ),
        ];
        for (codes, value, serving, place_id) in attributions {
            if value.is_empty() {
                continue;
            }
            let label = serving.unwrap_or("no-view");
            for code in codes.iter().filter(|code| !code.is_empty()) {
                let case = format!(
                    "{}-{}-{}-{value}-{code}-under-{label}",
                    place.title,
                    place.view,
                    spec.member
                );
                let body = emulator
                    .post_ok(
                        &case,
                        GEOCODE,
                        &components_only(spec.member, value, code, serving),
                    )
                    .await;
                let Some(item) = item_with(&body, place_id) else {
                    panic!(
                        "case {case}: expected the place as this request attributes it \
                         ({place_id:?}) among the results of a component-only query \
                         naming that attribution's {} ({value:?}), got {:?}",
                        spec.member,
                        place_ids(&body)
                    );
                };
                assert_eq!(
                    reported_text(&item, spec.reported),
                    value,
                    "case {case}: the component the query matched on must be the one \
                     the result reports, got {:?}",
                    reported_text(&item, spec.reported)
                );
                assert!(
                    names_country(&item, code),
                    "case {case}: the result must report the country the query named, \
                     got {:?}",
                    item.get("Address").and_then(|address| address.get("Country"))
                );
                // The SAME components under the view that attributes the place the
                // OTHER way name an attribution this request does not serve it
                // under, so they select it no longer.
                let other = match serving {
                    Some(_) => None,
                    None => Some(place.view.as_str()),
                };
                let case = format!(
                    "{}-{}-{}-{value}-{code}-under-{}",
                    place.title,
                    place.view,
                    spec.member,
                    other.unwrap_or("no-view")
                );
                let body = emulator
                    .post_ok(
                        &case,
                        GEOCODE,
                        &components_only(spec.member, value, code, other),
                    )
                    .await;
                let reported = place_ids(&body);
                for handle in place.handles() {
                    assert!(
                        !reported.iter().any(|found| found == handle),
                        "case {case}: this request attributes the place elsewhere, so \
                         a component-only query naming {value:?} in {code:?} must not \
                         report it, got {reported:?}"
                    );
                }
            }
        }
    }
}
