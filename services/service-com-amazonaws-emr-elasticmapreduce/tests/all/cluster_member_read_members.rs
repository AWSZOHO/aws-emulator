// SPDX-License-Identifier: CC0-1.0

//! What a read of a cluster's MEMBERS always carries, end to end over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/cluster_instances.rs` owns (Amazon EMR and Amazon
//! EC2 on one engine, as the assembled router mounts them). Nothing reaches into either
//! service's state struct.
//!
//! THE RULES, one per group of cases:
//!
//! * an instance of a cluster reports the public endpoint of the Amazon EC2 instance it is, as
//!   Amazon EC2 itself reports it: the public address where the placement it was launched into
//!   gives it one, and the hostname naming that address — reported whether or not there is one,
//!   the EMPTY name being what an instance with no public hostname carries;
//! * `Instance$Status` and `InstanceFleet$Status` always carry their `StateChangeReason`: the
//!   code and the explanatory message of whatever moved the state, and the empty structure (a
//!   fleet's with the empty message) while nothing has;
//! * an instance group always reports the specification last SUCCESSFULLY APPLIED to it and
//!   that specification's version — the empty list at version zero for a group no
//!   reconfiguration has landed on, and the applied specification and its version once one
//!   has;
//! * an automatic scaling policy's CloudWatch alarm dimension value naming the cluster by the
//!   `${emr.clusterId}` substitution is STORED with that cluster's own id in its place,
//!   whichever call attached the policy, so the attach's own echo and every later read of the
//!   group report the id.
//!
//! Nothing here waits a fixed time and nothing asserts on a clock: every phase is a stored due
//! instant, so each wait LOOKS AGAIN until the condition holds or a generous deadline passes.

use std::collections::BTreeMap;
use std::time::Instant;

use serde_json::{json, Value};

use crate::cluster_instances::{
    ec2_ids, emr, emulator, instances_in_state, launch, list_instances, subnet, Emulator,
    POLL_INTERVAL, WAIT_DEADLINE,
};

/// The zone every subnet this suite creates lives in.
const ZONE: &str = "us-west-2a";

/// The Region the harness signs every request for, which is the one the subnets live in.
const REGION: &str = "us-west-2";

/// `com.amazonaws.emr#InstanceState` for an instance that is part of the cluster.
const INSTANCE_RUNNING: &str = "RUNNING";

/// The substitution an automatic scaling policy writes the cluster's own id as (Amazon EMR
/// Management Guide, "Using automatic scaling with a custom policy for instance groups").
const CLUSTER_ID_TOKEN: &str = "${emr.clusterId}";

/// A subnet whose instances receive a public IPv4 address, in a VPC that hands out public DNS
/// hostnames — the placement an Amazon EC2 instance holds a public endpoint in.
///
/// Both facts are Amazon EC2's: "indicates whether instances launched in this subnet receive a
/// public IPv4 address" (`Subnet$MapPublicIpOnLaunch`) and "this name is only available if
/// you've enabled DNS hostnames for your VPC" (`Instance$PublicDnsName`), so they are set
/// THERE rather than assumed here.
async fn public_subnet(emulator: &Emulator) -> String {
    let vpc = emulator
        .ec2
        .create_vpc()
        .cidr_block("10.8.0.0/16")
        .send()
        .await
        .expect("EC2 must create the VPC");
    let vpc_id = vpc
        .vpc()
        .and_then(::aws_sdk_ec2::types::Vpc::vpc_id)
        .expect("CreateVpc reports the VPC it minted")
        .to_string();
    emulator
        .ec2
        .modify_vpc_attribute()
        .vpc_id(&vpc_id)
        .enable_dns_hostnames(
            ::aws_sdk_ec2::types::AttributeBooleanValue::builder()
                .value(true)
                .build(),
        )
        .send()
        .await
        .expect("EC2 must enable the VPC's DNS hostnames");
    let created = emulator
        .ec2
        .create_subnet()
        .vpc_id(&vpc_id)
        .cidr_block("10.8.1.0/24")
        .availability_zone(ZONE)
        .send()
        .await
        .expect("EC2 must create the subnet");
    let subnet_id = created
        .subnet()
        .and_then(::aws_sdk_ec2::types::Subnet::subnet_id)
        .expect("CreateSubnet reports the subnet it minted")
        .to_string();
    emulator
        .ec2
        .modify_subnet_attribute()
        .subnet_id(&subnet_id)
        .map_public_ip_on_launch(
            ::aws_sdk_ec2::types::AttributeBooleanValue::builder()
                .value(true)
                .build(),
        )
        .send()
        .await
        .expect("EC2 must map public addresses on launch in the subnet");
    subnet_id
}

