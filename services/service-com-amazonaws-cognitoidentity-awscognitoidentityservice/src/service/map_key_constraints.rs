// SPDX-License-Identifier: CC0-1.0

//! The one modelled constraint class the validating walk ahead of a handler never reports:
//! the constraints a MAP's KEY SHAPE declares.
//!
//! The framework's constraint walk treats a map's key as a PATH SEGMENT rather than as a
//! constrained leaf — codegen captures the element/value shape's constraints on a collection
//! member and nothing of the key's (`vendor/smithy-macros/src/lib.rs`) — so a key outside the
//! bounds its key shape states reaches a handler unrefused. AWS applies it with every other
//! modelled constraint of the request: a key outside its shape's bounds is refused with HTTP
//! 400 `ValidationException` before the operation runs, and the clause about it is counted in
//! the SAME envelope as every clause the walk itself found, because AWS counts all the
//! violations of one request together.
//!
//! That is why the rule lives HERE, in the constraint layer every operation of this service
//! is served behind ([`super::validation::QuotingSubmittedValues`]), and not in each handler:
//!
//! * a request whose map also breaks a constraint the WALK reports — the map's own `@length`,
//!   say — is refused by the walk before any handler runs, so a handler could never add its
//!   clause to that refusal and the envelope would undercount;
//! * the refusal is a property of the request rather than of the resource it addresses, so it
//!   is answered before the pool is looked up, before the caller's grant is read and before a
//!   login is verified — which is the order AWS admits a request in.
//!
//! WHAT a key has to satisfy is read from this service's model, held as data
//! ([`KEY_CONSTRAINED_MAPS`]) because the generated schemas carry no key constraints at all:
//! `tests::every_key_constrained_map_is_stated` rebuilds the table from the model that ships
//! beside this crate and fails when a map member is missing from it, carries the wrong
//! bounds, or names a member the model does not declare.
//!
//! Nothing of the WORDING is this module's: the clause, the bracketed requirement list and
//! the sentence for each requirement are the shared ones
//! (`service_common::validation_message::map_key_clause_quoting`, over the framework's own
//! requirement sentences), the value half is the map the request carried rendered as every
//! clause of this service renders one ([`crate::state::rendered_map`], and
//! [`super::map_length_clause`] for the one map whose values are modelled structures), with
//! the shared withholding marker (`service_common::validation::WITHHELD_VALUE`) in place of a
//! value the model marks `@sensitive`, and the envelope that counts the clauses is the
//! framework's ([`super::validation`]).

use ::service_common::submitted_collections::submitted_map_entries_at;
use ::service_common::validation::{quoted_echo_up_to, unanchored, WITHHELD_VALUE};
use ::service_common::validation_message::map_key_clause_quoting;
use aws_smithy_runtime_api::http::Request as RtRequest;

/// One map member of one operation of this service, with the constraints its KEY SHAPE
/// declares.
///
/// The operation is named as the model names it and the routing table keys it, and the
/// member as a validation path spells one segment (lowerCamel), so a clause stated here names
/// the member exactly as a clause the walk states does.
#[derive(Debug)]
struct KeyConstrainedMap {
    /// The operation whose input declares the member.
    operation: &'static str,
    /// The member path the map sits at, which the clause is stated at.
    member: &'static str,
    /// The key shape's declared `@length`, as `(min, max)`.
    key_length: (usize, usize),
    /// The key shape's declared `@pattern`, as the MODEL writes it, and `None` for a key
    /// shape that declares none.
    key_pattern: Option<&'static str>,
    /// Whether the map's VALUE shape is one the model marks `@sensitive`, so the clause
    /// states the marker in place of each value rather than the value itself
    /// ([`quoted_submitted_map`]).
    withholds_values: bool,
}

/// The MODELLED `@pattern` of `RoleType`, the key shape of `RolesMap`
/// (`smithy_query(query="shape",shape="RolesMap,RoleType")`) — the one key shape of this
/// model that declares an expression at all.
const ROLE_TYPE_PATTERN: &str = crate::state::pool_configuration::ROLE_TYPE_PATTERN;

