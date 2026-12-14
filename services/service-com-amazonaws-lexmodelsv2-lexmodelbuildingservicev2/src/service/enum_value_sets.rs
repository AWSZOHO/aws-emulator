// SPDX-License-Identifier: CC0-1.0

//! The ORDER this front door lists an enumerated type's admissible values in when it refuses
//! a value outside that type.
//!
//! A constraint refusal of such a value names the values the type admits — `Member must
//! satisfy enum value set: [ … ]` — and the order they are listed in is this front door's
//! rather than the model's: the values are held in a TABLE keyed on each value's own text and
//! the table is enumerated, so a refusal lists them by ascending bucket, a bucket being the
//! low bits of the value's string hash, with two values that share a bucket read from the head
//! each was pushed onto ([`::service_common::validation_message::in_hashed_enum_order`], this
//! tree's one derivation of that order). The model's declaration order is not what a caller
//! reads.
//!
//! The order is computed from the declared values themselves, so it belongs to the enumerated
//! TYPE and not to a member, an operation, a binding or a depth: every member of every
//! operation targeting one type is listed alike, and a type this model gains is listed by the
//! same derivation without a row anywhere. Nothing is added to or dropped from the set — only
//! its order moves.
//!
//! Nothing about the SENTENCE is this module's: the counted envelope, the clause, the member
//! path and the requirement each constraint class states stay with the shared home for
//! boundary-refusal wording ([`::service_common::validation_message`]) and with the framework
//! behind it, so this service cannot word a constraint differently from the services that
//! state the same sentence.

use ::service_common::validation_message::in_hashed_enum_order;
use ::smithy_server_runtime::Violation;

