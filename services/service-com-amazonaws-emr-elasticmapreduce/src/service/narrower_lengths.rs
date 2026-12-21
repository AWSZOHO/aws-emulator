// SPDX-License-Identifier: CC0-1.0

//! The widths Amazon EMR accepts a string member at that are NARROWER than the bound the
//! member's target declares.
//!
//! ## The rule
//!
//! A `@length` the model writes on a member is the widest value the SHAPE admits, and a
//! service plane may accept less: the `Name` the security-configuration plane addresses a
//! configuration by targets `XmlString` (`len 0..10280`), while that plane itself accepts a
//! name of at most [`crate::state::LONGEST_SECURITY_CONFIGURATION_NAME`] characters and
//! refuses every wider one — on the create that would store it as on the read and the delete
//! that would resolve it, so the three cannot disagree about which names exist.
//!
//! The refusal is about the REQUEST, so it is answered before anything is looked up: a name
//! past the width is refused for its width rather than reported absent, and nothing has to be
//! stored under it for the check to run. It is stated in the framework's counted constraint
//! envelope, naming the member as a validator member path spells it and echoing the value the
//! request sent — the same sentence the boundary states for the bound the model DOES carry —
//! under the error identity the served operation declares, which for every operation of this
//! plane is Amazon EMR's own client-input error.
//!
//! Nothing else is narrowed: every other member keeps the bound its target declares, and a
//! value past THAT is refused by the framework's own walk.
//!
//! ## Why a seam in front of the walk
//!
//! The framework's centralized walk is deserialize -> validate -> handle, and the validate
//! step applies the bounds the MODEL declares — so a value this plane refuses but the model
//! admits reaches a handler, where it would be answered for the resource it names rather than
//! for its width. Checking the width HERE, in front of the walk, is what puts the refusal
//! ahead of every lookup, the same place this service's other request-shaped refusals are
//! answered from ([`super::identifier_class`]).

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::smithy_server_runtime::{Violation, ViolationKind};

/// One member a plane of this service accepts at a width narrower than its target's bound:
/// the operation that carries it, the member as the wire spells it, and the widest value the
/// plane accepts.
struct AcceptedWidth {
    /// The operation the request was routed to, as the routing table names it.
    operation: &'static str,
    /// The input member, as this service's one protocol (awsJson1_1) spells it in the body.
    member: &'static str,
    /// The longest value this plane accepts for the member, counted in Unicode characters the
    /// way the modelled constraint counts them.
    longest: usize,
}

/// The `Name` the security-configuration plane addresses a configuration by, as the wire
/// spells it.
const NAME: &str = "Name";

/// Every member of this service whose plane accepts a width narrower than its target's bound.
///
/// Source for the members: `smithy_query(query="operation",
/// operation="CreateSecurityConfiguration,DescribeSecurityConfiguration,
/// DeleteSecurityConfiguration")` — the three operations of the security-configuration plane,
/// each taking `Name` against `XmlString`. The width is the plane's own
/// ([`crate::state::LONGEST_SECURITY_CONFIGURATION_NAME`]), stated once in this service's
/// state beside the other facts about that name.
const ACCEPTED_WIDTHS: &[AcceptedWidth] = &[
    AcceptedWidth {
        operation: "CreateSecurityConfiguration",
        member: NAME,
        longest: crate::state::LONGEST_SECURITY_CONFIGURATION_NAME,
    },
    AcceptedWidth {
        operation: "DescribeSecurityConfiguration",
        member: NAME,
        longest: crate::state::LONGEST_SECURITY_CONFIGURATION_NAME,
    },
    AcceptedWidth {
        operation: "DeleteSecurityConfiguration",
        member: NAME,
        longest: crate::state::LONGEST_SECURITY_CONFIGURATION_NAME,
    },
];

/// The sentence this service refuses `req` with when a member the operation `key` carries is
/// wider than the width that member's plane accepts.
///
/// `None` for every other request: an operation carrying no such member, a request carrying
/// none of them, a value the width admits, a value the member's modelled type cannot be read
/// from as a string at all (which stays the layer that refuses it), and a body that is not a
/// JSON object.
#[must_use]
pub fn refusal_of_a_value_past_an_accepted_width(key: &str, req: &RtRequest) -> Option<String> {
    let body = req.body().bytes()?;
    let object = ::serde_json::from_slice::<::serde_json::Value>(body).ok()?;
    let violation = value_past_an_accepted_width(key, &object)?;
    super::declared_patterns::validation_envelope(&[violation])
}

