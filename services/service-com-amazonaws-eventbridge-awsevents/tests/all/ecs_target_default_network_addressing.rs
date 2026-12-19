// SPDX-License-Identifier: CC0-1.0

//! An Amazon ECS task target of a rule placing its tasks in the account's OWN DEFAULT
//! NETWORK — the subnet a client that built no VPC of its own runs in.
//!
//! The RULE asserted here: `AwsVpcConfiguration$assignPublicIp` is "whether the task's
//! elastic network interface receives a public IP address", so what the target asked for
//! governs the ADDRESS of the interface Amazon ECS creates for the task it launched — and
//! that interface is Amazon VPC's own record, the one Amazon EC2's `DescribeNetworkInterfaces`
//! answers for under the id the task's `ElasticNetworkInterface` attachment names. The
//! address is therefore not an echoed field but real network state, which is what decides
//! what the placement can REACH: "to use an internet gateway, your subnet's route table must
//! contain a route that directs internet-bound traffic to the internet gateway" (Amazon VPC
//! User Guide) AND the task must hold a public address, so in a default network — whose only
//! route off the VPC is that gateway — the twin that asked for a public address reaches the
//! public registry its image is held in and comes up, while the twin that asked for none
//! reaches nothing and its launch fails with the container runtime's own pull error.
//!
//! What this suite adds over `tests/all/ecs_target_launched_interface_addressing.rs`, which
//! asserts the same differential: that one builds a network with a NAT gateway, so that no
//! row's `AssignPublicIp` decides whether the image can be fetched; this one places into the
//! network the account has held since it existed ("when you create an AWS account, we create
//! a default VPC for you in each AWS Region", Amazon VPC User Guide), where it decides both —
//! the address AND the reach — which is what a client that names a subnet of its default VPC
//! observes.
//!
//! The rows differ along what the rule generalises over: which value of `AssignPublicIp` each
//! target of the rule states, the ORDER the two values are delivered in, and the member being
//! left out altogether (whose default is `DISABLED`).

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::SERVICE_PRINCIPAL;

use crate::target_dispatch::{
    described, ec2, emulator, given_cluster, given_revision, given_role, given_rule, invocations,
    publish, tasks_until, xml_text, Emulator, POLL_INTERVAL,
};

/// The action the role an ECS task target names has to carry: EventBridge starts the task by
/// making this call.
const RUN_TASK_ACTION: &str = "ecs:RunTask";

/// `Attachment$type` of the interface an `awsvpc` task is allocated — "the type of the
/// attachment, such as `ElasticNetworkInterface`".
const ELASTIC_NETWORK_INTERFACE: &str = "ElasticNetworkInterface";

/// The `Attachment$status` an attachment whose interface is IN PLACE reports, one of the
/// values `Attachment$status` lists.
const ATTACHED: &str = "ATTACHED";

/// The `Attachment$details` entry an attached interface reports its identity under.
const NETWORK_INTERFACE_ID: &str = "networkInterfaceId";

/// The id prefix of an elastic network interface, which Amazon EC2 spells `eni-<hex>`.
const NETWORK_INTERFACE_ID_PREFIX: &str = "eni-";

/// `Task$stopCode` of a task whose containers Amazon ECS never started: the `TaskStopCode`
/// member for a launch that failed.
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// The class the container runtime words a failed image fetch under, which
/// `Task$stoppedReason` carries for a placement that cannot reach the registry.
const CANNOT_PULL_CONTAINER: &str = "CannotPullContainerError";

/// `Task$lastStatus` of a task whose containers are running.
const RUNNING: &str = "RUNNING";

/// The environment pair a target's `Input` carries into the run's `overrides`, which says
/// WHICH target a launched task came from.
const MARKER_NAME: &str = "TARGET";

/// The container the revisions of this suite declare, which those overrides name.
const CONTAINER_NAME: &str = "app";

/// How long the whole launch of a task — its interface created, attached and reported — is
/// given, and how long the launch of a task that cannot reach its registry is given to end.
/// Generous: what the assertions depend on is each step being taken at all, never how fast
/// the host runs.
const ATTACHMENT_BUDGET: Duration = Duration::from_secs(90);
const LAUNCH_OUTCOME_BUDGET: Duration = Duration::from_secs(120);

/// One target of a row: what it asks for, and how it is told apart from its twin.
#[derive(Debug, Clone, Copy)]
struct Target {
    /// The marker its `Input` carries into the run's overrides.
    marker: &'static str,
    /// The `AssignPublicIp` its `awsvpcConfiguration` states, or `None` for a target that
    /// leaves the member out.
    assign_public_ip: Option<&'static str>,
    /// Whether the target asked for a public address, which is what the row expects of the
    /// interface: the member's default is `DISABLED`, so a target that states nothing asks
    /// for none.
    wants_public_ip: bool,
}

