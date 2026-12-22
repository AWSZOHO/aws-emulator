// SPDX-License-Identifier: CC0-1.0

//! WHAT a RAW-EVENTS target's parameters have to state: the metadata keys the member admits,
//! and the event body such a target cannot be invoked without.
//!
//! `Target$EventBridgePutRawEventsParameters` is "the templated target type for the
//! EventBridge event bus v2 `PutRawEvents` API operation"
//! (`smithy_query(query="shape", shape="com.amazonaws.scheduler#Target")`), and that call
//! publishes the event BODY a schedule states in `Target$Input` under the metadata the block
//! carries. Two requirements follow, neither of them reachable by a walk over one member:
//!
//! * the block's `Metadata` is a map whose KEY shape declares a `@length` of 1..128 and a
//!   `@pattern` ("keys must be 1-128 characters and must not contain `/`",
//!   `EventBridgePutRawEventsParameters$Metadata`; the bounds and the expression are
//!   `EventBridgeMetadataKey`'s, `smithy_query(query="shape",
//!   shape="com.amazonaws.scheduler#EventBridgeMetadataMap")`). A map's key is a PATH SEGMENT
//!   to the walk that validates a request ahead of a handler, never a constrained leaf, so no
//!   layer before this one applies what the key shape declares and a key outside it would be
//!   stored for a call that could never carry it. The constraint is therefore applied here,
//!   over the request the write states, and worded as the walk would have worded it
//!   ([`metadata_key_violation`]);
//! * the event the call publishes is the payload `Target$Input` carries, so a target that
//!   states the block and no payload describes a publication with no event in it. The model
//!   marks neither member `@required` — the requirement is `Input`'s ONLY on a target of this
//!   kind — so it is this service's own cross-member check, stated in the sentence this
//!   service already states for parameters a target requires and a write leaves out
//!   ([`super::queue_target::parameters_must_be_specified`]).
//!
//! One concern, shared by the two operations that WRITE a schedule (`CreateSchedule` and
//! `UpdateSchedule`): both carry `Target`, so an update cannot move a stored schedule onto
//! metadata or a body a create would have refused, and a refused update leaves what is stored
//! untouched. WHETHER a target may carry this block at all — the block's own API operation and
//! the target's ARN naming the same service — is the rule beside this one
//! ([`super::target_parameters`]), which both operations apply first.
//!
//! The refusal is the 400 `ValidationException` the whole write surface takes for a request it
//! will not store. The key constraint is stated FIRST, because it is a constraint the model
//! declares on a member the request carries and such a constraint is answered before a rule
//! about two members together.

use ::std::collections::HashMap;

use ::service_common::validation::rendered_map_in_key_order;
use ::service_common::validation_message::map_key_refusal_quoting;

use crate::ops::types::Target;

/// The member path a clause about those metadata names them by: the dotted lowerCamel path
/// the validating walk reports a member of `Target$EventBridgePutRawEventsParameters` at.
const METADATA_MEMBER_PATH: &str = "target.eventBridgePutRawEventsParameters.metadata";

/// The `@length` bounds `EventBridgeMetadataKey` declares, which is the shape the map's keys
/// target (`smithy_query(query="shape",
/// shape="com.amazonaws.scheduler#EventBridgeMetadataMap")`).
const METADATA_KEY_MIN_LENGTH: i64 = 1;
const METADATA_KEY_MAX_LENGTH: i64 = 128;

/// The `@pattern` that same key shape declares, as the model writes it. It is rendered into a
/// clause the way this service renders every reported expression
/// ([`crate::service::validation::as_printed_expression`]) and matched as written.
const METADATA_KEY_PATTERN: &str = "^[^/]+$";

/// [`METADATA_KEY_PATTERN`] compiled ONCE, by the engine this crate already applies a
/// modelled expression with (`fancy_regex`, see [`super::event_bridge_target`]), or `None`
/// for an expression it cannot compile.
static METADATA_KEY_EXPRESSION: ::std::sync::LazyLock<Option<::fancy_regex::Regex>> =
    ::std::sync::LazyLock::new(|| ::fancy_regex::Regex::new(METADATA_KEY_PATTERN).ok());

/// `Target`'s own member name for the event body such a target publishes, as the API spells
/// it and as a caller wrote it in the request.
const INPUT_MEMBER: &str = "Input";

/// Whether `key` satisfies the expression its shape declares, read over the MODEL's own text.
///
/// An expression nothing could compile is treated as satisfied, which is what the request
/// boundary does with a pattern it cannot compile: a value is never refused for an expression
/// that was never evaluated.
fn key_matches(key: &str) -> bool {
    METADATA_KEY_EXPRESSION
        .as_ref()
        .is_none_or(|compiled| compiled.is_match(key).unwrap_or(true))
}

