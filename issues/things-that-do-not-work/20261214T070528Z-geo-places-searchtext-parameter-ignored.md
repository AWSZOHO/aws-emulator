Issue-Severity: LOW
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: fe9960d11508aa7ca9c77b8054f8f12941dcbe42

# SearchText silently drops TravelMode, with no handler note saying why

_Filed: 2026-12-14T07:05:28Z_
_Operation: SearchText | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `fe9960d11508aa7ca9c77b8054f8f12941dcbe42`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SearchTextRequest$TravelMode` is deserialized onto the input struct (`search_text_types.rs:27  pub travel_mode: Option<String>`) and then never read by the handler: the `handle` body (search_text.rs:256-576) touches `input.max_results`, `input.language`, `input.political_view`, `input.query_text`, `input.query_id`, `input.filter`, `input.bias_position`, `input.next_token`, `input.additional_features` and `input.intended_use`, but nothing in the file names `input.travel_mode`.

This crate has a stated convention for exactly that situation: every request member a handler cannot act on is enumerated in its OWN module doc with the reason the seeded catalog cannot distinguish on it. Suggest, which declares the identical `TravelMode` member against the identical catalog, does so (suggest.rs:22-25). SearchText's module doc (search_text.rs:3-12) describes only the catalog it searches and the `QueryId` resolution, and names no member it cannot act on at all, so `TravelMode` is dropped with neither an effect nor a stated reason and a reader cannot tell a deliberate no-op from an oversight. The same silence covers the `SearchTextAdditionalFeature` values the catalog records nothing for (`Phonemes`, `CrossReferences` — `RequestedFeatures` only projects `Contact`, `Access` and `TimeZone`, state.rs:263-279), which Suggest's module doc accounts for and SearchText's does not.

This is the same gap, in the same crate, that was filed and accepted for `ReverseGeocodeRequest$Heading` (issue 20261213T220458Z-geo-places-reversegeocode-parameter-ignored--r2), which asserts "Every OTHER request member this crate cannot act on is accounted for in its handler's own module doc — ... Suggest enumerates `TravelMode`, `AdditionalFeatures` and `IntendedUse`, each with the reason the catalog cannot distinguish on it"; SearchText's copy of that same member was overlooked.

## Evidence

The member is modelled and documented: smithy_query(query="operation",operation="SearchText") -> "TravelMode": {"target": "SearchTextTravelMode", "type": "enum"}, and the handler file reproduces its documentation at services/service-com-amazonaws-geoplaces-placesservice/src/ops/search_text.rs:99 ("//! * `TravelMode` (SearchTextTravelMode, one of: Car | Scooter | Truck) — Indicates the mode"); the sentence itself, from `SuggestRequest$TravelMode`, reads "Indicates the mode of mobility used by the end user. This is used to improve the relevance of search results. Valid values are Car, Scooter, and Truck."

It is stored and read nowhere: grep for `travel_mode|TravelMode` over src/ returns only services/service-com-amazonaws-geoplaces-placesservice/src/ops/types/search_text_types.rs:27 ("pub travel_mode: Option<String>"), src/ops/types/suggest_types.rs:26, the enum-name table at src/service/validation.rs:82 ("(\"TravelMode\", \"SearchTextTravelMode\")"), the value lists at src/ops/types/shared_types.rs:402,418 and the doc lines search_text.rs:99 / suggest.rs:23,117 — the whole `handle` body (search_text.rs:256-576) never names it.

The sibling convention it breaks, services/service-com-amazonaws-geoplaces-placesservice/src/ops/suggest.rs:21-29: "//! Three request members this catalog cannot distinguish on: //! //! * `TravelMode` \"is used to improve the relevance of search results\". The catalog //!   holds no road network, so no mode of mobility reaches a record the others do //!   not, and every mode reports the same suggestions. //! * `AdditionalFeatures` values `Phonemes` and `CrossReferences` ask for data no //!   record holds (no transcription, no other data source's id), so those members //!   stay absent whether or not they are asked for" — against services/service-com-amazonaws-geoplaces-placesservice/src/ops/search_text.rs:3-12, which contains no such note.

Existing coverage touches the member only to assert it is ACCEPTED beside a `QueryId`, never that it has an effect: services/service-com-amazonaws-geoplaces-placesservice/tests/all/search_text_query_id_other_members.rs:99 ("/// `IntendedUse`, `TravelMode` and `Key`.") and :139-141 ("// `SearchTextTravelMode` is `Car | Scooter | Truck`. ... member: json!({\"TravelMode\": \"Truck\"})"); the only other matches are enum-refusal rows (catalog_coverage_and_position_resolution.rs:1906-1908).

## Steps to Reproduce

1. POST /v2/search-text with {"QueryText":"coffee","BiasPosition":[-122.330062,47.603832],"TravelMode":"Car"} and keep the response.
2. POST /v2/search-text with the same body but "TravelMode": "Truck".
3. Both responses are byte-identical: the handler never reads `input.travel_mode` (search_text.rs:256-576).
4. Compare with suggest.rs:21-25, where the identical member on the identical catalog is named and justified in the handler's module doc; search_text.rs:3-12 names no such member.