/// The public endpoint Amazon EC2 reports for each of `ec2_instance_ids`, as
/// `(PublicIpAddress, PublicDnsName)` keyed by instance id — the service that OWNS the
/// instances, which is what the reported endpoint has to agree with.
async fn public_endpoints_in_ec2(
    emulator: &Emulator,
    ec2_instance_ids: &[String],
) -> BTreeMap<String, (Option<String>, Option<String>)> {
    let answer = emulator
        .ec2
        .describe_instances()
        .set_instance_ids(Some(ec2_instance_ids.to_vec()))
        .send()
        .await
        .expect("EC2 must describe the instances EMR launched");
    let mut held = BTreeMap::new();
    for reservation in answer.reservations() {
        for instance in reservation.instances() {
            let Some(id) = instance.instance_id() else {
                continue;
            };
            held.insert(
                id.to_string(),
                (
                    instance.public_ip_address().map(str::to_string),
                    instance.public_dns_name().map(str::to_string),
                ),
            );
        }
    }
    held
}

/// The instances of `cluster_id` once every one of them reports a public hostname, looked for
/// until the deadline passes rather than waited out: Amazon EC2 names the hostname of an
/// address when the launch that assigned it completes, which is a due instant of its own.
async fn instances_with_a_public_hostname(
    emulator: &Emulator,
    case: &str,
    cluster_id: &str,
    expected: usize,
) -> Vec<Value> {
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let listed = list_instances(emulator, case, cluster_id, json!({})).await;
        let named = listed.len() == expected
            && listed.iter().all(|instance| {
                instance["PublicDnsName"]
                    .as_str()
                    .is_some_and(|hostname| !hostname.is_empty())
            });
        if named {
            return listed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: every instance must report the hostname of its public address, got \
             {listed:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The instance groups `ListInstanceGroups` reports for `cluster_id`, keyed by the name the
/// launch gave each one.
async fn groups_by_name(emulator: &Emulator, cluster_id: &str) -> BTreeMap<String, Value> {
    emr(
        &emulator.router,
        "ListInstanceGroups",
        json!({ "ClusterId": cluster_id }),
    )
    .await["InstanceGroups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|group| {
            (
                group["Name"].as_str().unwrap_or_default().to_string(),
                group,
            )
        })
        .collect()
}

/// The three instance groups every group-shaped cluster below launches with, one per role.
fn three_groups() -> Value {
    json!({
        "InstanceGroups": [
            { "Name": "primary", "InstanceRole": "MASTER", "InstanceType": "m5.xlarge", "InstanceCount": 1 },
            { "Name": "core", "InstanceRole": "CORE", "InstanceType": "m5.xlarge", "InstanceCount": 1 },
            { "Name": "task", "InstanceRole": "TASK", "InstanceType": "m5.large", "InstanceCount": 1 },
        ],
    })
}

/// THE RULE for an instance's public endpoint and its status reason, over the placements an
/// Amazon EC2 instance can be launched into.
///
/// The rows span what the rule generalises over: a placement that gives an instance NO public
/// address — where the hostname member is still reported, as the empty name — and one that
/// gives it both an address and a hostname, where the two are the ones Amazon EC2 reports for
/// that same instance rather than anything this service made up.
#[tokio::test]
async fn every_listed_instance_reports_its_public_endpoint_and_its_status_reason() {
    let emulator = emulator();
    let private_subnet = subnet(&emulator).await;
    let public_subnet = public_subnet(&emulator).await;
    // Both clusters are launched first, so the bring-up spans the clock owes them run together.
    let private_case = "a subnet that assigns no public address";
    let public_case = "a subnet that assigns a public address, in a VPC naming hostnames";
    let private_cluster = launch(&emulator, private_case, &private_subnet, three_groups()).await;
    let public_cluster = launch(&emulator, public_case, &public_subnet, three_groups()).await;

    // The row with no public address: every instance reports the EMPTY hostname and no address
    // at all, so a client reading the member gets a definite "no public endpoint".
    let private_listed =
        instances_in_state(&emulator, private_case, &private_cluster, 3, INSTANCE_RUNNING).await;
    for instance in &private_listed {
        assert_eq!(
            instance["PublicDnsName"].as_str(),
            Some(""),
            "case {private_case:?}: an instance with no public address reports the empty public \
             hostname, got {instance}"
        );
        assert!(
            instance["PublicIpAddress"].is_null(),
            "case {private_case:?}: an instance with no public address reports none, got \
             {instance}"
        );
    }

    // The row with one: the address and the hostname are reported, and both are exactly what
    // the service that OWNS the instance reports for it.
    let public_listed =
        instances_with_a_public_hostname(&emulator, public_case, &public_cluster, 3).await;
    let ids = ec2_ids(&public_listed);
    let held = public_endpoints_in_ec2(&emulator, &ids).await;
    for (instance, id) in public_listed.iter().zip(&ids) {
        let (address, hostname) = held.get(id).unwrap_or_else(|| {
            panic!(
                "case {public_case:?}: EC2 holds no instance {id:?}, only {:?}",
                held.keys()
            )
        });
        assert_eq!(
            instance["PublicIpAddress"].as_str(),
            address.as_deref(),
            "case {public_case:?}: {id} must report the public address Amazon EC2 gave it, got \
             {instance}"
        );
        assert_eq!(
            instance["PublicDnsName"].as_str(),
            hostname.as_deref(),
            "case {public_case:?}: {id} must report the public hostname Amazon EC2 names it by, \
             got {instance}"
        );
        let reported = instance["PublicDnsName"].as_str().unwrap_or_default();
        assert!(
            reported.contains('.') && reported.contains(REGION),
            "case {public_case:?}: {id}'s public hostname is a DNS name of its Region, got \
             {reported:?}"
        );
    }

    // THE STATUS REASON, on both rows: present on every instance, and empty while nothing has
    // moved the instance's state.
    for (case, listed) in [
        (private_case, &private_listed),
        (public_case, &public_listed),
    ] {
        for instance in listed.iter() {
            let reason = &instance["Status"]["StateChangeReason"];
            assert!(
                reason.is_object(),
                "case {case:?}: every instance carries its status change reason, got {instance}"
            );
            assert!(
                reason["Code"].is_null() && reason["Message"].is_null(),
                "case {case:?}: nothing has moved this instance, so the reason is empty, got \
                 {instance}"
            );
        }
    }
}

/// THE RULE for an instance's status reason once something HAS moved its state: the same
/// member then carries the code and the message of that move, so the empty structure above is
/// the absence of a reason rather than the service never filling it in.
#[tokio::test]
async fn a_moved_instance_reports_the_reason_its_state_was_moved_for() {
    let emulator = emulator();
    let subnet_id = subnet(&emulator).await;
    let case = "a terminated cluster's instances";
    let cluster_id = launch(&emulator, case, &subnet_id, three_groups()).await;
    instances_in_state(&emulator, case, &cluster_id, 3, INSTANCE_RUNNING).await;

    emr(
        &emulator.router,
        "TerminateJobFlows",
        json!({ "JobFlowIds": [cluster_id.clone()] }),
    )
    .await;
    let listed = instances_in_state(&emulator, case, &cluster_id, 3, "TERMINATED").await;
    for instance in &listed {
        let reason = &instance["Status"]["StateChangeReason"];
        assert_eq!(
            reason["Code"].as_str(),
            Some("CLUSTER_TERMINATED"),
            "case {case:?}: an instance that went with its cluster names that reason, got \
             {instance}"
        );
        assert!(
            reason["Message"]
                .as_str()
                .is_some_and(|message| !message.is_empty()),
            "case {case:?}: the reason carries its explanation, got {instance}"
        );
    }
}

/// THE RULE for an instance FLEET's status reason, and for the resize specification a fleet
/// reports back: the reason is present on every fleet — with the empty explanation while
/// nothing has moved it — and the Spot resize specification a fleet was created with is the
/// one it reports.
///
/// The rows span the fleet roles a cluster carries and both halves of the resize
/// specification: the fleet that configured one and the fleet that configured none.
#[tokio::test]
async fn every_listed_instance_fleet_reports_its_status_reason_and_resize_specification() {
    let emulator = emulator();
    let subnet_id = subnet(&emulator).await;
    let case = "a fleet cluster, one fleet configuring its Spot resize specification";
    // `capacity-optimized` is one of `SpotProvisioningAllocationStrategy`'s values
    // (`smithy_query(query="shape", shape="SpotProvisioningAllocationStrategy")`).
    let cluster_id = launch(
        &emulator,
        case,
        &subnet_id,
        json!({
            "InstanceFleets": [
                {
                    "Name": "primary",
                    "InstanceFleetType": "MASTER",
                    "TargetOnDemandCapacity": 1,
                    "InstanceTypeConfigs": [{ "InstanceType": "m5.xlarge" }],
                },
                {
                    "Name": "core",
                    "InstanceFleetType": "CORE",
                    "TargetSpotCapacity": 1,
                    "InstanceTypeConfigs": [{ "InstanceType": "m5.xlarge" }],
                    "ResizeSpecifications": {
                        "SpotResizeSpecification": {
                            "TimeoutDurationMinutes": 30,
                            "AllocationStrategy": "capacity-optimized",
                        },
                    },
                },
            ],
        }),
    )
    .await;

    // Read straight after the launch, while the fleets are still provisioning, and again once
    // the clock has brought them up: the member is there in both states.
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let fleets = emr(
            &emulator.router,
            "ListInstanceFleets",
            json!({ "ClusterId": cluster_id.clone() }),
        )
        .await["InstanceFleets"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            fleets.len(),
            2,
            "case {case:?}: both fleets must be reported, got {fleets:?}"
        );
        for fleet in &fleets {
            let reason = &fleet["Status"]["StateChangeReason"];
            assert!(
                reason.is_object(),
                "case {case:?}: every fleet carries its status change reason, got {fleet}"
            );
            assert_eq!(
                reason["Message"].as_str(),
                Some(""),
                "case {case:?}: nothing has moved this fleet, so its explanation is empty, got \
                 {fleet}"
            );
            assert!(
                reason["Code"].is_null(),
                "case {case:?}: nothing has moved this fleet, so there is no code, got {fleet}"
            );
        }
        // The resize specification the core fleet was created with is what it reports, whatever
        // state it is in; the primary fleet is never resized, so it reports none of its own.
        let core = fleets
            .iter()
            .find(|fleet| fleet["Name"].as_str() == Some("core"))
            .unwrap_or_else(|| panic!("case {case:?}: no core fleet among {fleets:?}"));
        let spot = &core["ResizeSpecifications"]["SpotResizeSpecification"];
        assert_eq!(
            (
                spot["TimeoutDurationMinutes"].as_i64(),
                spot["AllocationStrategy"].as_str()
            ),
            (Some(30), Some("capacity-optimized")),
            "case {case:?}: the core fleet reports the resize specification it was created \
             with, got {core}"
        );
        let states: Vec<String> = fleets
            .iter()
            .map(|fleet| {
                fleet["Status"]["State"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        if states.iter().all(|state| state == "RUNNING") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: both fleets must come up, last saw {states:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// THE RULE for an instance group's applied configuration specification: every group reports
/// the specification last SUCCESSFULLY APPLIED to it and that specification's version — the
/// empty list at version zero while no reconfiguration has landed, and the applied
/// specification at its own version once one has.
///
/// The rows span the roles a cluster's groups fill and whether the group was launched carrying
/// a configuration specification of its own: neither makes a specification APPLIED, which is
/// what a reconfiguration does.
#[tokio::test]
async fn every_instance_group_reports_the_specification_last_applied_to_it() {
    let emulator = emulator();
    let subnet_id = subnet(&emulator).await;
    let case = "a cluster of three groups, one launched with a configuration";
    let cluster_id = launch(
        &emulator,
        case,
        &subnet_id,
        json!({
            "InstanceGroups": [
                { "Name": "primary", "InstanceRole": "MASTER", "InstanceType": "m5.xlarge", "InstanceCount": 1 },
                {
                    "Name": "core",
                    "InstanceRole": "CORE",
                    "InstanceType": "m5.xlarge",
                    "InstanceCount": 1,
                    "Configurations": [{
                        "Classification": "spark-defaults",
                        "Properties": { "spark.executor.memory": "2g" },
                    }],
                },
                { "Name": "task", "InstanceRole": "TASK", "InstanceType": "m5.large", "InstanceCount": 1 },
            ],
        }),
    )
    .await;

    for (name, group) in groups_by_name(&emulator, &cluster_id).await {
        assert_eq!(
            group["LastSuccessfullyAppliedConfigurations"]
                .as_array()
                .map(Vec::len),
            Some(0),
            "case {case:?}: group {name:?} has had nothing applied, so it reports the empty \
             specification, got {group}"
        );
        assert_eq!(
            group["LastSuccessfullyAppliedConfigurationsVersion"].as_i64(),
            Some(0),
            "case {case:?}: group {name:?} has had nothing applied, so it reports version zero, \
             got {group}"
        );
    }

    // And once a reconfiguration has landed, both members are the ones that landed — so the
    // zero values above are read off the record rather than always answered.
    let core_id = groups_by_name(&emulator, &cluster_id).await["core"]["Id"]
        .as_str()
        .expect("the core group carries an Id")
        .to_string();
    emr(
        &emulator.router,
        "ModifyInstanceGroups",
        json!({
            "ClusterId": cluster_id.clone(),
            "InstanceGroups": [{
                "InstanceGroupId": core_id.clone(),
                "ReconfigurationType": "OVERWRITE",
                "Configurations": [{
                    "Classification": "yarn-site",
                    "Properties": { "yarn.nodemanager.resource.memory-mb": "4096" },
                }],
            }],
        }),
    )
    .await;
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let group = groups_by_name(&emulator, &cluster_id).await["core"].clone();
        let applied = group["LastSuccessfullyAppliedConfigurationsVersion"].as_i64();
        if applied == Some(1) {
            let classifications: Vec<&str> = group["LastSuccessfullyAppliedConfigurations"]
                .as_array()
                .map(|entries| {
                    entries
                        .iter()
                        .map(|entry| entry["Classification"].as_str().unwrap_or_default())
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                classifications,
                vec!["yarn-site"],
                "case {case:?}: the applied specification is the one that landed, got {group}"
            );
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the reconfiguration must land as version 1, got {applied:?} in \
             {group}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One scaling rule whose CloudWatch alarm names the dimension value `value`.
fn rule_with_dimension(value: &str) -> Value {
    json!({
        "Name": "scale-out",
        "Action": {
            "SimpleScalingPolicyConfiguration": {
                "AdjustmentType": "CHANGE_IN_CAPACITY",
                "ScalingAdjustment": 1,
            },
        },
        "Trigger": {
            "CloudWatchAlarmDefinition": {
                "ComparisonOperator": "LESS_THAN",
                "MetricName": "YARNMemoryAvailablePercentage",
                "Period": 300,
                "Threshold": 15.0,
                "Dimensions": [{ "Key": "JobFlowId", "Value": value }],
            },
        },
    })
}

/// The dimension values of the policy `group` reports, in order.
fn reported_dimensions(group: &Value) -> Vec<String> {
    group["AutoScalingPolicy"]["Rules"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .flat_map(|rule| {
            rule["Trigger"]["CloudWatchAlarmDefinition"]["Dimensions"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .map(|dimension| dimension["Value"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// THE RULE for the cluster-id substitution: a dimension value naming the cluster by the
/// `${emr.clusterId}` token is stored with that cluster's own id in its place, so both the
/// attach's echo and the group's own listing report the id.
///
/// The rows span what the rule generalises over: the call that attached the policy (the
/// launch's own group configuration and `PutAutoScalingPolicy`), where the token sits in the
/// value (the whole value and part of a longer one), and a value carrying no token at all,
/// which passes through untouched.
#[tokio::test]
async fn the_cluster_id_substitution_is_resolved_in_a_stored_scaling_policy() {
    struct Row {
        label: &'static str,
        /// The value the request submits for the alarm's one dimension.
        submitted: &'static str,
        /// What the stored value is, with `{cluster}` standing for the cluster's own id.
        expected: &'static str,
    }
    let rows = [
        Row {
            label: "the token alone",
            submitted: CLUSTER_ID_TOKEN,
            expected: "{cluster}",
        },
        Row {
            label: "the token inside a longer value",
            submitted: "cluster-${emr.clusterId}-metrics",
            expected: "cluster-{cluster}-metrics",
        },
        Row {
            label: "a value carrying no token",
            submitted: "JobFlowId-not-a-token",
            expected: "JobFlowId-not-a-token",
        },
    ];

    let emulator = emulator();
    let subnet_id = subnet(&emulator).await;
    for row in &rows {
        let case = row.label;
        // The LAUNCH's own group configuration carries the policy on the task group, and
        // `PutAutoScalingPolicy` attaches one to the core group afterwards: one cluster, both
        // paths that store a policy.
        let cluster_id = launch(
            &emulator,
            case,
            &subnet_id,
            json!({
                "InstanceGroups": [
                    { "Name": "primary", "InstanceRole": "MASTER", "InstanceType": "m5.xlarge", "InstanceCount": 1 },
                    { "Name": "core", "InstanceRole": "CORE", "InstanceType": "m5.xlarge", "InstanceCount": 1 },
                    {
                        "Name": "task",
                        "InstanceRole": "TASK",
                        "InstanceType": "m5.large",
                        "InstanceCount": 1,
                        "AutoScalingPolicy": {
                            "Constraints": { "MinCapacity": 1, "MaxCapacity": 4 },
                            "Rules": [rule_with_dimension(row.submitted)],
                        },
                    },
                ],
            }),
        )
        .await;
        let expected = row.expected.replace("{cluster}", &cluster_id);

        let core_id = groups_by_name(&emulator, &cluster_id).await["core"]["Id"]
            .as_str()
            .expect("the core group carries an Id")
            .to_string();
        let attached = emr(
            &emulator.router,
            "PutAutoScalingPolicy",
            json!({
                "ClusterId": cluster_id.clone(),
                "InstanceGroupId": core_id.clone(),
                "AutoScalingPolicy": {
                    "Constraints": { "MinCapacity": 1, "MaxCapacity": 4 },
                    "Rules": [rule_with_dimension(row.submitted)],
                },
            }),
        )
        .await;
        let echoed: Vec<String> = attached["AutoScalingPolicy"]["Rules"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .flat_map(|rule| {
                rule["Trigger"]["CloudWatchAlarmDefinition"]["Dimensions"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            })
            .map(|dimension| dimension["Value"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            echoed,
            vec![expected.clone()],
            "case {case:?}: the attach echoes the stored dimension value, got {attached}"
        );

        let groups = groups_by_name(&emulator, &cluster_id).await;
        for name in ["core", "task"] {
            let group = groups
                .get(name)
                .unwrap_or_else(|| panic!("case {case:?}: no {name} group among {groups:?}"));
            assert_eq!(
                reported_dimensions(group),
                vec![expected.clone()],
                "case {case:?}: the {name} group reports the stored dimension value, got {group}"
            );
        }
    }
}
