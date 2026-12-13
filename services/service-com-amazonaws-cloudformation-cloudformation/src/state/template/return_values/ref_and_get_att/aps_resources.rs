// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the four Amazon Managed Service for Prometheus types and what
//! `Fn::GetAtt` reads off it — one concern of [`super`], carried here so that family's rows live
//! together and that file stays inside the line bound this project holds a file to.
//!
//! Three of the four publish the ARN that service holds the resource under, which is also what
//! their `Ref` returns, and two of those three carry an identifier that service MINTS — the
//! `ws-` id of a workspace and the `ad-` id of an anomaly detector — so the values here are
//! STAND-INS of those forms, which the deployment re-points at what the create really answered
//! ([`crate::state::provisioner::aps_resources`]). A workspace's PROMETHEUS ENDPOINT is that
//! service's own address for the workspace and no value a template could state, so it stands in
//! until that service has reported it.
//!
//! A RESOURCE POLICY is the fourth: the document attached to ONE workspace, which every call of
//! that service on it addresses by that workspace's ARN alone — so the `WorkspaceArn` its own
//! declaration states is its identity (what the naming rules already computed for it) and it
//! publishes no attribute of its own.

use super::*;

/// What `Ref` returns for a resource of one of the three types that publish an ARN, and what
/// `Fn::GetAtt` reads off it.
///
/// `attributes` is the map the caller is building for the resource, so a row here adds to the
/// one map every row of the table adds to. A resource POLICY is not one of these: it reaches
/// the table's default — its physical id is the `WorkspaceArn` the naming rules read out of its
/// own declaration — so it is left to that default rather than given a row of its own.
pub(super) fn aps_return_values(
    resource_type: &str,
    properties: &Value,
    region: &str,
    name: &str,
    scope: &Scope<'_>,
    budget: &mut Budget,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let arn = match resource_type {
        APS_WORKSPACE => {
            let workspace_id = minted_id(APS_WORKSPACE_ID_PREFIX, resource_type, name);
            let arn = aps_arn(region, APS_WORKSPACE_PATH, &workspace_id);
            attributes.insert(APS_WORKSPACE_ID_ATTRIBUTE.to_string(), workspace_id);
            attributes.insert(
                APS_PROMETHEUS_ENDPOINT_ATTRIBUTE.to_string(),
                service_assigned_document(name, APS_PROMETHEUS_ENDPOINT_ATTRIBUTE),
            );
            arn
        }
        APS_ANOMALY_DETECTOR => {
            let detector_id = minted_id(APS_ANOMALY_DETECTOR_ID_PREFIX, resource_type, name);
            let arn = aps_arn(
                region,
                APS_ANOMALY_DETECTOR_PATH,
                &format!(
                    "{}/{detector_id}",
                    declared_workspace_id(properties, name, scope, budget)
                ),
            );
            attributes.insert(APS_ANOMALY_DETECTOR_ID_ATTRIBUTE.to_string(), detector_id);
            arn
        }
        // A namespace's own name is what the declaration states, and the workspace it lives in
        // is the other half of the ARN that service holds it under.
        APS_RULE_GROUPS_NAMESPACE => aps_arn(
            region,
            APS_RULE_GROUPS_NAMESPACE_PATH,
            &format!(
                "{}/{name}",
                declared_workspace_id(properties, name, scope, budget)
            ),
        ),
        // A type this family holds no row for is named by its own declaration, which is what
        // every type with no entry in the table gets — so a type added under this namespace
        // later cannot quietly inherit a workspace's ARN path and its endpoint.
        _ => return (name.to_string(), attributes),
    };
    attributes.insert(APS_ARN_ATTRIBUTE.to_string(), arn.clone());
    (arn, attributes)
}

/// One ARN of that service: its own namespace, the resource path the type's ARNs carry and the
/// identity under it.
fn aps_arn(region: &str, path: &str, resource: &str) -> String {
    ::emulator_server::emulator_arn(APS_ARN_NAMESPACE, region, &format!("{path}/{resource}"))
}

/// A stand-in for one of the identifiers that service MINTS: its documented prefix followed by
/// a uuid, which is the form both `WorkspaceId` (`ws-example1-1234-abcd-5678-ef90abcd1234`) and
/// `AnomalyDetectorId` carry — derived from the resource's own name, so it is stable across
/// reads and no two resources of one stack collide.
fn minted_id(prefix: &str, resource_type: &str, name: &str) -> String {
    format!("{prefix}{}", generated_uuid(resource_type, name))
}

/// The workspace a child of a workspace is declared in, as the `ws-` id that service holds it
/// under: the last segment of the `Workspace` ARN the declaration states
/// (`arn:<partition>:aps:<region>:<account>:workspace/<workspaceId>`).
///
/// A declaration stating no workspace, or one whose value is no such ARN, addresses no
/// workspace at all — the property is REQUIRED on both child types — and the create is what
/// refuses it ([`crate::state::provisioner::aps_resources`]); what stands in here is the
/// resource's own name, so the computed ARN is still one value of the right shape.
fn declared_workspace_id(
    properties: &Value,
    name: &str,
    scope: &Scope<'_>,
    budget: &mut Budget,
) -> String {
    let declared = declared_or(
        properties,
        crate::state::provisioner::aps_resources::APS_WORKSPACE_PROPERTY,
        name,
        scope,
        budget,
    );
    crate::state::provisioner::aps_resources::workspace_id_of(&declared)
        .unwrap_or_else(|| declared.clone())
}
