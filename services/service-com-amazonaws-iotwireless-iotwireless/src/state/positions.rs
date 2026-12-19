// SPDX-License-Identifier: CC0-1.0

//! The POSITION a wireless device or a wireless gateway carries: the GeoJSON payload an
//! update records for one, the reader that reports it back, and the refusal of a request
//! that addresses a resource the account does not hold under the type it named.
//!
//! Part of [`crate::state`] — the two resource records live there, each holding its own
//! position, so a resource's position is created and dropped WITH that resource and no
//! second map can disagree with the store about which resources exist.
//!
//! # The rule
//!
//! A position call addresses its resource by a pair: the kind of resource
//! (`PositionResourceType`) and an identifier of that kind. The identifier is resolved only
//! in the store the named kind owns, so an identifier that store does not hold — one a
//! delete has removed, or one that belongs to the OTHER kind — resolves to nothing and is
//! refused with this API's own `ResourceNotFoundException`
//! ([`position_resource_not_found`]), whose sentence belongs to the position pair rather
//! than to the kind of resource it could not resolve.
//!
//! The position itself is an attribute OF the resolved resource: an update writes it on the
//! record and the reader reports what that record holds. A resource the store HOLDS that
//! nothing has located yet carries no position, which is a resource reported with no position
//! rather than a resource that is not there — the refusal is about the resource, never about
//! what it carries. A call carrying a payload of no bytes names no position at all, so it
//! records none.
//!
//! What a recorded position IS — the document held for the payload an update submitted — is
//! [`super::position_document`]'s.
//!
//! At most one document is held per stored resource and each is bounded by the payload the
//! update carried ([`MAX_GEO_JSON_PAYLOAD_BYTES`]) plus the fixed properties a held position
//! states, so this store stays bounded by the device and gateway ceilings the creates already
//! enforce. Nothing here reads outside this service's store or can panic on a request value.

use super::*;

/// The largest position payload this emulator records for one resource.
///
/// A ceiling, not a guess at AWS's published quota: it exists so repeated updates cannot
/// grow the emulator's heap without bound. The member carries no modelled length
/// (`smithy_query(query="shape", shape="GeoJsonPayload")` is a plain blob) and
/// `UpdateResourcePosition` models no quota error (`smithy_query(query="operation",
/// operation="UpdateResourcePosition")` lists AccessDenied / InternalServer /
/// ResourceNotFound / Throttling / Validation), so a payload past this refuses with
/// `ValidationException`. It is orders of magnitude above the coordinate geometry the
/// operation documents ("The position coordinates are based on the World Geodetic System
/// (WGS84)"), so no position a caller means to record is refused by it.
pub const MAX_GEO_JSON_PAYLOAD_BYTES: usize = 64 * 1024;

/// The member a position refusal names: the SHAPE member the payload reached
/// (`smithy_query(query="operation", operation="UpdateResourcePosition")` —
/// `GeoJsonPayload`, bound `@httpPayload`), not a spelling of the body it arrived in.
const GEO_JSON_PAYLOAD_MEMBER: &str = "GeoJsonPayload";

/// The `ValidationException` body for a position payload past
/// [`MAX_GEO_JSON_PAYLOAD_BYTES`]: the sentence this service's own checks state a refused
/// member value with, naming the member at fault and the ceiling it exceeded.
pub fn oversized_geo_json_payload(payload_bytes: usize) -> ValidationException {
    ValidationException {
        message: Some(format!(
            "{GEO_JSON_PAYLOAD_MEMBER} must be at most {MAX_GEO_JSON_PAYLOAD_BYTES} bytes, \
             got {payload_bytes}"
        )),
    }
}

/// The sentence this service's 404 carries when a position call cannot resolve the resource
/// it addressed: one wholly fixed text, interpolating neither the kind nor the identifier the
/// request carried.
///
/// RECORDED: an `UpdateResourcePosition` addressed to a wireless gateway a delete has removed,
/// and one carrying a well-formed identifier under the OTHER `PositionResourceType`, are both
/// answered `ResourceNotFoundException` with exactly this sentence — not the wording either
/// resource kind's own operations use ([`WIRELESS_DEVICE_NOT_FOUND_MESSAGE`],
/// [`wireless_gateway_not_found`]). The sentence belongs to the API that refuses rather than
/// to the kind of resource it could not resolve, which is why this service already carries
/// several wordings of this one error class; the downlink send happens to word it the same
/// way ([`DOWNLINK_SEND_NOT_FOUND_MESSAGE`]), and each stays its own recorded fact.
pub const POSITION_RESOURCE_NOT_FOUND_MESSAGE: &str = "Resource not found.";

