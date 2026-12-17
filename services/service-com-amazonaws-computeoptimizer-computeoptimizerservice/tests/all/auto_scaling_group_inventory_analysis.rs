// SPDX-License-Identifier: CC0-1.0

//! WHICH Auto Scaling groups Compute Optimizer analyses: the groups the ACCOUNT OWNS.
//!
//! A group is a resource Amazon EC2 Auto Scaling owns, so the groups this service reports
//! recommendations for are the ones that service holds for the account in the Region the
//! request addressed — a group the account created has a recommendation, a group it never
//! created has none, and a group it deleted stops having one. These suites drive the whole
//! path a client takes: the group is created over AUTO SCALING's own wire, the utilization of
//! the instances it launches is published into the CloudWatch metric store, and the
//! recommendation is then read over Compute Optimizer's wire — so what they prove is what a
//! client sees.
//!
//! Every expectation is computed from the group Amazon EC2 Auto Scaling holds and the figures
//! the Amazon EC2 catalog publishes for the instance types it launches, never written out, so
//! a reader answering from a fixed set of groups built into this crate fails them.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::HOURS_PER_MONTH;
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, call_auto_scaling, call_ec2_in, call_in_region, elements,
    emulator_with_auto_scaling_inventory, make_analysis_due, opt_in, publish_instance_utilization,
    AnalysedInstanceSpec, ACCOUNT, PUBLISHED_AT_SECS_AGO, REGION,
};

/// The Region a row of the table that spans Regions creates its second group in.
const OTHER_REGION: &str = "us-west-2";

/// How long a poll may wait for Amazon EC2 Auto Scaling to have launched a group's instances
/// before the suite gives up, and how long it waits between looks.
///
/// Generous: the condition polled for is that the group HOLDS its instances, not that it got
/// there inside any particular span, so a loaded or a fast host reaches the same verdict.
const LAUNCH_DEADLINE: Duration = Duration::from_secs(30);
/// See [`LAUNCH_DEADLINE`].
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// What the analysis does with the group of one row: move its workload onto a SMALLER
/// configuration, or onto a BIGGER one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sizing {
    /// The group runs more capacity than its workload needs, so the analysis would move it
    /// down — and adopting that option saves.
    Down,
    /// The workload outgrew the group's instance type, so the analysis would move it up —
    /// which saves nothing.
    Up,
}

/// One Auto Scaling group a row of the table creates, and the workload its instances run.
struct Row {
    /// What the row is a case of.
    case: &'static str,
    /// The group's name.
    group: &'static str,
    /// The instance type its launch template names.
    instance_type: &'static str,
    /// The instance types the overrides of a mixed instances policy name, empty for a group
    /// that launches from the template alone.
    mixed_instance_types: &'static [&'static str],
    /// The `OnDemandAllocationStrategy` the create states for a mixed instances policy, and
    /// the `AllocationStrategy` the recommendation then reports for it.
    allocation_strategy: Option<(&'static str, &'static str)>,
    /// The group's minimum, desired and maximum size.
    sizes: (i32, i32, i32),
    /// The `(CPU peak, memory peak)` percentages published for each instance the group
    /// launches, in launch order — one entry per instance of its desired capacity.
    published: &'static [(f64, f64)],
    /// Which way the analysis sizes this group's workload.
    sizing: Sizing,
}

