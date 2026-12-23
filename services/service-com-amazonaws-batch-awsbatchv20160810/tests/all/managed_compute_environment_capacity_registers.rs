// SPDX-License-Identifier: CC0-1.0

//! The CAPACITY a managed compute environment PROVISIONS, read back where it is observable: the
//! Amazon ECS cluster Batch runs for the environment — driven over the wire against the services
//! that own the resources (Amazon EC2 holds the machines and their launch templates, Amazon ECS
//! holds the cluster and the container instances their agents register).
//!
//! # The rule under test
//!
//! > A MANAGED compute environment whose compute type is Amazon EC2 provisions the machines the
//! > vCPUs it is holding capacity for need — `ComputeResource$minvCpus` is "the minimum number
//! > of vCPUs that a compute environment should maintain" — launching them in the environment's
//! > subnets, as the type its `instanceTypes` offers for that capacity, with the container
//! > agent's configuration appended to the user data its `launchTemplate` carried. So each
//! > machine's agent registers it into the cluster behind the environment and
//! > `ListContainerInstances`/`DescribeContainerInstances` report an `ACTIVE`, agent-connected
//! > container instance per machine, whose `registeredResources` are the amounts its instance
//! > type offers — the memory LESS what the agent's own configuration withholds from the pool
//! > (`ECS_RESERVED_MEMORY`, "the amount of memory, in MiB, to remove from the pool that is
//! > allocated to your tasks").
//!
//! No client call stands between the environment and that capacity: the machines are launched by
//! AWS Batch and the registration is made by the agent on each of them, so every row creates the
//! environment and then POLLS the cluster exactly as a client waiting for its capacity does.
//!
//! # What the rows span
//!
//! The capacity the environment maintains and the types its `instanceTypes` offers for it — a
//! stated SIZE that covers the capacity on its own, a stated size SMALLER than the capacity
//! (which is launched as many times as it takes), and the documented `optimal` bundle, which
//! leaves the size to Batch — plus the launch template a row carries, whose program withholds
//! memory from the agent's pool. Each row's memory and vCPUs are read from Amazon EC2's OWN
//! `DescribeInstanceTypes` rather than written down, so a registration reading some other type's
//! figures cannot pass.
//!
//! Sources: `smithy_query(query="doc",shape="ComputeResource",member="instanceTypes")` for the
//! types an environment offers and for `optimal`;
//! `smithy_query(query="doc",shape="ComputeResource",member="minvCpus")` for the capacity it
//! maintains; `smithy_query(query="doc",shape="ComputeEnvironmentDetail",member="ecsClusterArn")`
//! for the cluster the capacity registers into.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The `/16` each row's VPC is carved out of, and the `/24` its one subnet takes.
const VPC_CIDR: &str = "10.91.0.0/16";
const SUBNET_CIDR: &str = "10.91.1.0/24";

/// How long a poll below gives the clocks: far above the spans Batch, Amazon EC2 and Amazon ECS
/// give the moves between a created environment and a registered host. Every wait looks again
/// for the CONDITION rather than sleeping for a span.
const DEADLINE: Duration = Duration::from_secs(180);

/// How long one look waits before the next.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// `ContainerInstance$status` of a registered host.
const ACTIVE: &str = "ACTIVE";

/// The two `Resource$name`s a registration reports an AMOUNT for, spelled out here rather than
/// imported so a wrong constant in the implementation cannot make a row pass.
const RESOURCE_CPU: &str = "CPU";
const RESOURCE_MEMORY: &str = "MEMORY";

/// The CPU units one vCPU is: "1024 CPU units is the equivalent of 1 vCPU"
/// (`TaskDefinition$cpu`).
const CPU_UNITS_PER_VCPU: i64 = 1024;

/// One row: what the environment maintains and offers, and the machines that capacity is
/// launched as.
struct Row {
    case: &'static str,
    /// `ComputeResource$instanceTypes`.
    instance_types: &'static [&'static str],
    /// `ComputeResource$minvCpus`, the capacity the environment maintains.
    minv_cpus: i64,
    /// The type every machine of this row is launched as.
    instance_type: &'static str,
    /// How many machines that capacity needs of it.
    instances: usize,
    /// The MiB the launch template's program withholds from the agent's pool, and `0` for a row
    /// that carries no launch template at all.
    reserved_memory_mib: i64,
}

