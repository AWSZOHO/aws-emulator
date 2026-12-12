// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the four AWS Transfer Family resources beside the server —
//! the imported CERTIFICATE, the AS2 PROFILE, the WORKFLOW and the AS2/SFTP CONNECTOR — and
//! what `Fn::GetAtt` reads off it. One concern of [`super`], carried here so that family's
//! rows live together and the table they came out of stays well inside the line bound this
//! project holds a file to.
//!
//! Source for each row: the AWS CloudFormation resource and property type reference's own
//! "Return values" section for the type, read against Transfer Family's own model for the
//! FORM of each identifier and ARN — which is also what that service's own state module
//! mints (`certificate_arn`, `profile_arn`, `workflow_arn`, `connector_arn`).
//!
//! None of the four takes an identifier from the template: each create answers the one
//! Transfer Family ASSIGNED, in the form that service's model fixes (`CertificateId`
//! `^cert-([0-9a-f]{17})$`, `ProfileId` `^p-([0-9a-f]{17})$`, `WorkflowId`
//! `^w-([a-z0-9]{17})$`, `ConnectorId` `^c-([0-9a-f]{17})$`). So each row reports an
//! identifier of THAT form rather than CloudFormation's `<stack>-<logical id>-<unique id>`
//! name, which no Transfer Family call would accept — a STAND-IN that
//! [`crate::state::provisioning`] re-points at what the create really answered
//! ([`super::super::identity_is_service_assigned`] names all four), exactly as it re-points
//! the `ServerId` of the server beside them.

use super::*;

/// What `Ref` returns for a resource of one of these four types, and what `Fn::GetAtt` reads
/// off it: the assigned identifier, and that identifier beside the ARN built around it.
///
/// `attributes` is the map the caller is building for the resource, so this adds to the one
/// map every row of the table adds to.
pub(super) fn row(
    resource_type: &str,
    name: &str,
    region: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    // Every caller of this row has already matched one of the four type names, so a type
    // this catalogue does not hold cannot reach here; such a name keeps the physical name
    // the naming rules computed and publishes nothing, which is what the table's default
    // gives every type it carries no row for.
    let Some(resource_kind) = transfer::resource_of(resource_type) else {
        return (name.to_string(), attributes);
    };
    let assigned = generated_service_id(
        resource_kind.id_prefix(),
        name,
        transfer::TRANSFER_ASSIGNED_ID_DIGITS,
    );
    attributes.insert(
        transfer::ARN_ATTRIBUTE.to_string(),
        transfer::transfer_resource_arn(region, resource_kind, &assigned),
    );
    attributes.insert(resource_kind.id_member().to_string(), assigned.clone());
    (assigned, attributes)
}
