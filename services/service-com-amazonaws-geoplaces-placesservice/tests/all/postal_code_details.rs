// SPDX-License-Identifier: CC0-1.0

//! `PostalCodeDetails`: what a result reports about its OWN postal code, and what
//! `PostalCodeMode` chooses among.
//!
//! The rule: a result reports the details of the postal code the catalog holds for
//! its own address — the code itself, the postal authority it belongs to, the form
//! it is written in, and the USPS classification or delivery-segment record type the
//! catalog holds for it — with one entry per code the result spans, and no details at
//! all where the address names no code the modeled authority covers. `PostalCodeMode`
//! chooses how a code SPANNING several localities is split into entries, so it
//! changes nothing for a code that belongs to one locality, which is every code this
//! catalog holds.
//!
//! The tables below span what that rule generalises over: the form of the code (a
//! five-digit ZIP, a ZIP+4), the classification the code carries (a code serving one
//! recipient against an ordinary area code), whether the address names a street for
//! the +4 segment to identify, the postal authority of the country (a code outside
//! the US), an address that names no code at all, the operation that reports the
//! details (GetPlace, Geocode, ReverseGeocode), and each `PostalCodeMode` value.

use serde_json::{json, Value};

use crate::places_catalog::{items, text, Emulator, Place};

const GEOCODE: &str = "/v2/geocode";
const REVERSE_GEOCODE: &str = "/v2/reverse-geocode";

/// `PlaceType`s the rows below name.
const POINT_OF_INTEREST: &str = "PointOfInterest";
/// See [`POINT_OF_INTEREST`].
const LOCALITY: &str = "Locality";
/// See [`POINT_OF_INTEREST`].
const SUB_REGION: &str = "SubRegion";
/// See [`POINT_OF_INTEREST`].
const COUNTRY: &str = "Country";

/// The postal authority every detail of a US code names
/// (`com.amazonaws.geoplaces#PostalAuthority`, whose single value it is).
const USPS: &str = "Usps";

/// One `PostalCodeDetails` entry as a response carries it, flattened: an absent
/// member reads as `None`, which is how "the catalog records none" is reported.
#[derive(Debug, PartialEq, Eq)]
struct Details {
    postal_code: Option<String>,
    postal_authority: Option<String>,
    postal_code_type: Option<String>,
    zip_classification_code: Option<String>,
    record_type_code: Option<String>,
}

/// One expected entry: `(PostalCode, PostalCodeType, ZipClassificationCode,
/// RecordTypeCode)`, with the authority implied for every US code.
type Expected = (
    &'static str,
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
);

impl Details {
    fn expected(entry: Expected) -> Self {
        let (postal_code, postal_code_type, zip_classification_code, record_type_code) = entry;
        Self {
            postal_code: Some(postal_code.to_string()),
            postal_authority: Some(USPS.to_string()),
            postal_code_type: Some(postal_code_type.to_string()),
            zip_classification_code: zip_classification_code.map(str::to_string),
            record_type_code: record_type_code.map(str::to_string),
        }
    }
}

/// A string member at a dotted path, or `None` where the path is absent.
fn member(value: &Value, path: &str) -> Option<String> {
    let mut current = value;
    for step in path.split('.') {
        current = current.get(step)?;
    }
    current.as_str().map(str::to_string)
}

