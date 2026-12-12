// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `get_update` operation.
//!
//! HAND-WRITTEN at a generated path, and therefore NOT re-rendered by a model
//! update: the modelled `UpdateTarget` union carries a member whose target is
//! `smithy.api#Unit`, a shape the model does not declare and the scaffold's union
//! codegen cannot type, so that union's schema, writer and reader are written out
//! below exactly as the macro would have emitted them. Everything else in this
//! file is what the scaffold renders for this operation, member for member, and
//! has to be carried forward BY HAND when the model changes — a new or renamed
//! member of any shape declared here, and the union member list and indices below
//! with it.
//!
//! Each structure/union is declared exactly once across this service's `types/`
//! modules, and `types/mod.rs` re-exports them all.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-rtbfabric-rtbfabric.json");

/// The namespace every shape in this file belongs to, as the hand-written member
/// schemas below name it.
const NAMESPACE: &str = "com.amazonaws.rtbfabric";

/// One member schema of [`UpdateTarget`], named and indexed as the model orders
/// it.
///
/// Mirrors what `#[smithy_macros::smithy(union_for = ...)]` emits for a union
/// member, argument for argument: the member's shape id, the `ShapeType` of its
/// target, its wire name and its index.
macro_rules! update_target_member {
    ($name:literal, $ty:ident, $index:literal) => {
        ::aws_smithy_schema::Schema::new_member(
            ::aws_smithy_schema::ShapeId::from_static(
                concat!("com.amazonaws.rtbfabric#UpdateTarget$", $name),
                NAMESPACE,
                $name,
            ),
            ::aws_smithy_schema::ShapeType::$ty,
            $name,
            $index,
        )
    };
}

#[smithy_macros::smithy(shape = "com.amazonaws.rtbfabric#GetUpdateRequest")]
#[derive(Debug, Clone, Default)]
pub struct GetUpdateInput {
    pub gateway_id: String,
    pub update_id: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.rtbfabric#GetUpdateResponse")]
#[derive(Debug, Clone)]
pub struct GetUpdateOutput {
    pub update: Update,
}

/// One accepted change, as this service's ledger holds it
/// ([`crate::state::Update`]).
///
/// `parameters` — "the changes that the update requested" — is declared
/// unsupported rather than reported: the ledger records WHICH change a call
/// accepted, not the configuration it carried, so there is nothing stored to
/// report. The member is optional in the model, so an update this emulator
/// answers with carries every member it has a record for and leaves that one out,
/// rather than rendering a configuration no call sent.
#[smithy_macros::smithy(
    shape = "com.amazonaws.rtbfabric#Update",
    unsupported = ["parameters"]
)]
#[derive(Debug, Clone)]
pub struct Update {
    pub update_id: String,
    pub r#type: String,
    pub status: String,
    pub target: UpdateTarget,
    pub created_at: ::aws_smithy_types::DateTime,
    pub error_details: Option<Vec<ErrorDetail>>,
}

/// The resource an accepted change was accepted ON: the gateway itself, a link
/// one of its ends is, or a routing rule of such a link.
///
/// The modelled `gateway` member targets `smithy.api#Unit` — the resource is the
/// gateway the update is addressed through, so the member carries no value of its
/// own — which is why this union is hand-written: see the module docs.
#[derive(Debug, Clone)]
pub enum UpdateTarget {
    /// A change to the gateway's own configuration.
    gateway,
    /// A change to a link, named by that link.
    link(LinkTarget),
    /// A change to a routing rule, named by the rule and the link it routes for.
    routingRule(RoutingRuleTarget),
}

impl UpdateTarget {
    /// The `gateway` member's schema. Its target is `smithy.api#Unit`, a
    /// structure with no members, so its `ShapeType` is `Structure` and the value
    /// written for it is [`UnitValue`] — the empty object.
    const M_GATEWAY: ::aws_smithy_schema::Schema = update_target_member!("gateway", Structure, 0);
    /// The `link` member's schema: a `LinkTarget` structure.
    const M_LINK: ::aws_smithy_schema::Schema = update_target_member!("link", Structure, 1);
    /// The `routingRule` member's schema: a `RoutingRuleTarget` structure.
    const M_ROUTING_RULE: ::aws_smithy_schema::Schema =
        update_target_member!("routingRule", Structure, 2);

