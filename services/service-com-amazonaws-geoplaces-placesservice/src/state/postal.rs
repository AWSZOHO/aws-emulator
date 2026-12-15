// SPDX-License-Identifier: CC0-1.0

//! What a result reports about ITS OWN postal code: `PostalCodeDetails`, "contains
//! details about the postal code of the place/result"
//! (`GeocodeResultItem$PostalCodeDetails`,
//! `ReverseGeocodeResultItem$PostalCodeDetails`,
//! `GetPlaceResponse$PostalCodeDetails`).
//!
//! Every value the structure's enums admit names a United States Postal Service
//! classification — `PostalAuthority` admits `Usps` alone, and both `PostalCodeType`
//! values are USPS forms of a ZIP code — so the details are reported for an address
//! whose country is the United States, and a code under another country's postal
//! authority reports none.
//!
//! What each member is read off, for an address the catalog holds a code for:
//!
//! * `PostalCode` — that code. It is a code the place HAS, so neither the language
//!   the result is rendered in nor the naming `AddressNamesMode` chose for the
//!   address components changes it; a political view that reattributes the place
//!   reports the code of the address THAT view gives it
//!   ([`PlaceRecord::address_in`]).
//! * `PostalCodeType` — the FORM the code is written in: five digits is a ZIP,
//!   five digits and a four-digit delivery segment is a ZIP+4.
//! * `UspsZipPlus4$RecordTypeCode` — what the four-digit segment identifies, which
//!   for the segment of a street address is the street.
//! * `UspsZip$ZipClassificationCode` — the classification USPS gives the five-digit
//!   code, for the codes this catalog holds one for ([`ZIP_CLASSIFICATIONS`]).
//!
//! A member the catalog records nothing for is ABSENT rather than guessed, and so
//! is the whole list for a place whose address names no postal code.

use super::*;
use crate::ops::types::{PostalCodeDetails, UspsZip, UspsZipPlus4};

/// The alpha-2 code of the country whose postal operator the modeled
/// `PostalAuthority` names.
pub const COUNTRY_CODE_US: &str = "US";

/// `PostalCodeDetails$PostalAuthority`: "the postal authority or entity".
///
/// SOURCE: `com.amazonaws.geoplaces#PostalAuthority` (`POSTAL_AUTHORITY_VALUES` in
/// `ops::types::shared_types`), whose single value is the US Postal Service.
pub const POSTAL_AUTHORITY_USPS: &str = "Usps";

/// `PostalCodeDetails$PostalCodeType` for a five-digit ZIP code.
///
/// SOURCE: `com.amazonaws.geoplaces#PostalCodeType` (`POSTAL_CODE_TYPE_VALUES` in
/// `ops::types::shared_types`): UspsZip, UspsZipPlus4.
pub const POSTAL_CODE_TYPE_USPS_ZIP: &str = "UspsZip";

/// See [`POSTAL_CODE_TYPE_USPS_ZIP`]: a ZIP code written with its four-digit
/// delivery segment.
pub const POSTAL_CODE_TYPE_USPS_ZIP_PLUS4: &str = "UspsZipPlus4";

/// `UspsZipPlus4$RecordTypeCode` for a delivery segment that identifies a stretch
/// of a street.
///
/// SOURCE: `com.amazonaws.geoplaces#RecordTypeCode` (`RECORD_TYPE_CODE_VALUES` in
/// `ops::types::shared_types`): Firm, General, HighRise, PostOfficeBox, Rural,
/// Street.
pub const RECORD_TYPE_CODE_STREET: &str = "Street";

/// `UspsZip$ZipClassificationCode` for a code assigned to one recipient rather than
/// to an area of delivery addresses.
///
/// SOURCE: `com.amazonaws.geoplaces#ZipClassificationCode`
/// (`ZIP_CLASSIFICATION_CODE_VALUES` in `ops::types::shared_types`): Military,
/// PostOfficeBoxes, Unique.
pub const ZIP_CLASSIFICATION_UNIQUE: &str = "Unique";