/// The rows of the table: the groups an account can own, differing in the instance type they
/// launch, in how many instances they run, in whether the launch source names one type or
/// several, in the allocation strategy that spreads them and in how loaded their instances are.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a single-instance-type group running far below its capacity",
            group: "reporting-fleet",
            instance_type: "m5.2xlarge",
            mixed_instance_types: &[],
            allocation_strategy: None,
            sizes: (1, 1, 4),
            published: &[(12.0, 20.0)],
            sizing: Sizing::Down,
        },
        Row {
            case: "a two-instance group whose busiest member decides its utilization",
            group: "session-fleet",
            instance_type: "m5.large",
            mixed_instance_types: &[],
            allocation_strategy: None,
            sizes: (2, 2, 6),
            published: &[(68.0, 95.0), (41.0, 60.0)],
            sizing: Sizing::Up,
        },
        Row {
            case: "a mixed-instance-type group spread by the default allocation strategy",
            group: "batch-fleet",
            instance_type: "m5.xlarge",
            mixed_instance_types: &["m5.xlarge", "m5a.xlarge"],
            // "prioritized" is the default for a policy whose overrides name their instance
            // types, which this create leaves to the service.
            allocation_strategy: Some(("", "Prioritized")),
            sizes: (2, 3, 9),
            published: &[(9.0, 14.0), (11.0, 18.0), (7.0, 12.0)],
            sizing: Sizing::Down,
        },
        Row {
            case: "a mixed-instance-type group spread by the lowest-price strategy",
            group: "worker-fleet",
            instance_type: "c5.4xlarge",
            mixed_instance_types: &["c5.4xlarge", "c5a.4xlarge"],
            allocation_strategy: Some(("lowest-price", "LowestPrice")),
            sizes: (1, 2, 4),
            published: &[(15.0, 22.0), (10.0, 19.0)],
            sizing: Sizing::Down,
        },
    ]
}

/// One `(name, value)` request parameter.
fn p(name: &str, value: impl Into<String>) -> (String, String) {
    (name.to_string(), value.into())
}

/// What one instance type provides and what one of its hours costs, read from the service that
/// publishes instance types rather than written out here.
fn published_type(case: &str, instance_type: &str) -> (f64, f64, f64) {
    let record = ec2::state::instance_type_record(instance_type)
        .unwrap_or_else(|| panic!("case {case:?}: Amazon EC2 publishes {instance_type}"));
    #[allow(clippy::cast_precision_loss)]
    let memory_gib = record.memory_mib.max(0) as f64 / 1_024.0;
    #[allow(clippy::cast_precision_loss)]
    let hourly = ec2::state::on_demand_hour_micros(&record, false) as f64
        / ec2::state::MICROS_PER_DOLLAR as f64;
    (f64::from(record.default_vcpus.max(0)), memory_gib, hourly)
}

/// Create one Amazon EC2 launch template of `instance_type` at the endpoint of `region`.
async fn create_launch_template(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    name: &str,
    instance_type: &str,
) {
    let (status, body) = call_ec2_in(
        router,
        region,
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", name.to_string()),
            ("LaunchTemplateData.ImageId", LAUNCH_IMAGE.to_string()),
            (
                "LaunchTemplateData.InstanceType",
                instance_type.to_string(),
            ),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateLaunchTemplate for {name} expected 200, got {status}: {body}"
    );
}

/// The AMI a created launch template launches from — an id of the long printed form Amazon EC2
/// reads, which is all a launch template's write asks of it.
const LAUNCH_IMAGE: &str = "ami-00000000000000011";

