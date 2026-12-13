// SPDX-License-Identifier: CC0-1.0

//! How the TIME-SERIES resource operations resolve what a request identified, and
//! what they refuse it with when the identifier resolves to no data stream.
//!
//! A data stream and the alias binding that addresses it are two different things:
//! the binding belongs to the asset property (`UpdateAssetProperty` sets it,
//! `DescribeAsset` reports it), while the stream is a resource of its own that
//! `DeleteTimeSeries` removes and ingestion creates. So an identifier can resolve
//! to a property and still name no stream, which is a DIFFERENT absence from an
//! identifier nothing at all answers to — and the two are refused in two different
//! sentences.
//!
//! Stated once here and called from every operation that addresses a time series
//! as a resource (`DescribeTimeSeries`, `DeleteTimeSeries`), so the read and the
//! delete cannot word one absence two ways.

use super::*;

/// What the `alias` form of a time-series lookup resolved to.
///
/// An alias is resolved in TWO steps — the asset property that carries it, then
/// the stream standing behind that property — and either step can come up empty,
/// which is why this is three answers and not an `Option`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AliasedTimeSeries {
    /// The data stream the alias names: the one an asset property owns, or the
    /// one no property owns.
    Stream(SeriesKey),
    /// An asset property carries the alias, but no data stream stands behind it:
    /// the stream was deleted and the property kept the binding.
    WithoutStream,
    /// No asset property carries the alias and no stream answers to it.
    Unbound,
}

impl ComAmazonawsIotsitewiseAwsiotsitewiseState {
    /// The data stream `alias` names, or which of the two absences stopped the
    /// lookup ([`AliasedTimeSeries`]).
    ///
    /// The counterpart of [`Self::resolve_alias_series`] for an operation that
    /// addresses the time series as a RESOURCE: the binding resolves through the
    /// same index every alias-addressed call uses, and the stream behind it
    /// through the one `TimeSeriesId` derivation
    /// ([`Self::series_time_series_id`]), so a property whose stream was deleted
    /// is reported as the alias it still carries rather than as an alias nothing
    /// answers to.
    pub fn aliased_time_series(&self, alias: &str) -> AliasedTimeSeries {
        if let Some((asset_id, property_id)) = self.property_alias_index.get(alias) {
            let key = SeriesKey::Property(asset_id.clone(), property_id.clone());
            return match self.series_time_series_id(&key) {
                Some(_) => AliasedTimeSeries::Stream(key),
                None => AliasedTimeSeries::WithoutStream,
            };
        }
        match self.disassociated_time_series.contains_key(alias) {
            true => AliasedTimeSeries::Stream(SeriesKey::Disassociated(alias.to_string())),
            false => AliasedTimeSeries::Unbound,
        }
    }

    /// The data stream the asset property `(asset_id, property_id)` owns, or
    /// `None` when it owns none — because its stream was deleted, or because the
    /// store holds no such property.
    ///
    /// `asset_id` is a stored id and `property_id` takes either `CustomID` form,
    /// exactly as [`Self::series_time_series_id`] takes them.
    pub fn property_time_series(&self, asset_id: &str, property_id: &str) -> Option<SeriesKey> {
        let key = SeriesKey::Property(asset_id.to_string(), property_id.to_string());
        self.series_time_series_id(&key).map(|_| key)
    }
}

/// The message a lookup is refused with when the `alias` it supplied is carried
/// by an asset property but no data stream stands behind it.
///
/// A DIFFERENT sentence from [`alias_not_found_message`], which states the
/// absence of the alias itself: this one reports the alias as provided and the
/// time series as the thing it does not contain, so a client can tell "no
/// property carries this alias" from "the property carries it and its stream is
/// gone". The only variable part is the alias, echoed exactly as the request sent
/// it.
pub fn alias_without_time_series_message(alias: &str) -> String {
    format!("Provided Alias {alias} didn't contain timeSeries")
}

/// The same absence for the `(assetId, propertyId)` form: the property is there
/// and owns no data stream. Both ids are echoed exactly as the request supplied
/// them, in the order the member list declares them.
///
/// The same sentence family as [`alias_without_time_series_message`], so the two
/// identifying forms of one operation report one absence one way.
pub fn pair_without_time_series_message(asset_id: &str, property_id: &str) -> String {
    format!("Provided assetId {asset_id} propertyId {property_id} didn't contain timeSeries")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the two sentences state two different absences — an identifier no
    /// property carries, and an identifier a property carries with no stream
    /// behind it — so neither may be a rewording of the other, and each echoes
    /// the identifiers the request supplied and nothing else.
    ///
    /// The rows span the identifier forms and the alias shapes `PropertyAlias`
    /// admits (a deep path, a dotted segment, a bare word — the shape only
    /// forbids control characters).
    #[test]
    fn an_identifier_without_a_stream_is_not_worded_as_an_absent_alias() {
        let asset = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";
        let property = "11111111-2222-4333-8444-555555555555";
        for alias in [
            "/company/windfarm/3/turbine/7/temperature",
            "/plant/1/boiler/status.v2",
            "flow",
        ] {
            let without = alias_without_time_series_message(alias);
            assert_eq!(
                without,
                format!("Provided Alias {alias} didn't contain timeSeries"),
                "case {alias:?}: expected the provided-alias sentence, got {without:?}"
            );
            let absent = alias_not_found_message(alias);
            assert_ne!(
                without, absent,
                "case {alias:?}: the two absences must not share one sentence, got {without:?}"
            );
        }
        let pair = pair_without_time_series_message(asset, property);
        assert_eq!(
            pair,
            format!("Provided assetId {asset} propertyId {property} didn't contain timeSeries"),
            "the pair form: expected the provided-pair sentence, got {pair:?}"
        );
    }
}
