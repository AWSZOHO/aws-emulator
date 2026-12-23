// SPDX-License-Identifier: CC0-1.0

//! A `Tag` of an ACME endpoint's `CertificateTags`, as the WIRE carries it: the modelled
//! key and value, plus the shape discriminator written beside them.
//!
//! WHY THIS MODULE EXISTS. Where this service's recorded wire carries a serialized
//! structure's identity, it carries it as the AWS JSON family's `__type` member — the
//! structure's own shape name, written beside the structure's members. A model declares no
//! member for it (it is a fact of the protocol, not of the shape) and
//! `#[smithy_macros::smithy(shape = ...)]` admits exactly the model's member list, so a
//! structure whose serialization carries the discriminator cannot express it through the
//! derive at all. The ACME endpoint's certificate tag list is recorded with it on every
//! element, so its ELEMENT is this type: the modelled [`Tag`], serialized with the
//! discriminator ahead of the members the derive writes.
//!
//! It is the element type of `AcmeEndpoint$CertificateTags` and
//! `AcmeEndpointSummary$CertificateTags` — the two projections of one stored ACME endpoint
//! record ([`crate::state::acme_endpoint_detail`],
//! [`crate::state::acme_endpoint_summary`]) — and of nothing else, so a tag list another
//! shape carries keeps the two members the model declares, which is how this service's
//! other tag lists are recorded and what this crate's suites pin them to.
//!
//! The member schema below is the one the framework's own error-envelope discriminator
//! uses (`vendor/smithy-schema-server/src/rpc.rs`), spelled as the one other service that
//! writes the discriminator on a success body spells it
//! (`services/service-com-amazonaws-b2bi-b2bi/src/service/wire.rs`).
//!
//! WHAT IS DELIBERATELY ABSENT: a hand-written struct schema. The JSON codec takes each
//! object key from the MEMBER schema the value is written with and never from the
//! enclosing structure's member list, so the structure being serialized keeps the model's
//! own schema and only the discriminator's member schema is declared here.

use super::*;
use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeDeserializer, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};
use ::aws_smithy_schema_server::DeserializableStruct;

/// Schema for the `__type` member itself.
///
/// The awsJson codec reads a member's wire key off its name, so the name given here IS the
/// key written and the index is unused. It is a member of no modelled shape — which is why
/// the discriminator cannot come from a shape declaration and is written here instead — so
/// it lives in the `smithy.api` namespace the framework's own error-envelope discriminator
/// uses rather than colliding with one of this service's shapes.
static TYPE_MEMBER_SCHEMA: Schema = Schema::new_member(
    ShapeId::from_static("smithy.api#__type", "smithy.api", "__type"),
    ShapeType::String,
    "__type",
    0,
)
.with_json_name("__type");

/// The structure the discriminator names, held as a `static` so its shape name is borrowed
/// for `'static`: the model's own `Tag`, unchanged.
static TAG_SCHEMA: Schema = Tag::SCHEMA;

/// A `Tag` serialized with the AWS JSON shape discriminator beside its members.
#[derive(Debug, Clone, Default)]
pub struct AcmeCertificateTag(pub Tag);

impl AcmeCertificateTag {
    /// The schema of the structure being serialized: the model's `Tag`, so the element is
    /// the modelled shape and nothing about the member's declaration changes.
    pub const SCHEMA: Schema = Tag::SCHEMA;

    /// The discriminator's value: the shape name of the structure serialized, read off
    /// that structure's own schema rather than written out again.
    fn discriminator() -> &'static str {
        TAG_SCHEMA.shape_id().shape_name()
    }
}

impl From<Tag> for AcmeCertificateTag {
    fn from(tag: Tag) -> Self {
        Self(tag)
    }
}

impl SerializableStruct for AcmeCertificateTag {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(&TYPE_MEMBER_SCHEMA, Self::discriminator())?;
        self.0.serialize_members(s)
    }
}

impl DeserializableStruct for AcmeCertificateTag {
    fn deserialize(d: &mut dyn ShapeDeserializer) -> Result<Self, SerdeError> {
        Ok(Self(Tag::deserialize(d)?))
    }
}
