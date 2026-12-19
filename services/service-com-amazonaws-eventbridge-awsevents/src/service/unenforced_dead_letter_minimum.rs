// SPDX-License-Identifier: CC0-1.0

//! The one modelled `@length` MINIMUM this service's front door declares and does not
//! APPLY: the ARN of an event bus's own dead-letter configuration, on the write that TAKES
//! THAT SETTING AWAY.
//!
//! # The rule
//!
//! A bus holds its dead-letter queue as a SETTING, and a write of that setting may take it
//! away: `DeadLetterConfig` carries nothing but the `Arn` of the queue
//! (`smithy_query(query="shape", shape="DeadLetterConfig")`), so a configuration naming no
//! queue states the absence of one. This API is recorded SERVING such a write to an existing
//! bus — the bus is answered with its ARN and its name, and a later read of it reports no
//! dead-letter configuration at all — so the member's modelled minimum of one character is
//! not applied at the position a bus's own configuration sits at, on the UPDATE that states
//! it. What that write MEANS is the handler's: `UpdateEventBus` leaves the bus holding none
//! (`crate::state::request_validation::names_no_dead_letter_queue`), which is the reading it
//! takes of a configuration carrying no `Arn` at all as well — the two spellings of "no
//! queue" are one configuration.
//!
//! The CREATE is not that write: a bus that does not exist yet holds no setting to take
//! away, so an empty `Arn` there is a value that is no ARN rather than the absence of one,
//! and this API is recorded REFUSING it — 400 `ValidationException` in the ARN-format
//! sentence every value of that member that is no ARN earns
//! ([`super::dead_letter_destination`]), the submitted value quoted back as the empty text
//! it was. A create carrying no `Arn` at all breaks no bound and reaches the handler, which
//! reads it as the configuration naming no queue it is, exactly as the update does.
//!
//! Nothing else is relaxed. The member's modelled MAXIMUM still refuses a value past it,
//! in the counted envelope every other broken bound of this surface takes; a value that is
//! no ARN still earns this service's ARN-format sentence; and the same member inside one
//! TARGET of a rule — part of the target being written rather than a setting of a resource —
//! keeps every clause it had.
//!
//! # WHY a seam in front of the walk
//!
//! The framework's centralized walk is deserialize -> validate -> handle, and the validate
//! step enforces every constraint the model declares before a handler runs, so no handler
//! can serve a request a modelled bound has already refused, and `Service::override_refusal`
//! can only reword such a refusal. What this module does is take the empty `Arn` OUT of the
//! body that walk reads ([`without_the_empty_dead_letter_arn`]), which leaves the SAME
//! configuration — one naming no queue — for the handler to read, and hands the rewritten
//! request to the framework's own sequence.
//!
//! Nothing else of the request changes: the path, the method, the headers and every other
//! member travel on, and the handler, every other constraint and the modelled status stay
//! the framework's. A value the bound ADMITS is never touched — the body reaches the walk as
//! it arrived — so this seam is reached only by a request the framework would otherwise
//! refuse. Dropping the bound from the generated input schema instead would not do:
//! `skip_validation` on a member drops every constraint of the member named, so it would
//! drop the maximum this service DOES apply, at every position the member sits at.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::{Violation, ViolationKind};

use super::arn_valued_members::DEAD_LETTER_ARN_PATH;

/// The member of a request that carries an event bus's own dead-letter configuration, as
/// the wire spells it, and the member of that configuration this seam takes out.
const DEAD_LETTER_CONFIG_MEMBER: &str = "DeadLetterConfig";
const ARN_MEMBER: &str = "Arn";

/// The operation that writes a bus's dead-letter setting on a bus that already holds one —
/// the only write that can TAKE IT AWAY, and so the only one the minimum goes unapplied on.
const UPDATE_EVENT_BUS: &str = "UpdateEventBus";

/// Whether `violation` is the one requirement this service does not apply on `operation`:
/// the modelled minimum on the ARN of an EVENT BUS's own dead-letter configuration, which
/// sits at the top level of the request that writes it, on the update that takes that
/// setting away.
///
/// Keyed on the whole path rather than on its last segments, which is what keeps a TARGET's
/// own configuration — `targets.<n>.member.deadLetterConfig.arn` — outside it, on the
/// class of violation, which keeps the member's maximum and every other clause inside it,
/// and on the operation, which keeps the CREATE's own refusal of a value that is no ARN.
pub(super) fn is_unenforced(operation: &str, violation: &Violation) -> bool {
    operation == UPDATE_EVENT_BUS
        && matches!(violation.kind, ViolationKind::MinLength(_))
        && violation.path.eq_ignore_ascii_case(DEAD_LETTER_ARN_PATH)
}

