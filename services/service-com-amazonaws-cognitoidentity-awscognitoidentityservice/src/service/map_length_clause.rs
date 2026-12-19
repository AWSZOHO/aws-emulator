// SPDX-License-Identifier: CC0-1.0

//! How a MAP whose values are modelled STRUCTURES is quoted in the clause refusing it for
//! its modelled `@length`.
//!
//! A constraint clause names the value that was rejected, the member path it sat at and the
//! requirement it failed. A `@length` on a map is checked ON THE MEMBER, before the
//! validating walk descends into the entries, so the only rendering the framework has for
//! the rejected value there is a SUMMARY of its size — `<n> entries`
//! (`vendor/smithy-schema-server/src/constraints.rs`) — which is not a value any caller sent
//! and not a rendering AWS emits. AWS quotes the MAP: its entries as `<key>=<value>`, comma
//! separated, in braces.
//!
//! A map of STRINGS is quoted from the request one layer up ([`super::validation`], whose
//! per-operation wrapper reads the entries back through
//! `service_common::submitted_collections::quoting_submitted_maps`): the values are the
//! caller's own text, so the entries are complete there. A map whose VALUE SHAPE is a
//! structure is the gap this layer fills, and the two halves of such an entry come from
//! different places:
//!
//! * the KEY is the caller's own text, read back from the request through the same shared
//!   reader, in the order the service states a map's entries in;
//! * the VALUE is whatever the layer in front of the service prints a modelled structure as,
//!   and that layer prints one as its CLASS and the identity of the object it held it in
//!   ([`printed_value`]) rather than over the members it carries — so a clause about such a
//!   map carries one rendering per entry and nothing of any mapping's own content: the map's
//!   KEYS and its SIZE are the whole of it.
//!
//! Which map members those are, per value shape, is [`VALUE_SHAPES`].
//!
//! Everything else about the refusal stays where it already was: the requirement, the member
//! path, the clause around them, the order the entries are stated in, the envelope over the
//! clauses and the status come from the framework and from [`super::validation`].

use ::service_common::submitted_collections::{in_hashed_entry_order, submitted_map_keys_at};
use ::service_common::validation::{quoted_echo, rendered_map};
use ::service_common::validation_message::{map_entry_count, string_hash};
use ::smithy_server_runtime::{Violation, ViolationKind};
use aws_smithy_runtime_api::http::Request as RtRequest;

/// The package the layer in front of this service prints a modelled shape's class from.
///
/// It is the package of the class THAT LAYER holds the value in rather than the namespace this
/// service's model declares the shape under
/// (`smithy_query(query="shape",shape="RoleMapping")` answers
/// `com.amazonaws.cognitoidentity#RoleMapping`): a refusal quoting such a value names it under
/// this package, so the clause states the class a caller is really answered with. The SIMPLE
/// name is the model's ([`VALUE_SHAPES`]).
const PRINTED_CLASS_PACKAGE: &str = "com.amazonaws.cognito.identity.model";

/// The greatest number of entries one clause quotes.
///
/// A map a clause quotes is one the MODEL bounds, so the entries a clause ever has to state
/// are the declared maximum plus the few past it that make the map over its bound; this
/// ceiling is far above every such maximum this service declares
/// (`tests::every_bounded_structure_map_is_stated` asserts that against the model), so every
/// map the bound is about is quoted in full. Past it the framework's own count summary
/// stands, which is the fail-safe direction and what keeps a request from sizing the message
/// it is refused with: a request may carry any number of entries, and each one renders to
/// more text than it occupied.
const MAX_QUOTED_ENTRIES: usize = 256;

/// Every map member of this service whose values are modelled STRUCTURES and whose map shape
/// declares a `@length` MAXIMUM — the only maps of structures a clause can be asked to quote
/// — as `(member, value shape)`.
///
/// The member is spelled the way a violation path spells one segment (lowerCamel,
/// [`::aws_smithy_schema_server::constraints::path`]) and the shape is the simple name of the
/// shape one value is, which is what the printed class names.
///
/// Derived from the Smithy model that ships beside this crate rather than from the members
/// one recording exercises: `tests::every_bounded_structure_map_is_stated` rebuilds this
/// table from that model and fails when a member is missing from it, carries the wrong value
/// shape, or names a member the model does not declare.
const VALUE_SHAPES: &[(&str, &str)] = &[("roleMappings", "RoleMapping")];

