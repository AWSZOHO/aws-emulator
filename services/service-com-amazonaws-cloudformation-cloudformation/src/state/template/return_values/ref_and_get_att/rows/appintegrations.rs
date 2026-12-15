// SPDX-License-Identifier: CC0-1.0

//! The Amazon AppIntegrations family's stand-in return values, carried in a file of their own
//! so that family's rows live together and [`super`] stays inside the line bound this project
//! holds a file to.

use super::*;

/// The stand-in `Ref` and `Fn::GetAtt` values of the Amazon AppIntegrations APPLICATION and EVENT
/// INTEGRATION, computed off this match's own frame so neither type's locals sit in it.
///
/// The APPLICATION: "Ref returns the Application ARN" — the type's primary identifier — and
/// `Fn::GetAtt` reads that ARN under `ApplicationArn` beside the `Id` inside it. That service
/// MINTS both: `CreateApplication` takes the application's name, its namespace and its source
/// configuration and no identifier at all, and answers the `Id` it assigned (a `UUID`) with the
/// `Arn` built around it — `application/<id>` under that service's own ARN namespace. So both
/// values are STAND-INS of those forms.
///
/// The EVENT INTEGRATION: "Ref returns the name of the event integration" — the handle every call
/// of that service on one takes, so the physical id is that name — and
/// `Fn::GetAtt EventIntegrationArn` reads the ARN AppIntegrations minted for it, which is
/// `event-integration/<name>` under that same namespace: the very ARN that service mints, both
/// being built from the one account id this emulator mints and the integration's name.
///
/// Either way `super::provisioning` re-points what is published here at what the create really
/// answered ([`super::provisioner::Provisioner::AppIntegrationsResource`]).
pub(super) fn appintegrations_stand_in(
    resource_type: &str,
    name: &str,
    region: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    if resource_type == appintegrations_resources::APPINTEGRATIONS_EVENT_INTEGRATION {
        attributes.insert(
            appintegrations_resources::EVENT_INTEGRATION_ARN_ATTRIBUTE.to_string(),
            ::emulator_server::emulator_arn(
                APPINTEGRATIONS_ARN_NAMESPACE,
                region,
                &format!("{APPINTEGRATIONS_EVENT_INTEGRATION_PATH}/{name}"),
            ),
        );
        return (name.to_string(), attributes);
    }
    let id = generated_uuid(resource_type, name);
    let arn = ::emulator_server::emulator_arn(
        APPINTEGRATIONS_ARN_NAMESPACE,
        region,
        &format!("{APPINTEGRATIONS_APPLICATION_PATH}/{id}"),
    );
    attributes.insert(
        appintegrations_resources::APPLICATION_ARN_ATTRIBUTE.to_string(),
        arn.clone(),
    );
    attributes.insert(
        appintegrations_resources::APPLICATION_ID_ATTRIBUTE.to_string(),
        id,
    );
    (arn, attributes)
}
