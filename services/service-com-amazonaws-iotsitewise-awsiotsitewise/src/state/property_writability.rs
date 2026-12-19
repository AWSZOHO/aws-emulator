// SPDX-License-Identifier: CC0-1.0

//! Which asset properties a client may WRITE data points into, and what an
//! ingestion naming one it may not is refused with.
//!
//! # The rule
//!
//! A property's series is either ingested or computed, and only an ingested one
//! can be written to: an `attribute` is "a value the asset carries" that "you can
//! update ... after you create an asset" and a `measurement` is "a device's raw
//! sensor data stream", while a `transform` is "a one-to-one mapping of a
//! property's data points" and a `metric` is an aggregation of its inputs — both
//! defined entirely by their expression over the properties their variables name
//! ([`super::computed_property_series`]). So a data point written into a
//! computed property is refused rather than stored, and the refusal names the
//! offending property's type beside the types that CAN be written, which is how a
//! client discovers where its data points belong.
//!
//! Stated once here because every ingestion path of this service is held to it —
//! the per-entry gate of `BatchPutAssetPropertyValue` and the row landing of an
//! accepted bulk import — so neither can admit what the other turns away.

use super::*;

/// The property types a client may write data points into, named as
/// `PropertyType`'s own members and in the order the refusal lists them.
pub const WRITABLE_PROPERTY_TYPES: [&str; 2] = ["attribute", "measurement"];

/// The message an ingestion into a property of type `property_type` is refused
/// with: the type it addressed, and the types that accept written data points.
pub fn property_type_not_writable_message(property_type: &str) -> String {
    format!(
        "Property type '{property_type}' cannot be updated. The following property types can be \
         updated: [{}]",
        WRITABLE_PROPERTY_TYPES.join(", ")
    )
}

impl ComAmazonawsIotsitewiseAwsiotsitewiseState {
    /// The property type of the stream `key` names when that type accepts no
    /// written data point — `transform` or `metric` — and `None` when the write
    /// may go ahead.
    ///
    /// A data stream no asset property is associated with is ingested data by
    /// definition, so nothing computes it and nothing refuses it; an asset
    /// property's type is read off its asset model's definition through the one
    /// resolver every reader of a property's type takes
    /// ([`Self::asset_property_type_kind`]), so a property one of the model's
    /// composite models contributes is judged exactly as a top-level one is.
    #[must_use]
    pub fn unwritable_property_type(&self, key: &SeriesKey) -> Option<&'static str> {
        let SeriesKey::Property(asset_id, property_id) = key else {
            return None;
        };
        let kind = self.asset_property_type_kind(asset_id, property_id)?;
        (!WRITABLE_PROPERTY_TYPES.contains(&kind)).then_some(kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal names the offending property's type and the types that
    /// accept written data points.
    #[test]
    fn the_refusal_names_the_offending_type_and_the_writable_ones() {
        // (the property type the ingestion addressed, the expected sentence)
        let rows: [(&str, &str); 2] = [
            (
                "transform",
                "Property type 'transform' cannot be updated. The following property types can \
                 be updated: [attribute, measurement]",
            ),
            (
                "metric",
                "Property type 'metric' cannot be updated. The following property types can be \
                 updated: [attribute, measurement]",
            ),
        ];
        for (property_type, expected) in rows {
            let actual = property_type_not_writable_message(property_type);
            assert_eq!(
                actual, expected,
                "case {property_type:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
