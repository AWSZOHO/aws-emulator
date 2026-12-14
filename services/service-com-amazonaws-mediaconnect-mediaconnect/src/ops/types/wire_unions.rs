// SPDX-License-Identifier: CC0-1.0

//! The WIRE layer of every `union` shape this service models: each member's schema, the
//! union's `SCHEMA`, and the serialize/deserialize pair the restJson1 codec drives.
//!
//! A Smithy union member names itself on the JSON wire by its `@jsonName` when the model
//! gives it one, exactly as a structure member does — and every union member of this
//! service carries one (`standard`, `routerOutput`, `nameContains`, …, each the lowerCamel
//! spelling of the member). `@jsonName` is carried on the MEMBER SCHEMA
//! (`aws_smithy_schema::Schema::with_json_name`), which is what the JSON codec reads on
//! both directions: the deserializer matches an object key against it and the serializer
//! writes it. So the member schemas are built HERE, with their `@jsonName` on them, rather
//! than by `#[smithy_macros::smithy(union_for = ...)]`, whose member schemas carry the
//! Smithy member name alone — under which a body keyed the way an AWS SDK keys it matches
//! no member at all and the union reads as empty.
//!
//! [`smithy_unions`] is what keeps all of them identical: the schema, the `@jsonName`
//! wiring, the arity rule ("a union carries exactly one member") and the member reads and
//! writes are written once, so no two unions of this service can disagree about how a union
//! goes on the wire. Each union's Rust enum stays where its operation's types live; only its
//! wire layer is here.
//!
//! A body that selects no single member of a union is refused as the service's own client
//! error rather than as a bare codec failure — see [`union_member_not_set`] for why the
//! failure is raised the way it is.
//!
//! Every entry below — the member list, its order, each member's `@jsonName` and the shape
//! its value takes — is the model's, per
//! `smithy_query(query="shape",shape="<Union>",model_path="services/service-com-amazonaws-mediaconnect-mediaconnect/smithy-model/com-amazonaws-mediaconnect-mediaconnect.json")`.
#![allow(unused_imports)]

use super::*;

/// This service's Smithy namespace: the namespace of every shape id below.
///
/// The absolute shape ids inside [`smithy_unions`] spell it a second time, as a literal
/// inside `concat!`: that macro takes only literals, so a `const` cannot be concatenated
/// into one. The two spellings are the same string, and a mismatch would be a shape id in a
/// namespace this service does not model.
const NAMESPACE: &str = "com.amazonaws.mediaconnect";

/// The `ShapeType` a union member's target shape is written and read as.
macro_rules! union_member_shape_type {
    (structure) => {
        ::aws_smithy_schema::ShapeType::Structure
    };
    (integer) => {
        ::aws_smithy_schema::ShapeType::Integer
    };
    (string_list) => {
        ::aws_smithy_schema::ShapeType::List
    };
}

/// Writes the value of the union member that is set.
macro_rules! union_member_write {
    (structure, $s:ident, $member:expr, $value:expr) => {{
        $s.write_struct($member, $value)?;
    }};
    (integer, $s:ident, $member:expr, $value:expr) => {{
        $s.write_integer($member, *$value)?;
    }};
    (string_list, $s:ident, $member:expr, $value:expr) => {{
        $s.write_list($member, &|__sl| {
            for __item in $value.iter() {
                __sl.write_string($member, __item.as_str())?;
            }
            Ok(())
        })?;
    }};
}

/// Reads the value of the union member the wire carried.
macro_rules! union_member_read {
    (structure, $d:ident, $member:expr, $ty:ty) => {
        <$ty as ::aws_smithy_schema_server::DeserializableStruct>::deserialize($d)?
    };
    (integer, $d:ident, $member:expr, $ty:ty) => {
        $d.read_integer($member)?
    };
    (string_list, $d:ident, $member:expr, $ty:ty) => {{
        let mut __values: $ty = ::std::vec::Vec::new();
        $d.read_list($member, &mut |__dl| {
            __values.push(__dl.read_string($member)?);
            Ok(())
        })?;
        __values
    }};
}

