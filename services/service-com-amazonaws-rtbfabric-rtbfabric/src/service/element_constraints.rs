// SPDX-License-Identifier: CC0-1.0

//! Where this service reports a constraint one ELEMENT of a list broke, and what the clause
//! about it requires.
//!
//! RULE: a constraint broken by an element of a LIST is reported ONCE, at the member the
//! list sat at — never at the element, so neither the element's position nor the `member`
//! step the walk spells after it reaches the message — and the requirement it states is the
//! ELEMENT shape's WHOLE declared constraint set, nested inside
//! `Member must satisfy constraint: [ … ]`. So a request whose list carries one id that is
//! both too short and outside its expression is told the member, and what every element of
//! that member has to satisfy, as ONE validation error rather than one per constraint and
//! one per offending element.
//!
//! It holds at any DEPTH: the clause is stated at the innermost list's own member path,
//! whatever structures and lists that member sits inside, so a list declared on a structure
//! that is itself an element of another list keeps the outer list's position and loses only
//! its own.
//!
//! It is a property of the MODEL and not of any one operation: the set is read off the
//! member's own schema ([`element_constraint_set`], this tree's one reading of the element
//! constraints codegen attaches to a collection member) over every operation input of this
//! service ([`INPUT_SCHEMAS`]) and the shapes those inputs nest ([`NESTED_LIST_SHAPES`]), so
//! every constrained list of every operation is reported this way and nothing here is keyed
//! to one request's shape. A list whose elements declare no constraint of their own — every
//! list of STRUCTURES in this model, whose members keep their own paths and their own
//! clauses — is not grouped at all, and neither is a constraint the list ITSELF broke (its
//! own `@length`), which is about the member rather than about an element.
//!
//! A member is grouped only where a shape in hand declares it a LIST. The walk spells a
//! MAP entry's key where a list element's position goes, so a key written in digits reads
//! exactly like a position; which of the two a member is, is a property of the model
//! ([`declares_list_member`]), and a map keeps the clause its own entry earns.
//!
//! Nothing about the WORDING lives here: the nesting sentence is the shared home's
//! ([`element_set_requirement`]), and each requirement inside it is the framework's own
//! ([`requirement`]) over the one rendering this service chooses wherever it states a
//! requirement — a `@pattern` quoted without the whole-value anchors the model wraps it in
//! ([`super::validation`]'s dialect) — so a requirement nested in a list's clause and the
//! same requirement on a member of its own read alike.

use ::aws_smithy_schema::{Schema, ShapeType};
use ::aws_smithy_schema_server::constraints::{path, ViolationKind};
use ::service_common::validation::unanchored;
use ::service_common::validation_message::{
    element_constraint_set, element_set_requirement, requirement,
};