/// The classification the catalog holds for a five-digit code, `(code,
/// ZipClassificationCode)`: a code that serves a single high-volume recipient
/// instead of an area is a unique code, which is what `20500` (the White House's
/// own code) and `20560` (the Smithsonian Institution's) are.
///
/// A code this table does not name carries no classification of its own, so the
/// `UspsZip` detail of a result in it is absent rather than guessed.
pub const ZIP_CLASSIFICATIONS: [(&str, &str); 2] = [
    ("20500", ZIP_CLASSIFICATION_UNIQUE),
    ("20560", ZIP_CLASSIFICATION_UNIQUE),
];

/// The classification [`ZIP_CLASSIFICATIONS`] holds for a five-digit code.
fn zip_classification(zip: &str) -> Option<&'static str> {
    ZIP_CLASSIFICATIONS
        .iter()
        .find(|(code, _)| *code == zip)
        .map(|(_, classification)| *classification)
}

/// The five-digit ZIP and the four-digit delivery segment a code is written as, or
/// `None` where it is written as neither USPS form.
fn usps_zip_form(code: &str) -> Option<(&str, Option<&str>)> {
    let digits = |text: &str, count: usize| {
        text.len() == count && text.bytes().all(|byte| byte.is_ascii_digit())
    };
    match code.split_once('-') {
        Some((zip, segment)) if digits(zip, 5) && digits(segment, 4) => Some((zip, Some(segment))),
        None if digits(code, 5) => Some((code, None)),
        _ => None,
    }
}

/// What the four-digit delivery segment of this address's code identifies: the
/// street, for an address that names one. The catalog records no other kind of
/// segment, so a code on an address without a street reports no record type.
fn record_type_code(address: &AddressRecord) -> Option<&'static str> {
    address
        .street
        .as_deref()
        .filter(|street| !street.is_empty())
        .map(|_| RECORD_TYPE_CODE_STREET)
}

/// `PostalCodeDetails` for an address: one entry for the postal code it holds, or
/// `None` where it holds none the modeled postal authority covers.
///
/// The list holds ONE entry per postal code a result spans, and a code this catalog
/// holds belongs to a single locality — see the `PostalCodeMode` note on
/// [`crate::ops::geocode`] — so a result reports the one entry of its own code.
pub fn postal_code_details(address: &AddressRecord) -> Option<Vec<PostalCodeDetails>> {
    let code = address.postal_code.trim();
    if code.is_empty() || address.country_code2 != COUNTRY_CODE_US {
        return None;
    }
    let authority = Some(POSTAL_AUTHORITY_USPS.to_string());
    // A code written in neither USPS form names its authority and nothing more:
    // the two `PostalCodeType` values ARE the two forms.
    let Some((zip, segment)) = usps_zip_form(code) else {
        return Some(vec![PostalCodeDetails {
            postal_code: Some(code.to_string()),
            postal_authority: authority,
            ..PostalCodeDetails::default()
        }]);
    };
    let postal_code_type = if segment.is_some() {
        POSTAL_CODE_TYPE_USPS_ZIP_PLUS4
    } else {
        POSTAL_CODE_TYPE_USPS_ZIP
    };
    Some(vec![PostalCodeDetails {
        postal_code: Some(code.to_string()),
        postal_authority: authority,
        postal_code_type: Some(postal_code_type.to_string()),
        // The classification belongs to the five-digit code, so a ZIP+4 in a
        // classified code reports it too.
        usps_zip: zip_classification(zip).map(|classification| UspsZip {
            zip_classification_code: Some(classification.to_string()),
        }),
        usps_zip_plus4: segment
            .and_then(|_| record_type_code(address))
            .map(|record_type_code| UspsZipPlus4 {
                record_type_code: Some(record_type_code.to_string()),
            }),
    }])
}

impl PlaceRecord {
    /// `PostalCodeDetails` for this place under a political view: the details of
    /// the code the address THAT view gives it holds ([`postal_code_details`]).
    pub fn postal_code_details_in(
        &self,
        political_view: Option<&str>,
    ) -> Option<Vec<PostalCodeDetails>> {
        postal_code_details(self.address_in(political_view))
    }
}