/// Create one Auto Scaling group over Auto Scaling's own wire at the endpoint of `region`, and
/// answer the instance ids it launched once it holds its desired capacity.
async fn create_group(
    router: &MultiServiceRouter,
    region: &str,
    row: &Row,
    name: &str,
) -> Vec<String> {
    let (min_size, desired_capacity, max_size) = row.sizes;
    let template = format!("{name}-template");
    create_launch_template(router, region, row.case, &template, row.instance_type).await;

    let mut params = vec![
        p("AutoScalingGroupName", name),
        p("MinSize", min_size.to_string()),
        p("MaxSize", max_size.to_string()),
        p("DesiredCapacity", desired_capacity.to_string()),
        p("AvailabilityZones.member.1", format!("{region}a")),
    ];
    if row.mixed_instance_types.is_empty() {
        params.push(p("LaunchTemplate.LaunchTemplateName", template.clone()));
    } else {
        params.push(p(
            "MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification.LaunchTemplateName",
            template.clone(),
        ));
        for (position, instance_type) in row.mixed_instance_types.iter().enumerate() {
            params.push(p(
                &format!(
                    "MixedInstancesPolicy.LaunchTemplate.Overrides.member.{}.InstanceType",
                    position + 1
                ),
                *instance_type,
            ));
        }
        if let Some((asked, _)) = row.allocation_strategy.filter(|(asked, _)| !asked.is_empty()) {
            params.push(p(
                "MixedInstancesPolicy.InstancesDistribution.OnDemandAllocationStrategy",
                asked,
            ));
        }
    }
    let (status, body) = call_auto_scaling(router, region, "CreateAutoScalingGroup", &params).await;
    assert_eq!(
        status, 200,
        "case {:?}: CreateAutoScalingGroup for {name} expected 200, got {status}: {body}",
        row.case
    );
    launched_instances(router, region, row.case, name, desired_capacity).await
}

