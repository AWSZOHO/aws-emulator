// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused before any handler ran: which
//! half of a constraint clause states the offending VALUE, and which states only the member
//! and the requirement.
//!
//! The envelope, the member paths, the clause count and every requirement sentence stay the
//! framework's and the shared tree's
//! (`service_common::validation_message::aws_validation_refusal_withholding_violations`), so
//! nothing about them can drift per crate. Two things are this service's own:
//!
//! * a `@pattern` requirement is quoted as the expression a value has to satisfy, without
//!   the whole-value anchors the model writes around it — the shared rendering every entry
//!   point of that module applies;
//! * whether the clause carries a `Value '<the submitted value>'` half at all. For a value
//!   this service holds as TEXT — a string, or a collection of strings — that is a property
//!   of the MEMBER the clause is about rather than of the constraint it broke
//!   ([`states_the_submitted_value`]); a NUMBER is stated whichever member carried it
//!   ([`states_a_submitted_number`]), because a numeric member's clause is about a bound
//!   and the number that missed it, and this service discloses no member's number.
//!
//! Where the clause does carry that half it carries the value WHOLE — the request's own
//! bytes, and a list as its bracketed elements in request order. The framework's constraint
//! walk cannot state either: it renders a long value as a byte-bounded prefix plus a
//! marker naming the whole value's size, and a collection as a count of its elements,
//! neither of which any caller sent and neither of which AWS emits. Restoring them takes
//! the request, which this seam is not handed, so it happens around the operation
//! (`service_common::quoted_refusals::QuotedRefusals`, wired in [`super`]) and this module
//! only decides which clauses keep the restored half.

use ::service_common::validation_message::aws_validation_refusal_withholding_violations;
use aws_smithy_schema_server::constraints::ViolationKind;
use smithy_server_runtime::{Refusal, Refused, Violation};

/// State `refusal` the way this service states it, or `None` to keep the framework's own
/// wording (an authentication refusal, which is not an input-constraint failure).
///
/// The whole `Service::override_refusal` body: HTTP 400 `ValidationException` carrying the
/// shared envelope `N validation error(s) detected: <clause>, …`, with each clause's value
/// half decided by [`withholds_value`].
pub fn stated(refusal: &Refusal) -> Option<Refused> {
    aws_validation_refusal_withholding_violations(refusal, withholds_value)
}

/// Whether the clause `violation` earns states the member and the requirement ALONE.
///
/// Three things keep the value half: a `@range` bound, whose clause states the number the
/// request carried ([`states_a_submitted_number`]); a member whose refusals quote the
/// submitted value ([`states_the_submitted_value`]); and a member that was not there at
/// all — an absent `@required` member is stated `Value null at '<member>' …`, the one value
/// half that is about the request's shape rather than about a value it carried, so it is
/// never dropped.
fn withholds_value(violation: &Violation) -> bool {
    violation.value.is_some()
        && !states_a_submitted_number(&violation.kind)
        && !states_the_submitted_value(&violation.path)
}

/// Whether a clause about `kind` quotes the NUMBER the request submitted.
///
/// A `@range` bound is a constraint only a numeric member carries, and a clause about one
/// states both halves of the comparison that failed: the bound the model declares and the
/// number the request sent. That holds for every numeric member of this service — the
/// expiry windows and the extraction settings a space is configured with, and the page size
/// a listing asks for — and for both ends of each range, so the member is not consulted.
/// Nothing about a number is withheld: it is a setting the caller chose, carries no text of
/// its own, and the model marks no numeric member `@sensitive`.
fn states_a_submitted_number(kind: &ViolationKind) -> bool {
    matches!(kind, ViolationKind::MinValue(_) | ViolationKind::MaxValue(_))
}