/// The violation the first member of the request body `object` that is wider than its plane's
/// accepted width earns: the length class, at the member as a validator member path spells it,
/// echoing the value exactly as it arrived.
fn value_past_an_accepted_width(key: &str, object: &::serde_json::Value) -> Option<Violation> {
    ACCEPTED_WIDTHS
        .iter()
        .filter(|accepted| accepted.operation == key)
        .find_map(|accepted| {
            let value = object.get(accepted.member)?.as_str()?;
            (value.chars().count() > accepted.longest).then(|| Violation {
                path: super::identifier_class::as_a_member_path(accepted.member),
                kind: ViolationKind::MaxLength(
                    i64::try_from(accepted.longest).unwrap_or(i64::MAX),
                ),
                value: Some(value.to_string()),
                sensitive: false,
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sentence a refusal of `member` carrying `value` on `operation` states, read through
    /// the whole reading rather than through its parts.
    fn refusal(operation: &str, member: &str, value: &str) -> Option<String> {
        let object = ::serde_json::json!({ member: value });
        let violation = value_past_an_accepted_width(operation, &object)?;
        super::super::declared_patterns::validation_envelope(&[violation])
    }

    /// RULE: a name wider than the width the security-configuration plane accepts is refused
    /// in the counted constraint envelope naming the member and echoing the value, on every
    /// operation of that plane and on no other member; a name the width admits is not judged
    /// here at all.
    ///
    /// The rows span the accepted width, one character past it, far past it, a value counted
    /// in characters rather than bytes, each of the plane's three operations, a member of the
    /// same name on another plane, and a value no string member can be read from.
    #[test]
    fn only_a_name_past_the_accepted_width_is_refused_for_its_width() {
        let at_width = "n".repeat(crate::state::LONGEST_SECURITY_CONFIGURATION_NAME);
        let past_width = "n".repeat(crate::state::LONGEST_SECURITY_CONFIGURATION_NAME + 1);
        let far_past = "n".repeat(4_096);
        // 256 three-byte characters: 256 CHARACTERS, 768 bytes, so a width counted in bytes
        // would refuse it and one counted in characters admits it.
        let wide = "\u{4e2d}".repeat(crate::state::LONGEST_SECURITY_CONFIGURATION_NAME);
        let stated = |value: &str| {
            format!(
                "1 validation error detected: Value '{value}' at 'name' failed to satisfy \
                 constraint: Member must have length less than or equal to {}",
                crate::state::LONGEST_SECURITY_CONFIGURATION_NAME
            )
        };
        // (case, operation, member, the value sent, the sentence it is refused with)
        let rows: Vec<(&str, &str, &str, String, Option<String>)> = vec![
            (
                "a name at the accepted width, on the create",
                "CreateSecurityConfiguration",
                "Name",
                at_width.clone(),
                None,
            ),
            (
                "a name one character past the width, on the create",
                "CreateSecurityConfiguration",
                "Name",
                past_width.clone(),
                Some(stated(&past_width)),
            ),
            (
                "a name one character past the width, on the read",
                "DescribeSecurityConfiguration",
                "Name",
                past_width.clone(),
                Some(stated(&past_width)),
            ),
            (
                "a name one character past the width, on the delete",
                "DeleteSecurityConfiguration",
                "Name",
                past_width.clone(),
                Some(stated(&past_width)),
            ),
            (
                "a name far past the width, on the read",
                "DescribeSecurityConfiguration",
                "Name",
                far_past.clone(),
                Some(stated(&far_past)),
            ),
            (
                "a multi-byte name the character width admits",
                "CreateSecurityConfiguration",
                "Name",
                wide.clone(),
                None,
            ),
            (
                "a name of another plane, past that width",
                "CreateStudio",
                "Name",
                past_width.clone(),
                None,
            ),
            (
                "an empty name, which the width admits",
                "DescribeSecurityConfiguration",
                "Name",
                String::new(),
                None,
            ),
        ];

        for (case, operation, member, sent, expected) in rows {
            let actual = refusal(operation, member, &sent);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }

        // A value no string member can be read from is left to the layer that refuses it.
        let object = ::serde_json::json!({ "Name": 7 });
        let refused = value_past_an_accepted_width("DescribeSecurityConfiguration", &object);
        assert!(
            refused.is_none(),
            "case \"a name that is not a string\": expected no width refusal, got {refused:?}"
        );
    }

    /// Every row names an operation of the plane the width belongs to, so no row can narrow a
    /// member the plane does not carry.
    #[test]
    fn every_accepted_width_is_on_an_operation_of_its_plane() {
        for accepted in ACCEPTED_WIDTHS {
            assert!(
                accepted.operation.ends_with("SecurityConfiguration"),
                "case {:?}: the only narrowed width is the security-configuration plane's \
                 name, got {:?}",
                accepted.member,
                accepted.operation
            );
        }
    }
}
