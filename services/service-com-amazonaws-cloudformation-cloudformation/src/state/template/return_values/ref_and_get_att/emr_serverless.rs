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
