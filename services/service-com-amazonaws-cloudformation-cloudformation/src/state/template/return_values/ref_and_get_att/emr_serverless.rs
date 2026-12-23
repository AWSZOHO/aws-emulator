// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for the application an `AWS::EMRServerless::Application` declares and what
//! `Fn::GetAtt` reads off it, beside the same for the virtual cluster an
//! `AWS::EMRContainers::VirtualCluster` declares — one concern of [`super`], carried here so that
//! file stays inside the line bound this project holds a file to.
//!
//! "Ref returns the application ID", and `Fn::GetAtt` reads that same `ApplicationId` and the
//! `Arn` built around it. Amazon EMR Serverless MINTS that id — `CreateApplication` takes the
//! application's name, release label and engine type and no identifier at all, and answers the
//! `applicationId` it assigned (`@pattern ^[0-9a-z]+$`) — so the values here are STAND-INS of that
//! same form, which the deployment re-points at what the create really answered
//! ([`crate::state::provisioner::emr_serverless_applications`]).
//!
//! The virtual cluster is the same shape of resource in the neighbouring control plane: "Ref
//! returns the ID of the virtual cluster", `Fn::GetAtt` reads that `Id` and the `Arn` built around
//! it, and `CreateVirtualCluster` mints the id — so its row lives here beside the application's
//! and is re-pointed the same way
//! ([`crate::state::provisioner::emr_containers_virtual_clusters`]).
//!
//! The JOB TEMPLATE and the SECURITY CONFIGURATION of that same control plane are two more rows of
//! that shape, differing in which of the two minted values the type's `Ref` answers: for those it
//! is the ARN, with the id and the principal that service records published beside it
//! ([`emr_containers_estate_return_values`]).

use super::*;

/// What `Ref` returns for one such application, and what `Fn::GetAtt` reads off it.
///
/// `attributes` is the map the caller is building for the resource, so this row adds to the one
/// map every row of the table adds to.
pub(super) fn application_return_values(
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let application_id = derived_digits(
        emr_serverless_applications::EMRSERVERLESS_APPLICATION_ID_SALT,
        name,
        emr_serverless_applications::EMRSERVERLESS_APPLICATION_ID_CHARACTERS,
        Alphabet::Lower,
    );
    let arn = ::emulator_server::emulator_arn(
        emr_serverless_applications::EMRSERVERLESS_SIGNING_NAME,
        region,
        &format!(
            "{}/{application_id}",
            emr_serverless_applications::EMRSERVERLESS_APPLICATION_ARN_PATH
        ),
    );
    attributes.insert(
        emr_serverless_applications::EMRSERVERLESS_APPLICATION_ID_ATTRIBUTE.to_string(),
        application_id.clone(),
    );
    attributes.insert(
        emr_serverless_applications::EMRSERVERLESS_APPLICATION_ARN_ATTRIBUTE.to_string(),
        arn,
    );
    (application_id, attributes)
}

/// What `Ref` returns for one virtual cluster of Amazon EMR on EKS, and what `Fn::GetAtt` reads
/// off it.
///
/// "Ref returns the ID of the virtual cluster" — the type's primary identifier and the handle
/// every later call of that service on one takes — and `Fn::GetAtt` reads that `Id` and the `Arn`
/// built around it.
///
/// That service MINTS the id: `CreateVirtualCluster` takes the virtual cluster's name and the
/// container provider it registers a namespace of, and no identifier at all, answering the `id` it
/// drew (`ResourceIdString`, `@pattern ^[0-9a-z]+$`). So the id here is a STAND-IN of that form,
/// with the ARN built around it under that service's own template
/// (`/virtualclusters/{id}`), which the deployment re-points at what the create really answered.
pub(super) fn virtual_cluster_return_values(
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    use crate::state::provisioner::emr_containers_virtual_clusters as emr_containers;
    let virtual_cluster_id = derived_digits(
        emr_containers::EMRCONTAINERS_VIRTUAL_CLUSTER_ID_SALT,
        name,
        emr_containers::EMRCONTAINERS_VIRTUAL_CLUSTER_ID_CHARACTERS,
        Alphabet::Lower,
    );
    let arn = ::emulator_server::emulator_arn(
        emr_containers::EMRCONTAINERS_SIGNING_NAME,
        region,
        &format!(
            "{}/{virtual_cluster_id}",
            emr_containers::EMRCONTAINERS_VIRTUAL_CLUSTER_ARN_PATH
        ),
    );
    attributes.insert(
        emr_containers::EMRCONTAINERS_VIRTUAL_CLUSTER_ARN_ATTRIBUTE.to_string(),
        arn,
    );
    attributes.insert(
        emr_containers::EMRCONTAINERS_VIRTUAL_CLUSTER_ID_ATTRIBUTE.to_string(),
        virtual_cluster_id.clone(),
    );
    (virtual_cluster_id, attributes)
}

/// What `Ref` returns for one job template or one security configuration of Amazon EMR on EKS, and
/// what `Fn::GetAtt` reads off it.
///
/// "Ref returns the ARN" for each — the type's primary identifier — with `Fn::GetAtt` reading that
/// `Arn`, the `Id` inside it and the `CreatedBy` that service records.
///
/// That service MINTS the id: neither create takes an identifier at all, each answering the `id` it
/// drew (`ResourceIdString`, `@pattern ^[0-9a-z]+$`) and the `arn` it built around that id under
/// its own template (`/jobtemplates/{id}`, `/securityconfigurations/{id}`). So the values here are
/// STAND-INS of that form, which the deployment re-points at what the create really answered
/// ([`crate::state::provisioner::emr_containers_estate`]) — including the `CreatedBy`, which is no
/// value these naming rules can compute at all and so stands in as the document every published
/// value only the owning service can produce does.
pub(super) fn emr_containers_estate_return_values(
    resource_type: &str,
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    use crate::state::provisioner::emr_containers_estate as emr_containers;
    let (salt, arn_path) = if resource_type == emr_containers::EMRCONTAINERS_JOB_TEMPLATE {
        (
            emr_containers::EMRCONTAINERS_JOB_TEMPLATE_ID_SALT,
            emr_containers::EMRCONTAINERS_JOB_TEMPLATE_ARN_PATH,
        )
    } else {
        (
            emr_containers::EMRCONTAINERS_SECURITY_CONFIGURATION_ID_SALT,
            emr_containers::EMRCONTAINERS_SECURITY_CONFIGURATION_ARN_PATH,
        )
    };
    let id = derived_digits(
        salt,
        name,
        emr_containers::EMRCONTAINERS_RESOURCE_ID_CHARACTERS,
        Alphabet::Lower,
    );
    let arn = ::emulator_server::emulator_arn(
        crate::state::provisioner::emr_containers_virtual_clusters::EMRCONTAINERS_SIGNING_NAME,
        region,
        &format!("{arn_path}/{id}"),
    );
    attributes.insert(
        emr_containers::EMRCONTAINERS_ARN_ATTRIBUTE.to_string(),
        arn.clone(),
    );
    attributes.insert(emr_containers::EMRCONTAINERS_ID_ATTRIBUTE.to_string(), id);
    attributes.insert(
        emr_containers::EMRCONTAINERS_CREATED_BY_ATTRIBUTE.to_string(),
        service_assigned_document(name, emr_containers::EMRCONTAINERS_CREATED_BY_ATTRIBUTE),
    );
    (arn, attributes)
}
