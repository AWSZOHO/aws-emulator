// SPDX-License-Identifier: CC0-1.0

//! AWS Fargate's published default-quota catalog.

use super::*;

/// The SUSTAINED plane of a launch rate: the launches an account may keep up per second.
const SUSTAINED_PLANE: &str = "Sustained";

/// The BURST plane of a launch rate: the launches that may arrive at once.
const BURST_PLANE: &str = "Burst";

/// One LAUNCH-RATE plane of this service: how fast tasks start on one capacity model —
/// the rate an account may keep up (`Sustained`), or the launches that may arrive at once
/// beside it (`Burst`).
///
/// Every member of such a row but the capacity model's own name, which of the two planes it
/// is, and the limit is the same across the class — counted, published as adjustable, and
/// described by the sentence the class is published with, which names the capacity model,
/// the workloads the launches start, which of the two planes the row is and the maximum the
/// Regions introduced after the date it names carry — so one constructor fills them and two
/// rows of the class cannot drift apart.
///
/// `capacity_model` is the model as the row's own NAME publishes it; `sentence_model` the
/// same model as the published sentence words it, which this service states in a case of its
/// own; `workloads` the workloads that capacity starts, which the sentence names.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the
/// Spot sustained plane, both burst planes and the On-Demand sustained plane under exactly
/// these names, as adjustable, and with exactly this sentence around each row's own capacity
/// model, workloads and plane.
fn launch_rate(
    code: &str,
    capacity_model: &str,
    sentence_model: &str,
    workloads: &str,
    plane: &str,
    launches: f64,
) -> QuotaRow {
    // The plane decides both the phrase that names it and the maximum the sentence states
    // for the Regions introduced after the date it names.
    let (measured, newer_region_maximum) = if plane == BURST_PLANE {
        ("in a single burst (burst rate)", 25)
    } else {
        ("per second (sustained rate)", 5)
    };
    quota(
        format!("Fargate {capacity_model} {plane} Launch Rate"),
        launches,
    )
    .code(code)
    .describe(&format!(
        "The maximum number of {sentence_model} {workloads} launched {measured} in this account \
         in the current region. Note: For Regions introduced after May 20, 2025, the maximum is \
         {newer_region_maximum}"
    ))
}

/// The workloads one capacity model's launches start, as this service's published sentences
/// name them: the on-demand model backs the tasks of Amazon ECS and the pods of Amazon EKS,
/// while the Spot model backs ECS tasks alone.
///
/// SOURCE: the recorded default-quota listing of this service code, whose on-demand
/// launch-rate rows name both workloads and whose Spot rows name the ECS tasks only.
const ON_DEMAND_WORKLOADS: &str = "Amazon ECS tasks or Amazon EKS pods";
const SPOT_WORKLOADS: &str = "Amazon ECS tasks";

/// The capacity models this service publishes a plane of, as its published SENTENCES word
/// them: the Spot model capitalised, the on-demand one in lower case.
const SPOT_IN_SENTENCE: &str = "Spot";
const ON_DEMAND_IN_SENTENCE: &str = "on-demand";