const ROWS: &[Row] = &[
    Row {
        case: "a stated size that covers the capacity maintained",
        instance_types: &["m5.large"],
        minv_cpus: 2,
        instance_type: "m5.large",
        instances: 1,
        reserved_memory_mib: 0,
    },
    Row {
        case: "a stated size smaller than the capacity maintained",
        instance_types: &["c5.large"],
        minv_cpus: 4,
        instance_type: "c5.large",
        instances: 2,
        reserved_memory_mib: 0,
    },
    Row {
        case: "the optimal bundle, which leaves the size to Batch",
        instance_types: &["optimal"],
        minv_cpus: 4,
        instance_type: "m6i.xlarge",
        instances: 1,
        reserved_memory_mib: 0,
    },
    Row {
        case: "a launch template whose program withholds memory from the agent's pool",
        instance_types: &["m5.large"],
        minv_cpus: 2,
        instance_type: "m5.large",
        instances: 1,
        reserved_memory_mib: 512,
    },
];

/// AWS Batch, Amazon ECS and Amazon EC2 on ONE shared engine: the environment is Batch's, the
/// cluster and the container instances are Amazon ECS's, and the machines, their launch
/// templates and the subnet they are placed in are Amazon EC2's.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_batch_awsbatchv20160810::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 credential scope naming `service`, which is what routes the request. The key id and
/// signature are not credentials: this harness runs with request authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// The parsed body of a response, or the text it carried when that is not JSON.
fn decoded(payload: &[u8]) -> Value {
    if payload.is_empty() {
        return Value::Null;
    }
    serde_json::from_slice(payload)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(payload).into_owned()))
}

/// One AWS Batch call that must be served: `POST /v1/<operation>` with a JSON body.
async fn batch(router: &MultiServiceRouter, uri: &str, body: Value, case: &str) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://batch.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("batch.{REGION}.amazonaws.com"))
        .header("authorization", authorization("batch"))
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = decoded(response.into_body().as_ref());
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {uri}, got {status} with {answered}"
    );
    answered
}

/// One Amazon ECS call that must be served.
async fn ecs(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ecs.{REGION}.amazonaws.com"))
        .header("authorization", authorization("ecs"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AmazonEC2ContainerServiceV20141113.{operation}"),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = decoded(response.into_body().as_ref());
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ECS {operation}, got {status} with {answered}"
    );
    answered
}

/// One Amazon EC2 call that must be served: an `ec2Query` service, so a form body naming the
/// action, answered as XML. Each value is percent-encoded with the maintained encoder, because
/// the user data a launch template carries is base64 — bytes a form body has to escape.
async fn ec2(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)], case: &str) -> String {
    let mut body = format!("Action={action}&Version=2016-11-15");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(
            &::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC)
                .to_string(),
        );
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{REGION}.amazonaws.com"))
        .header("authorization", authorization("ec2"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from EC2 {action}, got {status} with {text}"
    );
    text
}

/// The text of the first `<name>` element of an XML answer.
fn element(xml: &str, name: &str, case: &str) -> String {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let from = xml
        .find(&open)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {name} in {xml}"))
        + open.len();
    let rest = &xml[from..];
    let to = rest
        .find(&close)
        .unwrap_or_else(|| panic!("case {case:?}: expected a closing {name} in {xml}"));
    rest[..to].to_string()
}

/// What Amazon EC2's OWN API publishes for `instance_type`: its memory in MiB and its default
/// vCPUs, read through `DescribeInstanceTypes` rather than written down here.
async fn published_facts(router: &MultiServiceRouter, instance_type: &str, case: &str) -> (i64, i64) {
    let described = ec2(
        router,
        "DescribeInstanceTypes",
        &[("InstanceType.1", instance_type)],
        case,
    )
    .await;
    let memory = element(&described, "sizeInMiB", case)
        .parse::<i64>()
        .unwrap_or_else(|_| panic!("case {case:?}: expected the published memory in {described}"));
    let vcpus = element(&described, "defaultVCpus", case)
        .parse::<i64>()
        .unwrap_or_else(|_| panic!("case {case:?}: expected the published vCPUs in {described}"));
    (memory, vcpus)
}

/// The subnet each row's environment launches its machines into, built through Amazon EC2's own
/// API so the id is one that service minted and holds.
async fn subnet(router: &MultiServiceRouter, case: &str) -> String {
    let vpc = element(
        &ec2(router, "CreateVpc", &[("CidrBlock", VPC_CIDR)], case).await,
        "vpcId",
        case,
    );
    element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", SUBNET_CIDR),
                ("AvailabilityZone", &format!("{REGION}a")),
            ],
            case,
        )
        .await,
        "subnetId",
        case,
    )
}