/// One row: what the rule's targets ask for.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    targets: &'static [Target],
    /// Whether the row also waits out what each launch came to: the task that could reach
    /// the registry running, and the one that could not failing. Asserted once rather than
    /// per row, because what it depends on is the addressing the whole table spans.
    awaits_launch_outcome: bool,
}

/// Every task an ECS task target launched into the default network reports an `ATTACHED`
/// interface, and the interface Amazon EC2 holds under the id that attachment names carries a
/// globally routable address exactly when the target's `AssignPublicIp` asked for one.
#[tokio::test]
async fn the_default_networks_launch_is_addressed_as_its_target_asked() {
    let rows: [Row; 3] = [
        Row {
            case: "twin targets of one rule, the one asking for a public address first",
            targets: &[
                Target {
                    marker: "public",
                    assign_public_ip: Some("ENABLED"),
                    wants_public_ip: true,
                },
                Target {
                    marker: "private",
                    assign_public_ip: Some("DISABLED"),
                    wants_public_ip: false,
                },
            ],
            awaits_launch_outcome: true,
        },
        Row {
            case: "twin targets of one rule, the one asking for none first",
            targets: &[
                Target {
                    marker: "private",
                    assign_public_ip: Some("DISABLED"),
                    wants_public_ip: false,
                },
                Target {
                    marker: "public",
                    assign_public_ip: Some("ENABLED"),
                    wants_public_ip: true,
                },
            ],
            awaits_launch_outcome: false,
        },
        Row {
            case: "a target leaving AssignPublicIp out beside one asking for an address",
            targets: &[
                Target {
                    marker: "default",
                    assign_public_ip: None,
                    wants_public_ip: false,
                },
                Target {
                    marker: "public",
                    assign_public_ip: Some("ENABLED"),
                    wants_public_ip: true,
                },
            ],
            awaits_launch_outcome: false,
        },
    ];

    for row in rows {
        assert_row(row).await;
    }
}