/// Every map member of every operation of this service whose KEY SHAPE declares a
/// constraint, with the bounds and the expression that shape states.
///
/// Four key shapes, each `length 1..128`
/// (`smithy_query(query="shape",shape="TagKeysType,PrincipalTagID,IdentityProviderName,RoleType")`):
/// `TagKeysType` for a tag map, `PrincipalTagID` for a principal-tag map,
/// `IdentityProviderName` for a provider-keyed map, and `RoleType` for the role map, which
/// alone also declares [`ROLE_TYPE_PATTERN`]. One of them, `LoginsMap`, carries VALUES the
/// model marks `@sensitive` (`IdentityProviderToken`, the caller's own bearer credential at
/// its identity provider), which a clause states the withholding marker for.
///
/// Rebuilt from the model by `tests::every_key_constrained_map_is_stated`, so a member the
/// model declares and this table does not is a failing test rather than an admitted request.
const KEY_CONSTRAINED_MAPS: &[KeyConstrainedMap] = &[
    KeyConstrainedMap {
        operation: "CreateIdentityPool",
        member: "supportedLoginProviders",
        key_length: (1, 128),
        key_pattern: None,
        withholds_values: false,
    },
    KeyConstrainedMap {
        operation: "CreateIdentityPool",
        member: "identityPoolTags",
        key_length: (1, 128),
        key_pattern: None,
        withholds_values: false,
    },
    KeyConstrainedMap {
        operation: "GetCredentialsForIdentity",
        member: "logins",
        key_length: (1, 128),
        key_pattern: None,
        withholds_values: true,
    },
    KeyConstrainedMap {
        operation: "GetId",
        member: "logins",
        key_length: (1, 128),
        key_pattern: None,
        withholds_values: true,
    },
    KeyConstrainedMap {
        operation: "GetOpenIdToken",
        member: "logins",
        key_length: (1, 128),
        key_pattern: None,
        withholds_values: true,
    },
    KeyConstrainedMap {
        operation: "GetOpenIdTokenForDeveloperIdentity",
        member: "logins",
        key_length: (1, 128),
        key_pattern: None,
        withholds_values: true,
    },
    KeyConstrainedMap {
        operation: "GetOpenIdTokenForDeveloperIdentity",
        member: "principalTags",
        key_length: (1, 128),
        key_pattern: None,
        withholds_values: false,
    },
    KeyConstrainedMap {
        operation: "SetIdentityPoolRoles",
        member: "roles",
        key_length: (1, 128),
        key_pattern: Some(ROLE_TYPE_PATTERN),
        withholds_values: false,
    },
    KeyConstrainedMap {
        operation: "SetIdentityPoolRoles",
        member: "roleMappings",
        key_length: (1, 128),
        key_pattern: None,
        withholds_values: false,
    },
    KeyConstrainedMap {
        operation: "SetPrincipalTagAttributeMap",
        member: "principalTags",
        key_length: (1, 128),
        key_pattern: None,
        withholds_values: false,
    },
    KeyConstrainedMap {
        operation: "TagResource",
        member: "tags",
        key_length: (1, 128),
        key_pattern: None,
        withholds_values: false,
    },
    KeyConstrainedMap {
        operation: "UnlinkIdentity",
        member: "logins",
        key_length: (1, 128),
        key_pattern: None,
        withholds_values: true,
    },
    KeyConstrainedMap {
        operation: "UpdateIdentityPool",
        member: "supportedLoginProviders",
        key_length: (1, 128),
        key_pattern: None,
        withholds_values: false,
    },
    KeyConstrainedMap {
        operation: "UpdateIdentityPool",
        member: "identityPoolTags",
        key_length: (1, 128),
        key_pattern: None,
        withholds_values: false,
    },
];

/// One clause per map member of `operation` whose KEY SHAPE's constraints the request broke,
/// in the order [`KEY_CONSTRAINED_MAPS`] declares them — which is the order this service's
/// model declares the members in.
///
/// A member fails one constraint ONCE: the value a clause is about is the MEMBER's own, so a
/// map carrying several keys outside the bounds earns one clause rather than one per key, and
/// the requirement half lists everything a key of that map has to satisfy rather than only
/// what this request broke.
///
/// Empty for a request whose maps are within their bounds, for one carrying none of them, and
/// for a body no reader of the two wire forms can read a map out of — the fail-safe
/// direction, in which the operation's own refusals stand.
#[must_use]
pub(super) fn refused_map_key_clauses(operation: &str, req: &RtRequest) -> Vec<String> {
    let body = req.body().bytes().unwrap_or_default();
    KEY_CONSTRAINED_MAPS
        .iter()
        .filter(|declared| declared.operation == operation)
        .filter_map(|declared| refused_clause(declared, body))
        .collect()
}

