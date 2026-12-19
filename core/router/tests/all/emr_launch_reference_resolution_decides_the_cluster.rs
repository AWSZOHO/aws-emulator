// SPDX-License-Identifier: CC0-1.0

//! What the resources an Amazon EMR cluster launch NAMES in other services decide about that
//! cluster, over the whole assembled router.
//!
//! THE RULE this suite asserts: `RunJobFlow` accepts a launch and resolves the resources it
//! names in the services that own them afterwards — the Amazon VPC subnet its instances are
//! placed in ("set this parameter to the identifier of the Amazon VPC subnet where you want
//! the cluster to launch", `JobFlowInstancesConfig$Ec2SubnetId` doc) and the IAM role Amazon
//! EMR acts under ("the IAM role that Amazon EMR assumes in order to access Amazon Web
//! Services resources on your behalf", `RunJobFlow$ServiceRole` doc). So a name that resolves
//! to nothing is no refusal of the call but a failure of the CLUSTER: it settles into
//! `TERMINATED_WITH_ERRORS` reporting `Status.StateChangeReason.Code` `VALIDATION_ERROR`
//! (`ClusterState`, `ClusterStateChangeReasonCode`) with the sentence naming the member and
//! the value that could not be resolved, and NO Amazon EC2 capacity is launched for it at
//! all. A launch whose every name DOES resolve is backed by capacity instead: `ListInstances`
//! "provides information for all active Amazon EC2 instances" and reports one `Instance` per
//! requested node, each carrying an `Ec2InstanceId` Amazon EC2 itself reports running in the
//! subnet the launch named and an `InstanceGroupId` naming the collection that asked for it,
//! while the cluster is not terminal.
//!
//! Both halves are the same rule read from its two sides, which is why one table spans them:
//! an accepted launch is either backed by the capacity its collections asked for or settled
//! terminally for the name it could not resolve, never left non-terminal with nothing behind
//! it.
//!
//! The rows differ along what the rule generalises over: WHICH reference does not resolve (the
//! subnet, the service role), HOW it is named (a 17-character and an 8-character subnet id, a
//! role named by its friendly name and one named by its ARN) and HOW MUCH capacity the launch
//! asked for (one node, two collections, several nodes) — with the resolvable launch as the
//! row the rule's other side holds for.
//!
//! Only a cross-service suite can pin this, which is why it lives here rather than in the EMR
//! crate: Amazon EC2 owns the subnet and the instances, IAM owns the role, and Amazon EMR is
//! asked for nothing but what it reports. Every `Ec2InstanceId` is resolved against Amazon
//! EC2's own `DescribeInstances`, and the absence of capacity is read there too — through the
//! tag Amazon EMR puts on what it provisions for a cluster — so a cluster that reports
//! capacity nothing launched, or quietly launches capacity for a launch it settled, cannot
//! pass.
//!
//! Assembling the whole router costs stack (see `boot_serve.rs`), so it is built — and the
//! requests driven — on a sized thread. Every wait is on the CONDITION under a generous
//! deadline; nothing here asserts on elapsed time.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, elements, form_encode, opt_element};

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every request below is signed for, and the zone the subnet lives in.
const REGION: &str = "us-west-2";
const ZONE: &str = "us-west-2a";

/// The EC2 API version a client sends in an ec2Query body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The IAM API version an awsQuery IAM request carries.
const IAM_API_VERSION: &str = "2010-05-08";

/// The role Amazon EMR itself acts under, and the instance profile the cluster's Amazon EC2
/// instances assume — both created in IAM before any launch names them.
const SERVICE_ROLE: &str = "EMR_DefaultRole";
const JOB_FLOW_ROLE: &str = "EMR_EC2_DefaultRole";

/// The release every launch here names, and the type every collection provisions.
const RELEASE_LABEL: &str = "emr-6.15.0";
const INSTANCE_TYPE: &str = "m5.xlarge";

/// The terminal state a launch that could not resolve a name settles into
/// (`com.amazonaws.emr#ClusterState`), and the modelled reason it carries
/// (`com.amazonaws.emr#ClusterStateChangeReasonCode`), spelled out here rather than imported
/// from the service crate so a wrong constant in the implementation cannot make this pass.
const TERMINATED_WITH_ERRORS: &str = "TERMINATED_WITH_ERRORS";
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// Every state of `com.amazonaws.emr#ClusterState` a cluster has ENDED in: what a client
/// waiting for a verdict on its launch polls for.
const TERMINAL_STATES: [&str; 2] = ["TERMINATED", TERMINATED_WITH_ERRORS];