/// The wire layer of one or more Smithy unions whose Rust enums are declared elsewhere in
/// `crate::ops::types`.
///
/// `$name` is both the Rust enum and the union's shape name in [`NAMESPACE`]; `$variant` is
/// both the Rust variant and the Smithy member name; `@ $index` is the member's position in
/// the model's member list (the index the deserializer dispatches on); `= $json` is the
/// member's `@jsonName`, the key it occupies on the JSON wire; and `$kind` is how its target
/// shape goes on the wire — `structure` for a structure, `integer` for an integer, and
/// `string_list` for a list of strings.
macro_rules! smithy_unions {
    (
        $(
            $(#[$meta:meta])*
            $name:ident {
                $(
                    $variant:ident @ $index:literal = $json:literal : $kind:ident($ty:ty)
                ),+ $(,)?
            }
        )+
    ) => {
        $(
            $(#[$meta])*
            impl $name {
                /// The union's member schemas, in the order the model declares them: each
                /// carries its `@jsonName`, which is the key the JSON codec reads and
                /// writes it under, and its index, which is what the read below dispatches
                /// on.
                const MEMBER_SCHEMAS: &'static [::aws_smithy_schema::Schema] = &[
                    $(
                        ::aws_smithy_schema::Schema::new_member(
                            ::aws_smithy_schema::ShapeId::from_static(
                                concat!(
                                    "com.amazonaws.mediaconnect#",
                                    stringify!($name),
                                    "$",
                                    stringify!($variant),
                                ),
                                NAMESPACE,
                                stringify!($variant),
                            ),
                            union_member_shape_type!($kind),
                            stringify!($variant),
                            $index,
                        )
                        .with_json_name($json),
                    )+
                ];

                /// The union's members, in model order, as the schema names them.
                const MEMBERS: &'static [&'static ::aws_smithy_schema::Schema] =
                    &[$(&Self::MEMBER_SCHEMAS[$index],)+];

                /// The union's own schema, naming its members in model order.
                pub const SCHEMA: ::aws_smithy_schema::Schema =
                    ::aws_smithy_schema::Schema::new_struct(
                        ::aws_smithy_schema::ShapeId::from_static(
                            concat!("com.amazonaws.mediaconnect#", stringify!($name)),
                            NAMESPACE,
                            stringify!($name),
                        ),
                        ::aws_smithy_schema::ShapeType::Union,
                        Self::MEMBERS,
                    );
            }

            impl ::aws_smithy_schema::serde::SerializableStruct for $name {
                fn serialize_members(
                    &self,
                    __s: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
                ) -> ::std::result::Result<(), ::aws_smithy_schema::serde::SerdeError> {
                    match self {
                        $(
                            Self::$variant(__value) => union_member_write!(
                                $kind,
                                __s,
                                &Self::MEMBER_SCHEMAS[$index],
                                __value
                            ),
                        )+
                    }
                    Ok(())
                }
            }

            impl ::aws_smithy_schema_server::DeserializableStruct for $name {
                fn deserialize(
                    __d: &mut dyn ::aws_smithy_schema::serde::ShapeDeserializer,
                ) -> ::std::result::Result<Self, ::aws_smithy_schema::serde::SerdeError> {
                    let mut __read: ::std::option::Option<Self> = ::std::option::Option::None;
                    __d.read_struct(&Self::SCHEMA, &mut |__member, __d| {
                        match __member.member_index() {
                            $(
                                ::std::option::Option::Some($index) => {
                                    // A union carries EXACTLY one member, so a second
                                    // member on the wire is ambiguous: refusing it is the
                                    // only place that arity can be enforced, because by
                                    // the time a handler runs the duplicate is already
                                    // unrecoverable.
                                    if __read.is_some() {
                                        return ::std::result::Result::Err(
                                            union_member_not_set(stringify!($name)),
                                        );
                                    }
                                    __read = ::std::option::Option::Some(Self::$variant(
                                        union_member_read!(
                                            $kind,
                                            __d,
                                            &Self::MEMBER_SCHEMAS[$index],
                                            $ty
                                        ),
                                    ));
                                }
                            )+
                            _ => {}
                        }
                        Ok(())
                    })?;
                    __read.ok_or_else(|| union_member_not_set(stringify!($name)))
                }
            }
        )+

        /// Every union shape this service gives a wire layer, by its Smithy shape name.
        ///
        /// Emitted from the very list the schemas above are built from, so it cannot drift
        /// from them; the suite pins it against the MODEL
        /// (`tests/all/union_member_arity.rs`), which is what says the wire layer covers
        /// every union this service declares rather than most of them.
        pub const UNION_SHAPE_NAMES: &[&str] = &[$(stringify!($name),)+];
    };
}