/// Whether a clause about `path` quotes the value the request submitted at it.
///
/// The members whose refusals do are this service's resource-TAGGING and PAGINATION
/// surface: the ARN a tagging call addresses, the tags it writes (their keys and their
/// values), the tag keys an untag call names, and the cursor a listing resumes from. A
/// clause about any of them quotes the caller's own value, in full and however long it was,
/// and quotes a list of them as its bracketed elements.
///
/// Every OTHER member of this service whose value is TEXT — the space, memory, event, actor,
/// session and strategy identifiers, the event payload and its message list, the metadata map
/// and the modelled enums — is refused with no value half at all. A clause about a `@range`
/// bound states its number whichever member carried it ([`states_a_submitted_number`]), so
/// this decision is only ever reached for a value held as text. That also holds every member the
/// model marks `@sensitive`, whose value the framework's own walk withholds as it records
/// the violation: none of them is on the list above, so no clause of this service can state
/// a value that walk dropped.
///
/// Decided on the TOP-LEVEL input member the path names, so a constraint broken inside one
/// of those members — a tag's value at `tags.<position>.member.value`, one key of
/// `tagKeys` — is stated the way the member it belongs to is.
#[must_use]
pub fn states_the_submitted_value(path: &str) -> bool {
    matches!(
        path.split('.').next(),
        Some("resourceArn" | "tags" | "tagKeys" | "nextToken")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `path`, carrying `value` as the framework's walk stores it.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// For a value held as TEXT the value half is decided by the member, not by the
    /// constraint: every member of the tagging and pagination surface quotes it, and every
    /// other member states none — whichever constraint the value broke.
    #[test]
    fn the_member_decides_the_value_half() {
        let rows: [(&str, &str, bool); 10] = [
            ("the tagging ARN", "resourceArn", true),
            ("a tag value", "tags.1.member.value", true),
            ("a tag key", "tags.2.member.key", true),
            ("the tag list itself", "tags", true),
            ("one named tag key", "tagKeys.3.member", true),
            ("the tag key list", "tagKeys", true),
            ("a listing cursor", "nextToken", true),
            ("a memory id", "memoryId", false),
            ("an actor id list", "actorIds", false),
            (
                "a payload message list",
                "payload.conversational.unified.source.object.messages",
                false,
            ),
        ];
        for (case, path, quoted) in rows {
            let actual = states_the_submitted_value(path);
            assert_eq!(
                actual, quoted,
                "case {case:?}: expected states_the_submitted_value({path:?}) == {quoted}, \
                 got {actual}"
            );
        }
    }

    /// A `@range` bound keeps the number the request carried whichever member broke it, and
    /// no other constraint class gains a value half from this rule.
    ///
    /// The members below are every numeric member of this service's input surface
    /// (`smithy_query` on `CreateSpace`, `UpdateSpace`, `ListSpaces`, `ListEvents`,
    /// `SearchEvents`, `ListMemories`, `SearchMemories` and `MemoryStrategyConfiguration`):
    /// the two expiry windows, the five extraction settings, and the page size.
    #[test]
    fn a_range_bound_keeps_the_number_whichever_member_broke_it() {
        let numeric: [(&str, &str, ViolationKind); 6] = [
            (
                "a space's event expiry window under its floor",
                "eventExpiryDays",
                ViolationKind::MinValue("1".to_string()),
            ),
            (
                "a space's memory expiry window past its ceiling",
                "memoryExpiryDays",
                ViolationKind::MaxValue("3650".to_string()),
            ),
            (
                "a strategy's extraction trigger past its ceiling",
                "memoryStrategies.1.member.configuration.extractEveryNMessages",
                ViolationKind::MaxValue("1000".to_string()),
            ),
            (
                "a strategy's idle timeout under its floor",
                "memoryStrategies.2.member.configuration.idleTimeoutSeconds",
                ViolationKind::MinValue("1".to_string()),
            ),
            (
                "a strategy's seed count past its ceiling",
                "memoryStrategies.1.member.configuration.extractionSeedTopK",
                ViolationKind::MaxValue("20".to_string()),
            ),
            (
                "a listing's page size past its ceiling",
                "maxResults",
                ViolationKind::MaxValue("100".to_string()),
            ),
        ];
        for (case, path, kind) in numeric {
            let broken = violation(path, kind, Some("4096"));
            assert!(
                !withholds_value(&broken),
                "case {case:?}: expected the clause about {path:?} to keep its number, got it \
                 withheld"
            );
        }

        // The same members, broken by a constraint that is not a `@range` bound: nothing
        // about a number is being stated, so the member decides as before.
        let other: [(&str, ViolationKind); 2] = [
            ("spaceId", ViolationKind::Pattern("sp-[a-f0-9]{12}".to_string())),
            ("memoryId", ViolationKind::MaxLength(128)),
        ];
        for (path, kind) in other {
            let broken = violation(path, kind, Some("anything"));
            assert!(
                withholds_value(&broken),
                "case {path:?}: expected the clause withheld, got it quoting its value"
            );
        }
    }

    /// A member that was ABSENT keeps the value half the framework writes for it, whichever
    /// member it is: `Value null at …` states the request's shape, not a value it carried.
    #[test]
    fn an_absent_member_keeps_its_clause() {
        for path in ["memoryId", "resourceArn"] {
            let absent = violation(path, ViolationKind::MissingRequiredMember, None);
            assert!(
                !withholds_value(&absent),
                "case {path:?}: expected the absent-member clause kept, got it withheld"
            );
        }
    }

    /// The whole refusal: the envelope and the requirement are the shared ones, the value
    /// half is this service's choice, and a `@pattern` is quoted without its anchors.
    #[test]
    fn a_refusal_states_the_shared_envelope() {
        let rows: [(&str, Violation, &str); 3] = [
            (
                "a withheld id",
                violation("memoryId", ViolationKind::MaxLength(128), Some(&"q".repeat(129))),
                "1 validation error detected: Value at 'memoryId' failed to satisfy \
                 constraint: Member must have length less than or equal to 128",
            ),
            (
                "a quoted cursor",
                violation("nextToken", ViolationKind::MaxLength(4096), Some("AAAA")),
                "1 validation error detected: Value 'AAAA' at 'nextToken' failed to satisfy \
                 constraint: Member must have length less than or equal to 4096",
            ),
            (
                "a quoted ARN outside its expression",
                violation(
                    "resourceArn",
                    ViolationKind::Pattern("^arn:aws:osm:[a-z0-9-]+$".to_string()),
                    Some("arn:aws:osm:?"),
                ),
                "1 validation error detected: Value 'arn:aws:osm:?' at 'resourceArn' failed \
                 to satisfy constraint: Member must satisfy regular expression pattern: \
                 arn:aws:osm:[a-z0-9-]+",
            ),
        ];
        for (case, broken, expected) in rows {
            let refused = stated(&Refusal::Invalid(vec![broken])).expect("a stated refusal");
            assert_eq!(
                refused.code, "ValidationException",
                "case {case:?}: expected ValidationException, got {:?}",
                refused.code
            );
            assert_eq!(
                refused.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
        }
    }

    /// An authentication refusal is not an input-constraint failure: it keeps the
    /// framework's own code and wording.
    #[test]
    fn an_unauthenticated_caller_keeps_the_framework_wording() {
        assert!(
            stated(&Refusal::Unauthenticated).is_none(),
            "case authentication: expected the framework's own wording, got a reworded refusal"
        );
    }
}
