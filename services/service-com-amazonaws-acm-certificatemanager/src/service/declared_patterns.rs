// SPDX-License-Identifier: CC0-1.0

//! WHERE this model declares a `@pattern` the framework's boundary cannot APPLY.
//!
//! That boundary compiles a member's expression with the `regex` crate and treats one it
//! cannot compile as satisfied (`pattern_matches` in
//! `vendor/smithy-schema-server/src/constraints.rs`, read-only from here). That crate has no
//! look-around, and both domain-name shapes of this model spell a label with a negative
//! lookahead — a label may not open with the hyphen its character class otherwise admits — so
//! the requirement the model states at every position targeting them reaches no request
//! unless this service applies it ([`super::stated_refusals`], which does, through the
//! tree's shared home for that rule).
//!
//! WHICH members carry such an expression is read off each operation's own input schema by
//! that shared walk, so no member and no expression is named here. One thing it cannot read
//! is named: a member schema carries its member's name and type rather than its target
//! shape's members, so the members INSIDE a structure a body nests are out of reach of a walk
//! over the input schema alone and the shape itself has to be named
//! ([`NESTED_BODY_SHAPES`]). The test below holds that list to the model, so a nested
//! position added later fails here rather than going unapplied.

use ::service_common::unapplied_patterns::NestedBodyShapes;

/// The structures a request body of this model carries BELOW an input's own members, each
/// named by the member path it sits at.
///
/// `DomainValidationOption` is the one: `RequestCertificate` carries its validation
/// configuration as a LIST of that structure, and both of its members target the domain-name
/// shape whose expression the boundary cannot compile
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#DomainValidationOption")`). Every
/// other position such an expression sits at is an input's own member or an element of a
/// collection on one, both of which the shared walk reaches from the input schema itself.
pub(super) const NESTED_BODY_SHAPES: NestedBodyShapes = &[(
    "DomainValidationOptions",
    &crate::ops::types::DomainValidationOption::SCHEMA,
)];

#[cfg(test)]
mod tests {
    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: no non-test build needs it.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-acm-certificatemanager.json"
    );

    /// How the Smithy AST spells the `@pattern` trait.
    const PATTERN_TRAIT: &str = "smithy.api#pattern";

    /// The construct the framework's own expression engine will not compile, as a model
    /// spells it: a look-around group.
    const LOOK_AROUND: [&str; 3] = ["(?!", "(?=", "(?<"];

    /// Whether the shape `id` names declares an expression carrying look-around.
    fn declares_an_inapplicable_expression(
        shapes: &serde_json::Map<String, serde_json::Value>,
        id: &str,
    ) -> bool {
        shapes
            .get(id)
            .and_then(|shape| shape["traits"][PATTERN_TRAIT].as_str())
            .is_some_and(|expression| LOOK_AROUND.iter().any(|group| expression.contains(group)))
    }

    /// Whether the structure `id` names has a member of its own whose target declares one.
    fn holds_an_inapplicable_member(
        shapes: &serde_json::Map<String, serde_json::Value>,
        id: &str,
    ) -> bool {
        let Some(shape) = shapes.get(id) else {
            return false;
        };
        if shape["type"] != "structure" {
            return false;
        }
        shape["members"]
            .as_object()
            .is_some_and(|members| {
                members.values().any(|member| {
                    member["target"]
                        .as_str()
                        .is_some_and(|target| declares_an_inapplicable_expression(shapes, target))
                })
            })
    }

    /// RULE: every member of an operation input that carries a STRUCTURE — on the member
    /// itself or as the element of a list on it — whose own members declare an expression
    /// the boundary cannot compile is named in [`NESTED_BODY_SHAPES`]. The shared walk
    /// reaches no such member without it, so an unnamed one would go unapplied.
    ///
    /// Read off the MODEL over every operation input, so a shape the model nests later fails
    /// here rather than silently losing its requirement. The inputs' own members, and the
    /// scalar elements of a collection on one, are reached from the input schema itself and
    /// are no rows of this list.
    #[test]
    fn every_nested_structure_carrying_an_inapplicable_expression_is_named() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let named: Vec<&str> = NESTED_BODY_SHAPES
            .iter()
            .map(|(member, _)| *member)
            .collect();

        let mut nested = 0usize;
        for (id, shape) in shapes {
            if shape["type"] != "operation" {
                continue;
            }
            let Some(input) = shape["input"]["target"].as_str() else {
                continue;
            };
            let Some(members) = shapes
                .get(input)
                .and_then(|input| input["members"].as_object())
            else {
                continue;
            };
            for (member, declared) in members {
                let Some(target) = declared["target"].as_str() else {
                    continue;
                };
                // The structure the member carries: the target itself, or the element shape
                // of a list or a union the target is.
                let carried: Vec<&str> = std::iter::once(target)
                    .chain(shapes.get(target).into_iter().flat_map(|targeted| {
                        targeted["member"]["target"]
                            .as_str()
                            .into_iter()
                            .chain(
                                targeted["members"]
                                    .as_object()
                                    .into_iter()
                                    .flat_map(|inner| {
                                        inner.values().filter_map(|m| m["target"].as_str())
                                    }),
                            )
                    }))
                    .collect();
                if !carried
                    .iter()
                    .any(|shape| holds_an_inapplicable_member(shapes, shape))
                {
                    continue;
                }
                nested += 1;
                assert!(
                    named.contains(&member.as_str()),
                    "case {id}${member}: a member carrying a structure whose own members \
                     declare an expression the boundary cannot apply must be named in \
                     NESTED_BODY_SHAPES, got {named:?}"
                );
            }
        }
        assert!(
            nested > 0,
            "case setup: this model must nest such a structure under an operation input, \
             got none"
        );
    }
}