/// The deserialization failure for a union whose wire form carried no SINGLE member of it:
/// none of its members at all, or more than one.
///
/// Raised as the framework's MISSING-MEMBER failure naming the union
/// ([`::aws_smithy_schema_server::missing_member`]) rather than as a free-form codec error,
/// because that is the only deserialization failure the framework describes structurally
/// (`smithy_server_runtime::refusal_of`) and so the only one it asks this service to word
/// (`crate::service::EmulatedService::override_refusal`). A free-form codec error reaches
/// the client in the framework's own envelope under the error code `ValidationException` —
/// which this service declares NOWHERE, so an SDK client branching on the modelled errors of
/// the operation it called (`BadRequestException`, `ConflictException`, the per-resource
/// quota error, …) cannot recognise it. Named this way, the refusal is the service's own
/// `BadRequestException` (HTTP 400) inside its validation envelope, stating the arity rule
/// ([`crate::state::union_arity_detail`]).
///
/// Both ways of breaking the rule raise the same failure because they are the same refusal
/// to a caller: the body did not select one member, so there is no union to hand the
/// handler. The path grows as the error unwinds — each enclosing member names itself on it
/// (`aws_smithy_schema_server::within_member`) — and the union names ITSELF on its end
/// ([`union_arity_path_segment`]), because a union is the one shape whose absent value no
/// member can name: any of its members would have satisfied it.
fn union_member_not_set(union: &str) -> ::aws_smithy_schema::serde::SerdeError {
    ::aws_smithy_schema::serde::SerdeError::MissingMember {
        member_name: union_arity_path_segment(union),
    }
}

/// The violation-path segment a union's arity refusal names the union by: its Smithy shape
/// name in angle brackets, `<SourceEndpointConfiguration>`.
///
/// BRACKETED because every other segment of such a path is a member name, and this model
/// names several members after the very union they target (`RouterInput$MaintenanceSchedule`
/// is one): a bare union name on the end of a path would be indistinguishable from one of
/// those members left out of a request, and the two are different refusals — one says the
/// request named no value for a member, the other that it named no one member of a union. A
/// Smithy identifier admits no bracket, so a bracketed segment names a union and nothing
/// else. It reaches no client: `crate::service::EmulatedService::override_refusal` reads the
/// union back out of it ([`union_of_path_segment`]) and words the refusal from it.
pub fn union_arity_path_segment(union: &str) -> String {
    format!("<{union}>")
}

/// The union a violation-path segment names, or `None` when the segment names a member.
///
/// The inverse of [`union_arity_path_segment`], and the ONE reader of that spelling, so the
/// two cannot disagree about which paths name a union.
pub fn union_of_path_segment(segment: &str) -> Option<&str> {
    segment.strip_prefix('<')?.strip_suffix('>')
}