/// `violations` with every clause about a map of modelled STRUCTURES quoting the map `req`
/// carried, where the validating walk stored its own summary of that map's SIZE.
///
/// Every other clause is handed back exactly as it arrived, this layer having nothing to say
/// about it: a clause about a map of strings is quoted from the request by the shared
/// restating one layer up, and one about any other value by the walk's own echo.
#[must_use]
pub(super) fn quoting_printed_map_entries(
    violations: Vec<Violation>,
    req: &RtRequest,
) -> Vec<Violation> {
    let body = req.body().bytes().unwrap_or_default();
    // The body is read at most once per member path asked for, and for at most
    // [`MAX_PARSED_PATHS`] paths, the NEGATIVE answer included — so the parses one refusal
    // performs are bounded by a constant rather than by anything the request chooses.
    let mut read: Vec<(String, Option<Vec<String>>)> = Vec::new();
    violations
        .into_iter()
        .map(|violation| match quoted_map(&violation, body, &mut read) {
            Some(quoted) => Violation {
                value: Some(quoted),
                ..violation
            },
            None => violation,
        })
        .collect()
}

/// The map `violation` is about, as a clause quotes it, or `None` when `violation` is not a
/// length violation of a map of modelled structures this layer can state the entries of.
///
/// The guards are the ones the shared restating of a map of strings states, for the same
/// reasons: the clause has to be a `@length` one whose stored value IS the walk's rendering
/// of a map's size (`service_common::validation_message::map_entry_count`), the member has to
/// be one this layer knows the value shape of, the request has to carry a map at that
/// member's path, and its entry count has to be the one the walk counted — so a clause never
/// quotes a map the caller did not send.
fn quoted_map(
    violation: &Violation,
    body: &[u8],
    read: &mut Vec<(String, Option<Vec<String>>)>,
) -> Option<String> {
    if !matches!(
        violation.kind,
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
    ) {
        return None;
    }
    let entries = map_entry_count(violation.value.as_deref()?)?;
    if entries > MAX_QUOTED_ENTRIES {
        return None;
    }
    let shape = value_shape(&violation.path)?;
    let keys = submitted_keys(&violation.path, body, read)?;
    if keys.len() != entries {
        return None;
    }
    printed_entries(shape, &violation.path, keys)
}

/// The map the request carried at the member path `path`, as a clause quotes a map of
/// modelled STRUCTURES — the keys it sent, each against the printed value — together with
/// those keys, and `None` when `path` names no such map of this service, the body carries no
/// map there, or it carries more entries than one clause quotes.
///
/// The sibling entry point of [`quoted_map`], for the layer that states a clause about such a
/// map's KEYS ([`super::map_key_constraints`]) rather than about its `@length`: the keys are
/// what that rule is decided on, and the rendering beside them is this module's one printed
/// form, so the two clauses about one map quote it identically.
#[must_use]
pub(super) fn quoted_printed_map(path: &str, body: &[u8]) -> Option<(Vec<String>, String)> {
    let shape = value_shape(path)?;
    let steps: Vec<&str> = path.split('.').collect();
    let keys = submitted_map_keys_at(body, &steps)?;
    if keys.len() > MAX_QUOTED_ENTRIES {
        return None;
    }
    let quoted = printed_entries(shape, path, &keys)?;
    Some((keys, quoted))
}

/// `keys` as the value half of a clause about the map of modelled structures at `path`
/// states them: the keys the request sent, in the order this service states a map's entries
/// in, each against the printed value the layer in front of this service holds that entry's
/// value in — so the value is taken from the entry's position in that order and carries
/// nothing of the request.
fn printed_entries(shape: &str, path: &str, keys: &[String]) -> Option<String> {
    let held: Vec<(String, String)> = keys
        .iter()
        .map(|key| (key.clone(), String::new()))
        .collect();
    let ordered = in_hashed_entry_order(&held)?;
    let printed: Vec<String> = (1..=ordered.len())
        .map(|position| printed_value(shape, path, position))
        .collect();
    let stated: Vec<(&str, &str)> = ordered
        .iter()
        .zip(&printed)
        .map(|((key, _), value)| (*key, value.as_str()))
        .collect();
    Some(quoted_echo(&rendered_map(&stated)).into_owned())
}