/// Every operation INPUT shape of this service, as the schemas codegen derives from the
/// Smithy model.
///
/// ALL of them rather than the ones a recorded refusal happens to name: the rule holds for
/// every constrained list of every operation.
/// `grep -h 'super::types::.*_INPUT_SCHEMA' src/ops/*.rs` names exactly these, one per
/// operation file; one missing from this list is not a wrong clause, only a clause stating
/// the single constraint that failed at the offending element.
const INPUT_SCHEMAS: &[&Schema] = {
    use crate::ops::types;

    &[
        types::ACCEPT_LINK_INPUT_SCHEMA,
        types::ASSOCIATE_CERTIFICATE_INPUT_SCHEMA,
        types::CREATE_INBOUND_EXTERNAL_LINK_INPUT_SCHEMA,
        types::CREATE_LINK_INPUT_SCHEMA,
        types::CREATE_LINK_ROUTING_RULE_INPUT_SCHEMA,
        types::CREATE_OUTBOUND_EXTERNAL_LINK_INPUT_SCHEMA,
        types::CREATE_REQUESTER_GATEWAY_INPUT_SCHEMA,
        types::CREATE_RESPONDER_GATEWAY_INPUT_SCHEMA,
        types::DELETE_INBOUND_EXTERNAL_LINK_INPUT_SCHEMA,
        types::DELETE_LINK_INPUT_SCHEMA,
        types::DELETE_LINK_ROUTING_RULE_INPUT_SCHEMA,
        types::DELETE_OUTBOUND_EXTERNAL_LINK_INPUT_SCHEMA,
        types::DELETE_REQUESTER_GATEWAY_INPUT_SCHEMA,
        types::DELETE_RESPONDER_GATEWAY_INPUT_SCHEMA,
        types::DISASSOCIATE_CERTIFICATE_INPUT_SCHEMA,
        types::GET_AVAILABLE_MODULE_INPUT_SCHEMA,
        types::GET_AVAILABLE_MODULE_VERSION_INPUT_SCHEMA,
        types::GET_CERTIFICATE_ASSOCIATION_INPUT_SCHEMA,
        types::GET_INBOUND_EXTERNAL_LINK_INPUT_SCHEMA,
        types::GET_LINK_INPUT_SCHEMA,
        types::GET_LINK_ROUTING_RULE_INPUT_SCHEMA,
        types::GET_OUTBOUND_EXTERNAL_LINK_INPUT_SCHEMA,
        types::GET_REQUESTER_GATEWAY_INPUT_SCHEMA,
        types::GET_RESPONDER_GATEWAY_INPUT_SCHEMA,
        types::GET_UPDATE_INPUT_SCHEMA,
        types::LIST_AVAILABLE_MODULES_INPUT_SCHEMA,
        types::LIST_AVAILABLE_MODULE_VERSIONS_INPUT_SCHEMA,
        types::LIST_CERTIFICATE_ASSOCIATIONS_INPUT_SCHEMA,
        types::LIST_LINKS_INPUT_SCHEMA,
        types::LIST_LINK_ROUTING_RULES_INPUT_SCHEMA,
        types::LIST_REQUESTER_GATEWAYS_INPUT_SCHEMA,
        types::LIST_RESPONDER_GATEWAYS_INPUT_SCHEMA,
        types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
        types::LIST_UPDATES_INPUT_SCHEMA,
        types::PUT_LINK_FLOWS_INPUT_SCHEMA,
        types::REJECT_LINK_INPUT_SCHEMA,
        types::TAG_RESOURCE_INPUT_SCHEMA,
        types::UNTAG_RESOURCE_INPUT_SCHEMA,
        types::UPDATE_LINK_INPUT_SCHEMA,
        types::UPDATE_LINK_MODULE_FLOW_INPUT_SCHEMA,
        types::UPDATE_LINK_ROUTING_RULE_INPUT_SCHEMA,
        types::UPDATE_REQUESTER_GATEWAY_INPUT_SCHEMA,
        types::UPDATE_RESPONDER_GATEWAY_INPUT_SCHEMA,
    ]
};

/// The shapes this service's operation inputs NEST that declare a list member of
/// constrained SCALARS — the members a clause of this class can be stated at below the top
/// level.
///
/// Why they are needed beside [`INPUT_SCHEMAS`]: the set is looked up by the member a clause
/// is stated at, and codegen attaches a list member's element constraints to that member's
/// OWN schema — which, for a member of a nested structure, lives on THAT shape's schema
/// rather than on the operation input's. So a nested member is looked up by its own name
/// here.
///
/// `grep -n 'Vec<' src/ops/types/*.rs` over the shapes an operation input reaches names
/// exactly these. A shape whose list members hold STRUCTURES, and one whose element shape
/// declares no constraint, is absent for the reason the module header states. A member two
/// of them declare with the same set reads the same either way, and one they declare
/// differently resolves to nothing, which leaves the framework's own clause.
const NESTED_LIST_SHAPES: &[&Schema] = {
    use crate::ops::types;

    &[
        // A flow module's dependencies, inside one module of a link's module flow.
        types::MODULE_CONFIGURATION_SCHEMA,
        // The capabilities a version attached to a flow turns on.
        types::FLOW_MODULE_SCHEMA,
        // The protocols a responder gateway's listener accepts.
        types::LISTENER_CONFIG_SCHEMA,
        // The certificate chains a responder gateway's trust store holds.
        types::TRUST_STORE_CONFIGURATION_SCHEMA,
        // The groups a managed endpoint scales over.
        types::AUTO_SCALING_GROUPS_CONFIGURATION_SCHEMA,
        // The log types a link's error masking emits.
        types::RESPONDER_ERROR_MASKING_FOR_HTTP_CODE_SCHEMA,
    ]
};

