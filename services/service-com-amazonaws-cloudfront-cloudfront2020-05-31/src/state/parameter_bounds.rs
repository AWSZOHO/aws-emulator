// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a parameter whose value passes a bound the API publishes for
//! that parameter.
//!
//! A member CloudFront documents a numeric domain for — a share of traffic "expressed as a
//! decimal number between 0 and 0.15", a TTL whose "allowed values are 300–3600 seconds" —
//! is refused, when the value is outside that domain, with a sentence that names the
//! PARAMETER and says WHICH bound the value passed. The submitted value and the bound itself
//! are no part of it: the caller sent the value and the API publishes the bound, so neither
//! is what the refusal has to tell it.
//!
//! Two sentences, one per end of a published range, written here once so every member refused
//! for a bound reads alike. They are this service's family of parameter sentences
//! ([`super::invalid_parameter_message`] for a value it cannot read,
//! [`super::parameter_required_message`] for one that is absent,
//! [`super::parameter_too_big_message`] for one that is longer than it admits,
//! [`super::parameter_out_of_range_message`] for the surfaces that name the kind of
//! parameter rather than which bound it passed), continued for the one condition those do not
//! word: a value inside the type and outside the published interval.

/// The sentence a value ABOVE the maximum published for `parameter` is refused with.
///
/// `parameter` is the member's own name as the API publishes it, so every value this takes is
/// a name of the model rather than anything read off a request: nothing of the request, and
/// nothing of the bound, reaches the text.
pub fn parameter_above_maximum_message(parameter: &str) -> String {
    format!("The parameter {parameter} is higher than the maximum allowed value.")
}

/// The sentence a value BELOW the minimum published for `parameter` is refused with — the
/// companion of [`parameter_above_maximum_message`] for the other end of one published range,
/// worded as that one words its own end of it.
pub fn parameter_below_minimum_message(parameter: &str) -> String {
    format!("The parameter {parameter} is lower than the minimum allowed value.")
}

/// The sentence `value` is refused with when it is outside the closed interval published for
/// `parameter`, or `None` when the interval holds it.
///
/// The ONE place a published numeric bound of this service is weighed, so a member refused
/// for its ceiling and one refused for its floor cannot word the same condition differently,
/// and a check cannot report the wrong end of its own range.
pub fn parameter_bound_refusal<T: PartialOrd>(
    parameter: &str,
    value: T,
    minimum: T,
    maximum: T,
) -> Option<String> {
    if value > maximum {
        return Some(parameter_above_maximum_message(parameter));
    }
    if value < minimum {
        return Some(parameter_below_minimum_message(parameter));
    }
    None
}

/// `ContinuousDeploymentSingleWeightConfig$Weight`, as a refusal of its published bound names
/// it: the member's own name, which is the one variable part of that sentence.
pub const TRAFFIC_WEIGHT_PARAMETER: &str = "Weight";

/// `SessionStickinessConfig$IdleTTL`, named as [`TRAFFIC_WEIGHT_PARAMETER`] is.
pub const IDLE_TTL_PARAMETER: &str = "IdleTTL";

