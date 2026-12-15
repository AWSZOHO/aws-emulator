// SPDX-License-Identifier: CC0-1.0

//! The two shapes a policy READ reports a static policy's definition through, and the one
//! member of each the on-disk model does not declare.
//!
//! WHY THIS MODULE EXISTS. `#[smithy_macros::smithy(shape = ...)]` derives a structure's
//! `Schema`, its serializer and its deserializer from the on-disk model's member list, and
//! it admits EXACTLY that list: a Rust field with no member behind it is a compile error, so
//! a member the service really puts on the wire but the model omits cannot be declared
//! through the derive at all. A read of a static policy reports the LANGUAGE its statement is
//! written in beside the statement's description, and the on-disk
//! `StaticPolicyDefinitionDetail` (`smithy_query(query="shape",
//! shape="StaticPolicyDefinitionDetail")`) declares only `description` and `statement`, while
//! `StaticPolicyDefinitionItem` declares only `description` — which is why both shapes' wire
//! forms are written out here.
//!
//! The model's own members keep the order and the indices the model gives them, and the
//! member it does not declare is appended LAST with its shape id in a namespace of its own
//! ([`RECORDED_NAMESPACE`]), so it can neither claim to be modelled nor collide with a member
//! the model may declare later — a model refresh only has to move it into place and put the
//! derive back. The ids never leave the process: the codec writes a member's NAME as the key.
//!
//! WHAT IS DELIBERATELY ABSENT, for the same reason the derive's own output would be inert
//! here: the constraint traits (the validating walk runs on operation INPUTS only, and both
//! shapes are output-only), the `@http` chain (baked on only for an operation's input) and
//! `@jsonName` (each member's wire name IS its member name).
//!
//! Nothing here decides a VALUE: what each member carries is the reading handler's
//! ([`crate::ops::get_policy`], [`crate::ops::batch_get_policy`] and
//! [`crate::ops::list_policies`]), each of which projects a persisted
//! [`crate::state::Policy`] — the language included, from the statement's stored language.

use ::aws_smithy_schema::serde::{
    SerdeError, SerializableStruct, ShapeDeserializer, ShapeSerializer,
};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};
use ::aws_smithy_schema_server::DeserializableStruct;

/// The namespace the member the on-disk model does not declare sits in: NOT this service's
/// own, so a hand-written member can never be mistaken for a modelled one.
const RECORDED_NAMESPACE: &str = "com.amazonaws.verifiedpermissions.recorded";

/// This service's own namespace, which the modelled members sit in.
const MODELLED_NAMESPACE: &str = "com.amazonaws.verifiedpermissions";

/// The DETAIL form of a static policy's definition: what a single-policy read
/// (`GetPolicy`, `BatchGetPolicy`) reports — the description, the Cedar text itself, and the
/// language that text is written in.
#[derive(Debug, Clone, Default)]
pub struct StaticPolicyDefinitionDetail {
    /// `description` — the description the policy was created or updated with.
    pub description: Option<String>,
    /// `statement` — the policy's own Cedar text, byte-identical to what was stored.
    pub statement: String,
    /// `language` — the policy language `statement` is written in. The member the on-disk
    /// model does not declare.
    pub language: Option<String>,
}

#[allow(non_upper_case_globals)]
impl StaticPolicyDefinitionDetail {
    /// `description`, the model's first member.
    pub const M_DESCRIPTION: Schema = Schema::new_member(
        ShapeId::from_static(
            "com.amazonaws.verifiedpermissions#StaticPolicyDefinitionDetail$description",
            MODELLED_NAMESPACE,
            "description",
        ),
        ShapeType::String,
        "description",
        0,
    );

    /// `statement`, the model's second member.
    pub const M_STATEMENT: Schema = Schema::new_member(
        ShapeId::from_static(
            "com.amazonaws.verifiedpermissions#StaticPolicyDefinitionDetail$statement",
            MODELLED_NAMESPACE,
            "statement",
        ),
        ShapeType::String,
        "statement",
        1,
    );

    /// `language`, the one member the model does not declare, appended after the model's own
    /// two (the index is its position in the member list the wire carries) and in
    /// [`RECORDED_NAMESPACE`].
    pub const M_LANGUAGE: Schema = Schema::new_member(
        ShapeId::from_static(
            "com.amazonaws.verifiedpermissions.recorded#StaticPolicyDefinitionDetail$language",
            RECORDED_NAMESPACE,
            "language",
        ),
        ShapeType::String,
        "language",
        2,
    );

    /// The shape, naming its members in the order the wire carries them.
    pub const SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static(
            "com.amazonaws.verifiedpermissions#StaticPolicyDefinitionDetail",
            MODELLED_NAMESPACE,
            "StaticPolicyDefinitionDetail",
        ),
        ShapeType::Structure,
        &[&Self::M_DESCRIPTION, &Self::M_STATEMENT, &Self::M_LANGUAGE],
    );
}

