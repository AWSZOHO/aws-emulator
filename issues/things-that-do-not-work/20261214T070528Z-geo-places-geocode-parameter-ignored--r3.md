Issue-Severity: LOW
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: fe9960d11508aa7ca9c77b8054f8f12941dcbe42

# Geocode silently drops PostalCodeMode, with no handler note saying why

_Filed: 2026-12-14T07:05:28Z_
_Operation: Geocode | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `fe9960d11508aa7ca9c77b8054f8f12941dcbe42`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GeocodeRequest$PostalCodeMode` is deserialized onto the input struct (`geocode_types.rs:27  pub postal_code_mode: Option<String>`) and then never read by the handler: the `handle` body (geocode.rs:207-449) touches `input.max_results`, `input.language`, `input.political_view`, `input.query_text`, `input.query_components`, `input.filter`, `input.bias_position`, `input.additional_features`, `input.intended_use`, `input.address_translations` and `input.address_names_mode`, but nothing in the file names `input.postal_code_mode`. The member is a no-op whose only trace is the generated contract doc.

This crate has a stated convention for exactly that situation: every request member a handler cannot act on is enumerated in its OWN module doc with the reason the seeded catalog cannot distinguish on it. Autocomplete, which declares the identical `PostalCodeMode` member against the identical catalog, does so (autocomplete.rs:9-14). Geocode's module doc (geocode.rs:3-21) accounts only for `AddressNamesMode` and `AddressTranslations`, so `PostalCodeMode` is dropped with neither an effect nor a stated reason and a reader cannot tell a deliberate no-op from an oversight. The output member that would carry the enumeration is left absent for the same unstated reason (`geocode_types.rs:67  pub postal_code_details: Option<Vec<PostalCodeDetails>>`, never assigned — the handler closes with `..GeocodeResultItem::default()` at geocode.rs:440).

This is the same gap, in the same crate, that was filed and accepted for `ReverseGeocodeRequest$Heading` (issue 20261213T220458Z-geo-places-reversegeocode-parameter-ignored--r2), which asserts "Every OTHER request member this crate cannot act on is accounted for in its handler's own module doc — Autocomplete enumerates `PostalCodeMode` ..."; Geocode's copy of that same member was overlooked.

## Evidence

The member is modelled with a documented, observable effect: smithy_query(query="shape",shape="GeocodeRequest") -> "PostalCodeMode": {"target": "PostalCodeMode", "type": "enum", "doc": "<p>The <code>PostalCodeMode</code> affects how postal code results are returned. If a postal code spans multiple localities and this value is empty, partial district or locality information may be returned under a single postal code result entry. If it's populated with the value <code>EnumerateSpannedLocalities</code>, all cities in that postal code are returned. If it's populated with the value <code>EnumerateSpannedDistricts</code>, all combinations of the postal code with the corresponding district and city names are returned.</p>"}, and the handler file reproduces that sentence at services/service-com-amazonaws-geoplaces-placesservice/src/ops/geocode.rs:106-107: "//! * `PostalCodeMode` (PostalCodeMode, one of: EnumerateSpannedDistricts | //!   EnumerateSpannedLocalities | MergeAllSpannedLocalities) — The PostalCodeMode affects how".

It is stored and read nowhere: grep for `postal_code_mode|PostalCodeMode` over src/ returns only services/service-com-amazonaws-geoplaces-placesservice/src/ops/types/geocode_types.rs:27 ("pub postal_code_mode: Option<String>"), src/ops/types/autocomplete_types.rs:21, the enum-name table at src/service/validation.rs:59 ("(\"PostalCodeMode\", \"PostalCodeMode\")"), the value list at src/ops/types/shared_types.rs:354, and the doc lines geocode.rs:106-107 / autocomplete.rs:11,95-96 — the whole `handle` body (geocode.rs:207-449) never names it.

The sibling convention it breaks, services/service-com-amazonaws-geoplaces-placesservice/src/ops/autocomplete.rs:9-14: "//! Two request members this catalog cannot distinguish on: //! //! * `PostalCodeMode` chooses how a postal code that SPANS several localities is //!   enumerated. Every postal code this catalog holds belongs to one locality, so //!   there is no spanned code to enumerate and all three modes report the same //!   single entry for it." — against services/service-com-amazonaws-geoplaces-placesservice/src/ops/geocode.rs:9-21, whose only such notes cover `AddressNamesMode` ("`AddressNamesMode` picks the names a result's `Address` carries ...") and `AddressTranslations` ("`AddressTranslations` names the address components a result reports the OTHER names of ...").

No test exercises the member on Geocode: grep for `PostalCodeMode` under tests/ returns no match.

## Steps to Reproduce

1. POST /v2/geocode with {"QueryComponents":{"PostalCode":"98109"},"PostalCodeMode":"MergeAllSpannedLocalities"} and keep the response.
2. POST /v2/geocode with the same body but "PostalCodeMode": "EnumerateSpannedDistricts".
3. Both responses are byte-identical: the handler never reads `input.postal_code_mode` (geocode.rs:207-449), and `PostalCodeDetails` is left absent by `..GeocodeResultItem::default()` (geocode.rs:440).
4. Compare with autocomplete.rs:9-14, where the identical member on the identical catalog is named and justified in the handler's module doc; geocode.rs:9-21 names only `AddressNamesMode` and `AddressTranslations`.
