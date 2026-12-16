// SPDX-License-Identifier: CC0-1.0

//! Amazon Elastic VMware Service's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name CloudWatch publishes this service's resource counts under,
/// which is the `Service` dimension of both rows below.
///
/// SOURCE: the `MetricDimensions` of the `UsageMetric` the recorded default-quota listing of
/// this service code carries, which name the service by its full display name. It is the
/// dimension VALUE a client puts in the query that reads the usage, never the `ServiceCode`.
const EVS_USAGE_SERVICE: &str = "Amazon Elastic VMware Service";

/// One plane of this service counted as the resources in use: the `AWS/Usage`
/// `ResourceCount` of that plane meters it, so the row also carries the window those counts
/// are published over.
///
/// `usage_resource` is the series CloudWatch publishes the count under, which is the
/// `Resource` dimension a client puts in the query that reads the usage.
fn evs_resource_count(code: &str, quota_name: &str, usage_resource: &str, limit: f64) -> QuotaRow {
    quota(quota_name, limit).code(code).metric(usage_metric(
        EVS_USAGE_SERVICE,
        &[
            ("Class", "None"),
            ("Resource", usage_resource),
            ("Type", "Resource"),
        ],
    ))
}

/// Amazon Elastic VMware Service's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `evs` service code, which states the
/// `QuotaCode` each of these two quotas is published under, the name AWS words it with, its
/// limit, its adjustability, the sentence AWS publishes under that code and the `AWS/Usage`
/// series its usage is read from, in the order that listing publishes them.
///
/// Both rows are published under the `L-` code AWS mints for them: the hosts ONE environment
/// may hold, and the environments the account may hold. Each is a COUNT of the resources in
/// use, so each is metered by that plane's own resource count over the window those counts
/// are published on — the series a client reads the quota's utilisation from.
pub(in crate::state) fn evs_quotas() -> Vec<QuotaRow> {
    vec![
        // The HOST plane of ONE environment, and the ENVIRONMENT plane of the account, each
        // with the sentence the recorded listing states under its own code: the host plane
        // is worded for a single environment, the environment plane for the account in the
        // current Region.
        evs_resource_count("L-96A49955", "Host count per EVS environment", "Host", 5.0).describe(
            "Maximum number of Hosts that can be provisioned within a single EVS environment",
        ),
        evs_resource_count(
            "L-27E780D9",
            "Environment count per AWS account",
            "Environment",
            3.0,
        )
        .describe(
            "The maximum number of EVS environments that can be created in this account in the \
             current Region.",
        ),
    ]
}