/// Drive ONE row against an emulator of its own.
async fn assert_row(row: Row) {
    let case = row.case;
    let emulator = emulator();
    let (subnet, security_group) = default_network(&emulator, case).await;
    let cluster = given_cluster(&emulator, case, "default-network").await;
    let revision = given_revision(&emulator, case, "ebecs-default-network", None).await;
    let role = given_role(
        &emulator,
        "events-default-network",
        SERVICE_PRINCIPAL,
        Some(RUN_TASK_ACTION),
    )
    .await;

    let targets: Vec<Value> = row
        .targets
        .iter()
        .map(|target| {
            json!({
                "Id": target.marker,
                "Arn": &cluster,
                "RoleArn": &role,
                "Input": marker_overrides(target.marker).to_string(),
                "EcsParameters": parameters(&revision, &subnet, &security_group, target),
            })
        })
        .collect();
    given_rule(&emulator, "to-the-default-network", Value::Array(targets)).await;

    publish(&emulator).await;

    let arns = tasks_until(&emulator, case, &cluster, row.targets.len()).await;
    assert_eq!(
        arns.len(),
        row.targets.len(),
        "case {case:?}: expected one task per target of the rule, got {arns:?} ({:?})",
        invocations(&emulator)
    );

    // The interface each launched task reports, read while the task holds it: an interface
    // Amazon ECS created for a task exists for as long as that task does.
    let mut addressed: Vec<(Target, String)> = Vec::new();
    for arn in &arns {
        let launched = awaited_task(&emulator, case, &cluster, arn).await;
        let marker = marker_of(&launched).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the launched task to run under the overrides its \
                 target named, got {launched}"
            )
        });
        let target = *row
            .targets
            .iter()
            .find(|target| target.marker == marker)
            .unwrap_or_else(|| {
                panic!("case {case:?}: no target of this row carries the marker {marker:?}")
            });
        let attachment = eni_attachment(&launched);
        assert_eq!(
            attachment["status"].as_str(),
            Some(ATTACHED),
            "case {case:?}: expected the interface attachment of the {marker:?} target's task \
             to reach {ATTACHED}, got {attachment}"
        );
        let interface_id = detail(&attachment, NETWORK_INTERFACE_ID).unwrap_or_else(|| {
            panic!("case {case:?}: an attached interface reports its id, got {attachment}")
        });
        assert!(
            interface_id.starts_with(NETWORK_INTERFACE_ID_PREFIX),
            "case {case:?}: expected the attachment of the {marker:?} target's task to name an \
             elastic network interface, got {interface_id:?}"
        );

        // The one thing `AssignPublicIp` governs: the association the interface Amazon EC2
        // holds under that id reports.
        let interface = ec2_interface(&emulator, case, &interface_id).await;
        assert_eq!(
            xml_text(&interface, "subnetId").as_deref(),
            Some(subnet.as_str()),
            "case {case:?}: expected the interface of the {marker:?} target's task to sit in \
             the subnet the target named, got {interface}"
        );
        let public_ip = association_public_ip(&interface);
        assert_eq!(
            public_ip.is_some(),
            target.wants_public_ip,
            "case {case:?}: expected the interface of the {marker:?} target's task to hold a \
             public address: {}, got {public_ip:?} in {interface}",
            target.wants_public_ip
        );
        if let Some(public_ip) = &public_ip {
            assert_globally_routable(case, &marker, public_ip);
        }
        addressed.push((target, arn.clone()));
    }

    // Each launched task its OWN interface and its own address: one task runs on one
    // interface, and an interface holds one address.
    assert_eq!(
        addressed.len(),
        row.targets.len(),
        "case {case:?}: expected every target's task to report an interface, got {addressed:?}"
    );

    if !row.awaits_launch_outcome {
        return;
    }
    // And what the address DECIDES: the task that holds a public one reaches the registry its
    // image is held in through the default network's internet gateway and comes up; the twin
    // that holds none reaches nothing, so its launch fails with the runtime's pull error.
    for (target, arn) in &addressed {
        let settled = awaited_launch_outcome(&emulator, case, &cluster, arn, target).await;
        let marker = target.marker;
        if target.wants_public_ip {
            assert_eq!(
                settled["lastStatus"].as_str(),
                Some(RUNNING),
                "case {case:?}: expected the {marker:?} target's task, whose interface holds a \
                 public address, to come up, got {settled}"
            );
        } else {
            assert_eq!(
                settled["stopCode"].as_str(),
                Some(TASK_FAILED_TO_START),
                "case {case:?}: expected the {marker:?} target's task, whose interface holds no \
                 public address, to fail its launch, got {settled}"
            );
            let reason = settled["stoppedReason"].as_str().unwrap_or_default();
            assert!(
                reason.contains(CANNOT_PULL_CONTAINER),
                "case {case:?}: expected the {marker:?} target's task to report the runtime's \
                 pull failure, got {reason:?}"
            );
        }
    }
}

/// The `EcsParameters` one target of a row is invoked through: the revision, the launch type
/// and the `awsvpcConfiguration` it places into.
fn parameters(revision: &str, subnet: &str, security_group: &str, target: &Target) -> Value {
    let mut awsvpc = json!({
        "Subnets": [subnet],
        "SecurityGroups": [security_group],
    });
    if let Some(assign) = target.assign_public_ip {
        awsvpc["AssignPublicIp"] = json!(assign);
    }
    json!({
        "TaskDefinitionArn": revision,
        "LaunchType": "FARGATE",
        "NetworkConfiguration": { "awsvpcConfiguration": awsvpc },
    })
}

/// The `TaskOverride` document a target's `Input` carries: the marker that says which target
/// a run was made from, as an environment pair of the revision's one container.
fn marker_overrides(marker: &str) -> Value {
    json!({
        "containerOverrides": [{
            "name": CONTAINER_NAME,
            "environment": [{ "name": MARKER_NAME, "value": marker }],
        }],
    })
}

/// The marker the overrides `task` runs under carry, which says which target launched it.
fn marker_of(task: &Value) -> Option<String> {
    task["overrides"]["containerOverrides"]
        .as_array()?
        .iter()
        .flat_map(|container| container["environment"].as_array().into_iter().flatten())
        .find(|pair| pair["name"] == json!(MARKER_NAME))
        .and_then(|pair| pair["value"].as_str().map(str::to_string))
}

