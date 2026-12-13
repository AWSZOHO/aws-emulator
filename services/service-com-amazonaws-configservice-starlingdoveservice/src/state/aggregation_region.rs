// SPDX-License-Identifier: CC0-1.0

//! Which Amazon Web Services Region a request may name where it names one data is
//! aggregated FROM or FOR, and how Config words the refusal of a value outside that set.
//!
//! A Region-valued member of this API is modelled as a bare string of 1..64 characters
//! (`com.amazonaws.configservice#AwsRegion`), so the model admits any text of that length;
//! the SERVICE admits only a Region its aggregation runs in, and refuses anything else
//! with `InvalidParameterValueException` and the sentence below. The Region is therefore
//! judged in the handler rather than at the request boundary, which can only hold a value
//! to what the model declares.
//!
//! The catalogue is the workspace's one set of Region codes
//! (`emulator_telemetry::policy::KNOWN_REGIONS`, "every AWS region the wire may carry"),
//! read here rather than copied, so this service cannot come to admit a different set of
//! Regions from every other one.

/// Whether Config aggregation runs in the Region `region` names.
///
/// Matched exactly, and with no trimming: a Region code is a lowercase token of the
/// catalogue, so a value differing from one by a space or a letter case is a value naming
/// no Region at all rather than a spelling of one.
#[must_use]
pub fn aggregation_supports_region(region: &str) -> bool {
    ::emulator_telemetry::policy::KNOWN_REGIONS.contains(&region)
}

/// How Config words `InvalidParameterValueException` for a Region its aggregation does not
/// run in.
///
/// The message is BUILT FROM THE REQUEST: the rejected Region is its one variable part,
/// quoted as the caller sent it, and the rest is fixed.
#[must_use]
pub fn unsupported_aggregation_region_message(region: &str) -> String {
    format!(
        "Your request contains unsupported region '{region}'. Specify a region where AWS \
         Config aggregation is supported."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a Region of the published catalogue is one aggregation runs in, and nothing
    /// else is.
    ///
    /// The rows differ along what the rule generalises over: the partition a Region
    /// belongs to (commercial, GovCloud, China, isolated), and the ways a value can name
    /// no Region \u2014 a word, a Region-looking name that is published nowhere, one differing
    /// from a published code by its case or by surrounding space, the longest value the
    /// member admits, and the empty value.
    #[test]
    fn only_a_published_region_is_one_aggregation_runs_in() {
        // (case, the value, whether aggregation runs in it)
        let rows: [(&str, &str, bool); 12] = [
            ("a commercial Region", "us-east-1", true),
            ("another commercial Region", "ap-southeast-2", true),
            ("a GovCloud Region", "us-gov-west-1", true),
            ("a China Region", "cn-north-1", true),
            ("an isolated Region", "us-iso-east-1", true),
            ("a word that is no Region", "nowhere", false),
            ("a Region-looking name nothing publishes", "us-east-9", false),
            ("a published code in capitals", "US-EAST-1", false),
            ("a published code with surrounding space", " us-east-1 ", false),
            ("the longest value the member admits", &"r".repeat(64), false),
            ("one character", "r", false),
            ("the empty value", "", false),
        ];
        for (case, value, expected) in rows {
            assert_eq!(
                aggregation_supports_region(value),
                expected,
                "case {case:?}: expected aggregation_supports_region({value:?}) = {expected}, \
                 got {}",
                aggregation_supports_region(value)
            );
        }
    }

    /// The refusal states the fixed sentence with the rejected Region quoted, whatever the
    /// value was.
    #[test]
    fn the_refusal_quotes_the_region_the_request_carried() {
        for region in ["nowhere", "US-EAST-1", "", &"r".repeat(64)] {
            let message = unsupported_aggregation_region_message(region);
            assert_eq!(
                message,
                format!(
                    "Your request contains unsupported region '{region}'. Specify a region \
                     where AWS Config aggregation is supported."
                ),
                "case {region:?}: expected the Region quoted into the fixed sentence, got \
                 {message:?}"
            );
        }
    }
}