/// The most distinct member paths ONE refusal reads the body for.
///
/// The parse count has to be bounded by the MODEL and not by the request, and a clause's
/// member path is not always the model's: a constraint broken by one of a map's VALUES is
/// reported at `<map member>.<key>`, where the key is the caller's own text, so a request can
/// present a path whose last segment reads as a member of the table above. This is that bound
/// — well above the map members this service's inputs declare, and a constant — so a refusal
/// reads the body a fixed number of times whatever a request chooses. A path past it is
/// answered as a member no map was found at, which keeps the validating walk's own rendering.
const MAX_PARSED_PATHS: usize = 8;

/// The keys the request carried at the member path `path` names, read at most once per path
/// however many clauses ask for it — the negative answer included — and `None` for every path
/// past [`MAX_PARSED_PATHS`], without reading the body again.
///
/// `path` is the member path the clause is stated at, so a map declared on a nested structure
/// member is read at the dotted path it is reported under and a top-level one at its own
/// name, exactly as the shared restating of a map of strings reads one.
fn submitted_keys<'r>(
    path: &str,
    body: &[u8],
    read: &'r mut Vec<(String, Option<Vec<String>>)>,
) -> Option<&'r [String]> {
    if !read.iter().any(|(named, _)| named == path) {
        if read.len() >= MAX_PARSED_PATHS {
            return None;
        }
        let steps: Vec<&str> = path.split('.').collect();
        read.push((path.to_string(), submitted_map_keys_at(body, &steps)));
    }
    read.iter()
        .find(|(named, _)| named == path)
        .and_then(|(_, keys)| keys.as_deref())
}

/// The shape the values of the map member at `path` are, when it is one this layer knows the
/// value shape of ([`VALUE_SHAPES`]).
///
/// Looked up by the LAST segment of the path, which is the member the clause is about: a map
/// declared on a nested structure is reported under the member chain that reaches it, and the
/// member is what names the value shape.
fn value_shape(path: &str) -> Option<&'static str> {
    let member = path.rsplit('.').next()?;
    VALUE_SHAPES
        .iter()
        .find(|(declared, _)| *declared == member)
        .map(|(_, shape)| *shape)
}