/// The one `ElasticNetworkInterface` attachment a task carries, or `Value::Null` while it
/// carries none.
fn eni_attachment(task: &Value) -> Value {
    task["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|attachment| attachment["type"].as_str() == Some(ELASTIC_NETWORK_INTERFACE))
        .cloned()
        .unwrap_or(Value::Null)
}

/// The value of the `Attachment$details` entry called `name`, where the attachment reports
/// one.
fn detail(attachment: &Value, name: &str) -> Option<String> {
    attachment["details"]
        .as_array()?
        .iter()
        .find(|detail| detail["name"].as_str() == Some(name))
        .and_then(|detail| detail["value"].as_str().map(str::to_string))
}

/// What `DescribeTasks` reports for `arn`, read again until its interface attachment reports
/// the interface it stands for.
async fn awaited_task(emulator: &Emulator, case: &str, cluster: &str, arn: &str) -> Value {
    let deadline = Instant::now() + ATTACHMENT_BUDGET;
    loop {
        let task = described(emulator, case, cluster, std::slice::from_ref(&arn.to_string()))
            .await
            .first()
            .cloned()
            .unwrap_or(Value::Null);
        let attachment = eni_attachment(&task);
        if attachment["status"].as_str() == Some(ATTACHED)
            && detail(&attachment, NETWORK_INTERFACE_ID).is_some()
        {
            return task;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the interface attachment of {arn} never reported an attached \
             interface, last {task}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// What `DescribeTasks` reports for `arn` once its launch has come to something: the task
/// running, or the launch it could not make failing.
async fn awaited_launch_outcome(
    emulator: &Emulator,
    case: &str,
    cluster: &str,
    arn: &str,
    target: &Target,
) -> Value {
    let deadline = Instant::now() + LAUNCH_OUTCOME_BUDGET;
    loop {
        let task = described(emulator, case, cluster, std::slice::from_ref(&arn.to_string()))
            .await
            .first()
            .cloned()
            .unwrap_or(Value::Null);
        let settled = if target.wants_public_ip {
            task["lastStatus"].as_str() == Some(RUNNING)
        } else {
            task["stopCode"].as_str().is_some()
        };
        if settled {
            return task;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the launch of the {:?} target's task {arn} never came to anything, \
             last {task}",
            target.marker
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The public address the interface `interface` holds, read off the association it is
/// reported under (`NetworkInterface$Association.PublicIp`), and `None` for an interface
/// holding no association at all.
fn association_public_ip(interface: &str) -> Option<String> {
    let open = "<association>";
    let start = interface.find(open)? + open.len();
    let end = interface[start..].find("</association>")? + start;
    xml_text(&interface[start..end], "publicIp")
}

/// Assert that `published` is an address of the class an Amazon-provided public address has:
/// it parses as IPv4 and it is PUBLIC address space. That question is the OWNING service's,
/// which already answers it for a range brought to AWS (`ProvisionByoipCidr`, whose `Cidr` is
/// "The public IPv4 or IPv6 address range"), so it is asked of Amazon EC2.
fn assert_globally_routable(case: &str, marker: &str, published: &str) {
    let address: Ipv4Addr = published.parse().unwrap_or_else(|error| {
        panic!(
            "case {case:?}: expected the public address of the {marker:?} target's task to be \
             an IPv4 address, got {published:?} ({error})"
        )
    });
    assert!(
        ::service_com_amazonaws_ec2_amazonec2::state::cidr_block_is_public(&format!(
            "{address}/32"
        )),
        "case {case:?}: expected the public address of the {marker:?} target's task to be \
         globally routable, got {published:?}"
    );
}

/// The interface Amazon EC2 holds under `interface_id`, as a client reads it: the id the
/// task's attachment reported has to resolve there.
async fn ec2_interface(emulator: &Emulator, case: &str, interface_id: &str) -> String {
    let (status, body) = ec2(
        emulator,
        "DescribeNetworkInterfaces",
        &[("NetworkInterfaceId.1", interface_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the id {interface_id} the task's attachment reports is an interface \
         Amazon EC2 holds; DescribeNetworkInterfaces answered {status}: {body}"
    );
    body
}

/// The subnet and the security group of the account's DEFAULT network, as a client that built
/// no VPC of its own finds them: "when we create a default VPC, we create a default subnet in
/// each Availability Zone in the Region" together with the VPC's default security group
/// (Amazon VPC User Guide, "Default VPCs"), so they are read rather than created.
async fn default_network(emulator: &Emulator, case: &str) -> (String, String) {
    let (status, subnets) = ec2(emulator, "DescribeSubnets", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeSubnets answered {status}: {subnets}"
    );
    let subnet = xml_text(&subnets, "subnetId").unwrap_or_else(|| {
        panic!("case {case:?}: the account's default network has a subnet, got {subnets}")
    });
    let (status, groups) = ec2(emulator, "DescribeSecurityGroups", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeSecurityGroups answered {status}: {groups}"
    );
    let group = xml_text(&groups, "groupId").unwrap_or_else(|| {
        panic!("case {case:?}: the default VPC has its own security group, got {groups}")
    });
    (subnet, group)
}