/// The `ResourceNotFoundException` body a position call refuses a pair it cannot resolve
/// with: a resource the account does not hold under the `PositionResourceType` the request
/// named.
///
/// The sentence is [`POSITION_RESOURCE_NOT_FOUND_MESSAGE`], one wholly fixed text, and the
/// two optional members REPORT the resource the lookup could not resolve: `ResourceId` the
/// identifier the request addressed it by and `ResourceType` the kind the request named it
/// under, which is what the model documents them as ("Id of the not found resource", "Type of
/// the ... found resource") — the members answer for the resource, not for the sentence, so a
/// refusal whose text spells out no type-and-id pair still reports both, exactly as
/// [`wireless_device_not_found`] already does for a kind whose sentence names nothing either.
///
/// RECORDED: the refusal of a position write naming a resource under the other
/// `PositionResourceType` reports `ResourceType` as the type the REQUEST named, rather than
/// the kind of resource that identifier happens to name elsewhere in the store.
///
/// One function, so the position pair's read and its update refuse an unresolved pair
/// identically whichever kind it named.
pub fn position_resource_not_found(
    resource_type: &str,
    resource_identifier: &str,
) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(POSITION_RESOURCE_NOT_FOUND_MESSAGE.to_string()),
        resource_id: Some(resource_identifier.to_string()),
        resource_type: Some(resource_type.to_string()),
    }
}

impl ComAmazonawsIotwirelessIotwirelessState {
    /// Whether the account holds the resource a position call addresses.
    ///
    /// The position is an attribute OF a resource, so the two kinds
    /// `PositionResourceType` names are resolved against the stores that hold them, each by
    /// its own `Id`; a kind outside that pair resolves to nothing.
    #[must_use]
    pub fn holds_position_resource(&self, resource_type: &str, resource_identifier: &str) -> bool {
        match resource_type {
            "WirelessDevice" => self.wireless_devices.contains_key(resource_identifier),
            "WirelessGateway" => self.wireless_gateways.contains_key(resource_identifier),
            _ => false,
        }
    }

    /// The position document `resource_type`/`resource_identifier` holds, or `None` when the
    /// account holds no such resource or nothing has recorded a position on it.
    ///
    /// The two cases are told apart by [`Self::holds_position_resource`], which is what
    /// decides the refusal: a read of a resource the store holds answers the position it
    /// carries — nothing at all for one nothing has located — and only a pair that names no
    /// resource is refused.
    #[must_use]
    pub fn resource_position(
        &self,
        resource_type: &str,
        resource_identifier: &str,
    ) -> Option<&[u8]> {
        match resource_type {
            "WirelessDevice" => self
                .wireless_devices
                .get(resource_identifier)
                .and_then(|device| device.position.as_deref()),
            "WirelessGateway" => self
                .wireless_gateways
                .get(resource_identifier)
                .and_then(|gateway| gateway.position.as_deref()),
            _ => None,
        }
    }

    /// Record `payload` as the position of `resource_type`/`resource_identifier`, replacing
    /// whatever that resource held, and report whether the account holds such a resource to
    /// record it on.
    ///
    /// A `false` writes nothing, which is what lets the update answer the modelled 404 from
    /// one lookup. What is recorded is the DOCUMENT the submitted payload stands for
    /// ([`recorded_position_document`]) — the caller's own geometry with the properties every
    /// held position carries — so an overwrite leaves a complete document behind exactly as
    /// the first write did, and the instant such a write is stamped with is the one it
    /// happened at ([`creation_instant`]). A caller that named no position never reaches
    /// here, so no resource is left holding an empty one.
    #[must_use]
    pub fn set_resource_position(
        &mut self,
        resource_type: &str,
        resource_identifier: &str,
        payload: &[u8],
    ) -> bool {
        let slot = match resource_type {
            "WirelessDevice" => self
                .wireless_devices
                .get_mut(resource_identifier)
                .map(|device| &mut device.position),
            "WirelessGateway" => self
                .wireless_gateways
                .get_mut(resource_identifier)
                .map(|gateway| &mut gateway.position),
            _ => None,
        };
        match slot {
            Some(position) => {
                *position = Some(recorded_position_document(payload, creation_instant()));
                true
            }
            None => false,
        }
    }
}