/// One value of a map of modelled structures, as the layer in front of this service prints
/// it: the value's class, then the identity of the object the layer held it in.
///
/// The printed form carries nothing of the value's own content — a modelled shape that states
/// no rendering of itself prints as its class and its object identity — so the mapping behind
/// an entry is not recoverable from it and is not part of it. The identity is a handle on an
/// object of ONE run: it is stated here from the member and the position the entry sat at in
/// the order the clause states, so one request is answered the same way twice and nothing of
/// the request's own values reaches it.
fn printed_value(shape: &str, path: &str, position: usize) -> String {
    let identity = string_hash(&format!("{path}.{position}"));
    format!("{PRINTED_CLASS_PACKAGE}.{shape}@{identity:x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: it is megabytes of JSON that no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-cognitoidentity-awscognitoidentityservice.json"
    );

    /// One violation, as the validating walk records one.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: value.map(str::to_owned),
            sensitive: false,
        }
    }

    /// A request carrying `body`.
    fn request(body: &'static str) -> RtRequest {
        RtRequest::new(::aws_smithy_types::body::SdkBody::from(body))
    }

    /// The simple name of a Smithy shape id (`com.amazonaws.cognitoidentity#RoleMapping` ->
    /// `RoleMapping`).
    fn simple_name(shape_id: &str) -> &str {
        shape_id.rsplit('#').next().unwrap_or(shape_id)
    }

    /// Every `(member, value shape, declared maximum)` the MODEL declares a bounded structure
    /// map at: a structure member whose target is a map with a `@length` maximum whose own
    /// value targets a structure.
    fn bounded_structure_maps(
        model: &serde_json::Value,
    ) -> std::collections::BTreeSet<(String, String, i64)> {
        let shapes = model["shapes"]
            .as_object()
            .expect("the model declares shapes");
        let mut stated = std::collections::BTreeSet::new();
        for shape in shapes.values() {
            if shape["type"] != "structure" {
                continue;
            }
            let Some(members) = shape["members"].as_object() else {
                continue;
            };
            for (member, declared) in members {
                let Some(target) = declared["target"].as_str() else {
                    continue;
                };
                let Some(map) = shapes.get(target) else {
                    continue;
                };
                if map["type"] != "map" {
                    continue;
                }
                let Some(maximum) = map["traits"]["smithy.api#length"]["max"].as_i64() else {
                    continue;
                };
                let Some(value) = map["value"]["target"].as_str() else {
                    continue;
                };
                if shapes
                    .get(value)
                    .is_none_or(|value| value["type"] != "structure")
                {
                    continue;
                }
                stated.insert((
                    ::aws_smithy_schema_server::constraints::path::member(member),
                    simple_name(value).to_owned(),
                    maximum,
                ));
            }
        }
        stated
    }

    /// RULE applied to the whole model: every bounded map of modelled structures this service
    /// declares has its value shape stated, nothing else is, and the ceiling one clause
    /// quotes up to is above every maximum those maps declare — so a clause about a map the
    /// model bounds quotes it in full.
    ///
    /// The pairs come from the MODEL rather than from a second hand list, so a member added
    /// to the model fails here instead of silently answering a clause with the framework's
    /// count summary in it.
    #[test]
    fn every_bounded_structure_map_is_stated() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let declared = bounded_structure_maps(&model);
        let stated: std::collections::BTreeSet<(String, String)> = VALUE_SHAPES
            .iter()
            .map(|(member, shape)| ((*member).to_owned(), (*shape).to_owned()))
            .collect();
        let members: std::collections::BTreeSet<(String, String)> = declared
            .iter()
            .map(|(member, shape, _)| (member.clone(), shape.clone()))
            .collect();
        assert_eq!(
            stated, members,
            "case \"the model's bounded structure maps\": expected {members:?}, got {stated:?}"
        );
        for (member, shape, maximum) in &declared {
            assert!(
                i64::try_from(MAX_QUOTED_ENTRIES).is_ok_and(|ceiling| ceiling > *maximum),
                "case {member:?}: the ceiling {MAX_QUOTED_ENTRIES} must be above the declared \
                 maximum {maximum} of a map of {shape}"
            );
        }
    }

    /// RULE: a length clause about a map of modelled structures quotes the map the request
    /// carried — one entry per key it sent, each printed as the value's class and object
    /// identity — and every other violation is handed on untouched.
    ///
    /// The rows differ along what the rule generalises over: the bound that was broken
    /// (minimum, maximum), the entry count, a count the request does not match, a count past
    /// the ceiling one clause quotes up to, a map member this layer states no value shape
    /// for, a member the body carries no map at, and the constraint class of a clause that is
    /// not a map's length at all.
    #[test]
    fn a_map_length_clause_quotes_the_keys_the_request_sent() {
        let eleven: Vec<String> = (0..11).map(|entry| format!("provider{entry}")).collect();
        let body: &'static str = r#"{
            "IdentityPoolId": "us-east-1:00000000-0000-0000-0000-000000000000",
            "Roles": {},
            "RoleMappings": {
                "provider0": {"Type": "Token", "AmbiguousRoleResolution": "Deny"},
                "provider1": {"Type": "Token", "AmbiguousRoleResolution": "Deny"},
                "provider2": {"Type": "Token", "AmbiguousRoleResolution": "Deny"},
                "provider3": {"Type": "Token", "AmbiguousRoleResolution": "Deny"},
                "provider4": {"Type": "Token", "AmbiguousRoleResolution": "Deny"},
                "provider5": {"Type": "Token", "AmbiguousRoleResolution": "Deny"},
                "provider6": {"Type": "Token", "AmbiguousRoleResolution": "Deny"},
                "provider7": {"Type": "Token", "AmbiguousRoleResolution": "Deny"},
                "provider8": {"Type": "Token", "AmbiguousRoleResolution": "Deny"},
                "provider9": {"Type": "Token", "AmbiguousRoleResolution": "Deny"},
                "provider10": {"Type": "Token", "AmbiguousRoleResolution": "Deny"}
            }
        }"#;
        let past_the_ceiling = format!("{} entries", MAX_QUOTED_ENTRIES + 1);
        let rows: Vec<(&str, Violation, Option<&[String]>)> = vec![
            (
                "a bounded structure map one entry over its maximum",
                violation(
                    "roleMappings",
                    ViolationKind::MaxLength(10),
                    Some("11 entries"),
                ),
                Some(&eleven),
            ),
            (
                "the same map stated for a minimum it broke",
                violation(
                    "roleMappings",
                    ViolationKind::MinLength(20),
                    Some("11 entries"),
                ),
                Some(&eleven),
            ),
            (
                "a count the request does not carry",
                violation(
                    "roleMappings",
                    ViolationKind::MaxLength(10),
                    Some("12 entries"),
                ),
                None,
            ),
            (
                "a map past the ceiling one clause quotes",
                violation(
                    "roleMappings",
                    ViolationKind::MaxLength(10),
                    Some(past_the_ceiling.as_str()),
                ),
                None,
            ),
            (
                "a map of strings, whose entries this layer does not state",
                violation("roles", ViolationKind::MaxLength(2), Some("3 entries")),
                None,
            ),
            (
                "a member the body carries no map at",
                violation(
                    "identityPoolId",
                    ViolationKind::MaxLength(55),
                    Some("11 entries"),
                ),
                None,
            ),
            (
                "the member named under a path the body does not nest",
                violation(
                    "other.roleMappings",
                    ViolationKind::MaxLength(10),
                    Some("11 entries"),
                ),
                None,
            ),
            (
                "a value outside its pattern",
                violation(
                    "identityPoolId",
                    ViolationKind::Pattern("[0-9a-f-]+".to_owned()),
                    Some("nope"),
                ),
                None,
            ),
        ];
        for (case, offence, keys) in rows {
            let stated = quoting_printed_map_entries(vec![offence.clone()], &request(body));
            let stated = stated
                .first()
                .unwrap_or_else(|| panic!("case {case:?}: one clause in, one clause out"));
            let Some(keys) = keys else {
                assert_eq!(
                    stated.value, offence.value,
                    "case {case:?}: expected the clause untouched, got {stated:?}"
                );
                continue;
            };
            let value = stated
                .value
                .as_deref()
                .unwrap_or_else(|| panic!("case {case:?}: a map is quoted"));
            let inner = value
                .strip_prefix('{')
                .and_then(|value| value.strip_suffix('}'))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a quoted map is braced, got {value:?}")
                });
            let mut stated_keys: Vec<&str> = Vec::new();
            for entry in inner.split(", ") {
                let (key, printed) = entry
                    .split_once('=')
                    .unwrap_or_else(|| panic!("case {case:?}: an entry is key=value, got {entry:?}"));
                assert!(
                    printed.starts_with(&format!("{PRINTED_CLASS_PACKAGE}.")),
                    "case {case:?}: expected a printed class, got {printed:?}"
                );
                stated_keys.push(key);
            }
            stated_keys.sort_unstable();
            let mut expected: Vec<&str> = keys.iter().map(String::as_str).collect();
            expected.sort_unstable();
            assert_eq!(
                stated_keys, expected,
                "case {case:?}: expected the keys the request sent, got {value:?}"
            );
        }
    }

    /// RULE: one refusal reads the body for at most [`MAX_PARSED_PATHS`] distinct member
    /// paths, however many clauses ask — a clause stated at `<map member>.<key>` carries the
    /// CALLER's own text in its last step, so the path count is not the model's.
    #[test]
    fn one_refusal_reads_the_body_for_a_bounded_number_of_paths() {
        let mut read: Vec<(String, Option<Vec<String>>)> = Vec::new();
        let body = br#"{"RoleMappings":{"a":{"Type":"Token"}}}"#;

        // The path the body does carry a map at is answered, and answered again without
        // spending a second read.
        for asked in 1..=3 {
            assert!(
                submitted_keys("roleMappings", body, &mut read).is_some(),
                "read {asked}: the member carrying a map must be read back"
            );
        }
        assert_eq!(
            read.len(),
            1,
            "one member path must spend one read however often it is asked for, got {}",
            read.len()
        );

        // Every path a caller could shape spends at most the rest of the budget: past it
        // nothing is read and nothing is kept.
        for index in 0..100 {
            let path = format!("principalTags.key-{index}.roleMappings");
            assert!(
                submitted_keys(&path, body, &mut read).is_none(),
                "path {index}: a caller-shaped path carries no map"
            );
        }
        assert_eq!(
            read.len(),
            MAX_PARSED_PATHS,
            "at most one remembered answer per read, got {}",
            read.len()
        );
    }
}
