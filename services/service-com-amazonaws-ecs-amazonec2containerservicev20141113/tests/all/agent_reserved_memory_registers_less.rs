// SPDX-License-Identifier: CC0-1.0

//! The memory a host REGISTERS when its container agent is configured to KEEP SOME BACK —
//! driven end to end over the shared wire harness in [`crate::ecs_wire`] with the Amazon EC2
//! service mounted beside this one on one engine, so each host is launched through EC2's own
//! `RunInstances` and every number asserted is read back through `ListContainerInstances`,
//! `DescribeContainerInstances`, `DescribeInstanceTypes` and `RunTask`.
//!
//! # The rule under test
//!
//! > The resources a container instance registers are the amounts its machine OFFERS a task:
//! > `ContainerInstance$registeredResources` is "the amount of each resource that was AVAILABLE
//! > on the container instance when the container agent registered it", and the agent's own
//! > `ECS_RESERVED_MEMORY` setting is "the amount of memory, in MiB, to remove from the pool
//! > that is allocated to your tasks" — so a host whose configuration withholds MiB registers
//! > its instance type's memory LESS those MiB, and the largest `EC2` task the cluster can place
//! > on it is one reserving exactly what is left.
//!
//! The setting is read the way the agent reads its configuration, which is the way the cluster
//! it joins is read: lines of `NAME=value`, the last assignment in force, out of the agent's
//! configuration file on the machine — the file the instance's own user-data program wrote — or
//! out of the document the launch carried where that file assigns nothing.
//!
//! # What the rows span
//!
//! What the configuration withholds: nothing at all (the agent's own default), a few hundred
//! MiB, a value written in the bare `NAME=value` form rather than through the documented shell
//! line, a value of zero, and one LARGER than the machine's whole memory — which leaves a host
//! offering nothing rather than a negative amount. Each row's memory is read from Amazon EC2's
//! own `DescribeInstanceTypes`, so the expected figure is derived rather than written down.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, ec2_element, ec2_form, emulator_with_ec2, list, ok, poll_until, string,
    xml_element, SIGNED_REGION,
};

/// The cluster each row launches its one host into.
const CLUSTER: &str = "reservedmemory";

/// The AMI every launch boots. Well-formed (`ami-<17 hexadecimal digits>`), which is all a
/// launch needs: which AMI carries the container agent is not a fact this emulator publishes.
const IMAGE_ID: &str = "ami-0123456789abcdef0";

/// The instance type every row launches, so the one figure the rows differ along is what the
/// agent withholds.
const INSTANCE_TYPE: &str = "m5.large";

/// `Resource$name` of the memory a registration reports.
const RESOURCE_MEMORY: &str = "MEMORY";

/// `Failure$reason` a placement no host had the memory for carries.
const MEMORY_RAN_OUT: &str = "RESOURCE:MEMORY";

/// The container every revision below runs.
const CONTAINER: &str = "web";
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// One row: the agent configuration a launch carries, and the MiB it withholds from the pool.
struct Row {
    case: &'static str,
    /// The lines the launch's user-data program carries BESIDE the cluster assignment, or the
    /// empty text for a launch that configures nothing else.
    configuration: &'static str,
    /// What those lines withhold.
    reserved_mib: i64,
}

const ROWS: &[Row] = &[
    Row {
        case: "a configuration that withholds nothing, the agent's own default",
        configuration: "",
        reserved_mib: 0,
    },
    Row {
        case: "the documented shell line withholding a few hundred MiB",
        configuration: "echo ECS_RESERVED_MEMORY=512 >> /etc/ecs/ecs.config\n",
        reserved_mib: 512,
    },
    Row {
        case: "a bare assignment of the same setting",
        configuration: "ECS_RESERVED_MEMORY=1024\n",
        reserved_mib: 1_024,
    },
    Row {
        case: "a configuration withholding nothing explicitly",
        configuration: "echo ECS_RESERVED_MEMORY=0 >> /etc/ecs/ecs.config\n",
        reserved_mib: 0,
    },
    Row {
        case: "a configuration withholding more than the machine has",
        configuration: "echo ECS_RESERVED_MEMORY=99999999 >> /etc/ecs/ecs.config\n",
        reserved_mib: 99_999_999,
    },
];

/// What Amazon EC2's own API publishes for the instance type every row launches: its memory in
/// MiB.
async fn published_memory_mib(router: &MultiServiceRouter, case: &str) -> i64 {
    let described = ec2_form(
        router,
        "DescribeInstanceTypes",
        &[("InstanceType.1", INSTANCE_TYPE)],
        case,
    )
    .await;
    xml_element(&described, "sizeInMiB")
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected Amazon EC2 to publish the memory of {INSTANCE_TYPE}")
        })
}

/// Launch ONE instance into the cluster the documented way, with `configuration` carried in the
/// same user-data program: the agent's `ECS_CLUSTER` assignment appended to its configuration
/// file, base64 as a launch carries user data.
async fn launch(router: &MultiServiceRouter, configuration: &str, case: &str) -> String {
    use ::base64::Engine as _;

    let vpc = ec2_element(
        &ec2_form(router, "CreateVpc", &[("CidrBlock", "10.72.0.0/16")], case).await,
        "vpcId",
        case,
    );
    let subnet = ec2_element(
        &ec2_form(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.72.0.0/20"),
                ("AvailabilityZone", format!("{SIGNED_REGION}a").as_str()),
            ],
            case,
        )
        .await,
        "subnetId",
        case,
    );
    let user_data = ::base64::engine::general_purpose::STANDARD.encode(format!(
        "#!/bin/bash\n{configuration}echo ECS_CLUSTER={CLUSTER} >> /etc/ecs/ecs.config\n"
    ));
    ec2_element(
        &ec2_form(
            router,
            "RunInstances",
            &[
                ("ImageId", IMAGE_ID),
                ("InstanceType", INSTANCE_TYPE),
                ("SubnetId", subnet.as_str()),
                ("MinCount", "1"),
                ("MaxCount", "1"),
                ("UserData", user_data.as_str()),
            ],
            case,
        )
        .await,
        "instanceId",
        case,
    )
}