/// The `PostalCodeDetails` a result item or a GetPlace response carries, in order.
fn details(value: &Value) -> Vec<Details> {
    value
        .get("PostalCodeDetails")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| Details {
                    postal_code: member(entry, "PostalCode"),
                    postal_authority: member(entry, "PostalAuthority"),
                    postal_code_type: member(entry, "PostalCodeType"),
                    zip_classification_code: member(entry, "UspsZip.ZipClassificationCode"),
                    record_type_code: member(entry, "UspsZipPlus4.RecordTypeCode"),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One place of the catalog, and the details its postal code must come back with.
struct Row {
    case: &'static str,
    /// The catalog record's own name.
    name: &'static str,
    place_type: &'static str,
    /// A fragment of the place's assembled label, for a name the catalog holds
    /// several places under (a chain's branches).
    label: &'static str,
    /// Empty where the address names no code the modeled authority covers.
    expected: &'static [Expected],
}

/// The rows: one per shape of postal code the catalog holds.
fn rows() -> Vec<Row> {
    vec![
        // A plain five-digit ZIP: the form `UspsZip` names.
        Row {
            case: "five-digit-zip",
            name: "Space Needle",
            place_type: POINT_OF_INTEREST,
            label: "",
            expected: &[("98109", "UspsZip", None, None)],
        },
        // A code assigned to a single recipient rather than to an area of
        // delivery addresses carries the classification the catalog holds for it.
        Row {
            case: "unique-zip",
            name: "White House",
            place_type: POINT_OF_INTEREST,
            label: "",
            expected: &[("20500", "UspsZip", Some("Unique"), None)],
        },
        Row {
            case: "unique-zip-of-another-recipient",
            name: "National Air and Space Museum",
            place_type: POINT_OF_INTEREST,
            label: "",
            expected: &[("20560", "UspsZip", Some("Unique"), None)],
        },
        // A ZIP+4: the four-digit segment identifies the street the address names.
        Row {
            case: "zip-plus-four",
            name: "STARBUCKS",
            place_type: POINT_OF_INTEREST,
            label: "500 Mercer St",
            expected: &[("98109-4654", "UspsZipPlus4", None, Some("Street"))],
        },
        Row {
            case: "zip-plus-four-of-another-segment",
            name: "STARBUCKS",
            place_type: POINT_OF_INTEREST,
            label: "442 Terry Ave N",
            expected: &[("98109-5210", "UspsZipPlus4", None, Some("Street"))],
        },
        // A place that is a whole settlement holds a code and no street, so there
        // is no delivery segment to report a record type for.
        Row {
            case: "zip-without-a-street",
            name: "Seattle",
            place_type: LOCALITY,
            label: "",
            expected: &[("98104", "UspsZip", None, None)],
        },
        // A code under another country's postal authority: every value the
        // structure's enums admit is a USPS one, so it reports no details.
        Row {
            case: "another-postal-authority",
            name: "Tour Eiffel",
            place_type: POINT_OF_INTEREST,
            label: "",
            expected: &[],
        },
        // An address that names no postal code at all has no details to report.
        Row {
            case: "no-postal-code",
            name: "King County",
            place_type: SUB_REGION,
            label: "",
            expected: &[],
        },
        Row {
            case: "country-names-no-postal-code",
            name: "United States",
            place_type: COUNTRY,
            label: "",
            expected: &[],
        },
    ]
}

/// The catalog record a row names.
fn seeded(emulator: &Emulator, row: &Row) -> Place {
    emulator
        .catalog()
        .into_iter()
        .find(|place| {
            place.name == row.name
                && place.place_type == row.place_type
                && place.label.contains(row.label)
        })
        .unwrap_or_else(|| {
            panic!(
                "case {}: the catalog seeds {:?} as a {} at {:?}",
                row.case, row.name, row.place_type, row.label
            )
        })
}

/// What a row expects, as entries.
fn expected(row: &Row) -> Vec<Details> {
    row.expected
        .iter()
        .map(|entry| Details::expected(*entry))
        .collect()
}

/// GetPlace reports the details of the code the catalog holds for the place.
#[tokio::test]
async fn get_place_reports_the_details_of_its_own_postal_code() {
    let emulator = Emulator::new();
    for row in rows() {
        let place = seeded(&emulator, &row);
        let body = emulator
            .get_ok(row.case, &format!("/v2/place/{}", place.place_id))
            .await;
        let reported = details(&body);
        assert_eq!(
            reported,
            expected(&row),
            "case {}: expected the details of the code {:?} holds, got {:?}",
            row.case,
            place.label,
            body.get("PostalCodeDetails")
        );
    }
}

/// Geocode and ReverseGeocode report, for the same place, exactly the details
/// GetPlace reports: the details belong to the place, not to the operation.
#[tokio::test]
async fn every_operation_reports_the_same_details_for_one_place() {
    let emulator = Emulator::new();
    for row in rows() {
        let place = seeded(&emulator, &row);
        let wanted = expected(&row);

        // Found by its own text: the assembled label is the record's own address.
        let geocoded = emulator
            .post_ok(
                row.case,
                GEOCODE,
                &json!({"QueryText": place.label, "MaxResults": 100}),
            )
            .await;
        let item = item_for(&geocoded, &place.place_id).unwrap_or_else(|| {
            panic!(
                "case {}: a geocode of {:?} must answer with that place",
                row.case, place.label
            )
        });
        assert_eq!(
            details(&item),
            wanted,
            "case {}: expected Geocode to report the details GetPlace reports, got {:?}",
            row.case,
            item.get("PostalCodeDetails")
        );

        // Found by its own position: the place covers the point it sits at.
        let reversed = emulator
            .post_ok(
                row.case,
                REVERSE_GEOCODE,
                &json!({
                    "QueryPosition": [place.position[0], place.position[1]],
                    "MaxResults": 100,
                }),
            )
            .await;
        let item = item_for(&reversed, &place.place_id).unwrap_or_else(|| {
            panic!(
                "case {}: a reverse geocode of {:?} must answer with that place",
                row.case, place.position
            )
        });
        assert_eq!(
            details(&item),
            wanted,
            "case {}: expected ReverseGeocode to report the details GetPlace reports, \
             got {:?}",
            row.case,
            item.get("PostalCodeDetails")
        );
    }
}

/// The result item a response carries for one `PlaceId`.
fn item_for(body: &Value, place_id: &str) -> Option<Value> {
    items(body)
        .into_iter()
        .find(|item| text(item, "PlaceId") == place_id)
}

/// `PostalCodeMode` chooses how a postal code that SPANS several localities is
/// enumerated, so a code that belongs to ONE locality — every code this catalog
/// holds — is answered with the same entries whichever mode the request names, and
/// each entry carries the details of its own code.
#[tokio::test]
async fn every_postal_code_mode_answers_an_unspanned_code_alike() {
    let emulator = Emulator::new();
    // SOURCE: `com.amazonaws.geoplaces#PostalCodeMode`
    // (`POSTAL_CODE_MODE_VALUES` in `ops::types::shared_types`), plus the request
    // that names no mode at all.
    let modes = [
        ("no-mode", None),
        ("merge-all-spanned-localities", Some("MergeAllSpannedLocalities")),
        ("enumerate-spanned-localities", Some("EnumerateSpannedLocalities")),
        ("enumerate-spanned-districts", Some("EnumerateSpannedDistricts")),
    ];

    for query in ["Space Needle", "Pike Place Market", "1600 Pennsylvania Ave NW"] {
        let mut baseline: Option<Value> = None;
        for (case, mode) in modes {
            let case = format!("{query}/{case}");
            let mut body = json!({"QueryText": query, "MaxResults": 100});
            if let Some(mode) = mode {
                body["PostalCodeMode"] = json!(mode);
            }
            let response = emulator.post_ok(&case, GEOCODE, &body).await;
            let reported = items(&response);
            assert!(
                !reported.is_empty(),
                "case {case}: the query must answer with at least one result"
            );
            let first = &reported[0];
            assert!(
                !details(first).is_empty(),
                "case {case}: expected the details of the result's own postal code, \
                 got {:?}",
                first.get("PostalCodeDetails")
            );
            match &baseline {
                None => baseline = Some(response),
                Some(baseline) => assert_eq!(
                    &response, baseline,
                    "case {case}: a code that belongs to one locality has nothing to \
                     enumerate, so this mode must answer as the others do"
                ),
            }
        }
    }
}
