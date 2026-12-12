// SPDX-License-Identifier: CC0-1.0

//! The answer a successful DELETE of this service carries: the id of the record it
//! removed.
//!
//! `DeleteComponent`, `DeleteForm` and `DeleteTheme` are the three operations of this
//! service that remove a resource addressed by an `id` in the request path, and the model
//! gives each of them the EMPTY output shape
//! (`smithy_query(query="operation", operation="DeleteComponent,DeleteForm,DeleteTheme")`
//! reports `output_shape: "Unit"` for all three, with `http.code: 200,
//! codeDefaulted: true` — so neither the body nor the status is a modelled fact). What
//! the service answers is therefore recorded behaviour: a JSON object whose single member
//! `id` names the record the call removed, which is what lets a client read the deleted
//! entity's id back off its own delete response, and what gives that response a
//! representation for the service's front door to put an `ETag` validator on
//! ([`crate::service::front_door`]).
//!
//! One shape serves all three deletes, because one shape is what they answer: the member
//! set, the wire name and the value's meaning are identical, and a shape id is not on the
//! wire under restJson1 (the protocol reads an output schema only to decide whether the
//! answer has a body and which member is its payload —
//! `vendor/smithy-schema-server/src/rest_json.rs`). The value is taken from the record the
//! store REMOVED rather than from the request path, so the answer reports what the service
//! did.
//!
//! No `@http` trait is attached here: the status of a success is an operation fact the
//! framework reads from `Operation::SUCCESS_STATUS`, never from the output shape (the
//! generator states that rule in `vendor/smithy-macros`, and every macro-derived output of
//! this service carries no `@http` either).
#![allow(unused_imports)]

use super::*;

/// One record a delete removed, as the answer names it.
#[derive(Debug, Clone, Default)]
pub struct DeletedRecord {
    /// The id of the removed record — the value the store held for it, which is also the
    /// id the request addressed it by.
    pub id: String,
}

impl DeletedRecord {
    /// The `id` member, written as the codec writes any string member of a structure: the
    /// wire name is the JSON key the answer carries.
    pub const M_ID: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_member(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.amplifyuibuilder#DeletedRecord$id",
            "com.amazonaws.amplifyuibuilder",
            "id",
        ),
        ::aws_smithy_schema::ShapeType::String,
        "id",
        0,
    );

    /// The structure the answer renders as. NOT `smithy.api#Unit`: that is the one shape
    /// the renderers treat as bodyless, so a Unit-shaped answer could carry no member at
    /// all.
    pub const SCHEMA: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.amplifyuibuilder#DeletedRecord",
            "com.amazonaws.amplifyuibuilder",
            "DeletedRecord",
        ),
        ::aws_smithy_schema::ShapeType::Structure,
        &[&Self::M_ID],
    );
}

/// The output schema every delete of this service names.
pub static DELETED_RECORD_SCHEMA: &::aws_smithy_schema::Schema = &DeletedRecord::SCHEMA;

impl ::aws_smithy_schema::serde::SerializableStruct for DeletedRecord {
    fn serialize_members(
        &self,
        s: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> ::std::result::Result<(), ::aws_smithy_schema::serde::SerdeError> {
        s.write_string(&Self::M_ID, self.id.as_str())
    }
}
