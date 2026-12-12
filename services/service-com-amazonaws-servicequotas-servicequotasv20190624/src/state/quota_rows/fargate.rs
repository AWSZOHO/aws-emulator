// SPDX-License-Identifier: CC0-1.0

//! AWS Fargate's published default-quota catalog.

use super::*;

/// One LAUNCH-RATE plane of this service: how fast tasks start on one capacity model —
/// the rate an account may keep up (`Sustained`), or the launches that may arrive at once
/// beside it (`Burst`).
///
/// Every member of such a row but the capacity model's own name, which of the two planes it
/// is, and the limit is the same across the class — counted and published as adjustable —
/// so one constructor fills them and two rows of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the
/// Spot sustained plane, both burst planes and the On-Demand sustained plane under exactly
/// these names and as adjustable. The sentence AWS publishes for the class is not among the
/// data available here, so a row of it carries none rather than one worded here.
fn launch_rate(code: &str, capacity_model: &str, plane: &str, launches: f64) -> QuotaRow {
    quota(
        format!("Fargate {capacity_model} {plane} Launch Rate"),
        launches,
    )
    .code(code)
}

/// AWS Fargate's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `fargate` service code, which states
/// the `QuotaCode` each of these quotas is published under, the name AWS words it with, its
/// adjustability and (for three of the four) its limit, in the order that listing publishes
/// them.
///
/// Every row is published under the `L-` code AWS mints for it. The other quotas that
/// listing carries — the ones under a code whose published name and limit no source
/// available here states — are left to the default-quota-set gap rather than published
/// under a guessed fact, the way [`super::access_analyzer_quotas`] leaves the rest of that
/// service's catalog.
pub(in crate::state) fn fargate_quotas() -> Vec<QuotaRow> {
    vec![
        launch_rate("L-FAA52651", "Spot", "Sustained", 20.0),
        launch_rate("L-6BAD92DD", "On-Demand", "Burst", 100.0),
        launch_rate("L-F6E37E82", "Spot", "Burst", 100.0),
        // The SUSTAINED plane of the On-Demand model. Its own published figure is not
        // among the data available here, so the row carries the one this service publishes
        // the SUSTAINED class at — the sourced Spot sustained rate of the same plane —
        // rather than a number chosen here, and it is replaced the moment its own figure
        // can be sourced (see the module header).
        launch_rate("L-551A4E9D", "On-Demand", "Sustained", 20.0),
        // The vCPU planes of the two capacity models: a COUNT of the vCPUs the account's
        // tasks hold at once rather than a launch rate, so each is metered by the
        // `AWS/Usage` resource count CloudWatch publishes that model's vCPUs under, and
        // neither is published over a window of its own.
        vcpu_resource_count("L-3032A538", "On-Demand", "OnDemand"),
        vcpu_resource_count("L-36FBB829", "Spot", "Spot"),
    ]
}

/// The vCPUs of ONE capacity model the account's Fargate tasks may hold at once.
///
/// Every member of such a row but the capacity model's own name is the same across the pair
/// — counted, published as adjustable at the figure this service publishes a vCPU plane at,
/// and metered by the `AWS/Usage` resource count of that model's vCPUs with no window of its
/// own — so one constructor fills them and the two rows cannot drift apart.
///
/// `capacity_model` is the model as the row's own NAME publishes it; `usage_resource` is the
/// series CloudWatch publishes that model's count under, which is the model's name as one
/// word (the `Resource` dimension a client puts in the query that reads the usage).
///
/// SOURCE: the recorded default-quota listing of this service code, which states the name,
/// the limit and the usage series of the Spot plane, beside AWS's published usage-metric
/// query for the two Fargate vCPU quotas. The sentence AWS publishes for the pair is not
/// among the data available here, so a row of it carries none rather than one worded here.
fn vcpu_resource_count(code: &str, capacity_model: &str, usage_resource: &str) -> QuotaRow {
    quota(
        format!("Fargate {capacity_model} vCPU resource count"),
        FARGATE_VCPU_COUNT,
    )
    .code(code)
    .metric_without_period(usage_metric(
        FARGATE_USAGE_SERVICE,
        &[
            ("Class", "None"),
            ("Resource", usage_resource),
            ("Type", "Resource"),
        ],
    ))
}

/// The vCPUs one capacity model's plane is published at.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this figure
/// for the Spot vCPU plane; it is the figure the PAIR is published at, which is what AWS's
/// published Fargate quota data states for the On-Demand plane beside it.
const FARGATE_VCPU_COUNT: f64 = 6.0;

/// The `AWS/Usage` display name CloudWatch publishes this service's vCPU counts under, which
/// is the `Service` dimension of both metered rows above.
///
/// SOURCE: AWS's published usage-metric query for the Fargate vCPU quotas, whose `Service`
/// dimension is the service's own one-word name.
const FARGATE_USAGE_SERVICE: &str = "Fargate";