/// The shape as a static, as the derive emits one for every structure it generates, so a
/// caller that needs the shape by reference reads the same one the codec writes against.
pub static STATIC_POLICY_DEFINITION_DETAIL_SCHEMA: &Schema = &StaticPolicyDefinitionDetail::SCHEMA;

impl SerializableStruct for StaticPolicyDefinitionDetail {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        // An optional member is written only when it is there, and the `@required`
        // `statement` always — exactly as the derive writes each.
        if let Some(description) = self.description.as_ref() {
            s.write_string(&Self::M_DESCRIPTION, description.as_str())?;
        }
        s.write_string(&Self::M_STATEMENT, self.statement.as_str())?;
        if let Some(language) = self.language.as_ref() {
            s.write_string(&Self::M_LANGUAGE, language.as_str())?;
        }
        Ok(())
    }
}

impl DeserializableStruct for StaticPolicyDefinitionDetail {
    fn deserialize(d: &mut dyn ShapeDeserializer) -> Result<Self, SerdeError> {
        let mut description = None;
        let mut statement = None;
        let mut language = None;
        d.read_struct(&Self::SCHEMA, &mut |member, d| {
            match member.member_index() {
                Some(0) => description = Some(d.read_string(&Self::M_DESCRIPTION)?),
                Some(1) => statement = Some(d.read_string(&Self::M_STATEMENT)?),
                Some(2) => language = Some(d.read_string(&Self::M_LANGUAGE)?),
                _ => {}
            }
            Ok(())
        })?;
        Ok(Self {
            description,
            statement: statement
                .ok_or_else(|| ::aws_smithy_schema_server::missing_member("statement"))?,
            language,
        })
    }
}

/// The LIST-ITEM form of a static policy's definition: what `ListPolicies` reports for each
/// static element — the description and the language, with no statement, which is what the
/// model says a list item carries.
#[derive(Debug, Clone, Default)]
pub struct StaticPolicyDefinitionItem {
    /// `description` — the description the policy was created or updated with.
    pub description: Option<String>,
    /// `language` — the policy language the policy's statement is written in. The member the
    /// on-disk model does not declare.
    pub language: Option<String>,
}

#[allow(non_upper_case_globals)]
impl StaticPolicyDefinitionItem {
    /// `description`, the model's only member.
    pub const M_DESCRIPTION: Schema = Schema::new_member(
        ShapeId::from_static(
            "com.amazonaws.verifiedpermissions#StaticPolicyDefinitionItem$description",
            MODELLED_NAMESPACE,
            "description",
        ),
        ShapeType::String,
        "description",
        0,
    );

    /// `language`, the one member the model does not declare, appended after the model's own
    /// one and in [`RECORDED_NAMESPACE`].
    pub const M_LANGUAGE: Schema = Schema::new_member(
        ShapeId::from_static(
            "com.amazonaws.verifiedpermissions.recorded#StaticPolicyDefinitionItem$language",
            RECORDED_NAMESPACE,
            "language",
        ),
        ShapeType::String,
        "language",
        1,
    );

    /// The shape, naming its members in the order the wire carries them.
    pub const SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static(
            "com.amazonaws.verifiedpermissions#StaticPolicyDefinitionItem",
            MODELLED_NAMESPACE,
            "StaticPolicyDefinitionItem",
        ),
        ShapeType::Structure,
        &[&Self::M_DESCRIPTION, &Self::M_LANGUAGE],
    );
}

/// The shape as a static, as the derive emits one for every structure it generates.
pub static STATIC_POLICY_DEFINITION_ITEM_SCHEMA: &Schema = &StaticPolicyDefinitionItem::SCHEMA;

impl SerializableStruct for StaticPolicyDefinitionItem {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        if let Some(description) = self.description.as_ref() {
            s.write_string(&Self::M_DESCRIPTION, description.as_str())?;
        }
        if let Some(language) = self.language.as_ref() {
            s.write_string(&Self::M_LANGUAGE, language.as_str())?;
        }
        Ok(())
    }
}

impl DeserializableStruct for StaticPolicyDefinitionItem {
    fn deserialize(d: &mut dyn ShapeDeserializer) -> Result<Self, SerdeError> {
        let mut description = None;
        let mut language = None;
        d.read_struct(&Self::SCHEMA, &mut |member, d| {
            match member.member_index() {
                Some(0) => description = Some(d.read_string(&Self::M_DESCRIPTION)?),
                Some(1) => language = Some(d.read_string(&Self::M_LANGUAGE)?),
                _ => {}
            }
            Ok(())
        })?;
        Ok(Self {
            description,
            language,
        })
    }
}
