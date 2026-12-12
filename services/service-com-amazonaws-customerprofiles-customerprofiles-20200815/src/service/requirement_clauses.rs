// SPDX-License-Identifier: CC0-1.0

//! The two halves of a constraint clause this SERVICE chooses, in one place: the expression
//! a `@pattern` requirement quotes back, and which clauses state no value at all.
//!
//! Everything else about a refused input — the envelope, the member paths, the requirement
//! wording, the clause count — belongs to the framework's own walk and to the shared
//! renderer (`service_common::validation_message`), so it cannot differ per clause or per
//! layer. These two can, and both layers that word a refusal of this service's input ask
//! this module rather than deciding for themselves: the wrapper every modelled operation is
//! served behind ([`super::modelled_refusal`]) and the service-level seam
//! (`Service::override_refusal`) a request that layer did not reach falls through to.
//!
//! ## The expression a `@pattern` clause quotes
//!
//! A clause states the expression the SERVICE publishes for the violated member's target
//! TYPE. That is the type's own modelled expression — anchors and all — for every type of
//! this model but the ones [`PUBLISHED_PATTERNS`] records, where the live service's own
//! refusals quote a different expression for the same check. It is a property of the TYPE,
//! computed from the modelled expression itself, so every member targeting one type is
//! stated alike and a type the model gains needs no entry anywhere.
//!
//! WHAT THIS REPLACED, and why the rendering is not read off the request: this service used
//! to quote the modelled expression for a value bound to the request URI and drop the
//! whole-value anchors for a BODY member. The recorded refusals do not divide that way —
//! `displayName`'s expression is quoted WITH its anchors for a body member, while
//! `uuid`'s is quoted without them for another body member — so the binding a value
//! travelled in decides nothing here, and a per-type record of what the service publishes
//! is what the evidence supports. The CHECK always runs the model's pattern as written;
//! only the quoting differs.
//!
//! ## The clauses that state no value
//!
//! A clause states the value the request carried, except where this service is recorded
//! stating none:
//!
//! * a violation of a `@range` bound — the member and the bound it broke, and no number.
//!   That is a property of the CONSTRAINT CLASS and not of a member: the same member states
//!   its value for a `@pattern` or an enumerated set and withholds it for a bound;
//! * a member the model marks `@sensitive`, whose value the service never discloses
//!   ([`super::modelled_refusal::withholds_value`], read off the model itself).

use smithy_server_runtime::{Violation, ViolationKind};

/// The modelled `@pattern` expressions this service does NOT publish as the snapshot writes
/// them, each with the expression its own refusals quote: `(the model's, the service's)`.
///
/// One row per TYPE whose published expression differs, keyed by the modelled expression —
/// which is what identifies the type to a violation, since the walk carries the constraint
/// and not the shape it came from. Every expression absent from here is quoted exactly as
/// the model declares it.
///
/// The one row: the 32-character lower-case hex id (`com.amazonaws.customerprofiles#uuid`,
/// `smithy_query(query="shape", shape="uuid")`), which the service's own refusals of a
/// profile id quote without the whole-value anchors the model wraps it in.
const PUBLISHED_PATTERNS: &[(&str, &str)] = &[("^[a-f0-9]{32}$", "[a-f0-9]{32}")];

/// The expression a clause about `modelled` quotes: what this service publishes for the type
/// that declares it (see the module docs).
#[must_use]
pub fn published_pattern(modelled: &str) -> String {
    PUBLISHED_PATTERNS
        .iter()
        .find(|(declared, _)| *declared == modelled)
        .map_or_else(|| modelled.to_string(), |(_, published)| (*published).to_string())
}

/// Whether the clause for `violation` states NO value: a `@range` bound, whatever member
/// broke it, and a member the model marks `@sensitive` (see the module docs).
#[must_use]
pub fn withholds_value(violation: &Violation) -> bool {
    bounded_value(violation) || super::modelled_refusal::withholds_value(&violation.path)
}

/// Whether `violation` is a `@range` bound — the constraint class whose clause this service
/// states without the number that broke it.
fn bounded_value(violation: &Violation) -> bool {
    matches!(
        violation.kind,
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the expression a clause quotes is the one the service publishes for the type
    /// that declares it — the modelled expression for every type but the one recorded
    /// published differently.
    #[test]
    fn a_pattern_is_quoted_as_this_service_publishes_it() {
        // (case, the modelled expression, the expression a clause quotes)
        for (case, modelled, quoted) in [
            (
                "the domain-name charset, published as modelled",
                "^[a-zA-Z0-9_-]+$",
                "^[a-zA-Z0-9_-]+$",
            ),
            (
                "a display name, published as modelled",
                r"^[a-zA-Z_][a-zA-Z_0-9-\s]*$",
                r"^[a-zA-Z_][a-zA-Z_0-9-\s]*$",
            ),
            (
                "a calculated-attribute name, published as modelled",
                "^[a-zA-Z_][a-zA-Z_0-9-]*$",
                "^[a-zA-Z_][a-zA-Z_0-9-]*$",
            ),
            (
                "a domain ARN, published as modelled",
                "^arn:[a-z0-9]{1,10}:profile$",
                "^arn:[a-z0-9]{1,10}:profile$",
            ),
            (
                "a profile id, published without the whole-value anchors",
                "^[a-f0-9]{32}$",
                "[a-f0-9]{32}",
            ),
            (
                "an expression this model does not declare",
                "^probe$",
                "^probe$",
            ),
        ] {
            let stated = published_pattern(modelled);
            assert_eq!(
                stated, quoted,
                "case {case:?}: expected the clause to quote {quoted:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a `@range` clause states no value, whatever member broke the bound, and every
    /// other class states the value the request carried.
    #[test]
    fn only_a_bound_and_a_sensitive_member_withhold_the_value() {
        // (case, the violation, whether its clause states no value)
        for (case, kind, withheld) in [
            ("a page size above the ceiling", ViolationKind::MaxValue("100".to_string()), true),
            ("a retention below the floor", ViolationKind::MinValue("1".to_string()), true),
            (
                "a value outside its pattern",
                ViolationKind::Pattern("^[a-zA-Z0-9_-]+$".to_string()),
                false,
            ),
            (
                "a value outside an enumerated set",
                ViolationKind::EnumValue(vec!["PROFILE_EXPLORER".to_string()]),
                false,
            ),
            ("a value over its length", ViolationKind::MaxLength(64), false),
            ("a required member the request omits", ViolationKind::MissingRequiredMember, false),
        ] {
            // `maxResults` is not a member the model marks `@sensitive`, so the class is
            // the only thing deciding here.
            let violation = Violation {
                path: "maxResults".to_string(),
                kind,
                value: Some("101".to_string()),
                sensitive: false,
            };
            assert_eq!(
                withholds_value(&violation),
                withheld,
                "case {case:?}: expected the clause to state {} value",
                if withheld { "no" } else { "the submitted" }
            );
        }
    }
}
