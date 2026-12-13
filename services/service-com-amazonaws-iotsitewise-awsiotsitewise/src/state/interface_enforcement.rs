// SPDX-License-Identifier: CC0-1.0

//! What an applied interface requires of the asset model it is applied to: which
//! interfaces a model implements, and which of their mapped properties the model
//! is not allowed to drop.
//!
//! An interface relationship is stored once
//! ([`super::InterfaceRelationshipRecord`]) and read from here by every
//! operation that reports or enforces it, so a read of a model's interfaces and
//! a write that would break one cannot disagree about what is applied.

use super::*;

impl ComAmazonawsIotsitewiseAwsiotsitewiseState {
    /// The interface asset models applied to `asset_model_id`, by their own ids,
    /// lowest first.
    ///
    /// One entry per stored application of an interface to this model, which is
    /// what a read of the model reports as the interfaces it implements. Sorted,
    /// so two reads of one store report one order; empty for a model no
    /// interface was applied to. `asset_model_id` is a STORED id — resolve a
    /// `CustomID` label with [`Self::resolve_asset_model_id`] first.
    pub fn applied_interface_ids(&self, asset_model_id: &str) -> Vec<String> {
        let mut applied: Vec<String> = self
            .interface_relationships
            .values()
            .filter(|relationship| relationship.asset_model_id == asset_model_id)
            .map(|relationship| relationship.interface_asset_model_id.clone())
            .collect();
        applied.sort();
        applied
    }

    /// The interface whose mapped properties `kept` would stop implementing: the
    /// id of an interface asset model applied to `asset_model_id` that maps one
    /// of its properties to a property of this model that is not among `kept`.
    ///
    /// A model an interface is applied to has to carry a property for every
    /// property the interface maps onto it, so a write that leaves one of those
    /// out breaks the application rather than changing it. Answered against the
    /// property list a call WOULD write, before it writes anything, and from the
    /// stored mappings rather than by re-deriving them, so the properties the
    /// application really paired are the ones enforced. `None` when the model
    /// implements no interface, or when every mapped property survives. The
    /// lowest interface id wins, so a write that breaks several is refused for
    /// one of them in one order.
    pub fn interface_requiring_dropped_property(
        &self,
        asset_model_id: &str,
        kept: &[AssetModelProperty],
    ) -> Option<String> {
        let mut breached: Vec<&str> = self
            .interface_relationships
            .values()
            .filter(|relationship| relationship.asset_model_id == asset_model_id)
            .filter(|relationship| {
                relationship.property_mappings.iter().any(|mapping| {
                    !kept.iter().any(|property| {
                        property.id.as_deref() == Some(mapping.asset_model_property_id.as_str())
                    })
                })
            })
            .map(|relationship| relationship.interface_asset_model_id.as_str())
            .collect();
        breached.sort_unstable();
        breached.first().map(|id| (*id).to_string())
    }
}

/// How this service states that an asset model may not stop implementing a
/// property of an interface applied to it: the asset model the write addressed
/// and the interface asset model whose mapping it would have broken.
pub fn interface_properties_required_message(
    asset_model_label: &str,
    interface_asset_model_id: &str,
) -> String {
    format!(
        "Enforced AssetModel must implement all properties in the Interface, \
         assetModelId : {asset_model_label}, \
         interfaceAssetModelId : {interface_asset_model_id}"
    )
}

/// How this service states that no interface relationship stands between the two
/// asset models a request named: the relationship is the APPLICATION of one to
/// the other, so a pair nothing applied is an absent relationship rather than an
/// empty answer.
pub fn interface_not_enforced_message() -> String {
    "Interface is not enforced to the asset model".to_string()
}

/// How this service states that the asset model a request named as an interface
/// is not one: only a model of the `INTERFACE` type can be applied as an
/// interface, which is a rule about the TYPE and so names no model.
pub fn interface_type_required_message() -> String {
    "Interface model must be type Interface".to_string()
}

/// How this service states that no asset can be created from an asset model of
/// the `INTERFACE` type: an interface is APPLIED to other asset models rather
/// than instantiated, which is a rule about the type and so names no model.
pub fn asset_from_interface_type_message() -> String {
    "Creating Asset from Interface type AssetModel is not allowed.".to_string()
}

/// How this service states that an INTERFACE asset model another asset model
/// still implements cannot be removed.
///
/// Its one variable part is the interface asset model the request named, which
/// is the model that cannot go; the asset models enforcing it are stated as the
/// class of dependant they are rather than listed, however many there are.
pub fn interface_in_use_message(interface_asset_model_id: &str) -> String {
    format!(
        "Can not delete interface model: {interface_asset_model_id}, \
         there are enforced asset models"
    )
}