/// The instances Amazon EC2 Auto Scaling holds for the group `name`, once it holds `wanted` of
/// them: the group launches them when its capacity is asked for, so the suite looks again until
/// that is done rather than waiting a fixed span for it.
async fn launched_instances(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    name: &str,
    wanted: i32,
) -> Vec<String> {
    let deadline = ::std::time::Instant::now() + LAUNCH_DEADLINE;
    loop {
        let (status, body) = call_auto_scaling(
            router,
            region,
            "DescribeAutoScalingGroups",
            &[p("AutoScalingGroupNames.member.1", name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAutoScalingGroups expected 200, got {status}: {body}"
        );
        let instances = elements(&body, "InstanceId");
        if i32::try_from(instances.len()).unwrap_or(i32::MAX) >= wanted {
            return instances;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: the group {name} must hold the {wanted} instance(s) its desired \
             capacity asks for, got {instances:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Publish the workload one row states on the instances the group launched: the `AWS/EC2`
/// series Amazon EC2 publishes about an instance, and the CloudWatch agent measurement its
/// memory is observed with — the series Compute Optimizer reads an instance's utilization from.
fn publish_group_workload(
    engine: &::std::sync::Arc<engine::InMemoryEngine>,
    row: &Row,
    instances: &[String],
) {
    let now = ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::now_secs();
    for (instance_id, (cpu, memory)) in instances.iter().zip(row.published) {
        let observed = AnalysedInstanceSpec::new(instance_id, row.instance_type)
            .observing("Cpu", *cpu, *cpu)
            .observing("Memory", *memory, *memory);
        publish_instance_utilization(engine, &observed, now - PUBLISHED_AT_SECS_AGO);
    }
}

/// The one recommendation a response carries for the group `name`.
fn reported<'a>(case: &str, body: &'a Value, name: &str) -> &'a Value {
    body["autoScalingGroupRecommendations"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .find(|entry| entry["autoScalingGroupName"] == json!(name))
        .unwrap_or_else(|| panic!("case {case:?}: no recommendation for {name}, got {body}"))
}

/// The group names a response reports, in the order it reported them.
fn reported_names(body: &Value) -> Vec<String> {
    body["autoScalingGroupRecommendations"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            entry["autoScalingGroupName"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// A JSON number, or `f64::NAN` when the member is missing — which fails any comparison and so
/// reports as a mismatch rather than a panic.
fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or(f64::NAN)
}

/// The utilization figures a recommendation reports, by `MetricName`.
fn reported_utilization(entry: &Value) -> BTreeMap<String, f64> {
    entry["utilizationMetrics"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|metric| {
            (
                metric["name"].as_str().unwrap_or_default().to_string(),
                number(&metric["value"]),
            )
        })
        .collect()
}

/// A group the account CREATES is the group the analysis reports, computed from what Amazon EC2
/// Auto Scaling holds for it and what the Amazon EC2 catalog publishes for the instance types it
/// launches.
#[tokio::test]
async fn the_analysis_reports_the_groups_the_account_created() {
    for row in rows() {
        // One emulator per row: each row's account owns exactly the group that row creates, so
        // nothing another row created can explain what this one reads.
        let (router, engine) = emulator_with_auto_scaling_inventory();
        opt_in(&router).await;
        make_analysis_due(&engine);

        // Before the account owns a group, there is nothing to report: the analysis holds the
        // groups the account owns, not a set of its own.
        let (status, empty) = call(&router, "GetAutoScalingGroupRecommendations", json!({})).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 before any group exists, got {status}: {empty}",
            row.case
        );
        assert_eq!(
            reported_names(&empty),
            Vec::<String>::new(),
            "case {:?}: the account owns no Auto Scaling group yet, so none is analysed, got \
             {empty}",
            row.case
        );

        let instances = create_group(&router, REGION, &row, row.group).await;
        publish_group_workload(&engine, &row, &instances);

        let (status, body) = call(&router, "GetAutoScalingGroupRecommendations", json!({})).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200, got {status}: {body}",
            row.case
        );
        assert_eq!(
            reported_names(&body),
            vec![row.group.to_string()],
            "case {:?}: expected exactly the group the account created, got {body}",
            row.case
        );
        let entry = reported(row.case, &body, row.group);

        // The ARN the reader names the group by is the ARN Amazon EC2 Auto Scaling minted for
        // it: one group, one identity, whichever service is asked.
        let (status, described) = call_auto_scaling(
            &router,
            REGION,
            "DescribeAutoScalingGroups",
            &[p("AutoScalingGroupNames.member.1", row.group)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: DescribeAutoScalingGroups expected 200, got {status}: {described}",
            row.case
        );
        let owned_arn = elements(&described, "AutoScalingGroupARN")
            .into_iter()
            .next()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: Auto Scaling reports the group's ARN, got {described}",
                    row.case
                )
            });
        assert_eq!(
            entry["autoScalingGroupArn"],
            json!(owned_arn),
            "case {:?}: expected the ARN the owning service holds ({owned_arn}), got {entry}",
            row.case
        );
        assert_eq!(
            entry["accountId"],
            json!(ACCOUNT),
            "case {:?}: expected the owning account, got {entry}",
            row.case
        );

        // The configuration reported is the group as Auto Scaling holds it: its size
        // parameters, and the instance type(s) its launch source names.
        let (min_size, desired_capacity, max_size) = row.sizes;
        let configuration = &entry["currentConfiguration"];
        assert_eq!(
            (
                configuration["minSize"].clone(),
                configuration["desiredCapacity"].clone(),
                configuration["maxSize"].clone(),
            ),
            (json!(min_size), json!(desired_capacity), json!(max_size)),
            "case {:?}: expected the group's own size parameters, got {configuration}",
            row.case
        );
        if row.mixed_instance_types.is_empty() {
            assert_eq!(
                configuration["instanceType"],
                json!(row.instance_type),
                "case {:?}: expected the type the group launches, got {configuration}",
                row.case
            );
            assert_eq!(
                configuration["type"],
                json!("SingleInstanceType"),
                "case {:?}: a group launching one type is single-instance-type, got \
                 {configuration}",
                row.case
            );
        } else {
            let mut expected: Vec<&str> = row.mixed_instance_types.to_vec();
            expected.sort_unstable();
            assert_eq!(
                configuration["mixedInstanceTypes"],
                json!(expected),
                "case {:?}: expected the types the group's launch source names, got \
                 {configuration}",
                row.case
            );
            assert_eq!(
                configuration["type"],
                json!("MixedInstanceTypes"),
                "case {:?}: a group launching several types is mixed, got {configuration}",
                row.case
            );
        }
        if let Some((_, reported_strategy)) = row.allocation_strategy {
            assert_eq!(
                configuration["allocationStrategy"],
                json!(reported_strategy),
                "case {:?}: expected the allocation strategy the group spreads its launches \
                 with, got {configuration}",
                row.case
            );
        } else {
            assert!(
                configuration["allocationStrategy"].is_null(),
                "case {:?}: a group with one launch source spreads nothing, so it reports no \
                 allocation strategy, got {configuration}",
                row.case
            );
        }

        // The utilization reported is the utilization published for the instances the group
        // runs: a group is one resource, so its figure is the highest any of its instances
        // reached.
        let observed = reported_utilization(entry);
        for (metric, expected) in [
            (
                "Cpu",
                row.published
                    .iter()
                    .map(|(cpu, _)| *cpu)
                    .fold(0.0_f64, f64::max),
            ),
            (
                "Memory",
                row.published
                    .iter()
                    .map(|(_, memory)| *memory)
                    .fold(0.0_f64, f64::max),
            ),
        ] {
            let held = observed.get(metric).copied().unwrap_or(f64::NAN);
            assert!(
                (held - expected).abs() < 0.01,
                "case {:?}: expected the peak {metric} across the group's instances \
                 ({expected}), got {held} in {entry}",
                row.case
            );
        }

        // Every option is priced from the Amazon EC2 catalog: what the group costs today is one
        // hour of its type times the instances it runs, and what an option saves is the
        // difference between the two.
        let (current_vcpus, current_memory, current_hour) =
            published_type(row.case, row.instance_type);
        let current_monthly = current_hour * f64::from(desired_capacity) * HOURS_PER_MONTH;
        let options = entry["recommendationOptions"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            !options.is_empty(),
            "case {:?}: an analysed group's recommendation consists of at least one option, got \
             {entry}",
            row.case
        );
        for option in &options {
            let configuration = &option["configuration"];
            let option_type = configuration["instanceType"]
                .as_str()
                .map(str::to_string)
                .or_else(|| {
                    configuration["mixedInstanceTypes"]
                        .as_array()
                        .and_then(|types| types.first())
                        .and_then(|value| value.as_str())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: an option states the configuration it would move the group \
                         to, got {option}",
                        row.case
                    )
                });
            let (option_vcpus, option_memory, option_hour) =
                published_type(row.case, &option_type);
            let expected_saving =
                (current_monthly - option_hour * f64::from(desired_capacity) * HOURS_PER_MONTH)
                    .max(0.0);
            let reported_saving =
                number(&option["savingsOpportunity"]["estimatedMonthlySavings"]["value"]);
            assert!(
                (reported_saving - expected_saving).abs() < 0.05,
                "case {:?}: option {option_type} must save what the catalog's prices make it \
                 save ({expected_saving}), got {reported_saving} in {option}",
                row.case
            );
            match row.sizing {
                // "An instance is Overprovisioned if at least one specification can be sized
                // down": the analysis moves an under-utilized group onto a smaller
                // configuration.
                Sizing::Down => assert!(
                    option_vcpus < current_vcpus || option_memory < current_memory,
                    "case {:?}: option {option_type} ({option_vcpus} vCPU, {option_memory} GiB) \
                     must size the group down from {} ({current_vcpus} vCPU, {current_memory} \
                     GiB)",
                    row.case,
                    row.instance_type
                ),
                // A workload that outgrew its type is moved UP, so no option is smaller and
                // none of them saves.
                Sizing::Up => {
                    assert!(
                        option_memory >= current_memory && option_vcpus >= current_vcpus,
                        "case {:?}: option {option_type} ({option_vcpus} vCPU, {option_memory} \
                         GiB) must carry a workload that outgrew {} ({current_vcpus} vCPU, \
                         {current_memory} GiB)",
                        row.case,
                        row.instance_type
                    );
                    assert!(
                        reported_saving.abs() < 0.01,
                        "case {:?}: sizing a group up saves nothing, got {reported_saving} in \
                         {option}",
                        row.case
                    );
                }
            }
        }
        if row.sizing == Sizing::Down {
            let top = options
                .iter()
                .find(|option| option["rank"] == json!(1))
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: the top recommendation option is ranked as 1, got {entry}",
                        row.case
                    )
                });
            assert!(
                number(&top["savingsOpportunity"]["estimatedMonthlySavings"]["value"]) > 0.0,
                "case {:?}: adopting the top option of an over-provisioned group saves, got \
                 {top}",
                row.case
            );
        }
    }
}

