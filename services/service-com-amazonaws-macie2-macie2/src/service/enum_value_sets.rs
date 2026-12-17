// SPDX-License-Identifier: CC0-1.0

//! The ORDER this service lists an enumerated type's admissible values in when it refuses a
//! value outside that set.
//!
//! The framework's constraint walk words the refusal — `N validation error(s) detected: Value
//! '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy enum value
//! set: [...]` — and lists the set in the order the model DECLARES it. The front door in front
//! of this service does not: it holds the admissible values in a hash table keyed on each
//! value's own text and enumerates the table, so the set is listed in ascending bucket of the
//! value's string hash
//! ([`::service_common::validation_message::in_hashed_enum_order`], this tree's one home for
//! that order, whose own docs carry the derivation and the recorded evidence for it).
//!
//! The order is computed from the declared values themselves, so it belongs to the enumerated
//! TYPE rather than to a member, an operation or a depth: every enum of this model is listed
//! that way, including one nested inside a structure the request carried, and a type the model
//! gains needs no row anywhere. Nothing else about the refusal is touched — the member path,
//! the echoed value, the requirement's wording, the envelope and the error code all stay the
//! framework's — so only the ORDER of the bracketed set is this module's.

use ::aws_smithy_schema_server::{envelope, Violation, ViolationKind};
use ::service_common::validation_message::in_hashed_enum_order;
use ::smithy_server_runtime::{Refusal, Refused};

/// `refusal` restated with every enumerated value set it reports listed in the order this
/// service's front door walks its own table of those values, or `None` to keep the framework's
/// wording untouched.
///
/// `None` for a refusal that reports no enumerated value set at all — an absent member, a
/// value outside a declared bound, a pattern that does not match, an unauthenticated caller —
/// because there is then nothing about it this module decides, and restating it would move the
/// wording of every other constraint class into this crate.
pub(super) fn in_front_door_order(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    if !violations
        .iter()
        .any(|violation| matches!(violation.kind, ViolationKind::EnumValue(_)))
    {
        return None;
    }
    let listed: Vec<Violation> = violations.iter().map(in_hashed_enum_order).collect();
    // The ENVELOPE and every clause are the framework's own renderer over the restated
    // violations, so the only difference from the wording this service would otherwise answer
    // is the order inside the brackets. A renderer that somehow states nothing leaves the
    // refusal to the framework rather than answering with no sentence at all.
    Some(Refused {
        code: super::VALIDATION_EXCEPTION_CODE.to_string(),
        message: envelope(&listed)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of an enumerated member, as the walk reports it.
    fn outside_the_set(path: &str, value: &str, declared: &[&str]) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::EnumValue(declared.iter().map(|v| (*v).to_string()).collect()),
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// RULE: the bracketed value set is listed in the front door's own table order, whatever
    /// order the model declares the type in, while the rest of the clause stays the
    /// framework's.
    ///
    /// The rows are enumerated types of this model, read off it with
    /// `smithy_query(query="shape",shape="<Enum>",
    /// model_path="services/service-com-amazonaws-macie2-macie2/smithy-model/com-amazonaws-macie2-macie2.json")`:
    /// the sort attributes a resource search takes, a job's status, and a finding's
    /// publication frequency. They differ along what the rule generalises over: how many
    /// values the type declares, how long they are, and whether the table order happens to
    /// agree with the declared one.
    #[test]
    fn the_value_set_is_listed_in_the_front_doors_table_order() {
        // (case, the member path, the value sent, the declared values, the listed set)
        let cases: [(&str, &str, &str, &[&str], &str); 3] = [
            (
                "a resource search's sort attribute",
                "sortCriteria.attributeName",
                "BUCKET_NAME",
                &[
                    "ACCOUNT_ID",
                    "RESOURCE_NAME",
                    "S3_CLASSIFIABLE_OBJECT_COUNT",
                    "S3_CLASSIFIABLE_SIZE_IN_BYTES",
                ],
                "[S3_CLASSIFIABLE_OBJECT_COUNT, ACCOUNT_ID, RESOURCE_NAME, \
                 S3_CLASSIFIABLE_SIZE_IN_BYTES]",
            ),
            (
                "a classification job's status",
                "jobStatus",
                "STOPPED",
                &["RUNNING", "PAUSED", "CANCELLED", "COMPLETE", "IDLE", "USER_PAUSED"],
                "[USER_PAUSED, PAUSED, CANCELLED, IDLE, COMPLETE, RUNNING]",
            ),
            (
                "a finding publication frequency",
                "configuration.publishFrequency",
                "DAILY",
                &["FIFTEEN_MINUTES", "ONE_HOUR", "SIX_HOURS"],
                "[SIX_HOURS, ONE_HOUR, FIFTEEN_MINUTES]",
            ),
        ];
        for (case, path, value, declared, listed) in cases {
            let refusal = Refusal::Invalid(vec![outside_the_set(path, value, declared)]);
            let stated = in_front_door_order(&refusal)
                .unwrap_or_else(|| panic!("case {case:?}: an enumerated set must be restated"));
            assert_eq!(
                stated.code, "ValidationException",
                "case {case:?}: the code must stay the modelled one, got {:?}",
                stated.code
            );
            let expected = format!(
                "1 validation error detected: Value '{value}' at '{path}' failed to satisfy \
                 constraint: Member must satisfy enum value set: {listed}"
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: a refusal reporting no enumerated value set is left to the framework, so no other
    /// constraint class is reworded here.
    ///
    /// The rows span the other classes a violation can be and the non-constraint refusal.
    #[test]
    fn a_refusal_about_another_class_is_left_alone() {
        let other_classes = [
            (
                "an absent required member",
                ViolationKind::MissingRequiredMember,
            ),
            ("a value past a length ceiling", ViolationKind::MaxLength(50)),
            (
                "a value that matches no pattern",
                ViolationKind::Pattern("^[a-z]+$".to_string()),
            ),
        ];
        for (case, kind) in other_classes {
            let refusal = Refusal::Invalid(vec![Violation {
                path: "name".to_string(),
                kind,
                value: None,
                sensitive: false,
            }]);
            assert!(
                in_front_door_order(&refusal).is_none(),
                "case {case:?}: the framework's own wording must stand"
            );
        }
        assert!(
            in_front_door_order(&Refusal::Unauthenticated).is_none(),
            "case {:?}: an unauthenticated caller is not a constraint refusal",
            "an unauthenticated caller"
        );
    }
}