/// A launch template whose user data withholds `reserved` MiB from the agent's pool, created
/// through Amazon EC2's own API: the documented way to configure the agent ("echo
/// ECS_RESERVED_MEMORY=<MiB> >> /etc/ecs/ecs.config"), base64 as a launch carries user data.
async fn launch_template(router: &MultiServiceRouter, reserved: i64, case: &str) -> String {
    use ::base64::Engine as _;

    let user_data = ::base64::engine::general_purpose::STANDARD.encode(format!(
        "#!/bin/bash\necho ECS_RESERVED_MEMORY={reserved} >> /etc/ecs/ecs.config\n"
    ));
    let name = format!("batch-reserved-{reserved}");
    let created = ec2(
        router,
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", name.as_str()),
            ("LaunchTemplateData.UserData", user_data.as_str()),
        ],
        case,
    )
    .await;
    element(&created, "launchTemplateId", case)
}

/// Create the managed Amazon EC2 compute environment of `row` and answer the cluster AWS Batch
/// runs for it, waiting for the environment to report `VALID` first.
async fn environment_cluster(router: &MultiServiceRouter, row: &Row, case: &str) -> String {
    let subnet_id = subnet(router, case).await;
    let mut resources = json!({
        "type": "EC2",
        "maxvCpus": 64,
        "minvCpus": row.minv_cpus,
        "instanceTypes": row.instance_types,
        "subnets": [subnet_id],
    });
    if row.reserved_memory_mib > 0 {
        let template = launch_template(router, row.reserved_memory_mib, case).await;
        resources["launchTemplate"] = json!({ "launchTemplateId": template });
    }
    let name = "capacity-environment";
    batch(
        router,
        "/v1/createcomputeenvironment",
        json!({
            "computeEnvironmentName": name,
            "type": "MANAGED",
            "state": "ENABLED",
            "computeResources": resources,
        }),
        case,
    )
    .await;
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = batch(
            router,
            "/v1/describecomputeenvironments",
            json!({ "computeEnvironments": [name] }),
            case,
        )
        .await;
        let detail = described["computeEnvironments"][0].clone();
        if detail["status"].as_str() == Some("VALID") {
            return detail["ecsClusterArn"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected the environment's cluster ARN, got {detail}")
                });
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the compute environment never reached VALID, last {detail}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The container instances of `cluster`, waited for until there are `expected` of them: the
/// registration is the agent's and falls due on the clock, so this polls the listing for the
/// CONDITION.
async fn registered_hosts(
    router: &MultiServiceRouter,
    cluster: &str,
    expected: usize,
    case: &str,
) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = ecs(
            router,
            "ListContainerInstances",
            json!({ "cluster": cluster }),
            case,
        )
        .await;
        let arns: Vec<String> = listed["containerInstanceArns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|value| value.as_str().map(str::to_string))
            .collect();
        if arns.len() >= expected {
            return arns;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {expected} connected container instance(s) in the cluster \
             behind the environment, last read {arns:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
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

/// RULE: a managed Amazon EC2 compute environment launches the machines the capacity it
/// maintains needs, and each of them registers into the cluster behind the environment as an
/// `ACTIVE`, agent-connected container instance reporting the resources its instance type
/// offers, less the memory the agent's configuration withholds.
#[tokio::test]
async fn a_managed_ec2_environment_registers_the_capacity_it_maintains() {
    for row in ROWS {
        let case = row.case;
        // One emulator per row, so the capacity a row reads is the one ITS environment
        // provisioned.
        let router = router();
        let (memory_mib, vcpus) = published_facts(&router, row.instance_type, case).await;

        let cluster = environment_cluster(&router, row, case).await;
        let arns = registered_hosts(&router, &cluster, row.instances, case).await;
        assert_eq!(
            arns.len(),
            row.instances,
            "case {case:?}: expected a capacity of {} vCPUs to be {} machine(s) of {}, got \
             {arns:?}",
            row.minv_cpus,
            row.instances,
            row.instance_type
        );

        let described = ecs(
            &router,
            "DescribeContainerInstances",
            json!({ "cluster": cluster, "containerInstances": arns }),
            case,
        )
        .await;
        let hosts: Vec<Value> = described["containerInstances"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            hosts.len(),
            row.instances,
            "case {case:?}: expected every registration back, got {described}"
        );
        for host in &hosts {
            // 1. The registration is a live machine's, with its agent connected.
            assert_eq!(
                host["status"].as_str(),
                Some(ACTIVE),
                "case {case:?}: expected an {ACTIVE} container instance, got {host}"
            );
            assert_eq!(
                host["agentConnected"].as_bool(),
                Some(true),
                "case {case:?}: expected the agent to be connected, got {host}"
            );

            // 2. The machine behind it is one Amazon EC2 holds, of the type the environment's
            //    `instanceTypes` offered for this capacity.
            let instance_id = host["ec2InstanceId"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: expected the registration to name its machine, got {host}")
            });
            let machine = ec2(
                &router,
                "DescribeInstances",
                &[("InstanceId.1", instance_id)],
                case,
            )
            .await;
            assert_eq!(
                element(&machine, "instanceType", case),
                row.instance_type,
                "case {case:?}: expected the machine {instance_id} to be a {}, got {machine}",
                row.instance_type
            );

            // 3. And it registers what that type offers: the memory less what the agent's own
            //    configuration withholds, and the CPU in the units Amazon ECS counts it in.
            let registered_memory = amount(host, "registeredResources", RESOURCE_MEMORY, case);
            assert_eq!(
                registered_memory,
                memory_mib - row.reserved_memory_mib,
                "case {case:?}: expected a {} host whose agent withholds {} MiB to register {} \
                 MiB of {RESOURCE_MEMORY}, got {registered_memory} in {host}",
                row.instance_type,
                row.reserved_memory_mib,
                memory_mib - row.reserved_memory_mib
            );
            let registered_cpu = amount(host, "registeredResources", RESOURCE_CPU, case);
            assert_eq!(
                registered_cpu,
                vcpus * CPU_UNITS_PER_VCPU,
                "case {case:?}: expected a {} host to register its {vcpus} vCPUs as {} \
                 {RESOURCE_CPU} units, got {registered_cpu} in {host}",
                row.instance_type,
                vcpus * CPU_UNITS_PER_VCPU
            );
        }
    }
}

/// RULE: the container of a job placed on such an environment runs ON one of those machines, so
/// what the host's kernel publishes about its memory — `/proc/meminfo`'s `MemTotal` — is the
/// MACHINE's own memory, and not the hard limit the container runs under: a limit is a ceiling
/// the runtime enforces on the container ("the memory hard limit (in MiB) present to the
/// container", `ResourceRequirement$type` `MEMORY`), not a smaller machine. This is the reading
/// a client sizes jobs against the instance's memory with, beside the registered resources the
/// cluster reports for the same host.
#[tokio::test]
async fn a_job_on_that_capacity_sees_the_memory_of_the_machine_it_runs_on() {
    let case = "a container reading the memory of the machine it runs on";
    let router = router();
    // The machine every job below runs on, and what Amazon EC2 publishes for its memory.
    let instance_type = "m5.large";
    let (memory_mib, _) = published_facts(&router, instance_type, case).await;
    let machine_kib = memory_mib * 1_024;

    let row = Row {
        case,
        instance_types: &["m5.large"],
        minv_cpus: 2,
        instance_type,
        instances: 1,
        // The same launch template the rows above drive, so the machine this job runs on is one
        // whose agent withholds memory from the pool: what the container reads is the MACHINE's
        // own memory, which that reserve takes nothing from.
        reserved_memory_mib: 288,
    };
    let cluster = environment_cluster(&router, &row, case).await;
    // The capacity is really there before a job is placed on it, which is the same anchor the
    // rows above read.
    registered_hosts(&router, &cluster, 1, case).await;

    batch(
        &router,
        "/v1/createjobqueue",
        json!({
            "jobQueueName": "capacity-queue",
            "priority": 1,
            "computeEnvironmentOrder": [
                {"order": 1, "computeEnvironment": "capacity-environment"},
            ],
        }),
        case,
    )
    .await;
    // The container's program READS the machine's memory file and compares `MemTotal` with the
    // machine's own size: the job can only succeed if the file publishes that figure. Its own
    // hard limit is a fraction of it, which is what makes the two figures tell apart.
    batch(
        &router,
        "/v1/registerjobdefinition",
        json!({
            "jobDefinitionName": "capacity-definition",
            "type": "container",
            "containerProperties": {
                "image": "public.ecr.aws/amazonlinux/amazonlinux:2023",
                "command": [
                    "/bin/sh",
                    "-c",
                    format!(
                        "test \"$(grep MemTotal /proc/meminfo | tr -s ' ' | cut -d' ' -f2)\" = \
                         \"{machine_kib}\""
                    ),
                ],
                "resourceRequirements": [
                    {"type": "VCPU", "value": "1"},
                    {"type": "MEMORY", "value": "512"},
                ],
            },
        }),
        case,
    )
    .await;
    let submitted = batch(
        &router,
        "/v1/submitjob",
        json!({
            "jobName": "reads-its-machine",
            "jobQueue": "capacity-queue",
            "jobDefinition": "capacity-definition",
        }),
        case,
    )
    .await;
    let job_id = submitted["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a jobId in {submitted}"))
        .to_string();

    let deadline = Instant::now() + DEADLINE;
    let detail = loop {
        let described = batch(&router, "/v1/describejobs", json!({ "jobs": [job_id] }), case).await;
        let detail = described["jobs"][0].clone();
        let status = detail["status"].as_str().unwrap_or_default();
        if status == "SUCCEEDED" || status == "FAILED" {
            break detail;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the job never reached a terminal status, last {detail}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    assert_eq!(
        detail["status"].as_str(),
        Some("SUCCEEDED"),
        "case {case:?}: expected the container of a job on a {instance_type} host to read \
         {machine_kib} kB of MemTotal, got {detail}"
    );
}

/// RULE: an environment whose capacity is not machines Batch launches registers none — a
/// Fargate environment's capacity is no instance of this account's, and "Batch doesn't scale
/// out" a `DISABLED` one — so the cluster behind such an environment reports no container
/// instance even once a managed Amazon EC2 environment beside it has registered its own.
#[tokio::test]
async fn an_environment_that_provisions_no_machines_registers_no_container_instance() {
    let case = "an environment whose capacity Batch launches no machines for";
    let router = router();
    let subnet_id = subnet(&router, case).await;

    // Three environments on one emulator: the Amazon EC2 one, whose capacity really is machines,
    // and the two that provision none.
    for (name, resources) in [
        (
            "launching-environment",
            json!({
                "type": "EC2",
                "maxvCpus": 16,
                "minvCpus": 2,
                "instanceTypes": ["m5.large"],
                "subnets": [subnet_id.clone()],
            }),
        ),
        (
            "fargate-environment",
            json!({
                "type": "FARGATE",
                "maxvCpus": 16,
                "subnets": [subnet_id.clone()],
                "securityGroupIds": [],
            }),
        ),
        (
            "disabled-environment",
            json!({
                "type": "EC2",
                "maxvCpus": 16,
                "minvCpus": 2,
                "instanceTypes": ["m5.large"],
                "subnets": [subnet_id.clone()],
            }),
        ),
    ] {
        let state = if name == "disabled-environment" {
            "DISABLED"
        } else {
            "ENABLED"
        };
        batch(
            &router,
            "/v1/createcomputeenvironment",
            json!({
                "computeEnvironmentName": name,
                "type": "MANAGED",
                "state": state,
                "computeResources": resources,
            }),
            case,
        )
        .await;
    }

    // The clusters of the three, as the environments report them.
    let described = batch(
        &router,
        "/v1/describecomputeenvironments",
        json!({ "computeEnvironments": [] }),
        case,
    )
    .await;
    let mut clusters: Vec<(String, String)> = Vec::new();
    for detail in described["computeEnvironments"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let (Some(name), Some(cluster)) = (
            detail["computeEnvironmentName"].as_str(),
            detail["ecsClusterArn"].as_str(),
        ) else {
            panic!("case {case:?}: expected every environment to report its cluster, got {detail}");
        };
        clusters.push((name.to_string(), cluster.to_string()));
    }
    assert_eq!(
        clusters.len(),
        3,
        "case {case:?}: expected the three environments back, got {described}"
    );

    // The machine of the one that launches machines is the anchor: once it has registered, the
    // clock has carried every environment past the point at which a launch of its own would
    // have been made.
    let launching = clusters
        .iter()
        .find(|(name, _)| name == "launching-environment")
        .map(|(_, cluster)| cluster.clone())
        .unwrap_or_else(|| panic!("case {case:?}: expected the launching environment's cluster"));
    registered_hosts(&router, &launching, 1, case).await;

    for (name, cluster) in &clusters {
        if name == "launching-environment" {
            continue;
        }
        let listed = ecs(
            &router,
            "ListContainerInstances",
            json!({ "cluster": cluster }),
            case,
        )
        .await;
        let arns: Vec<Value> = listed["containerInstanceArns"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            arns.is_empty(),
            "case {case:?}: expected the cluster of {name} to report no container instance, got \
             {arns:?}"
        );
    }
}