/// The `InstanceState` values that say a node is not gone — "AWAITING_FULFILLMENT",
/// "PROVISIONING", "BOOTSTRAPPING" and "RUNNING" of `com.amazonaws.emr#InstanceState`, which
/// is what `ListInstances` "provides information for all active Amazon EC2 instances" means.
const LIVE_STATES: [&str; 4] = [
    "AWAITING_FULFILLMENT",
    "PROVISIONING",
    "BOOTSTRAPPING",
    "RUNNING",
];

/// The states Amazon EC2 reports for an instance that is up (`InstanceState$Name`:
/// `pending | running | shutting-down | terminated | stopping | stopped`).
const EC2_UP: [&str; 2] = ["pending", "running"];

/// The tag Amazon EMR puts on the Amazon EC2 resources it provisions for a cluster, which is
/// how Amazon EC2 itself is asked which instances belong to one (`aws:elasticmapreduce:` is
/// Amazon EMR's reserved tag namespace, Amazon EMR Management Guide, "Tag clusters").
const CLUSTER_ID_TAG: &str = "aws:elasticmapreduce:job-flow-id";

/// How long a wait for a condition may take before the case fails, and how often it looks
/// again. Generous for a clock this emulator advances in seconds, so a host running the whole
/// workspace at once still reaches it; it times nothing.
const POLL_DEADLINE: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Send one request to the service `signing_name` addresses, and answer `(status, body)`.
fn send(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    signing_name: &str,
    target: Option<&str>,
    content_type: &str,
    body: String,
) -> (u16, String) {
    let host = if signing_name == "iam" {
        "iam.amazonaws.com".to_string()
    } else {
        format!("{signing_name}.{REGION}.amazonaws.com")
    };
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}\
                 /aws4_request, SignedHeaders=host, Signature=deadbeef"
            ),
        )
        .header("content-type", content_type);
    if let Some(target) = target {
        request = request.header("x-amz-target", target);
    }
    let request = request
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = runtime.block_on(router.dispatch(request));
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// One form body: the action, the version and the parameters.
fn form(action: &str, version: &str, params: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    body
}

/// Drive one ec2Query action that must succeed, and answer its body.
fn ec2_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = send(
        router,
        runtime,
        "ec2",
        None,
        "application/x-www-form-urlencoded",
        form(action, EC2_API_VERSION, params),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon EC2 {action} must answer 200, got {status} {body}"
    );
    body
}

/// Drive one IAM action that must succeed, and answer its body.
fn iam_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = send(
        router,
        runtime,
        "iam",
        None,
        "application/x-www-form-urlencoded",
        form(action, IAM_API_VERSION, params),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: IAM {action} must answer 200, got {status} {body}"
    );
    body
}

/// Drive one Amazon EMR operation that must answer 200: `POST /` with `X-Amz-Target` and an
/// awsJson1_1 body.
fn emr_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, text) = send(
        router,
        runtime,
        "elasticmapreduce",
        Some(&format!("ElasticMapReduce.{operation}")),
        "application/x-amz-json-1.1",
        body.to_string(),
    );
    let payload: Value = if text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or_else(|error| {
            panic!("case {case:?}: {operation} answered {status} with no JSON ({error}): {text}")
        })
    };
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must answer 200, got {status} {payload}"
    );
    payload
}

/// A trust policy admitting `principal` and nothing else, written compactly and with no `&`,
/// `=`, `+` or `%` so it travels in a form body as written.
fn trust_policy(principal: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":{{\"Service\":\"{principal}\"}},\"Action\":\"sts:AssumeRole\"}}]}}"
    )
}

/// The cluster `DescribeCluster` reports for `cluster_id`.
fn describe(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    cluster_id: &str,
) -> Value {
    emr_ok(
        router,
        runtime,
        case,
        "DescribeCluster",
        &json!({ "ClusterId": cluster_id }),
    )["Cluster"]
        .clone()
}