/// Whether `key` is outside what the key shape declares: its `@length` bounds, counted in
/// CHARACTERS as `@length` counts a string, or its `@pattern`.
fn key_is_outside_its_shape(key: &str) -> bool {
    let length = i64::try_from(key.chars().count()).unwrap_or(i64::MAX);
    !(METADATA_KEY_MIN_LENGTH..=METADATA_KEY_MAX_LENGTH).contains(&length) || !key_matches(key)
}

/// Refuse a metadata map holding a key outside what the key shape declares; `None` for a map
/// whose every key satisfies it.
///
/// ONE clause however many keys are outside it: the clause names the member, the map the
/// request carried and what a key of it has to satisfy — the same sentence for every offending
/// key — so one offending map is one validation error. The map is quoted in KEY order
/// (`service_common::validation::rendered_map_in_key_order`, the one rendering of a submitted
/// map a handler holding the built input can state), and a map too large for one clause to
/// carry leaves the clause stating the member and the requirement alone.
fn metadata_key_violation(metadata: &HashMap<String, String>) -> Option<String> {
    if !metadata.keys().any(|key| key_is_outside_its_shape(key)) {
        return None;
    }
    let entries: Vec<(&str, String)> = metadata
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect();
    let quoted = rendered_map_in_key_order(&entries);
    Some(map_key_refusal_quoting(
        METADATA_MEMBER_PATH,
        quoted.as_deref(),
        METADATA_KEY_MIN_LENGTH,
        METADATA_KEY_MAX_LENGTH,
        Some(&crate::service::validation::as_printed_expression(
            METADATA_KEY_PATTERN,
        )),
    ))
}

/// Refuse a target whose raw-events parameters are outside what this service takes: a
/// `Metadata` key outside the key shape's own constraints, and a target of this kind stating
/// no `Target$Input` at all. `None` for every target that states no such parameters.
pub(crate) fn raw_events_target_violation(target: &Target) -> Option<String> {
    let parameters = target.event_bridge_put_raw_events_parameters.as_ref()?;
    if let Some(metadata) = parameters.metadata.as_ref() {
        if let Some(message) = metadata_key_violation(metadata) {
            return Some(message);
        }
    }
    // A payload of no bytes is a payload the member's own `@length` already refuses, so a
    // target states a body exactly when it carries one with something in it.
    target
        .input
        .as_deref()
        .is_none_or(str::is_empty)
        .then(|| super::queue_target::parameters_must_be_specified(INPUT_MEMBER))
}

#[cfg(test)]
mod tests {
    //! The rules this module owns, over a SET of maps and a SET of targets rather than the one
    //! recorded request. The same rules are driven through real requests, on both operations
    //! that write a schedule, in `tests/all/raw_events_target_parameters.rs`.

    use super::*;
    use crate::ops::types::EventBridgePutRawEventsParameters;

    /// The event bus every row's target names: a raw-events target publishes onto one.
    const BUS: &str = "arn:aws:events:eu-west-2:000000000000:event-bus/orders";

    /// A raw-events target carrying `metadata` and the payload `input`.
    fn raw_events_target(
        metadata: Option<HashMap<String, String>>,
        input: Option<&str>,
    ) -> Target {
        Target {
            arn: BUS.to_string(),
            role_arn: "arn:aws:iam::000000000000:role/r".to_string(),
            input: input.map(ToString::to_string),
            event_bridge_put_raw_events_parameters: Some(EventBridgePutRawEventsParameters {
                metadata,
            }),
            ..Target::default()
        }
    }

    /// One metadata entry.
    fn entry(key: &str, value: &str) -> HashMap<String, String> {
        HashMap::from([(key.to_string(), value.to_string())])
    }