/// The clause the map at `declared`'s member earns, or `None` when the request carried no
/// such map or every key of it satisfies the key shape's constraints.
fn refused_clause(declared: &KeyConstrainedMap, body: &[u8]) -> Option<String> {
    let quoted = quoted_submitted_map(declared, body)?;
    if quoted.keys.iter().all(|key| satisfies_key_shape(declared, key)) {
        return None;
    }
    let (min, max) = declared.key_length;
    // The expression is quoted UNANCHORED, as every constraint clause of this service quotes
    // one ([`super::validation`]); the CHECK above used the model's own, anchors included.
    let pattern = declared.key_pattern.map(unanchored);
    Some(map_key_clause_quoting(
        declared.member,
        Some(&quoted.value),
        i64::try_from(min).unwrap_or(i64::MAX),
        i64::try_from(max).unwrap_or(i64::MAX),
        pattern.as_deref(),
    ))
}

/// Whether `key` satisfies everything the key shape of `declared` states: its `@length`,
/// counted in CHARACTERS as the trait measures a string, and the expression it declares,
/// matched as AWS's constraint layer reads a modelled expression
/// ([`crate::state::pool_configuration::satisfies_modelled_pattern`]).
fn satisfies_key_shape(declared: &KeyConstrainedMap, key: &str) -> bool {
    let (min, max) = declared.key_length;
    if !crate::state::length_is_within(key, &(min..=max)) {
        return false;
    }
    declared.key_pattern.is_none_or(|pattern| {
        crate::state::pool_configuration::satisfies_modelled_pattern(key, pattern)
    })
}

/// A map the request carried: the keys it holds, and the whole map as a clause quotes it.
struct SubmittedMap {
    /// The keys, as the request spelled them — what the constraints are checked against.
    keys: Vec<String>,
    /// The map as the value half of a clause states it, `{<key>=<value>, …}`.
    value: String,
}