/// The one container instance of the cluster, waited for: the registration is the AGENT's and
/// falls due on the CLOCK, so this polls the listing for the condition.
async fn registered_host(router: &MultiServiceRouter, case: &str) -> String {
    let listed = poll_until(
        case,
        "the launched instance to register as container-instance capacity",
        || {
            ok(
                router,
                "ListContainerInstances",
                json!({ "cluster": CLUSTER }),
                case,
            )
        },
        |body| {
            body["containerInstanceArns"]
                .as_array()
                .is_some_and(|arns| arns.len() == 1)
        },
    )
    .await;
    list(&listed, "containerInstanceArns", case)
        .into_iter()
        .next()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_else(|| panic!("case {case:?}: expected one container-instance ARN, got {listed}"))
}

/// That registration, as `DescribeContainerInstances` reports it now.
async fn described_host(router: &MultiServiceRouter, arn: &str, case: &str) -> Value {
    let described = ok(
        router,
        "DescribeContainerInstances",
        json!({ "cluster": CLUSTER, "containerInstances": [arn] }),
        case,
    )
    .await;
    list(&described, "containerInstances", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the registration back, got {described}"))
}

/// The amount a named resource of `instance` reports, out of the named resource LIST.
fn amount(instance: &Value, list_member: &str, name: &str, case: &str) -> i64 {
    instance[list_member]
        .as_array()
        .into_iter()
        .flatten()
        .find(|resource| resource["name"].as_str() == Some(name))
        .and_then(|resource| resource["integerValue"].as_i64())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected {list_member} to report {name}, got {instance}")
        })
}

/// Register one `EC2`-compatible revision of `family` reserving `memory` MiB for the whole task.
async fn register_revision(router: &MultiServiceRouter, family: &str, memory: i64, case: &str) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "bridge",
            "requiresCompatibilities": ["EC2"],
            "memory": memory.to_string(),
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "memory": memory,
            }],
        }),
        case,
    )
    .await;
}

/// One `RunTask` of `family` on the cluster's own capacity, answered with the whole body.
async fn run_task(router: &MultiServiceRouter, family: &str, case: &str) -> Value {
    ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": family,
            "count": 1,
            "launchType": "EC2",
        }),
        case,
    )
    .await
}

#[tokio::test]
async fn a_host_registers_its_memory_less_what_its_agent_withholds() {
    for row in ROWS {
        let case = row.case;
        // One emulator per row, so the capacity a row reads is the one ITS launch gave.
        let router = emulator_with_ec2();
        create_cluster(&router, CLUSTER, case).await;

        let memory_mib = published_memory_mib(&router, case).await;
        let expected = (memory_mib - row.reserved_mib).max(0);

        let instance_id = launch(&router, row.configuration, case).await;
        let arn = registered_host(&router, case).await;
        let host = described_host(&router, &arn, case).await;
        assert_eq!(
            string(&host, "ec2InstanceId", case),
            instance_id,
            "case {case:?}: expected the registration of the launched host {instance_id}, got \
             {host}"
        );

        // 1. What the host registers is its machine's memory less what its agent withholds.
        let registered = amount(&host, "registeredResources", RESOURCE_MEMORY, case);
        assert_eq!(
            registered, expected,
            "case {case:?}: expected a {INSTANCE_TYPE} host ({memory_mib} MiB) whose agent \
             withholds {} MiB to register {expected} MiB of {RESOURCE_MEMORY}, got {registered} \
             in {host}",
            row.reserved_mib
        );

        // 2. And that is the memory the cluster can place a task against: one MiB past it places
        //    nothing, and exactly it is placed, taking the whole host with it. A host that
        //    registers NO memory at all reports no figure for the resource, and "an instance that
        //    reports no figure for a resource is held to nothing by it", so the boundary is
        //    asserted where there is one.
        if expected > 0 {
            let oversized = format!("reservedover{}", row.reserved_mib);
            register_revision(&router, &oversized, expected + 1, case).await;
            let refused = run_task(&router, &oversized, case).await;
            assert_eq!(
                list(&refused, "tasks", case),
                Vec::<Value>::new(),
                "case {case:?}: expected a run of {} MiB to place no task, got {refused}",
                expected + 1
            );
            let failures = list(&refused, "failures", case);
            let reasons: Vec<String> = failures
                .iter()
                .filter_map(|failure| failure["reason"].as_str().map(str::to_string))
                .collect();
            assert!(
                reasons.iter().any(|reason| reason == MEMORY_RAN_OUT),
                "case {case:?}: expected the structured code of the resource that ran out, got \
                 {refused}"
            );
            let fits = format!("reservedfits{}", row.reserved_mib);
            register_revision(&router, &fits, expected, case).await;
            let placed = run_task(&router, &fits, case).await;
            assert_eq!(
                list(&placed, "failures", case),
                Vec::<Value>::new(),
                "case {case:?}: expected a run of exactly {expected} MiB to be placed, got \
                 {placed}"
            );
            let left = amount(
                &described_host(&router, &arn, case).await,
                "remainingResources",
                RESOURCE_MEMORY,
                case,
            );
            assert_eq!(
                left, 0,
                "case {case:?}: expected a host whose whole registered memory one task reserves \
                 to report none left, got {left} of {expected} MiB"
            );
        }
    }
}