/// The violations of one request this service APPLIES — everything [`is_unenforced`] does
/// not name.
///
/// What a refusal is worded over, so a refusal never states a requirement this service does
/// not apply.
pub(super) fn applied(operation: &str, violations: &[Violation]) -> Vec<Violation> {
    violations
        .iter()
        .filter(|violation| !is_unenforced(operation, violation))
        .cloned()
        .collect()
}

/// `req` with the EMPTY `Arn` of the bus's own dead-letter configuration taken out of its
/// body, or `None` when there is nothing to take or the request cannot be rebuilt.
///
/// `None` covers a body that is no JSON object, one whose `DeadLetterConfig` is no object or
/// carries an `Arn` that is not the empty value, and a request whose body cannot be replayed
/// — each of which is served exactly as it arrived, which for the last is the walk's own
/// refusal of the value the member carries.
pub(super) fn without_the_empty_dead_letter_arn(req: &RtRequest) -> Option<RtRequest> {
    let taken = body_without_the_empty_arn(req.body().bytes()?)?;
    let Some(mut served) = req.try_clone() else {
        // Visible to an operator: this is the one path where the rule above is not applied,
        // so it is traced rather than passing silently as a refusal.
        ::tracing::warn!(
            "an event bus's dead-letter configuration naming no queue was left as the caller \
             sent it: the request cannot be rebuilt"
        );
        return None;
    };
    // A length the client advertised is corrected, so nothing downstream frames the
    // shortened body by the length of the one that arrived.
    if served.headers().get("content-length").is_some() {
        let length = taken.len().to_string();
        let _ = served.headers_mut().try_insert("content-length", length);
    }
    *served.body_mut() = SdkBody::from(taken);
    Some(served)
}

/// `body` with the empty `Arn` removed from the dead-letter configuration it carries, or
/// `None` when it carries no such value — so a request the bound admits is never rebuilt.
///
/// Only the configuration at the TOP LEVEL of the request is read, which is the bus's own:
/// the one a target carries sits inside the target list and keeps every clause it had.
fn body_without_the_empty_arn(body: &[u8]) -> Option<String> {
    let mut object = match ::serde_json::from_slice::<::serde_json::Value>(body).ok()? {
        ::serde_json::Value::Object(object) => object,
        _ => return None,
    };
    let configuration = object.get_mut(DEAD_LETTER_CONFIG_MEMBER)?.as_object_mut()?;
    let empty = configuration
        .get(ARN_MEMBER)
        .and_then(::serde_json::Value::as_str)
        .is_some_and(str::is_empty);
    if !empty {
        return None;
    }
    configuration.remove(ARN_MEMBER);
    Some(::serde_json::Value::Object(object).to_string())
}

#[cfg(test)]
mod tests {
    //! Which requirement this module relaxes, over a SET of positions, classes and
    //! operations, and what it takes out of a body. The rule is driven through real requests
    //! in `tests/all/event_bus_dead_letter_clearance.rs`.

    use super::*;