    /// This union's own schema, with its members in the order the model declares
    /// them — which is the order their indices above state.
    pub const SCHEMA: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.rtbfabric#UpdateTarget",
            NAMESPACE,
            "UpdateTarget",
        ),
        ::aws_smithy_schema::ShapeType::Union,
        &[&Self::M_GATEWAY, &Self::M_LINK, &Self::M_ROUTING_RULE],
    );
}

/// The value written for a union member whose target is `smithy.api#Unit`: a
/// structure with no members, which every protocol renders as the empty document.
struct UnitValue;

impl ::aws_smithy_schema::serde::SerializableStruct for UnitValue {
    fn serialize_members(
        &self,
        _: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> ::std::result::Result<(), ::aws_smithy_schema::serde::SerdeError> {
        ::std::result::Result::Ok(())
    }
}

impl ::aws_smithy_schema::serde::SerializableStruct for UpdateTarget {
    fn serialize_members(
        &self,
        s: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> ::std::result::Result<(), ::aws_smithy_schema::serde::SerdeError> {
        // A union carries exactly one member, so exactly one is written.
        match self {
            Self::gateway => s.write_struct(&Self::M_GATEWAY, &UnitValue)?,
            Self::link(target) => s.write_struct(&Self::M_LINK, target)?,
            Self::routingRule(target) => s.write_struct(&Self::M_ROUTING_RULE, target)?,
        }
        ::std::result::Result::Ok(())
    }
}

impl ::aws_smithy_schema_server::DeserializableStruct for UpdateTarget {
    fn deserialize(
        d: &mut dyn ::aws_smithy_schema::serde::ShapeDeserializer,
    ) -> ::std::result::Result<Self, ::aws_smithy_schema::serde::SerdeError> {
        let mut members: Vec<&'static str> = Vec::new();
        let mut set: Option<Self> = None;
        d.read_struct(&Self::SCHEMA, &mut |member, d| {
            match member.member_index() {
                Some(0) => {
                    members.push("gateway");
                    // `smithy.api#Unit` carries no value of its own: that the
                    // member is present is what says the target is the gateway.
                    set = Some(Self::gateway);
                }
                Some(1) => {
                    members.push("link");
                    set = Some(Self::link(<LinkTarget as
                        ::aws_smithy_schema_server::DeserializableStruct>::deserialize(d)?));
                }
                Some(2) => {
                    members.push("routingRule");
                    set = Some(Self::routingRule(<RoutingRuleTarget as
                        ::aws_smithy_schema_server::DeserializableStruct>::deserialize(d)?));
                }
                _ => {}
            }
            Ok(())
        })?;
        match set {
            Some(target) if members.len() == 1 => ::std::result::Result::Ok(target),
            _ => ::std::result::Result::Err(::aws_smithy_schema::serde::SerdeError::custom(
                format!(
                    "Each UpdateTarget must contain exactly one member. An UpdateTarget in \
                     your request contains the members [{}].",
                    members.join(", ")
                ),
            )),
        }
    }
}

/// The schema static the scaffold emits beside every declared shape, so a
/// containing shape's codegen can name this union's own schema.
pub static UPDATE_TARGET_SCHEMA: &::aws_smithy_schema::Schema = &UpdateTarget::SCHEMA;

#[smithy_macros::smithy(shape = "com.amazonaws.rtbfabric#LinkTarget")]
#[derive(Debug, Clone, Default)]
pub struct LinkTarget {
    pub link_id: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.rtbfabric#RoutingRuleTarget")]
#[derive(Debug, Clone, Default)]
pub struct RoutingRuleTarget {
    pub link_id: String,
    pub rule_id: String,
}
