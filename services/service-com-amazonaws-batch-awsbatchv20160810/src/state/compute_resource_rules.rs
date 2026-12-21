// SPDX-License-Identifier: CC0-1.0

//! The rules AWS Batch holds the `computeResources` of a compute-environment create to
//! BEFORE it provisions anything: which members apply to the compute type the request names.
//!
//! It is a boundary in front of the provisioning a create would otherwise start — the capacity
//! provider it would configure — so a request outside it is refused and NO environment is
//! stored. The sentences are recorded behaviour, not model text: each constant below says what
//! it was observed on, and none carries a value of one call that is not read out of the
//! request. The other boundary the same create is held to, the Kubernetes version its AMI
//! selection may ask for, lives in [`super::kubernetes_versions`].

use super::*;

/// `CRType$ECS_MANAGED_INSTANCES`, the compute type whose capacity the Amazon ECS Managed
/// Instances provider owns (`smithy_query(query="shape", shape="CRType")`).
pub const CR_TYPE_ECS_MANAGED_INSTANCES: &str = "ECS_MANAGED_INSTANCES";

/// `ComputeResource$minvCpus`, as the API spells it.
pub const MINV_CPUS_MEMBER: &str = "minvCpus";

/// How AWS Batch states that a `computeResources` member does not apply to the compute type
/// the request names: the member as the API spells it, then that type.
///
/// Recorded for `CreateComputeEnvironment` naming [`MINV_CPUS_MEMBER`] on a
/// [`CR_TYPE_ECS_MANAGED_INSTANCES`] environment; the member and the type are both read out
/// of the request, so the sentence carries no value of any one call.
pub fn inapplicable_compute_resource_message(member: &str, compute_type: &str) -> String {
    format!("{member} is not applicable for {compute_type}.")
}

/// The detail a create whose `computeResources` names a member that does not apply to its
/// own compute type is refused with, and `None` when every member it names applies.
///
/// `minvCpus` is "the minimum number of vCPUs that a compute environment should maintain" —
/// capacity the environment holds ITSELF. On an `ECS_MANAGED_INSTANCES` environment that
/// capacity belongs to the Managed Instances capacity provider instead
/// (`ComputeResource$managedInstancesProvider`: "the configuration for the Amazon ECS Managed
/// Instances capacity provider … required when `computeResources.type` is
/// `ECS_MANAGED_INSTANCES`"), so the member does not apply and a request naming it is refused
/// for naming it at all, whatever it holds — the same reading as the other member-presence
/// refusal of this service ([`super::NETWORK_CONFIGURATION_NOT_FOR_EC2`]). The pairs below are
/// the ones a refusal is recorded for; a member no refusal is recorded for is accepted, so
/// nothing is refused on a guess.
pub fn inapplicable_compute_resource_detail(resources: &ComputeResource) -> Option<String> {
    if resources.r#type != CR_TYPE_ECS_MANAGED_INSTANCES {
        return None;
    }
    let named = [(MINV_CPUS_MEMBER, resources.minv_cpus.is_some())];
    named
        .into_iter()
        .find_map(|(member, stated)| stated.then_some(member))
        .map(|member| inapplicable_compute_resource_message(member, &resources.r#type))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The compute resources a create carries, with nothing else stated.
    fn resources(compute_type: &str) -> ComputeResource {
        ComputeResource {
            r#type: compute_type.to_string(),
            maxv_cpus: 16,
            ..ComputeResource::default()
        }
    }

    /// One row of the applicability table: the case, the compute type, the `minvCpus` and
    /// `desiredvCpus` the create states, and the member the refusal must name.
    struct Row {
        case: &'static str,
        compute_type: &'static str,
        minv_cpus: Option<i32>,
        desiredv_cpus: Option<i32>,
        member: Option<&'static str>,
    }

    /// RULE: the vCPU count a compute environment maintains itself does not apply to an
    /// environment whose capacity the Managed Instances provider owns, and a create naming it
    /// is refused naming that member and the type; the same member on every other compute
    /// type, and a member no such refusal is recorded for, are accepted.
    #[test]
    fn the_vcpu_counts_do_not_apply_to_managed_instances() {
        let rows: &[Row] = &[
            Row {
                case: "minvCpus on managed instances",
                compute_type: CR_TYPE_ECS_MANAGED_INSTANCES,
                minv_cpus: Some(0),
                desiredv_cpus: None,
                member: Some(MINV_CPUS_MEMBER),
            },
            Row {
                case: "a non-zero minvCpus on managed instances",
                compute_type: CR_TYPE_ECS_MANAGED_INSTANCES,
                minv_cpus: Some(4),
                desiredv_cpus: None,
                member: Some(MINV_CPUS_MEMBER),
            },
            Row {
                case: "minvCpus beside a desiredvCpus on managed instances",
                compute_type: CR_TYPE_ECS_MANAGED_INSTANCES,
                minv_cpus: Some(1),
                desiredv_cpus: Some(2),
                member: Some(MINV_CPUS_MEMBER),
            },
            Row {
                case: "neither on managed instances",
                compute_type: CR_TYPE_ECS_MANAGED_INSTANCES,
                minv_cpus: None,
                desiredv_cpus: None,
                member: None,
            },
            Row {
                case: "minvCpus on EC2",
                compute_type: "EC2",
                minv_cpus: Some(0),
                desiredv_cpus: Some(0),
                member: None,
            },
            Row {
                case: "minvCpus on SPOT",
                compute_type: "SPOT",
                minv_cpus: Some(1),
                desiredv_cpus: None,
                member: None,
            },
            Row {
                case: "minvCpus on Fargate",
                compute_type: "FARGATE",
                minv_cpus: Some(0),
                desiredv_cpus: None,
                member: None,
            },
        ];

        for row in rows {
            let built = inapplicable_compute_resource_detail(&ComputeResource {
                minv_cpus: row.minv_cpus,
                desiredv_cpus: row.desiredv_cpus,
                ..resources(row.compute_type)
            });
            let expected = row
                .member
                .map(|member| inapplicable_compute_resource_message(member, row.compute_type));
            assert_eq!(
                built, expected,
                "case {}: expected {expected:?}, got {built:?}",
                row.case
            );
        }
    }
}