smithy_unions! {
    // ---- Destination endpoints -------------------------------------------------------
    DestinationEndpointConfiguration {
        Standard @ 0 = "standard": structure(StandardDestinationEndpointConfiguration),
        RouterInput @ 1 = "routerInput": structure(RouterInputDestinationEndpointConfiguration),
    }

    StandardDestinationEndpointNetworkingConfiguration {
        Public @ 0 = "public": structure(PublicDestinationEndpointNetworkingConfiguration),
        Vpc @ 1 = "vpc": structure(VpcDestinationEndpointNetworkingConfiguration),
    }

    StandardDestinationEndpointProtocolConfiguration {
        Rist @ 0 = "rist": structure(RistStandardDestinationEndpointConfiguration),
        SrtListener @ 1 = "srtListener": structure(SrtListenerStandardDestinationEndpointConfiguration),
        SrtCaller @ 2 = "srtCaller": structure(SrtCallerStandardDestinationEndpointConfiguration),
        Rtp @ 3 = "rtp": structure(RtpStandardDestinationEndpointConfiguration),
    }

    DestinationEndpointConnectionDetails {
        Standard @ 0 = "standard": structure(StandardDestinationEndpointConnectionDetails),
        RouterInput @ 1 = "routerInput": structure(RouterInputDestinationEndpointConnectionDetails),
    }

    DestinationEndpointAssociatedResourceDetails {
        Standard @ 0 = "standard": structure(StandardDestinationEndpointAssociatedResourceDetails),
        RouterInput @ 1 = "routerInput": structure(RouterInputDestinationEndpointAssociatedResourceDetails),
    }

    DestinationEndpointFilter {
        RegionNames @ 0 = "regionNames": string_list(Vec<String>),
        DestinationTypes @ 1 = "destinationTypes": string_list(Vec<String>),
        NameContains @ 2 = "nameContains": string_list(Vec<String>),
    }

    // ---- Source endpoints ------------------------------------------------------------
    SourceEndpointConfiguration {
        Standard @ 0 = "standard": structure(StandardSourceEndpointConfiguration),
        RouterOutput @ 1 = "routerOutput": structure(RouterOutputSourceEndpointConfiguration),
    }

    StandardSourceEndpointNetworkingConfiguration {
        Public @ 0 = "public": structure(PublicSourceEndpointNetworkingConfiguration),
        Vpc @ 1 = "vpc": structure(VpcSourceEndpointNetworkingConfiguration),
    }

    StandardSourceEndpointProtocolConfiguration {
        Rist @ 0 = "rist": structure(RistStandardSourceEndpointConfiguration),
        SrtListener @ 1 = "srtListener": structure(SrtListenerStandardSourceEndpointConfiguration),
        SrtCaller @ 2 = "srtCaller": structure(SrtCallerStandardSourceEndpointConfiguration),
        Rtp @ 3 = "rtp": structure(RtpStandardSourceEndpointConfiguration),
    }

    SourceEndpointConnectionDetails {
        Standard @ 0 = "standard": structure(StandardSourceEndpointConnectionDetails),
        RouterOutput @ 1 = "routerOutput": structure(RouterOutputSourceEndpointConnectionDetails),
    }

    SourceEndpointAssociatedResourceDetails {
        Standard @ 0 = "standard": structure(StandardSourceEndpointAssociatedResourceDetails),
        RouterOutput @ 1 = "routerOutput": structure(RouterOutputSourceEndpointAssociatedResourceDetails),
    }

    SourceEndpointFilter {
        RegionNames @ 0 = "regionNames": string_list(Vec<String>),
        SourceTypes @ 1 = "sourceTypes": string_list(Vec<String>),
        NameContains @ 2 = "nameContains": string_list(Vec<String>),
    }

    // ---- Shared endpoint members -----------------------------------------------------
    ResourceShareDetails {
        Owned @ 0 = "owned": structure(OwnedResourceShareDetails),
        Consumed @ 1 = "consumed": structure(ConsumedResourceShareDetails),
    }

    EndpointEncryptionConfiguration {
        SecretsManager @ 0 = "secretsManager": structure(SecretsManagerEndpointEncryptionConfiguration),
        Automatic @ 1 = "automatic": structure(AutomaticEndpointEncryptionConfiguration),
    }

    // ---- Router inputs ---------------------------------------------------------------
    RouterInputConfiguration {
        DestinationEndpoint @ 0 = "destinationEndpoint": structure(DestinationEndpointRouterInputConfiguration),
        Standard @ 1 = "standard": structure(StandardRouterInputConfiguration),
        MediaLiveChannel @ 2 = "mediaLiveChannel": structure(MediaLiveChannelRouterInputConfiguration),
        Failover @ 3 = "failover": structure(FailoverRouterInputConfiguration),
        MediaConnectFlow @ 4 = "mediaConnectFlow": structure(MediaConnectFlowRouterInputConfiguration),
        Merge @ 5 = "merge": structure(MergeRouterInputConfiguration),
    }

    RouterInputProtocolConfiguration {
        Rist @ 0 = "rist": structure(RistRouterInputConfiguration),
        SrtListener @ 1 = "srtListener": structure(SrtListenerRouterInputConfiguration),
        RtmpPush @ 2 = "rtmpPush": structure(RtmpPushRouterInputConfiguration),
        SrtCaller @ 3 = "srtCaller": structure(SrtCallerRouterInputConfiguration),
        Rtp @ 4 = "rtp": structure(RtpRouterInputConfiguration),
    }

    FailoverRouterInputProtocolConfiguration {
        Rist @ 0 = "rist": structure(RistRouterInputConfiguration),
        SrtListener @ 1 = "srtListener": structure(SrtListenerRouterInputConfiguration),
        RtmpPush @ 2 = "rtmpPush": structure(RtmpPushRouterInputConfiguration),
        SrtCaller @ 3 = "srtCaller": structure(SrtCallerRouterInputConfiguration),
        Rtp @ 4 = "rtp": structure(RtpRouterInputConfiguration),
    }

    MergeRouterInputProtocolConfiguration {
        Rtp @ 0 = "rtp": structure(RtpRouterInputConfiguration),
        Rist @ 1 = "rist": structure(RistRouterInputConfiguration),
        SrtListener @ 2 = "srtListener": structure(SrtListenerRouterInputConfiguration),
        SrtCaller @ 3 = "srtCaller": structure(SrtCallerRouterInputConfiguration),
    }

    RouterInputTransitEncryptionKeyConfiguration {
        SecretsManager @ 0 = "secretsManager": structure(SecretsManagerEncryptionKeyConfiguration),
        Automatic @ 1 = "automatic": structure(AutomaticEncryptionKeyConfiguration),
    }

    RouterInputStreamDetails {
        DestinationEndpoint @ 0 = "destinationEndpoint": structure(DestinationEndpointRouterInputStreamDetails),
        Standard @ 1 = "standard": structure(StandardRouterInputStreamDetails),
        MediaLiveChannel @ 2 = "mediaLiveChannel": structure(MediaLiveChannelRouterInputStreamDetails),
        Failover @ 3 = "failover": structure(FailoverRouterInputStreamDetails),
        MediaConnectFlow @ 4 = "mediaConnectFlow": structure(MediaConnectFlowRouterInputStreamDetails),
        Merge @ 5 = "merge": structure(MergeRouterInputStreamDetails),
    }

    RouterInputMetadata {
        TransportStreamMediaInfo @ 0 = "transportStreamMediaInfo": structure(TransportMediaInfo),
        RtmpInfo @ 1 = "rtmpInfo": structure(RtmpSourceMetadataInfo),
    }

    RouterInputFilter {
        NameContains @ 0 = "nameContains": string_list(Vec<String>),
        RegionNames @ 1 = "regionNames": string_list(Vec<String>),
        NetworkInterfaceArns @ 2 = "networkInterfaceArns": string_list(Vec<String>),
        RoutingScopes @ 3 = "routingScopes": string_list(Vec<String>),
        InputTypes @ 4 = "inputTypes": string_list(Vec<String>),
    }

    // ---- Router outputs --------------------------------------------------------------
    RouterOutputConfiguration {
        Standard @ 0 = "standard": structure(StandardRouterOutputConfiguration),
        MediaConnectFlow @ 1 = "mediaConnectFlow": structure(MediaConnectFlowRouterOutputConfiguration),
        MediaLiveInput @ 2 = "mediaLiveInput": structure(MediaLiveInputRouterOutputConfiguration),
        SourceEndpoint @ 3 = "sourceEndpoint": structure(SourceEndpointRouterOutputConfiguration),
    }

    RouterOutputProtocolConfiguration {
        Rist @ 0 = "rist": structure(RistRouterOutputConfiguration),
        SrtListener @ 1 = "srtListener": structure(SrtListenerRouterOutputConfiguration),
        RtmpPush @ 2 = "rtmpPush": structure(RtmpPushRouterOutputConfiguration),
        SrtCaller @ 3 = "srtCaller": structure(SrtCallerRouterOutputConfiguration),
        Rtp @ 4 = "rtp": structure(RtpRouterOutputConfiguration),
    }

    RouterOutputStreamDetails {
        Standard @ 0 = "standard": structure(StandardRouterOutputStreamDetails),
        MediaConnectFlow @ 1 = "mediaConnectFlow": structure(MediaConnectFlowRouterOutputStreamDetails),
        MediaLiveInput @ 2 = "mediaLiveInput": structure(MediaLiveInputRouterOutputStreamDetails),
        SourceEndpoint @ 3 = "sourceEndpoint": structure(SourceEndpointRouterOutputStreamDetails),
    }

    FabricSwitchingConfiguration {
        Immediate @ 0 = "immediate": structure(ImmediateFabricSwitchingConfiguration),
        KeyFrame @ 1 = "keyFrame": structure(KeyFrameFabricSwitchingConfiguration),
    }

    TransportStreamIdConfiguration {
        Passthrough @ 0 = "passthrough": structure(Passthrough),
        Set @ 1 = "set": integer(i32),
    }

    ProgramNumberConfiguration {
        Passthrough @ 0 = "passthrough": structure(Passthrough),
        Set @ 1 = "set": integer(i32),
    }

    ProgramMapTablePidConfiguration {
        Passthrough @ 0 = "passthrough": structure(Passthrough),
        Set @ 1 = "set": integer(i32),
    }

    ProgramClockReferencePidConfiguration {
        Passthrough @ 0 = "passthrough": structure(Passthrough),
        Set @ 1 = "set": integer(i32),
    }

    RouterOutputFilter {
        RegionNames @ 0 = "regionNames": string_list(Vec<String>),
        NetworkInterfaceArns @ 1 = "networkInterfaceArns": string_list(Vec<String>),
        RoutingScopes @ 2 = "routingScopes": string_list(Vec<String>),
        OutputTypes @ 3 = "outputTypes": string_list(Vec<String>),
        RoutedInputArns @ 4 = "routedInputArns": string_list(Vec<String>),
        NameContains @ 5 = "nameContains": string_list(Vec<String>),
    }

    // ---- Router network interfaces ---------------------------------------------------
    RouterNetworkInterfaceConfiguration {
        Public @ 0 = "public": structure(PublicRouterNetworkInterfaceConfiguration),
        Vpc @ 1 = "vpc": structure(VpcRouterNetworkInterfaceConfiguration),
    }

    RouterNetworkInterfaceFilter {
        RegionNames @ 0 = "regionNames": string_list(Vec<String>),
        NetworkInterfaceTypes @ 1 = "networkInterfaceTypes": string_list(Vec<String>),
        NameContains @ 2 = "nameContains": string_list(Vec<String>),
    }

    // ---- Maintenance, quality analysis and flow-side encryption ----------------------
    MaintenanceConfiguration {
        PreferredDayTime @ 0 = "preferredDayTime": structure(PreferredDayTimeMaintenanceConfiguration),
        Default @ 1 = "default": structure(DefaultMaintenanceConfiguration),
    }

    MaintenanceSchedule {
        Window @ 0 = "window": structure(WindowMaintenanceSchedule),
    }

    RouterContentQualityAnalysisConfiguration {
        ContentLevel @ 0 = "contentLevel": structure(ContentQualityAnalysisFeatureConfiguration),
    }

    FlowTransitEncryptionKeyConfiguration {
        SecretsManager @ 0 = "secretsManager": structure(SecretsManagerEncryptionKeyConfiguration),
        Automatic @ 1 = "automatic": structure(AutomaticEncryptionKeyConfiguration),
    }

    MediaLiveTransitEncryptionKeyConfiguration {
        SecretsManager @ 0 = "secretsManager": structure(SecretsManagerEncryptionKeyConfiguration),
        Automatic @ 1 = "automatic": structure(AutomaticEncryptionKeyConfiguration),
    }

    TlsEncryptionConfiguration {
        Public @ 0 = "public": structure(PublicTlsEncryptionConfiguration),
    }

    RtmpPushNamingConfiguration {
        Manual @ 0 = "manual": structure(ManualRtmpPushNamingConfiguration),
        Automatic @ 1 = "automatic": structure(AutomaticRtmpPushNamingConfiguration),
    }
}
