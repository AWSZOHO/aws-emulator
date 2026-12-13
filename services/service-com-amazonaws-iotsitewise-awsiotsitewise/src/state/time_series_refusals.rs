// SPDX-License-Identifier: CC0-1.0

//! Which identifiers name ONE time series, and what the operations that address
//! one refuse a request that breaks that rule with.
//!
//! A time series is addressed either by its `alias` or by the
//! `(assetId, propertyId)` pair of the asset property it is attached to, and the
//! read and the delete take all three as optional members, so the rule — exactly
//! one of the two forms — is the handler's to enforce and its two sentences
//! belong to the family rather than to one operation. The conflict an alias
//! already attached to an asset property is refused with is the same rule seen
//! from the attaching side, so it is stated here too.
//!
//! What an identifier RESOLVED to, and the absence it reports when a property
//! owns no stream, live in `time_series_identity` beside it.

/// The message a request that identifies NO time series is refused with.
///
/// A time series is addressed either by its `alias` or by the
/// `(assetId, propertyId)` pair, so a call carrying neither form — or only half of
/// the pair — names no one series. The sentence is entirely
/// fixed: it names the three members the model declares for the two forms and
/// nothing of the request.
///
/// One place, so every operation that addresses a time series by that trio — the
/// read and the delete — words the rule identically.
pub const IDENTIFY_TIME_SERIES_MESSAGE: &str =
    "Please provide either alias or assetId and propertyId";

/// The message a request that identifies a time series TWICE is refused with:
/// it carries the alias AND the asset-property pair, which are the two
/// identifying forms, and a request may take exactly one of them.
///
/// A distinct sentence from [`IDENTIFY_TIME_SERIES_MESSAGE`], because the two
/// state opposite faults — too many identifiers against none — and the text is
/// the only thing a client has to tell them apart by. Entirely fixed: it names
/// the members of the two forms and nothing of the request.
pub const ONE_TIME_SERIES_IDENTIFIER_MESSAGE: &str =
    "Only one of alias or assetId and propertyId is allowed";

/// The message the conflict an alias ALREADY attached to an asset property is
/// refused with: the alias the request named, and the asset property it is
/// attached to as the store holds it.
///
/// An alias names one data stream and a stream is attached to at most one asset
/// property, so attaching one that is already attached conflicts with the
/// attachment that exists; the ids are the EXISTING attachment's, read from the
/// store, not the ones the refused request asked for.
#[must_use]
pub fn alias_already_attached_message(alias: &str, asset_id: &str, property_id: &str) -> String {
    format!("Alias {alias} has already attached to assetId {asset_id} propertyId {property_id}")
}
