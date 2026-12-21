// SPDX-License-Identifier: CC0-1.0

//! `EksAccessEntry`, with its schema and codec written out instead of derived.
//!
//! WHY. `EksAccessEntry$desiredState` is modelled `@required` AND `@clientOptional`
//! (`smithy_query(query="shape", shape="EksAccessEntry")`) — Smithy's statement that the member
//! is not always on the wire — and the member's own documentation says exactly when it is not:
//! "if you don't specify this field, Batch doesn't record a `desiredState` for the compute
//! environment and `DescribeComputeEnvironments` doesn't return one". The entry is still
//! reported for such an environment, because `status` is "the observed state of the access entry
//! on the cluster … a read-only field returned by `DescribeComputeEnvironments`" and that state
//! is observable whether or not a `desiredState` was recorded. The difference is observable:
//! `#[smithy_macros::smithy(shape = ...)]` refuses an `Option<T>` field for a `@required` member
//! and writes it unconditionally, so an environment that recorded none would report
//! `desiredState` as the String default, the empty string — a value the enum does not carry.
//! So the member is held as an `Option` here and written only for an environment that recorded
//! one.
//!
//! Everything else mirrors the derive exactly: the member order and `member_index` values, the
//! shape ids, the write call per member kind, and the value set each enum-targeted member
//! carries, which the request-path validating walk enforces — this structure DOES appear in
//! `CreateComputeEnvironmentInput` and `UpdateComputeEnvironmentInput`, so the
//! `DeserializableStruct` half and the error attribution the derive gives a read raised inside a
//! member are both carried too. What is deliberately absent is what the derive's own output
//! would make inert here: `@jsonName`, which neither member declares — on this service's
//! `restJson1` protocol a member's wire name IS its Smithy member name — and the XML layout
//! traits, read by no JSON codec.

use super::*;

/// `EksAccessEntryDesiredState`'s value set
/// (`smithy_query(query="shape", shape="EksAccessEntryDesiredState")`), which the request-path
/// validating walk enforces on a request that names one.
#[allow(non_upper_case_globals)]
static EKS_ACCESS_ENTRY_M_DESIRED_STATE_TRAITS: ::std::sync::LazyLock<
    ::aws_smithy_schema::TraitMap,
> = ::std::sync::LazyLock::new(|| {
    let mut m = ::aws_smithy_schema::TraitMap::new();
    m.insert(::std::boxed::Box::new(
        ::aws_smithy_schema_server::constraints::EnumTrait::new(&[
            "ENABLED",
            "DISABLED",
            "INHERIT_FROM_CLUSTER",
        ]),
    ));
    m
});

/// `EksAccessEntryStatus`'s value set
/// (`smithy_query(query="shape", shape="EksAccessEntryStatus")`).
#[allow(non_upper_case_globals)]
static EKS_ACCESS_ENTRY_M_STATUS_TRAITS: ::std::sync::LazyLock<::aws_smithy_schema::TraitMap> =
    ::std::sync::LazyLock::new(|| {
        let mut m = ::aws_smithy_schema::TraitMap::new();
        m.insert(::std::boxed::Box::new(
            ::aws_smithy_schema_server::constraints::EnumTrait::new(&["ACTIVE", "INACTIVE"]),
        ));
        m
    });

/// Whether Batch manages an Amazon EKS access entry on the cluster for a compute environment,
/// and what that entry's observed state on the cluster is.
///
/// `desired_state` stays `Option` — an environment that recorded none reports none — and
/// `status` is the read-only member a read fills in (see this module's note).
#[derive(Debug, Clone, Default)]
pub struct EksAccessEntry {
    pub desired_state: Option<String>,
    pub status: Option<String>,
}

#[allow(non_upper_case_globals)]
impl EksAccessEntry {
    pub const M_DESIRED_STATE: ::aws_smithy_schema::Schema = member_schema(
        "com.amazonaws.batch#EksAccessEntry$desiredState",
        "desiredState",
        // An enum-targeted member takes the String shape type, as the derive does for one.
        ::aws_smithy_schema::ShapeType::String,
        0,
    )
    .with_traits(&EKS_ACCESS_ENTRY_M_DESIRED_STATE_TRAITS);

    pub const M_STATUS: ::aws_smithy_schema::Schema = member_schema(
        "com.amazonaws.batch#EksAccessEntry$status",
        "status",
        ::aws_smithy_schema::ShapeType::String,
        1,
    )
    .with_traits(&EKS_ACCESS_ENTRY_M_STATUS_TRAITS);

    pub const SCHEMA: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.batch#EksAccessEntry",
            "com.amazonaws.batch",
            "EksAccessEntry",
        ),
        ::aws_smithy_schema::ShapeType::Structure,
        &[&Self::M_DESIRED_STATE, &Self::M_STATUS],
    );
}

pub static EKS_ACCESS_ENTRY_SCHEMA: &::aws_smithy_schema::Schema = &EksAccessEntry::SCHEMA;

impl ::aws_smithy_schema::serde::SerializableStruct for EksAccessEntry {
    fn serialize_members(
        &self,
        s: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> ::std::result::Result<(), ::aws_smithy_schema::serde::SerdeError> {
        if let ::std::option::Option::Some(value) = self.desired_state.as_ref() {
            s.write_string(&Self::M_DESIRED_STATE, value.as_str())?;
        }
        if let ::std::option::Option::Some(value) = self.status.as_ref() {
            s.write_string(&Self::M_STATUS, value.as_str())?;
        }
        Ok(())
    }
}

impl ::aws_smithy_schema_server::DeserializableStruct for EksAccessEntry {
    fn deserialize(
        d: &mut dyn ::aws_smithy_schema::serde::ShapeDeserializer,
    ) -> ::std::result::Result<Self, ::aws_smithy_schema::serde::SerdeError> {
        let mut entry = Self::default();
        let mut read = |member: &::aws_smithy_schema::Schema,
                        d: &mut dyn ::aws_smithy_schema::serde::ShapeDeserializer|
         -> ::std::result::Result<(), ::aws_smithy_schema::serde::SerdeError> {
            match member.member_index() {
                ::std::option::Option::Some(0) => {
                    entry.desired_state = ::std::option::Option::Some(d.read_string(member)?);
                }
                ::std::option::Option::Some(1) => {
                    entry.status = ::std::option::Option::Some(d.read_string(member)?);
                }
                _ => {}
            }
            Ok(())
        };
        d.read_struct(&Self::SCHEMA, &mut |member, d| {
            read(member, d).map_err(|error| {
                super::container_properties_wire::within_enclosing_member(error, member)
            })
        })?;
        Ok(entry)
    }
}
