// SPDX-License-Identifier: CC0-1.0

//! The rows of [`super`]'s table for the configurations the PRIVATE Amazon ECR registry itself
//! holds, carried in a file of their own so that family's rows live together and [`super`] stays
//! inside the line bound this project holds a file to.

use super::*;

/// What a configuration of the private Amazon ECR registry publishes: the REGISTRY it belongs to,
/// which is also what its `Ref` returns.
///
/// Both such types are in that position for the same reason. `PutSigningConfiguration` keeps ONE
/// signing configuration per registry ("Creates or updates the registry's signing configuration")
/// and `PutRegistryScanningConfiguration` ONE scanning configuration ("Creates or updates the
/// scanning configuration for your private registry"); neither takes an identifier for it, while
/// the calls that report one answer the `registryId` it belongs to — so each resource's identity
/// is that registry, not a name of its own, and a second declaration of either type in the same
/// account names the same resource.
///
/// The registry id is the owning account's id (`RegistryId`: `^[0-9]{12}$`), which this emulator
/// mints, so the value is computed here rather than standing in for one Amazon ECR assigns.
pub(super) fn registry_configuration_return_values(
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let registry_id = ::emulator_server::emulator_account_id().to_string();
    attributes.insert(ECR_REGISTRY_ID_ATTRIBUTE.to_string(), registry_id.clone());
    (registry_id, attributes)
}

/// What a REPOSITORY CREATION TEMPLATE of that registry publishes: the two instants that
/// registry's own clock recorded for it, which no naming rule can compute.
///
/// `Ref` returns the `Prefix` the declaration states — the type's primary identifier, which the
/// naming rules already computed as the resource's physical id — so the identity here is `name`
/// itself. The instants stand in until the create's own answer has been read, exactly as every
/// other published value only the owning service can produce does
/// ([`service_assigned_document`]); `super::super::provisioning::repoint_references` re-points
/// them at what that registry answered.
pub(super) fn creation_template_return_values(
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    for attribute in published_attribute_names(
        crate::state::provisioner::ECR_REPOSITORY_CREATION_TEMPLATE,
    ) {
        attributes.insert(
            (*attribute).to_string(),
            service_assigned_document(name, attribute),
        );
    }
    (name.to_string(), attributes)
}