/// AWS Fargate's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `fargate` service code, which states
/// the `QuotaCode` each of these quotas is published under, the name AWS words it with, its
/// adjustability, the sentence it is published with and (for three of the four launch rates)
/// its limit, in the order that listing publishes them.
///
/// Every row is published under the `L-` code AWS mints for it. The other quotas that
/// listing carries — the ones under a code whose published name and limit no source
/// available here states — are left to the default-quota-set gap rather than published
/// under a guessed fact, the way [`super::access_analyzer_quotas`] leaves the rest of that
/// service's catalog.
pub(in crate::state) fn fargate_quotas() -> Vec<QuotaRow> {
    vec![
        launch_rate(
            "L-FAA52651",
            "Spot",
            SPOT_IN_SENTENCE,
            SPOT_WORKLOADS,
            SUSTAINED_PLANE,
            20.0,
        ),
        launch_rate(
            "L-6BAD92DD",
            "On-Demand",
            ON_DEMAND_IN_SENTENCE,
            ON_DEMAND_WORKLOADS,
            BURST_PLANE,
            100.0,
        ),
        launch_rate(
            "L-F6E37E82",
            "Spot",
            SPOT_IN_SENTENCE,
            SPOT_WORKLOADS,
            BURST_PLANE,
            100.0,
        ),
        // The SUSTAINED plane of the On-Demand model. Its own published figure is not
        // among the data available here, so the row carries the one this service publishes
        // the SUSTAINED class at — the sourced Spot sustained rate of the same plane —
        // rather than a number chosen here, and it is replaced the moment its own figure
        // can be sourced (see the module header).
        launch_rate(
            "L-551A4E9D",
            "On-Demand",
            ON_DEMAND_IN_SENTENCE,
            ON_DEMAND_WORKLOADS,
            SUSTAINED_PLANE,
            20.0,
        ),
        // The vCPU planes of the two capacity models: a COUNT of the vCPUs the account's
        // tasks hold at once rather than a launch rate, so each is metered by the
        // `AWS/Usage` resource count CloudWatch publishes that model's vCPUs under, and
        // neither is published over a window of its own.
        vcpu_resource_count("L-3032A538", "On-Demand", "Standard/OnDemand"),
        vcpu_resource_count("L-36FBB829", "Spot", "Standard/Spot"),
    ]
}

/// The vCPUs of ONE capacity model the account's Fargate tasks may hold at once.
///
/// Every member of such a row but the capacity model's own name is the same across the pair
/// — counted, published as adjustable at the figure this service publishes a vCPU plane at,
/// described by the sentence the pair is published with, and metered by the `AWS/Usage`
/// resource count of the vCPUs in that capacity CLASS with no window of its own — so one
/// constructor fills them and the two rows cannot drift apart.
///
/// `capacity_model` is the model as the row's own NAME publishes it; `usage_class` is the
/// capacity class CloudWatch publishes that model's vCPU count under (the `Class` dimension
/// a client puts in the query that reads the usage), while the `Resource` dimension of both
/// rows is the resource the count is OF.
///
/// SOURCE: the recorded default-quota listing of this service code, which states the name,
/// the limit, the sentence and the usage dimensions of the Spot plane, beside AWS's
/// published usage-metric query for the two Fargate vCPU quotas.
fn vcpu_resource_count(code: &str, capacity_model: &str, usage_class: &str) -> QuotaRow {
    quota(
        format!("Fargate {capacity_model} vCPU resource count"),
        FARGATE_VCPU_COUNT,
    )
    .code(code)
    .metric_without_period(usage_metric(
        FARGATE_USAGE_SERVICE,
        &[
            ("Class", usage_class),
            ("Resource", FARGATE_VCPU_RESOURCE),
            ("Type", "Resource"),
        ],
    ))
    .describe(&format!(
        "The number of Fargate vCPUs running concurrently as Fargate {capacity_model} in this \
         account in the current Region."
    ))
}

/// The vCPUs one capacity model's plane is published at.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this figure
/// for the Spot vCPU plane; it is the figure the PAIR is published at, which is what AWS's
/// published Fargate quota data states for the On-Demand plane beside it.
const FARGATE_VCPU_COUNT: f64 = 6.0;

/// The series CloudWatch publishes a Fargate vCPU count under, which is the `Resource`
/// dimension of both metered rows above: the resource the count is OF, with the capacity
/// model carried by the `Class` dimension beside it.
///
/// SOURCE: AWS's published usage-metric query for the Fargate vCPU quotas, and the
/// `MetricDimensions` the recorded default-quota listing of this service code carries on
/// those two rows.
const FARGATE_VCPU_RESOURCE: &str = "vCPU";

/// The `AWS/Usage` display name CloudWatch publishes this service's vCPU counts under, which
/// is the `Service` dimension of both metered rows above.
///
/// SOURCE: AWS's published usage-metric query for the Fargate vCPU quotas, whose `Service`
/// dimension is the service's own one-word name.
const FARGATE_USAGE_SERVICE: &str = "Fargate";
