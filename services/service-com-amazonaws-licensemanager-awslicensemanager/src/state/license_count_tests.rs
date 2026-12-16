// SPDX-License-Identifier: CC0-1.0

//! The rule a replacement license count is judged by: a configuration cannot be given
//! a count below the licenses already consumed through it.
//!
//! The guard is checked here rather than over the wire because the consumed count is a
//! property of the stored configuration, and no operation of this service consumes a
//! license through a configuration yet: a freshly created one has consumed nothing, so
//! only this table can state the rule over a consumed count that is not zero.

use super::consumed_license_count_rejection;

/// A license-configuration ARN, as [`crate::state::configuration_arn`] spells one: the
/// variable part of the sentence that comes from the request.
const ARN: &str =
    "arn:aws:license-manager:us-east-1:000000000000:license-configuration:lic-0000000000000000";

#[test]
fn a_count_below_the_consumed_count_is_refused_and_one_at_or_above_it_is_not() {
    // The rows span what the rule generalises over: how many licenses are consumed,
    // and where the requested count falls relative to them — far below, just below,
    // exactly at the boundary, above it, and absent (which replaces nothing).
    let rows: Vec<(&str, i64, Option<i64>, bool)> = vec![
        ("nothing consumed, a count far below", 0, Some(-9_007_199_254_740_991), true),
        ("nothing consumed, a count just below", 0, Some(-1), true),
        ("nothing consumed, the boundary", 0, Some(0), false),
        ("nothing consumed, a count above", 0, Some(12), false),
        ("one consumed, a count just below", 1, Some(0), true),
        ("one consumed, the boundary", 1, Some(1), false),
        ("seven consumed, a count below", 7, Some(3), true),
        ("seven consumed, the boundary", 7, Some(7), false),
        ("seven consumed, a count above", 7, Some(8), false),
        ("seven consumed, no count at all", 7, None, false),
    ];

    for (case, consumed, license_count, refused) in rows {
        let stated = consumed_license_count_rejection(ARN, consumed, license_count);
        assert_eq!(
            stated.is_some(),
            refused,
            "case {case:?}: expected refused = {refused}, got {stated:?}"
        );
        let Some(stated) = stated else {
            continue;
        };
        assert_eq!(
            stated,
            format!(
                "New license count value cannot be lower than already consumed ({consumed}) \
                 licenses for license configuration {ARN}."
            ),
            "case {case:?}: unexpected refusal sentence"
        );
    }
}