/// The analysis follows the owning service's inventory: only the groups Amazon EC2 Auto Scaling
/// holds for the account IN THE REGION addressed are reported, an identifier naming a group the
/// account never created selects nothing, and a group the account deletes stops being reported.
#[tokio::test]
async fn only_the_groups_the_owning_service_holds_are_analysed() {
    let (router, engine) = emulator_with_auto_scaling_inventory();
    opt_in(&router).await;
    make_analysis_due(&engine);

    let table = rows();
    let here = table
        .first()
        .expect("the table states at least one group to create");
    let elsewhere = table
        .get(1)
        .expect("the table states a second group to create");

    let here_instances = create_group(&router, REGION, here, here.group).await;
    publish_group_workload(&engine, here, &here_instances);
    let there_instances = create_group(&router, OTHER_REGION, elsewhere, elsewhere.group).await;
    publish_group_workload(&engine, elsewhere, &there_instances);

    // Each Region's endpoint reports the groups of ITS OWN Region: an Auto Scaling group lives
    // in the Region it was created in.
    for (region, expected) in [
        (REGION, vec![here.group.to_string()]),
        (OTHER_REGION, vec![elsewhere.group.to_string()]),
    ] {
        let (status, body) = call_in_region(
            &router,
            region,
            "GetAutoScalingGroupRecommendations",
            json!({}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {region}: expected 200, got {status}: {body}"
        );
        assert_eq!(
            reported_names(&body),
            expected,
            "case {region}: expected exactly the groups the account owns in this Region, got \
             {body}"
        );
    }

    // An identifier naming a group the account never created names nothing this service has a
    // recommendation for, so it selects nothing and is no error of the request.
    let absent = format!(
        "arn:aws:autoscaling:{REGION}:{ACCOUNT}:autoScalingGroup:\
         11111111-2222-3333-4444-555555555555:autoScalingGroupName/never-created-asg"
    );
    let (status, body) = call(
        &router,
        "GetAutoScalingGroupRecommendations",
        json!({"autoScalingGroupArns": [absent]}),
    )
    .await;
    assert_eq!(status, 200, "an absent group: expected 200, got {status}: {body}");
    assert_eq!(
        reported_names(&body),
        Vec::<String>::new(),
        "an absent group: the account owns no such group, so none is reported, got {body}"
    );
    assert_eq!(
        body["errors"],
        json!([]),
        "an absent group: an identifier with no recommendation is no error, got {body}"
    );

    // A group the account DELETES stops being analysed: the reader follows the inventory of the
    // service that owns the group rather than a set of its own.
    let (status, deleted) = call_auto_scaling(
        &router,
        REGION,
        "DeleteAutoScalingGroup",
        &[
            p("AutoScalingGroupName", here.group),
            p("ForceDelete", "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "deleting the group: expected 200, got {status}: {deleted}"
    );
    let deadline = ::std::time::Instant::now() + LAUNCH_DEADLINE;
    loop {
        let (status, body) = call(&router, "GetAutoScalingGroupRecommendations", json!({})).await;
        assert_eq!(
            status, 200,
            "after the delete: expected 200, got {status}: {body}"
        );
        if reported_names(&body).is_empty() {
            break;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "after the delete: a group the account no longer owns has no recommendation, got \
             {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