/// The `Status.State` of a described cluster.
fn state(cluster: &Value) -> String {
    cluster["Status"]["State"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The `Status.StateChangeReason` member `member` of a described cluster, if it carries one.
fn reason(cluster: &Value, member: &str) -> Option<String> {
    cluster["Status"]["StateChangeReason"][member]
        .as_str()
        .map(str::to_string)
}

/// Poll `DescribeCluster` until the cluster satisfies `settled`, answering the cluster it
/// settled as. Fails the case — quoting the last cluster read — once the deadline passes: the
/// wait is on the CONDITION, and the deadline only keeps a stalled lifecycle from hanging the
/// suite rather than timing anything.
fn poll_until(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    cluster_id: &str,
    expected: &str,
    settled: impl Fn(&Value) -> bool,
) -> Value {
    let started = Instant::now();
    let mut last = Value::Null;
    while started.elapsed() < POLL_DEADLINE {
        last = describe(router, runtime, case, cluster_id);
        if settled(&last) {
            return last;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    panic!("case {case:?}: expected {expected}, got {last}");
}

/// The `Instance`s `ListInstances` reports for `cluster_id` that are not gone, read exactly as
/// a client reads them: filtered to the active states of `InstanceState`.
fn live_instances(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    cluster_id: &str,
) -> Vec<Value> {
    emr_ok(
        router,
        runtime,
        case,
        "ListInstances",
        &json!({ "ClusterId": cluster_id, "InstanceStates": LIVE_STATES }),
    )["Instances"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The `Ec2InstanceId`s of `instances`, as the set a client collects them into.
fn ec2_ids(instances: &[Value]) -> BTreeSet<String> {
    instances
        .iter()
        .filter_map(|instance| instance["Ec2InstanceId"].as_str().map(str::to_string))
        .collect()
}

/// The instances AMAZON EC2 itself holds for the cluster `cluster_id`: the ones carrying the
/// tag Amazon EMR puts on what it provisions for a cluster. This is the reading that says
/// whether capacity EXISTS, rather than whether Amazon EMR reports some.
fn ec2_instances_of_cluster(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    cluster_id: &str,
) -> BTreeSet<String> {
    let body = ec2_ok(
        router,
        runtime,
        case,
        "DescribeInstances",
        &[
            ("Filter.1.Name", &format!("tag:{CLUSTER_ID_TAG}")),
            ("Filter.1.Value.1", cluster_id),
        ],
    );
    elements(&body, "instanceId").into_iter().collect()
}

/// What Amazon EC2 holds for one instance: its state, its type and its subnet, resolved in the
/// service that OWNS instances through its own `DescribeInstances`.
fn held_in_ec2(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    ec2_instance_id: &str,
) -> (String, String, String) {
    let body = ec2_ok(
        router,
        runtime,
        case,
        "DescribeInstances",
        &[("InstanceId.1", ec2_instance_id)],
    );
    let instance_state = opt_element(&body, "instanceState")
        .as_deref()
        .and_then(|held| opt_element(held, "name"))
        .unwrap_or_default();
    (
        instance_state,
        opt_element(&body, "instanceType").unwrap_or_default(),
        opt_element(&body, "subnetId").unwrap_or_default(),
    )
}

/// The `RunJobFlow` a row sends: a cluster that stays up after its (empty) step queue, placed
/// in `subnet_id`, acting under `service_role`, asking for `groups` as `(role, count)`.
fn run_job_flow_body(
    name: &str,
    subnet_id: &str,
    service_role: &str,
    groups: &[(&str, i64)],
) -> Value {
    json!({
        "Name": name,
        "ReleaseLabel": RELEASE_LABEL,
        "Applications": [{ "Name": "Hadoop" }],
        "ServiceRole": service_role,
        "JobFlowRole": JOB_FLOW_ROLE,
        "Instances": {
            "Ec2SubnetId": subnet_id,
            "KeepJobFlowAliveWhenNoSteps": true,
            "InstanceGroups": groups
                .iter()
                .map(|(role, count)| json!({
                    "Name": format!("{role}-group"),
                    "InstanceRole": role,
                    "InstanceType": INSTANCE_TYPE,
                    "InstanceCount": count,
                }))
                .collect::<Vec<Value>>(),
        },
    })
}

/// Seed the network and the roles the launches name, answering the subnet Amazon EC2 minted
/// and the ARN IAM reports for the service role — the ARN a row builds the name of a role IAM
/// holds NOTHING under from, so that row names this account's own IAM rather than another's.
fn seed(router: &MultiServiceRouter, runtime: &tokio::runtime::Runtime) -> (String, String) {
    let case = "setup";
    let vpc = element(
        &ec2_ok(
            router,
            runtime,
            case,
            "CreateVpc",
            &[("CidrBlock", "10.70.0.0/16")],
        ),
        "vpcId",
    );
    let subnet = element(
        &ec2_ok(
            router,
            runtime,
            case,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.70.1.0/24"),
                ("AvailabilityZone", ZONE),
            ],
        ),
        "subnetId",
    );

    let created = iam_ok(
        router,
        runtime,
        case,
        "CreateRole",
        &[
            ("RoleName", SERVICE_ROLE),
            (
                "AssumeRolePolicyDocument",
                &trust_policy("elasticmapreduce.amazonaws.com"),
            ),
        ],
    );
    let service_role_arn = element(&created, "Arn");
    iam_ok(
        router,
        runtime,
        case,
        "CreateRole",
        &[
            ("RoleName", JOB_FLOW_ROLE),
            ("AssumeRolePolicyDocument", &trust_policy("ec2.amazonaws.com")),
        ],
    );
    iam_ok(
        router,
        runtime,
        case,
        "CreateInstanceProfile",
        &[("InstanceProfileName", JOB_FLOW_ROLE), ("Path", "/")],
    );
    iam_ok(
        router,
        runtime,
        case,
        "AddRoleToInstanceProfile",
        &[
            ("InstanceProfileName", JOB_FLOW_ROLE),
            ("RoleName", JOB_FLOW_ROLE),
        ],
    );

    (subnet, service_role_arn)
}

/// One row: the launch a client makes, and what the references it names come to.
struct Row {
    case: &'static str,
    /// What the launch states as `Instances.Ec2SubnetId`.
    subnet_id: String,
    /// What the launch states as `ServiceRole`.
    service_role: String,
    /// The collections the launch asks for, as `(InstanceRole, InstanceCount)`.
    groups: Vec<(&'static str, i64)>,
    /// The member whose value does not resolve, and that value — `None` for the launch whose
    /// every reference resolves, which is the row the rule's other side holds for.
    unresolvable: Option<(&'static str, String)>,
}

impl Row {
    /// How many nodes the launch asked for in all: how many `Instance`s a cluster it was
    /// accepted for is backed by.
    fn requested_nodes(&self) -> usize {
        self.groups
            .iter()
            .map(|(_, count)| usize::try_from(*count).unwrap_or(0))
            .sum()
    }

    /// `ClusterStateChangeReason$Message` this row's cluster settles with: the sentence naming
    /// the member that could not be resolved and the value the request carried, as this
    /// service words every unresolvable launch reference ("Invalid InstanceProfile: <name>.",
    /// the recorded wording of the launch reference it resolves while answering the call).
    fn expected_message(&self) -> Option<String> {
        self.unresolvable
            .as_ref()
            .map(|(member, value)| format!("Invalid {member}: {value}."))
    }
}

/// The table: one accepted launch per row, differing along which reference does not resolve,
/// how it is named, and how much capacity the launch asked for.
fn rows(subnet_id: &str, service_role_arn: &str) -> Vec<Row> {
    // The name a role IAM holds nothing under, and the ARN of that same absent role under the
    // account IAM reported for the role it DOES hold — so the ARN row names this account.
    let absent_role = "EMR_ServiceRole_Never_Created";
    let absent_role_arn = service_role_arn.replace(
        &format!(":role/{SERVICE_ROLE}"),
        &format!(":role/{absent_role}"),
    );
    // Subnet ids of both forms Amazon EC2 prints — the 17-character one it mints today and the
    // 8-character one it minted before — that the account holds no subnet under.
    let absent_subnet_long = "subnet-00000000000000abc";
    let absent_subnet_short = "subnet-0a1b2c3d";

    vec![
        Row {
            case: "every reference resolves, so the cluster is backed by its capacity",
            subnet_id: subnet_id.to_string(),
            service_role: SERVICE_ROLE.to_string(),
            groups: vec![("MASTER", 1), ("CORE", 2)],
            unresolvable: None,
        },
        Row {
            case: "a 17-character subnet id the account holds no subnet under",
            subnet_id: absent_subnet_long.to_string(),
            service_role: SERVICE_ROLE.to_string(),
            groups: vec![("MASTER", 1), ("CORE", 1)],
            unresolvable: Some(("Ec2SubnetId", absent_subnet_long.to_string())),
        },
        Row {
            case: "an 8-character subnet id the account holds no subnet under",
            subnet_id: absent_subnet_short.to_string(),
            service_role: SERVICE_ROLE.to_string(),
            groups: vec![("MASTER", 1)],
            unresolvable: Some(("Ec2SubnetId", absent_subnet_short.to_string())),
        },
        Row {
            case: "a service role named by a name IAM holds no role under",
            subnet_id: subnet_id.to_string(),
            service_role: absent_role.to_string(),
            groups: vec![("MASTER", 1), ("CORE", 3)],
            unresolvable: Some(("ServiceRole", absent_role.to_string())),
        },
        Row {
            case: "a service role named by the ARN of a role IAM does not hold",
            subnet_id: subnet_id.to_string(),
            service_role: absent_role_arn.clone(),
            groups: vec![("MASTER", 1)],
            unresolvable: Some(("ServiceRole", absent_role_arn)),
        },
    ]
}

/// The capacity half of the rule, for the row whose every reference resolves: the cluster is
/// not terminal and holds one `Instance` per requested node, each an instance Amazon EC2
/// itself reports running with the launch's type in the launch's subnet.
fn assert_backed_by_capacity(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    row: &Row,
    cluster_id: &str,
) {
    let case = row.case;
    let expected = row.requested_nodes();

    // The nodes are reported for a cluster that is NOT terminal: a launch backed by capacity
    // never has to end for a client to see its nodes.
    let started = Instant::now();
    let instances = loop {
        let cluster = describe(router, runtime, case, cluster_id);
        let reported = state(&cluster);
        assert!(
            !TERMINAL_STATES.contains(&reported.as_str()),
            "case {case:?}: a launch whose every reference resolves must not end, got \
             {reported} ({})",
            cluster["Status"]
        );
        let instances = live_instances(router, runtime, case, cluster_id);
        if instances.len() == expected {
            break instances;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected {expected} active instances, got {} ({instances:?})",
            instances.len()
        );
        std::thread::sleep(POLL_INTERVAL);
    };

    for instance in &instances {
        let ec2_instance_id = instance["Ec2InstanceId"].as_str().unwrap_or_default();
        assert!(
            !ec2_instance_id.is_empty(),
            "case {case:?}: every reported instance names the Amazon EC2 instance behind it, \
             got {instance}"
        );
        assert!(
            !instance["InstanceGroupId"]
                .as_str()
                .unwrap_or_default()
                .is_empty(),
            "case {case:?}: every reported instance names its instance group, got {instance}"
        );
        let node_state = instance["Status"]["State"].as_str().unwrap_or_default();
        assert!(
            LIVE_STATES.contains(&node_state),
            "case {case:?}: expected an active InstanceState, got {node_state:?} ({instance})"
        );
        let held = held_in_ec2(router, runtime, case, ec2_instance_id);
        assert!(
            EC2_UP.contains(&held.0.as_str()),
            "case {case:?}: Amazon EC2 must report {ec2_instance_id} up, got {held:?}"
        );
        assert_eq!(
            held.1, INSTANCE_TYPE,
            "case {case:?}: Amazon EC2 must report {ec2_instance_id} as the type the launch \
             asked for, got {held:?}"
        );
        assert_eq!(
            held.2, row.subnet_id,
            "case {case:?}: Amazon EC2 must report {ec2_instance_id} in the launch's subnet, \
             got {held:?}"
        );
    }

    // And the capacity is Amazon EC2's own answer about the cluster, not only Amazon EMR's
    // report of it: the instances Amazon EC2 holds for this cluster are exactly those ids.
    let reported = ec2_ids(&instances);
    let held = ec2_instances_of_cluster(router, runtime, case, cluster_id);
    assert_eq!(
        reported, held,
        "case {case:?}: Amazon EC2 must hold exactly the instances the cluster reports"
    );

    // The cluster then rests with that same capacity: coming up neither drops a node nor
    // invents one.
    let resting = poll_until(
        router,
        runtime,
        case,
        cluster_id,
        "the cluster to reach WAITING",
        |cluster| state(cluster) == "WAITING",
    );
    let after = ec2_ids(&live_instances(router, runtime, case, cluster_id));
    assert_eq!(
        after, reported,
        "case {case:?}: the resting cluster keeps the capacity it came up with ({})",
        resting["Status"]
    );
    assert_eq!(
        reason(&resting, "Code"),
        None,
        "case {case:?}: a cluster whose references resolved records no state-change reason, \
         got {resting}"
    );
}

/// The settlement half of the rule, for a row naming a reference that resolves to nothing: the
/// cluster ends `TERMINATED_WITH_ERRORS` / `VALIDATION_ERROR` naming what could not be
/// resolved, and no Amazon EC2 capacity was launched for it at all.
fn assert_settled_terminally(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    row: &Row,
    cluster_id: &str,
) {
    let case = row.case;
    let settled = poll_until(
        router,
        runtime,
        case,
        cluster_id,
        "the cluster to reach a terminal state",
        |cluster| TERMINAL_STATES.contains(&state(cluster).as_str()),
    );
    assert_eq!(
        state(&settled),
        TERMINATED_WITH_ERRORS,
        "case {case:?}: expected {TERMINATED_WITH_ERRORS}, got {settled}"
    );
    assert_eq!(
        reason(&settled, "Code").as_deref(),
        Some(VALIDATION_ERROR),
        "case {case:?}: expected the {VALIDATION_ERROR} reason, got {settled}"
    );
    assert_eq!(
        reason(&settled, "Message"),
        row.expected_message(),
        "case {case:?}: the reason must name the member and the value that did not resolve, \
         got {settled}"
    );
    assert!(
        !settled["Status"]["Timeline"]["EndDateTime"].is_null(),
        "case {case:?}: the settled cluster carries an EndDateTime, got {settled}"
    );

    // No capacity, on either side of the hop: Amazon EMR reports none and Amazon EC2 holds
    // none for this cluster.
    let instances = live_instances(router, runtime, case, cluster_id);
    assert!(
        instances.is_empty(),
        "case {case:?}: a cluster whose launch never resolved its references holds no \
         instances, got {instances:?}"
    );
    let held = ec2_instances_of_cluster(router, runtime, case, cluster_id);
    assert!(
        held.is_empty(),
        "case {case:?}: Amazon EC2 must hold no instance for this cluster, got {held:?}"
    );
}

#[test]
fn a_launchs_references_decide_whether_its_cluster_holds_capacity_or_ends_in_validation_error() {
    std::thread::Builder::new()
        .name("emr-launch-reference-resolution".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("a current-thread runtime");
            let (subnet_id, service_role_arn) = seed(&router, &runtime);
            let rows = rows(&subnet_id, &service_role_arn);

            // Every row's launch is made before any of them is read, so the clock walks them
            // together rather than one launch after another. Each is ACCEPTED — the
            // references are resolved after the call, so a name that resolves to nothing is
            // no refusal of it.
            let mut launched: Vec<(&Row, String)> = Vec::new();
            for row in &rows {
                let answered = emr_ok(
                    &router,
                    &runtime,
                    row.case,
                    "RunJobFlow",
                    &run_job_flow_body(row.case, &row.subnet_id, &row.service_role, &row.groups),
                );
                let cluster_id = answered["JobFlowId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    !cluster_id.is_empty(),
                    "case {:?}: the launch must answer a JobFlowId, got {answered}",
                    row.case
                );
                launched.push((row, cluster_id));
            }

            for (row, cluster_id) in &launched {
                if row.unresolvable.is_some() {
                    assert_settled_terminally(&router, &runtime, row, cluster_id);
                } else {
                    assert_backed_by_capacity(&router, &runtime, row, cluster_id);
                }
            }
        })
        .expect("spawn the launch-reference thread")
        .join()
        .expect("every launch's references must decide its cluster");
}