/// The requirement a clause stated at the list member `collection` nests: the element
/// shape's whole declared constraint set inside `Member must satisfy constraint: [ … ]`, or
/// `None` where no shape of this model declares that member a list of constrained
/// elements — which leaves the clause the framework's own, stated at the offending element.
///
/// A member of an operation INPUT is looked up by its whole dotted path, and one declared
/// inside a structure by its own member name on the shapes this model nests
/// ([`NESTED_LIST_SHAPES`]), which is the schema codegen attached its element constraints
/// to.
pub(super) fn stated_element_set(collection: &str) -> Option<String> {
    let requirements: Vec<String> = declared_element_constraints(collection)?
        .into_iter()
        .map(stated_requirement)
        .collect();
    Some(element_set_requirement(&requirements))
}

/// Whether a constraint one of `collection`'s elements broke is stated AT that member — the
/// presence half of [`stated_element_set`], answered without rendering a requirement.
///
/// The order the clauses are stated in has to know which violations move before any clause is
/// built ([`super::validation`]), and asks this rather than building a set to throw away.
pub(super) fn groups_at_its_collection(collection: &str) -> bool {
    declared_element_constraints(collection).is_some()
}

/// Every constraint the element shape of the collection member `collection` declares, in the
/// order a clause states them, and `None` where no shape of this model declares that member a
/// list of constrained elements.
fn declared_element_constraints(collection: &str) -> Option<Vec<ViolationKind>> {
    list_element_constraints(INPUT_SCHEMAS, collection).or_else(|| {
        let (_, nested) = collection.rsplit_once('.')?;
        list_element_constraints(NESTED_LIST_SHAPES, nested)
    })
}