/// One violation as this front door states it: an enumerated type's admissible values listed
/// in the order the table of them is walked, and every other violation unchanged.
pub(super) fn as_stated(violation: &Violation) -> Violation {
    in_hashed_enum_order(violation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::smithy_server_runtime::ViolationKind;

    /// The violation the framework's walk hands over for a value outside the enumerated type
    /// whose admissible values are `declared`.
    fn enum_violation(declared: &[&str]) -> Violation {
        Violation {
            path: "filters.1.member.name".to_string(),
            kind: ViolationKind::EnumValue(
                declared.iter().map(|value| (*value).to_string()).collect(),
            ),
            value: Some("NotAModelledValue".to_string()),
            sensitive: false,
        }
    }

    /// The values a clause lists, read back off the restated violation.
    fn listed(violation: &Violation) -> Vec<String> {
        match &violation.kind {
            ViolationKind::EnumValue(values) => values.clone(),
            other => panic!("expected an enum value set, got {other:?}"),
        }
    }

    /// RULE: a set is RE-ORDERED, never changed — every value the model declares for the type
    /// is listed exactly once, whatever the size of the set.
    ///
    /// The rows span the widths this model declares, from a two-value type to one with more
    /// values than most buckets hold.
    #[test]
    fn every_declared_value_is_listed_exactly_once() {
        for declared in [
            crate::ops::types::SLOT_TYPE_FILTER_NAME_VALUES,
            crate::ops::types::TEST_EXECUTION_SORT_ATTRIBUTE_VALUES,
            crate::ops::types::TEST_RESULT_TYPE_FILTER_VALUES,
            crate::ops::types::SPEECH_DETECTION_SENSITIVITY_VALUES,
            crate::ops::types::BOT_LOCALE_STATUS_VALUES,
            crate::ops::types::ANALYTICS_INTENT_FILTER_NAME_VALUES,
            crate::ops::types::DIALOG_ACTION_TYPE_VALUES,
        ] {
            let stated = listed(&as_stated(&enum_violation(declared)));
            let mut sorted_stated = stated.clone();
            sorted_stated.sort_unstable();
            let mut sorted_declared: Vec<String> =
                declared.iter().map(|value| (*value).to_string()).collect();
            sorted_declared.sort_unstable();
            assert_eq!(
                sorted_stated, sorted_declared,
                "case {declared:?}: the listed set is the declared one re-ordered, got {stated:?}"
            );
        }
    }

    /// RULE: the set is listed in the order this front door's table of the values is walked,
    /// which is neither the model's declaration order nor the lexicographic one.
    ///
    /// One row per enumerated type whose listing is known from this service's refusals,
    /// including the five-value type two of whose values share a bucket — the case that pins
    /// the direction a bucket's chain is read in.
    #[test]
    fn a_set_is_listed_in_the_order_the_table_is_walked() {
        // (the type, its modelled value set, the order a refusal lists it in)
        let rows: &[(&str, &[&str], &[&str])] = &[
            (
                // `smithy_query(query="shape",shape="SlotTypeFilterName")`.
                "SlotTypeFilterName",
                crate::ops::types::SLOT_TYPE_FILTER_NAME_VALUES,
                &["ExternalSourceType", "SlotTypeName"],
            ),
            (
                // `smithy_query(query="shape",shape="TestExecutionSortAttribute")`.
                "TestExecutionSortAttribute",
                crate::ops::types::TEST_EXECUTION_SORT_ATTRIBUTE_VALUES,
                &["CreationDateTime", "TestSetName"],
            ),
            (
                // `smithy_query(query="shape",shape="TestResultTypeFilter")`.
                "TestResultTypeFilter",
                crate::ops::types::TEST_RESULT_TYPE_FILTER_VALUES,
                &[
                    "IntentClassificationTestResults",
                    "UtteranceLevelResults",
                    "ConversationLevelTestResults",
                    "OverallTestResults",
                    "SlotResolutionTestResults",
                ],
            ),
            (
                // `smithy_query(query="shape",shape="SpeechDetectionSensitivity")` — a type
                // the same derivation covers, cited by no refusal of this service.
                "SpeechDetectionSensitivity",
                crate::ops::types::SPEECH_DETECTION_SENSITIVITY_VALUES,
                &["Default", "MaximumNoiseTolerance", "HighNoiseTolerance"],
            ),
        ];

        for (case, declared, stated) in rows {
            let got = listed(&as_stated(&enum_violation(declared)));
            assert_eq!(
                got, *stated,
                "case {case:?}: expected the set listed as {stated:?}, got {got:?}"
            );
        }
    }

    /// RULE: re-ordering a set restates the SET and nothing else — the member path, the
    /// rejected value and whether that value is withheld reach the clause exactly as the
    /// framework's walk reported them, whatever the constraint class.
    #[test]
    fn only_the_listed_set_is_restated() {
        let refused = enum_violation(crate::ops::types::TEST_RESULT_TYPE_FILTER_VALUES);
        // (case, the violation the walk reported)
        let rows = [
            ("a value outside an enum", refused.clone()),
            (
                "a length maximum",
                Violation {
                    kind: ViolationKind::MaxLength(64),
                    ..refused.clone()
                },
            ),
            (
                "a length minimum",
                Violation {
                    kind: ViolationKind::MinLength(1),
                    ..refused.clone()
                },
            ),
            (
                "a range maximum",
                Violation {
                    kind: ViolationKind::MaxValue("1000".to_string()),
                    ..refused.clone()
                },
            ),
            (
                "a pattern",
                Violation {
                    kind: ViolationKind::Pattern("^[0-9a-zA-Z]+$".to_string()),
                    ..refused.clone()
                },
            ),
            (
                "a value the walk withholds",
                Violation {
                    sensitive: true,
                    ..refused.clone()
                },
            ),
            (
                "an absent required member",
                Violation {
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    ..refused.clone()
                },
            ),
        ];

        for (case, violation) in rows {
            let stated = as_stated(&violation);
            assert_eq!(
                (&stated.path, &stated.value, stated.sensitive),
                (&violation.path, &violation.value, violation.sensitive),
                "case {case:?}: expected the path and value half of {violation:?}, got {stated:?}"
            );
        }
    }
}