/// `SessionStickinessConfig$MaximumTTL`, named as [`TRAFFIC_WEIGHT_PARAMETER`] is.
pub const MAXIMUM_TTL_PARAMETER: &str = "MaximumTTL";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{
        MAX_SESSION_STICKINESS_TTL, MAX_TRAFFIC_WEIGHT, MIN_SESSION_STICKINESS_TTL,
        MIN_TRAFFIC_WEIGHT,
    };

    /// Each sentence is the parameter's name in fixed text that states which bound the value
    /// passed, and carries nothing of the value or of the bound — one row per member of this
    /// service refused for a published numeric bound.
    #[test]
    fn a_bound_sentence_names_the_parameter_and_which_bound_it_passed() {
        // (case, the parameter, the sentence above its maximum, the sentence below its
        // minimum) — the three members this service weighs a published interval for.
        let rows: [(&str, &str, &str, &str); 3] = [
            (
                "a continuous deployment weight",
                TRAFFIC_WEIGHT_PARAMETER,
                "The parameter Weight is higher than the maximum allowed value.",
                "The parameter Weight is lower than the minimum allowed value.",
            ),
            (
                "a session stickiness idle TTL",
                IDLE_TTL_PARAMETER,
                "The parameter IdleTTL is higher than the maximum allowed value.",
                "The parameter IdleTTL is lower than the minimum allowed value.",
            ),
            (
                "a session stickiness maximum TTL",
                MAXIMUM_TTL_PARAMETER,
                "The parameter MaximumTTL is higher than the maximum allowed value.",
                "The parameter MaximumTTL is lower than the minimum allowed value.",
            ),
        ];
        for (case, parameter, above, below) in rows {
            let actual = parameter_above_maximum_message(parameter);
            assert_eq!(
                actual, above,
                "case {case:?}: expected the maximum sentence {above:?}, got {actual:?}"
            );
            let actual = parameter_below_minimum_message(parameter);
            assert_eq!(
                actual, below,
                "case {case:?}: expected the minimum sentence {below:?}, got {actual:?}"
            );
        }
    }

    /// A value inside the published interval is no refusal, each bound itself is inside it,
    /// and a value past either end is refused naming THAT end — over both kinds of number
    /// this service publishes an interval for.
    #[test]
    fn a_value_is_weighed_against_each_end_of_its_published_interval() {
        // (case, the value, the sentence it is refused with or None) — the documented bounds
        // ("between 0 and 0.15"), each of them, one step past each of them, and the middle.
        let weight_rows: [(&str, f32, Option<String>); 5] = [
            ("the published ceiling", MAX_TRAFFIC_WEIGHT, None),
            ("the published floor", MIN_TRAFFIC_WEIGHT, None),
            ("a share inside the interval", 0.1, None),
            (
                "one step past the ceiling",
                MAX_TRAFFIC_WEIGHT + 0.01,
                Some(parameter_above_maximum_message(TRAFFIC_WEIGHT_PARAMETER)),
            ),
            (
                "a negative share",
                -0.01,
                Some(parameter_below_minimum_message(TRAFFIC_WEIGHT_PARAMETER)),
            ),
        ];
        for (case, value, expected) in weight_rows {
            let actual = parameter_bound_refusal(
                TRAFFIC_WEIGHT_PARAMETER,
                value,
                MIN_TRAFFIC_WEIGHT,
                MAX_TRAFFIC_WEIGHT,
            );
            assert_eq!(
                actual, expected,
                "case {case:?} ({value}): expected {expected:?}, got {actual:?}"
            );
        }

        // The seconds member of the same configuration, over its own published interval
        // ("allowed values are 300–3600 seconds").
        let ttl_rows: [(&str, i32, Option<String>); 5] = [
            ("the published ceiling", MAX_SESSION_STICKINESS_TTL, None),
            ("the published floor", MIN_SESSION_STICKINESS_TTL, None),
            ("a TTL inside the interval", 900, None),
            (
                "one second past the ceiling",
                MAX_SESSION_STICKINESS_TTL + 1,
                Some(parameter_above_maximum_message(IDLE_TTL_PARAMETER)),
            ),
            (
                "one second below the floor",
                MIN_SESSION_STICKINESS_TTL - 1,
                Some(parameter_below_minimum_message(IDLE_TTL_PARAMETER)),
            ),
        ];
        for (case, value, expected) in ttl_rows {
            let actual = parameter_bound_refusal(
                IDLE_TTL_PARAMETER,
                value,
                MIN_SESSION_STICKINESS_TTL,
                MAX_SESSION_STICKINESS_TTL,
            );
            assert_eq!(
                actual, expected,
                "case {case:?} ({value}): expected {expected:?}, got {actual:?}"
            );
        }
    }
}