/// Every constraint the element shape of `member` declares, over the handed-over shapes that
/// declare `member` a LIST, in the order a clause states them — and `None` for a member none
/// of them declares a constrained list.
///
/// The shapes are narrowed to the LIST declarations first, so a member another shape declares
/// a MAP cannot lend its value shape's set to a list's clause, and neither can a map's own
/// entry be read as a list element's.
fn list_element_constraints(
    shapes: &[&'static Schema],
    member: &str,
) -> Option<Vec<ViolationKind>> {
    let declaring: Vec<&'static Schema> = shapes
        .iter()
        .copied()
        .filter(|schema| declares_list_member(schema, member))
        .collect();
    element_constraint_set(&declaring, member)
}

/// Whether `schema` declares `member` — as a violation path spells it — a LIST member.
fn declares_list_member(schema: &Schema, member: &str) -> bool {
    schema.members().iter().any(|declared| {
        declared.shape_type() == ShapeType::List
            && declared
                .member_name()
                .is_some_and(|name| path::member(name) == member)
    })
}

/// One constraint of an element shape as this service states that requirement: the
/// framework's own sentence over the one rendering this service chooses — the expression
/// without the whole-value anchors the model wraps it in — so a requirement nested inside a
/// list's clause cannot drift from the same requirement stated at a member of its own.
fn stated_requirement(kind: ViolationKind) -> String {
    match kind {
        // The CHECK always used the model's expression as written; only the quoting differs.
        ViolationKind::Pattern(pattern) => requirement(ViolationKind::Pattern(unanchored(&pattern))),
        other => requirement(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The set a clause nests is the element shape's WHOLE declared set, in the order AWS
    /// states one — the `@length` ceiling, its floor, then the expression — for a top-level
    /// list member and for one nested inside a structure alike, and a `@pattern` inside it
    /// is quoted without the model's anchors.
    #[test]
    fn a_list_members_clause_nests_the_whole_element_set() {
        // (case, the member path a clause is stated at, the set it nests). Every bound and
        // expression is the model's: `smithy_query(query="shape", shape="SubnetIdList,\
        // SecurityGroupIdList,TagKeyList,FlowModuleNameList,ProtocolList")`.
        let rows = [
            (
                "a top-level list of ids",
                "subnetIds",
                "Member must satisfy constraint: [Member must have length less than or equal \
                 to 24, Member must have length greater than or equal to 15, Member must \
                 satisfy regular expression pattern: subnet-\\w{8,17}]",
            ),
            (
                "another top-level list, of another operation",
                "securityGroupIds",
                "Member must satisfy constraint: [Member must have length less than or equal \
                 to 43, Member must have length greater than or equal to 11, Member must \
                 satisfy regular expression pattern: sg-[0-9a-f]{8,40}]",
            ),
            (
                "a list carried as a query parameter",
                "tagKeys",
                "Member must satisfy constraint: [Member must have length less than or equal \
                 to 128, Member must have length greater than or equal to 1, Member must \
                 satisfy regular expression pattern: \
                 (resourceArn|internalId|[a-zA-Z0-9+\\-=._:/@]+)]",
            ),
            (
                "a list declared on a structure that is itself a list element",
                "modules.1.member.dependsOn",
                "Member must satisfy constraint: [Member must have length less than or equal \
                 to 255, Member must have length greater than or equal to 0, Member must \
                 satisfy regular expression pattern: [A-Za-z0-9 -]+]",
            ),
            (
                "a list of an enumerated type, declared on a nested structure",
                "listenerConfig.protocols",
                "Member must satisfy constraint: [Member must satisfy enum value set: \
                 [HTTP, HTTPS]]",
            ),
        ];
        for (case, collection, set) in rows {
            let stated = stated_element_set(collection);
            assert_eq!(
                stated.as_deref(),
                Some(set),
                "case {case:?}: expected the element set of {collection:?}, got {stated:?}"
            );
            assert!(
                groups_at_its_collection(collection),
                "case {case:?}: expected {collection:?} to be grouped at its collection"
            );
        }
    }

    /// Nothing is grouped for a member this model declares no constrained list: a scalar
    /// member, a list of STRUCTURES, a MAP whose values carry the constraints instead, and a
    /// name no shape of this model declares at all.
    #[test]
    fn a_member_that_is_no_constrained_list_nests_nothing() {
        for (case, member) in [
            ("a scalar member", "vpcId"),
            ("a list of structures", "modules"),
            ("a map whose values are constrained", "tags"),
            ("a member no shape declares", "notAMemberOfThisModel"),
            ("a nested name no shape declares", "modules.1.member.notAMember"),
        ] {
            let stated = stated_element_set(member);
            assert!(
                stated.is_none(),
                "case {case:?}: expected no grouped requirement for {member:?}, got {stated:?}"
            );
            assert!(
                !groups_at_its_collection(member),
                "case {case:?}: expected {member:?} not to be grouped at its collection"
            );
        }
    }

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: it is megabytes of JSON that no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-rtbfabric-rtbfabric.json"
    );

    /// GUARD on [`INPUT_SCHEMAS`] and [`NESTED_LIST_SHAPES`]: every list member the MODEL
    /// declares with constrained ELEMENTS, anywhere a REQUEST can carry it, resolves its
    /// element constraint set.
    ///
    /// The members come from the model rather than from a second hand list, so a shape added
    /// to the model and left out of the two lists above fails here instead of silently
    /// falling back to the one constraint a request happened to break. Which SENTENCES each
    /// set reads as is pinned by
    /// [`tests::a_list_members_clause_nests_the_whole_element_set`] over named members; this
    /// one is about COMPLETENESS.
    #[test]
    fn every_constrained_list_member_a_request_can_carry_resolves_its_element_set() {
        let model = std::fs::read_to_string(MODEL_PATH).expect("the model ships beside this crate");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");

        // The list members every REQUEST-reachable shape declares whose element shape carries
        // a constraint of its own, as the member path segment a violation spells.
        let mut constrained: Vec<String> = Vec::new();
        for id in request_reachable_shapes(shapes) {
            let Some(members) = shapes[&id].get("members").and_then(|m| m.as_object()) else {
                continue;
            };
            for (name, member) in members {
                let target = member["target"].as_str().unwrap_or_default();
                let Some(list) = shapes.get(target) else {
                    continue;
                };
                if list["type"] != "list" {
                    continue;
                }
                let element = list["member"]["target"].as_str().unwrap_or_default();
                if shapes.get(element).is_some_and(declares_a_constraint) {
                    constrained.push(path::member(name));
                }
            }
        }
        constrained.sort();
        constrained.dedup();
        assert!(
            constrained.len() >= 9,
            "case the model's constrained list members: expected every list of constrained \
             elements a request of this service can carry, got {constrained:?}"
        );

        for member in constrained {
            // A member of an operation INPUT is looked up by its whole path, and one declared
            // inside a structure by its own name under whatever path led to it; a member is
            // one or the other, so resolving either way is what this asks.
            let nested = format!("outer.1.member.{member}");
            let stated = stated_element_set(&member).or_else(|| stated_element_set(&nested));
            assert!(
                stated.is_some(),
                "case the list member {member:?}: expected its element constraint set to \
                 resolve, got nothing: add the shape declaring it to INPUT_SCHEMAS or \
                 NESTED_LIST_SHAPES"
            );
        }
    }

    /// Whether `shape` is a shape a request's value is checked against: one carrying a
    /// constraint trait of its own, or an enumerated type, whose admissible values are the
    /// constraint.
    fn declares_a_constraint(shape: &serde_json::Value) -> bool {
        if shape["type"] == "enum" {
            return true;
        }
        let Some(traits) = shape["traits"].as_object() else {
            return false;
        };
        [
            "smithy.api#length",
            "smithy.api#pattern",
            "smithy.api#range",
            "smithy.api#enum",
        ]
        .iter()
        .any(|id| traits.contains_key(*id))
    }

    /// Every shape id a REQUEST of this service can reach: each operation's input shape, and
    /// everything those inputs nest through their members, their list elements and their map
    /// keys and values.
    ///
    /// Output-only shapes are left out on purpose: a clause is stated about a member the
    /// request carried, so a list declared only on a response is not a member this grouping
    /// can be asked about.
    fn request_reachable_shapes(
        shapes: &serde_json::Map<String, serde_json::Value>,
    ) -> std::collections::HashSet<String> {
        let mut pending: Vec<String> = shapes
            .values()
            .filter(|shape| shape["type"] == "operation")
            .filter_map(|operation| operation["input"]["target"].as_str())
            .map(str::to_owned)
            .collect();
        let mut reached: std::collections::HashSet<String> = std::collections::HashSet::new();
        while let Some(id) = pending.pop() {
            if reached.contains(&id) {
                continue;
            }
            // A shape this model does not declare is a prelude type, which carries no members
            // and no constraint of its own.
            let Some(shape) = shapes.get(&id) else {
                continue;
            };
            reached.insert(id);
            if let Some(members) = shape["members"].as_object() {
                pending.extend(
                    members
                        .values()
                        .filter_map(|member| member["target"].as_str())
                        .map(str::to_owned),
                );
            }
            for part in ["member", "key", "value"] {
                if let Some(target) = shape[part]["target"].as_str() {
                    pending.push(target.to_owned());
                }
            }
        }
        reached
    }
}