    /// One violation, as the boundary walk hands it over.
    fn violation(path: &str, kind: ViolationKind, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// Only the bus's own dead-letter ARN, only its minimum and only on the UPDATE goes
    /// unapplied: not the same member's maximum, not the same member inside a target, not the
    /// same member on the create, and no other member.
    #[test]
    fn only_the_buses_own_dead_letter_minimum_is_unapplied() {
        let over_long = "a".repeat(8);
        let rows: [(&str, &str, Violation, bool); 8] = [
            (
                "the bus's own dead-letter ARN, empty, on the update that takes it away",
                UPDATE_EVENT_BUS,
                violation(DEAD_LETTER_ARN_PATH, ViolationKind::MinLength(1), ""),
                true,
            ),
            (
                "the same member, empty, on the create that holds no setting yet",
                "CreateEventBus",
                violation(DEAD_LETTER_ARN_PATH, ViolationKind::MinLength(1), ""),
                false,
            ),
            (
                "the same member's published maximum",
                UPDATE_EVENT_BUS,
                violation(
                    DEAD_LETTER_ARN_PATH,
                    ViolationKind::MaxLength(1600),
                    &over_long,
                ),
                false,
            ),
            (
                "one target's dead-letter ARN, empty",
                "PutTargets",
                violation(
                    "targets.1.member.deadLetterConfig.arn",
                    ViolationKind::MinLength(1),
                    "",
                ),
                false,
            ),
            (
                "the resource a tag read addresses",
                "ListTagsForResource",
                violation("resourceARN", ViolationKind::MinLength(1), ""),
                false,
            ),
            (
                "the target a rule listing names",
                "ListRuleNamesByTarget",
                violation("targetArn", ViolationKind::MinLength(1), ""),
                false,
            ),
            (
                "a target's own ARN",
                "PutTargets",
                violation("targets.1.member.arn", ViolationKind::MinLength(1), ""),
                false,
            ),
            (
                "the configuration structure itself rather than its member",
                UPDATE_EVENT_BUS,
                violation("deadLetterConfig", ViolationKind::MinLength(1), ""),
                false,
            ),
        ];
        for (case, operation, refused, expected) in &rows {
            let actual = is_unenforced(operation, refused);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected is_unenforced == {expected}, got {actual}"
            );
        }

        // What a refusal of an UPDATE is worded over: every violation this service applies,
        // in the order the walk found them.
        let all: Vec<Violation> = rows
            .iter()
            .map(|(_, _, violation, _)| violation.clone())
            .collect();
        let applied_to_update = applied(UPDATE_EVENT_BUS, &all);
        let dropped = all
            .iter()
            .filter(|violation| is_unenforced(UPDATE_EVENT_BUS, violation))
            .count();
        assert_eq!(
            applied_to_update.len(),
            all.len() - dropped,
            "expected only the update's own empty dead-letter ARN to be dropped, got \
             {applied_to_update:?}"
        );
        // And a refusal of the CREATE is worded over every one of them.
        assert_eq!(
            applied("CreateEventBus", &all).len(),
            all.len(),
            "expected the create to apply every requirement"
        );
    }

    /// RULE: the empty `Arn` is taken out of the bus's own configuration and NOTHING else
    /// is, so what the handler reads is the same request with a configuration naming no
    /// queue.
    ///
    /// The rows span the class: the empty value beside other members, a configuration
    /// carrying no `Arn` at all, a queue ARN the bound admits, a value past the maximum, a
    /// configuration that is no object, the same member inside a target, a body carrying no
    /// configuration, and a body that is no JSON object.
    #[test]
    fn only_the_empty_arn_of_the_buses_own_configuration_is_taken_out() {
        // (case, the body as the caller sent it, the body the walk is given)
        let rows: [(&str, &str, Option<&str>); 8] = [
            (
                "the empty ARN beside the bus's name",
                r#"{"Name":"a-bus","DeadLetterConfig":{"Arn":""}}"#,
                Some(r#"{"Name":"a-bus","DeadLetterConfig":{}}"#),
            ),
            (
                "the empty ARN beside another setting",
                r#"{"DeadLetterConfig":{"Arn":""},"Description":"d"}"#,
                Some(r#"{"DeadLetterConfig":{},"Description":"d"}"#),
            ),
            (
                "a configuration carrying no ARN at all",
                r#"{"DeadLetterConfig":{}}"#,
                None,
            ),
            (
                "a queue ARN the bound admits",
                r#"{"DeadLetterConfig":{"Arn":"arn:aws:sqs:us-east-1:000000000000:q"}}"#,
                None,
            ),
            (
                "a configuration that is no object",
                r#"{"DeadLetterConfig":"not-an-object"}"#,
                None,
            ),
            (
                "the same member inside one target",
                r#"{"Targets":[{"DeadLetterConfig":{"Arn":""}}]}"#,
                None,
            ),
            ("a body carrying no configuration", r#"{"Name":"a-bus"}"#, None),
            ("a body that is no JSON object", r#"["a-bus"]"#, None),
        ];
        for (case, sent, expected) in rows {
            let taken = body_without_the_empty_arn(sent.as_bytes());
            match expected {
                Some(expected) => assert_eq!(
                    taken.as_deref(),
                    Some(expected),
                    "case {case:?}: expected the walk to be given {expected}, got {taken:?}"
                ),
                None => assert_eq!(
                    taken, None,
                    "case {case:?}: expected the body to travel as it arrived, got {taken:?}"
                ),
            }
        }
    }
}