    /// RULE: a key is admitted exactly where it satisfies the `@length` bounds and the
    /// `@pattern` its shape declares, and a key outside either earns the clause the walk would
    /// have stated.
    ///
    /// The rows differ along the key's LENGTH (either side of each published bound), along
    /// where in the key the excluded character stands, along the characters it is spelled with
    /// (multi-byte, since `@length` counts characters), and along how many entries the map
    /// carries beside the offending one.
    #[test]
    fn a_metadata_key_is_admitted_exactly_where_its_shape_admits_it() {
        // (case, the map, whether the key constraint refuses it)
        type KeyRow = (String, HashMap<String, String>, bool);
        let rows: Vec<KeyRow> = vec![
            ("no metadata at all".to_string(), HashMap::new(), false),
            ("a one-character key".to_string(), entry("t", "west"), false),
            (
                "a key carrying a dot, which the expression admits".to_string(),
                entry("tenant.region", "west"),
                false,
            ),
            (
                "a key at the maximum length".to_string(),
                entry(&"m".repeat(METADATA_KEY_MAX_LENGTH as usize), "edge"),
                false,
            ),
            (
                "a key one past the maximum length".to_string(),
                entry(&"m".repeat(METADATA_KEY_MAX_LENGTH as usize + 1), "edge"),
                true,
            ),
            (
                "a key of no characters at all".to_string(),
                entry("", "west"),
                true,
            ),
            (
                "a key carrying the excluded character".to_string(),
                entry("tenant/region", "west"),
                true,
            ),
            (
                "a key opening with the excluded character".to_string(),
                entry("/tenant", "west"),
                true,
            ),
            (
                "a key that is nothing but the excluded character".to_string(),
                entry("/", "west"),
                true,
            ),
            (
                "the maximum length in multi-byte characters".to_string(),
                entry(&"é".repeat(METADATA_KEY_MAX_LENGTH as usize), "edge"),
                false,
            ),
            (
                "one multi-byte character past the maximum".to_string(),
                entry(&"é".repeat(METADATA_KEY_MAX_LENGTH as usize + 1), "edge"),
                true,
            ),
            (
                "an offending key beside admitted ones".to_string(),
                HashMap::from([
                    ("tenant".to_string(), "acme".to_string()),
                    ("team/blue".to_string(), "east".to_string()),
                    ("lane".to_string(), "blue".to_string()),
                ]),
                true,
            ),
        ];

        for (case, metadata, refused) in rows {
            let stated =
                raw_events_target_violation(&raw_events_target(Some(metadata.clone()), Some("{}")));
            assert_eq!(
                stated.is_some(),
                refused,
                "case {case:?}: expected refused={refused} for {metadata:?}, got {stated:?}"
            );
            if refused {
                let stated = stated.unwrap_or_default();
                assert!(
                    stated.contains(METADATA_MEMBER_PATH)
                        && stated.contains("Map keys must satisfy constraint"),
                    "case {case:?}: expected the key clause stated at \
                     {METADATA_MEMBER_PATH:?}, got {stated:?}"
                );
            }
        }
    }

    /// RULE: the clause states the member, the map the request carried, and the whole
    /// constraint set a key of that member has to satisfy — the sentence the validating walk
    /// would have stated, under its own counted envelope.
    #[test]
    fn the_clause_states_the_map_and_what_a_key_must_satisfy() {
        let metadata = entry("tenant/region", "west");
        let stated = metadata_key_violation(&metadata);
        let expected = format!(
            "1 validation error detected: Value '{{tenant/region=west}}' at \
             '{METADATA_MEMBER_PATH}' failed to satisfy constraint: Map keys must satisfy \
             constraint: [Member must have length less than or equal to \
             {METADATA_KEY_MAX_LENGTH}, Member must have length greater than or equal to \
             {METADATA_KEY_MIN_LENGTH}, Member must satisfy regular expression pattern: [^/]+]"
        );
        assert_eq!(
            stated.as_deref(),
            Some(expected.as_str()),
            "case \"a key carrying the excluded character\": expected {expected:?}, got \
             {stated:?}"
        );
    }

    /// RULE: a target of this kind states the event body it publishes, so one carrying no
    /// `Input` is refused and one carrying any payload at all is not — and a target stating no
    /// raw-events parameters is subject to neither rule, whatever it carries.
    #[test]
    fn a_raw_events_target_states_the_body_it_publishes() {
        // (case, the payload the target states, whether it is refused for stating none)
        let payloads: [(&str, Option<&str>, bool); 5] = [
            ("no payload at all", None, true),
            ("a payload of no bytes", Some(""), true),
            ("a JSON object", Some("{\"order\":7}"), false),
            ("a JSON array", Some("[1,2]"), false),
            ("free text", Some("nightly"), false),
        ];
        let expected_refusal = super::super::queue_target::parameters_must_be_specified(INPUT_MEMBER);
        for (case, input, refused) in payloads {
            let stated =
                raw_events_target_violation(&raw_events_target(Some(entry("lane", "blue")), input));
            let expected = refused.then(|| expected_refusal.clone());
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            // ...and the same payload on a target of another kind states nothing about it:
            // the requirement is this block's.
            let other = Target {
                arn: BUS.to_string(),
                role_arn: "arn:aws:iam::000000000000:role/r".to_string(),
                input: input.map(ToString::to_string),
                ..Target::default()
            };
            let stated = raw_events_target_violation(&other);
            assert!(
                stated.is_none(),
                "case {case:?}: expected a target stating no raw-events parameters admitted, \
                 got {stated:?}"
            );
        }
    }

    /// RULE: the metadata constraint is answered BEFORE the rule about the two members
    /// together, because it is a constraint the model declares on a member the request
    /// carries.
    #[test]
    fn the_key_constraint_is_stated_ahead_of_the_missing_body() {
        let metadata = entry("team/blue", "east");
        let stated = raw_events_target_violation(&raw_events_target(Some(metadata.clone()), None));
        let expected = metadata_key_violation(&metadata);
        assert_eq!(
            stated, expected,
            "case \"an offending key on a target stating no body\": expected {expected:?}, got \
             {stated:?}"
        );
    }
}