/// The map the request carried at `declared`'s member, or `None` when its body carries none
/// there.
///
/// Both renderings are the shared ones, and WHICH of them a member takes is read from the
/// model rather than from the body: a map whose values are modelled STRUCTURES has no value
/// any reader renders, so its entries are stated as the layer in front of this service prints
/// such a value ([`super::map_length_clause`]), and every other map is quoted over the values
/// the caller sent ([`crate::state::rendered_map`]). The rendering is held to the same
/// ceiling one clause of this service quotes a value up to
/// ([`super::validation::MAX_QUOTED_VALUE`]), so no message is sized by the request.
///
/// A map whose VALUE shape the model marks `@sensitive` is quoted over its KEYS and the
/// WITHHOLDING MARKER (`service_common::validation::WITHHELD_VALUE`) in place of each value:
/// the clause has to name which entries were refused, which is what the keys do, and the
/// value beside them is a credential the model says not to disclose. The keys the constraints
/// are decided on are the request's own either way — the marker stands only in what is
/// QUOTED.
fn quoted_submitted_map(declared: &KeyConstrainedMap, body: &[u8]) -> Option<SubmittedMap> {
    let member = declared.member;
    if let Some(printed) = super::map_length_clause::quoted_printed_map(member, body) {
        return Some(SubmittedMap {
            keys: printed.0,
            value: printed.1,
        });
    }
    let entries = submitted_map_entries_at(body, &[member])?;
    let keys: Vec<String> = entries.iter().map(|(key, _)| key.clone()).collect();
    let submitted: ::std::collections::BTreeMap<String, String> = entries
        .into_iter()
        .map(|(key, value)| {
            let stated = if declared.withholds_values {
                WITHHELD_VALUE.to_owned()
            } else {
                value
            };
            (key, stated)
        })
        .collect();
    let value = quoted_echo_up_to(
        &crate::state::rendered_map(&submitted),
        super::validation::MAX_QUOTED_VALUE,
    )
    .into_owned();
    Some(SubmittedMap { keys, value })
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

    /// A request carrying `body`.
    fn request(body: String) -> RtRequest {
        RtRequest::new(::aws_smithy_types::body::SdkBody::from(body))
    }

    /// One row of the table, as the model states it:
    /// `(operation, member, min, max, pattern, sensitive values)`.
    type DeclaredMap = (String, String, i64, i64, Option<String>, bool);

    /// Every `(operation, member, key bounds, key pattern)` the MODEL declares a
    /// key-constrained map at: an operation's input member whose target is a map whose KEY
    /// target declares a `@length` or a `@pattern`.
    fn declared_key_constrained_maps(model: &serde_json::Value) -> Vec<DeclaredMap> {
        let shapes = model["shapes"]
            .as_object()
            .expect("the model declares shapes");
        let mut declared: Vec<DeclaredMap> = Vec::new();
        for (shape_id, shape) in shapes {
            if shape["type"] != "operation" {
                continue;
            }
            let operation = shape_id
                .rsplit('#')
                .next()
                .expect("a shape id names a shape")
                .to_owned();
            let Some(input) = shape["input"]["target"].as_str() else {
                continue;
            };
            let Some(members) = shapes[input]["members"].as_object() else {
                continue;
            };
            for (member, declared_member) in members {
                let Some(target) = declared_member["target"].as_str() else {
                    continue;
                };
                let Some(map) = shapes.get(target) else {
                    continue;
                };
                if map["type"] != "map" {
                    continue;
                }
                let Some(key) = map["key"]["target"].as_str() else {
                    continue;
                };
                let traits = &shapes[key]["traits"];
                let length = &traits["smithy.api#length"];
                let pattern = traits["smithy.api#pattern"].as_str().map(ToOwned::to_owned);
                let (min, max) = (length["min"].as_i64(), length["max"].as_i64());
                if min.is_none() && max.is_none() && pattern.is_none() {
                    continue;
                }
                declared.push((
                    operation.clone(),
                    ::aws_smithy_schema_server::constraints::path::member(member),
                    min.unwrap_or(0),
                    max.unwrap_or(i64::MAX),
                    pattern,
                    map["value"]["target"]
                        .as_str()
                        .and_then(|value| shapes.get(value))
                        .is_some_and(|value| value["traits"]["smithy.api#sensitive"].is_object()),
                ));
            }
        }
        declared.sort();
        declared
    }

    /// RULE applied to the whole model: every map member whose key shape declares a
    /// constraint is stated here, with the bounds and the expression that shape declares, and
    /// nothing else is.
    ///
    /// The rows come from the MODEL rather than from a second hand-written list, so a member
    /// added to the model fails here instead of silently admitting a key AWS refuses.
    #[test]
    fn every_key_constrained_map_is_stated() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let declared = declared_key_constrained_maps(&model);
        let mut stated: Vec<DeclaredMap> = KEY_CONSTRAINED_MAPS
            .iter()
            .map(|row| {
                (
                    row.operation.to_owned(),
                    row.member.to_owned(),
                    i64::try_from(row.key_length.0).expect("a modelled bound fits an i64"),
                    i64::try_from(row.key_length.1).expect("a modelled bound fits an i64"),
                    row.key_pattern.map(ToOwned::to_owned),
                    row.withholds_values,
                )
            })
            .collect();
        stated.sort();
        assert_eq!(
            stated, declared,
            "case \"the model's key-constrained maps\": expected {declared:?}, got {stated:?}"
        );
    }

    /// RULE: every expression this table names is one the service's matcher actually applies
    /// — the matcher answers `true` for an expression it holds no compiled form of, so a
    /// pattern missing from it would admit every key.
    #[test]
    fn every_stated_expression_is_matched() {
        // A key no expression of this model admits: it is spelled with a character class
        // none of them names.
        let outside_every_expression = "!!not-a-modelled-key!!";
        for row in KEY_CONSTRAINED_MAPS {
            let Some(pattern) = row.key_pattern else {
                continue;
            };
            assert!(
                !crate::state::pool_configuration::satisfies_modelled_pattern(
                    outside_every_expression,
                    pattern
                ),
                "case {:?}: the expression {pattern:?} must be one the matcher compiles",
                row.member
            );
        }
    }

    /// RULE: a key outside the bounds its key shape declares earns one clause at the MAP
    /// MEMBER, quoting the whole map the request carried and listing what a key of that map
    /// has to satisfy; a request whose keys are inside them earns none.
    ///
    /// The rows differ along what the rule generalises over: which bound is broken (over the
    /// maximum, under the minimum), how many entries the map carries and how many of them are
    /// bad, the operation and the member, the key shape's expression, a map of modelled
    /// structures, and the control rows sitting exactly ON each bound.
    #[test]
    fn a_key_outside_its_shape_earns_one_clause_at_the_member() {
        let over = "k".repeat(129);
        let at_maximum = "k".repeat(128);
        let tags_over = format!(r#"{{"ResourceArn":"arn","Tags":{{"{over}":"over"}}}}"#);
        let tags_at_bound = format!(r#"{{"ResourceArn":"arn","Tags":{{"{at_maximum}":"ok"}}}}"#);

        // (case, operation, body, the member each clause is expected at)
        let rows: Vec<(&str, &str, String, Vec<&str>)> = vec![
            (
                "a tag key one character past the maximum",
                "TagResource",
                tags_over,
                vec!["tags"],
            ),
            (
                "a tag key exactly on the maximum",
                "TagResource",
                tags_at_bound,
                vec![],
            ),
            (
                "an empty tag key, under the minimum",
                "TagResource",
                r#"{"ResourceArn":"arn","Tags":{"":"under"}}"#.to_owned(),
                vec!["tags"],
            ),
            (
                "a bad key beside a good one, in a map of three",
                "TagResource",
                r#"{"ResourceArn":"arn","Tags":{"":"under","Owner":"platform","Env":"test"}}"#
                    .to_owned(),
                vec!["tags"],
            ),
            (
                "the same map on an operation that declares no such member",
                "DescribeIdentityPool",
                r#"{"IdentityPoolId":"us-east-1:0","Tags":{"":"under"}}"#.to_owned(),
                vec![],
            ),
            (
                "a role key outside the role expression",
                "SetIdentityPoolRoles",
                r#"{"IdentityPoolId":"us-east-1:0","Roles":{"guest":"arn:aws:iam::1:role/r"}}"#
                    .to_owned(),
                vec!["roles"],
            ),
            (
                "the role keys the expression admits",
                "SetIdentityPoolRoles",
                r#"{"IdentityPoolId":"us-east-1:0","Roles":{"authenticated":"arn:a","unauthenticated":"arn:b"}}"#
                    .to_owned(),
                vec![],
            ),
            (
                "a role-mapping provider past the maximum, a map of modelled structures",
                "SetIdentityPoolRoles",
                format!(
                    r#"{{"IdentityPoolId":"us-east-1:0","Roles":{{}},"RoleMappings":{{"{over}":{{"Type":"Token"}}}}}}"#
                ),
                vec!["roleMappings"],
            ),
            (
                "a principal-tag key and a login key, both past the maximum, on one request",
                "GetOpenIdTokenForDeveloperIdentity",
                format!(
                    r#"{{"IdentityPoolId":"us-east-1:0","Logins":{{"{over}":"t"}},"PrincipalTags":{{"{over}":"tier"}}}}"#
                ),
                vec!["logins", "principalTags"],
            ),
            (
                "a request carrying no map at all",
                "GetId",
                r#"{"IdentityPoolId":"us-east-1:0"}"#.to_owned(),
                vec![],
            ),
        ];

        for (case, operation, body, members) in rows {
            let clauses = refused_map_key_clauses(operation, &request(body));
            let stated: Vec<String> = clauses
                .iter()
                .map(|clause| {
                    clause
                        .split_once("' at '")
                        .and_then(|(_, rest)| rest.split_once('\''))
                        .map(|(member, _)| member.to_owned())
                        .unwrap_or_else(|| panic!("case {case:?}: a clause names its member, got {clause:?}"))
                })
                .collect();
            assert_eq!(
                stated, members,
                "case {case:?}: expected clauses at {members:?}, got {clauses:?}"
            );
            for clause in &clauses {
                assert!(
                    clause.contains("Map keys must satisfy constraint: [Member must have length \
                                     less than or equal to 128, Member must have length greater \
                                     than or equal to 1"),
                    "case {case:?}: expected the key shape's bounds, got {clause:?}"
                );
            }
        }
    }
}
