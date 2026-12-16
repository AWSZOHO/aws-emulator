Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: d4ffb5040bba8ed2531e315756c8299df05e1bdd

# Country filter and structured component matching read the default attribution, not the political view the result is served under

_Filed: 2026-12-13T14:21:57Z_
_Operation: Geocode | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d4ffb5040bba8ed2531e315756c8299df05e1bdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every projection in the Geocode handler resolves the result's address through the political view the request asked for (`PlaceRecord::address_in`), but the SELECTION side of the same request — `Filter.IncludeCountries` (`PlaceRecord::in_countries`) and the `QueryComponents` matching (`PlaceRecord::component_score` -> `AddressRecord::component_affinity`) — reads `self.address`, the record's DEFAULT attribution, and never the attribution the view selects. For the seeded disputed-territory records the two disagree, so one response both filters on one country and reports another:

* `{"QueryText":"Crimea","PoliticalView":"RUS","Filter":{"IncludeCountries":["UKR"]}}` keeps the record (its default attribution is UA/UKR) and then reports it with `Address.Country.Code3 = "RUS"` — an item the page's own filter says must be in Ukraine, reported as being in Russia.
* The mirror case, `IncludeCountries: ["RUS"]` with `PoliticalView: "RUS"`, answers with NO items, even though that is precisely the attribution the service reports those records under for that view.
* `{"QueryComponents":{"Country":"RU"},"PoliticalView":"RUS"}` matches nothing for the same reason, while the record's RUS attribution holds `country_code2 = "RU"`.

The same handler already threads the view into the per-result work that needs it — `state.translations_of(&place, political_view.as_deref(), …)` — for exactly this reason, so the selection path is the one place in the request that skips the helper the crate already has.

The filter/matching helpers are shared, so Autocomplete, Suggest, SearchText and SearchNearby inherit the same split; Geocode is named here because it is the operation that declares both the country filter and the structured components.

## Evidence

The selection reads the DEFAULT attribution — `services/.../src/state.rs:2504-2508`:
```rust
    pub fn in_countries(&self, codes: &[String]) -> bool {
        codes.iter().any(|code| {
            code.eq_ignore_ascii_case(&self.address.country_code2)
                || code.eq_ignore_ascii_case(&self.address.country_code3)
```
and `services/.../src/state.rs:2410-2418`:
```rust
    pub fn component_score(&self, components: &[(&str, String)]) -> Option<f64> {
        …
            matched += self.address.component_affinity(component, value)?;
```
while the response of the SAME request is projected through the view — `services/.../src/state.rs:2094-2100`:
```rust
    /// This place's address under a political view: the attribution that view
    /// gives it, or its default attribution when that view leaves it unchanged
    pub fn address_in(&self, political_view: Option<&str>) -> &AddressRecord {
```
called from `services/.../src/ops/geocode.rs:420-422`:
```rust
                    address: Some(
                        place.address_modeled_in(political_view.as_deref(), language, naming),
                    ),
```
and the same handler DOES pass the view where it threads it — `services/.../src/ops/geocode.rs:376-380`:
```rust
                let translations = state.translations_of(
                    &place,
                    political_view.as_deref(),
                    &requested_translations,
                );
```
with the reason spelled out in `services/.../src/state/translations.rs:255-257`: "under the same political view the result is served in, since a view that reattributes an area files it under its own divisions".

The filter itself: `services/.../src/ops/geocode.rs:287-291`:
```rust
        if let Some(filter) = input.filter.as_ref() {
            if let Some(countries) = crate::state::non_empty(filter.include_countries.as_deref()) {
                candidates
                    .retain(|candidate| state.places[candidate.index].in_countries(countries));
```

The two attributions differ in country — `services/.../src/state/seed.rs:96-99` and `:138-141`:
```rust
    let ukraine = AddressRecord {
        country_code2: "UA".to_string(),
        country_code3: "UKR".to_string(),
```
```rust
    let crimea_russia = AddressRecord {
        country_code2: "RU".to_string(),
        country_code3: "RUS".to_string(),
```
and the record is reachable by text: `services/.../src/state/seed.rs:903-904` `.with_alternate_names(&["Crimea", "Krym", "Крым"]) .with_political_attribution("RUS", crimea_russia)`.

Test coverage states the invariant that breaks — `services/.../tests/all/catalog_coverage_and_position_resolution.rs:215-221`:
```rust
    /// `Address.Country.Code3` every item must carry, or `None` when the filter
    /// leaves no match at all.
    expected: Option<&'static str>,
…
/// `Filter.IncludeCountries` DISAMBIGUATES a name several countries hold: the
/// filtered page holds that country's match, not an empty page.
```
Its rows (`geocode-paris-usa-alpha3` … `geocode-paris-jpn`) never combine the filter with `PoliticalView`, so no test pins the behaviour reported here.

## Steps to Reproduce

1. POST /v2/geocode with {"QueryText": "Crimea", "MaxResults": 100, "PoliticalView": "RUS", "Filter": {"IncludeCountries": ["UKR"]}} — the page is filtered to Ukraine yet the returned item carries Address.Country.Code3 = "RUS"/Code2 = "RU".
2. POST /v2/geocode with the same query and {"Filter": {"IncludeCountries": ["RUS"]}} plus "PoliticalView": "RUS" — ResultItems is empty, although the previous call proves the service reports that very place as being in RU under that view.
3. POST /v2/geocode with {"QueryComponents": {"Country": "RU"}, "PoliticalView": "RUS"} — no items, because component_affinity is evaluated against the default (UA) attribution.
