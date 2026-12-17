// SPDX-License-Identifier: CC0-1.0

//! The Amazon Web Services Agent Registry family's stand-in return values, carried in a file of
//! their own so that family's rows live together and [`super`] stays inside the line bound this
//! project holds a file to.

use super::*;

/// The stand-in `Ref` and `Fn::GetAtt` values of the Agent Registry REGISTRY and of the RECORD
/// inside one, computed off the table's own frame so neither type's locals sit in it.
///
/// The REGISTRY: "Ref returns the registry ARN" — the type's primary identifier and one of the
/// two forms every `RegistryIdentifier` of that service accepts — and `Fn::GetAtt` reads that
/// ARN, the `RegistryId` inside it, the status the registry is in and the two instants of that
/// service's clock. That service MINTS the id: `CreateRegistry` takes the registry's name and
/// its configuration and no identifier at all, answering the `registryArn` whose resource path
/// carries 12 to 16 characters of its own (`RegistryArn`:
/// `…:registry/[a-zA-Z0-9]{12,16}$`), so the ARN and the id here are STAND-INS of those forms.
///
/// The RECORD: "Ref returns the record ARN" the same way, and `Fn::GetAtt` reads that ARN, the
/// `RecordId` inside it and the ARN of the registry holding it beside the status and the two
/// instants. `CreateRegistryRecord` mints the record id and nests it under the registry's own
/// path (`RegistryRecordArn`: `…:registry/[a-zA-Z0-9]{12,16}/record/[a-zA-Z0-9]{12}$`), and the
/// registry the record belongs to is a `Ref` the declaration states rather than anything these
/// rules compute — so the registry path of this stand-in is derived from the record's own name
/// like the record segment is.
///
/// Every other published attribute is one no naming rule can compute: the status that service
/// settles the resource at and the instants of its clock reach the resource off that service's
/// own report of it, so each stands here as the document a not-yet-created resource publishes
/// ([`service_assigned_document`]).
///
/// Either way `super::provisioning` re-points what is published here at what the create really
/// answered ([`super::provisioner::Provisioner::AgentRegistryRegistry`],
/// [`super::provisioner::Provisioner::AgentRegistryRegistryRecord`]).
pub(super) fn agent_registry_stand_in(
    resource_type: &str,
    name: &str,
    region: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let registry_id = derived_digits(
        agent_registry_resources::AGENT_REGISTRY_REGISTRY_ID_SALT,
        name,
        agent_registry_resources::AGENT_REGISTRY_REGISTRY_ID_CHARACTERS,
        Alphabet::Lower,
    );
    let registry_arn = ::emulator_server::emulator_arn(
        agent_registry_resources::AGENT_REGISTRY_ARN_NAMESPACE,
        region,
        &format!(
            "{}/{registry_id}",
            agent_registry_resources::AGENT_REGISTRY_REGISTRY_PATH
        ),
    );
    let (identity, published, computed) =
        if resource_type == agent_registry_resources::AGENT_REGISTRY_REGISTRY {
            (
                registry_arn.clone(),
                agent_registry_resources::AGENT_REGISTRY_REGISTRY_ATTRIBUTES,
                vec![
                    (
                        agent_registry_resources::AGENT_REGISTRY_REGISTRY_ARN_ATTRIBUTE,
                        registry_arn,
                    ),
                    (
                        agent_registry_resources::AGENT_REGISTRY_REGISTRY_ID_ATTRIBUTE,
                        registry_id,
                    ),
                ],
            )
        } else {
            let record_id = derived_digits(
                agent_registry_resources::AGENT_REGISTRY_RECORD_ID_SALT,
                name,
                agent_registry_resources::AGENT_REGISTRY_RECORD_ID_CHARACTERS,
                Alphabet::Lower,
            );
            let record_arn = format!(
                "{registry_arn}/{}/{record_id}",
                agent_registry_resources::AGENT_REGISTRY_RECORD_PATH
            );
            (
                record_arn.clone(),
                agent_registry_resources::AGENT_REGISTRY_RECORD_ATTRIBUTES,
                vec![
                    (
                        agent_registry_resources::AGENT_REGISTRY_RECORD_ARN_ATTRIBUTE,
                        record_arn,
                    ),
                    (
                        agent_registry_resources::AGENT_REGISTRY_RECORD_ID_ATTRIBUTE,
                        record_id,
                    ),
                    (
                        agent_registry_resources::AGENT_REGISTRY_REGISTRY_ARN_ATTRIBUTE,
                        registry_arn,
                    ),
                ],
            )
        };
    for (attribute, value) in &computed {
        attributes.insert((*attribute).to_string(), value.clone());
    }
    for attribute in published.iter().filter(|attribute| {
        !computed
            .iter()
            .any(|(computed, _)| computed == *attribute)
    }) {
        attributes.insert(
            (*attribute).to_string(),
            service_assigned_document(name, attribute),
        );
    }
    (identity, attributes)
}
