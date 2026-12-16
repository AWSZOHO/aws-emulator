// SPDX-License-Identifier: CC0-1.0

//! A LONG-RUNNING client of an `awsvpc` task follows the server's security group WHILE IT RUNS:
//! the probe it repeats keeps being answered, stops being answered the moment the rule naming its
//! group is revoked, and is answered again once that rule is authorized anew — while a client
//! another rule still names is untouched throughout.
//!
//! RULE: whether a packet reaches a workload at the private address of another workload's elastic
//! network interface is decided by the inbound rules of the security groups on that interface AT
//! THE INSTANT THE PACKET IS SENT — "all rules are permissive", so a packet no rule names is
//! dropped and nothing comes back — which makes a client that repeats its request observe the
//! change a later `AuthorizeSecurityGroupIngress`/`RevokeSecurityGroupIngress` made, without
//! anything of either workload being restarted.
//!
//! The grounds. `RegisterTaskDefinition$networkMode`: "If the network mode is `awsvpc`, the task
//! is allocated an elastic network interface", in the subnet and with the security groups the
//! launch names (`AwsVpcConfiguration$subnets`/`$securityGroups`), and `Attachment$details` "for
//! elastic network interfaces ... includes ... the private IPv4 address". A security group "acts
//! as a virtual firewall ... to control inbound and outbound traffic" and "all rules are
//! permissive" (Amazon VPC User Guide, "Security groups"), so a revoked rule leaves the packet
//! unanswered rather than refused.
//!
//! The sibling suite `awsvpc_task_eni_reachability.rs` pins the same rule for a client that asks
//! ONCE per task. What this one adds is the client that keeps asking: what it observes differs
//! along WHEN in its own run the rule naming its group changed (named before it started, revoked
//! while it was running, authorized again while it was running), and the untouched control is a
//! client of the group the revoke did not name, which the same change leaves answered.
//!
//! Driven end to end over the real operations on ONE shared engine — the network through Amazon
//! EC2's own API, the log group through CloudWatch Logs' own, the role through IAM's own, every
//! task through `RunTask`, and every line read back with `GetLogEvents`. Every wait is a POLL for
//! the condition, never a sleep, and nothing asserts on how long anything took.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, ec2, ec2_element, iam, list, logs, ok, poll_until, string, ACCOUNT,
    SIGNED_REGION,
};

/// The cluster every task below runs in.
const CLUSTER: &str = "eni-probe-loop";

/// The one container of each revision below.
const SERVER_CONTAINER: &str = "server";
const CLIENT_CONTAINER: &str = "client";
const CONTROL_CONTAINER: &str = "control";

/// The families those revisions are registered under: the serving one, the one whose program
/// KEEPS probing, and the one that probes ONCE and exits — the control a change naming another
/// client must leave untouched.
const SERVER_FAMILY: &str = "eni-probe-loop-server";
const CLIENT_FAMILY: &str = "eni-probe-loop-client";
const CONTROL_FAMILY: &str = "eni-probe-loop-control";

/// The log group both containers deliver their output to, and the stream prefix.
const LOG_GROUP: &str = "/emulator/ecs/eni-probe-loop";
const STREAM_PREFIX: &str = "loop";

/// The image both revisions start from: a language runtime, whose container is given its work as
/// a program of that runtime.
const IMAGE: &str = "public.ecr.aws/lambda/python:3.12";

/// The network every task below is placed in.
const VPC_CIDR: &str = "10.73.0.0/16";
const SUBNET_CIDR: &str = "10.73.1.0/24";

/// The port the server's own program listens on.
const SERVED_PORT: i32 = 8080;

/// The IAM role the revisions below name as their task execution role.
const EXECUTION_ROLE: &str = "eniProbeLoopExecutionRole";

/// The service principal Amazon ECS assumes a task's roles as, and the action it performs to do it.
const ECS_TASKS_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";
const ASSUME_ROLE: &str = "sts:AssumeRole";

/// The variable the client's program reads the address it probes out of.
const SERVER_URL_VARIABLE: &str = "PROBE_URL";

/// What each program writes: the server's own report of the addresses its task holds, the value
/// it serves, the source address of a request it answered, and one line per probe the client made.
const METADATA_LINE: &str = "SRVMETA ";
const NONCE_LINE: &str = "SRVNONCE ";
const HIT_LINE: &str = "SRVHIT ";
const PROBE_LINE: &str = "PROBE ";

/// How the client reports a probe that was answered and one that was not.
const PROBE_OK: &str = "OK";
const PROBE_TIMEOUT: &str = "FAIL timeout";

/// What the one-shot control client's LAST line states: the status its own HTTP client exited
/// with, which is how a request that was answered tells itself from one that went nowhere.
const EXIT_LINE: &str = "exit=";

/// The status `curl` exits with for a request that was answered (the curl manual's exit codes).
const CURL_ANSWERED: i32 = 0;

/// A router carrying Amazon ECS, Amazon EC2 — which owns the VPC, the subnet and the security
/// groups this rule is decided by — IAM, which holds the execution role, and CloudWatch Logs,
/// which each container's output is delivered to, over ONE shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_ec2_amazonec2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// The network the tasks below run in.
struct Network {
    subnet_id: String,
    vpc_id: String,
}

/// Build that network through Amazon EC2's OWN API.
async fn network(router: &MultiServiceRouter, case: &str) -> Network {
    let vpc_id = ec2_element(
        &ec2(router, "CreateVpc", &[("CidrBlock", VPC_CIDR)], case).await,
        "vpcId",
        case,
    );
    let subnet_id = ec2_element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", &vpc_id),
                ("CidrBlock", SUBNET_CIDR),
                ("AvailabilityZone", &format!("{SIGNED_REGION}a")),
            ],
            case,
        )
        .await,
        "subnetId",
        case,
    );
    // "To use an internet gateway, your subnet's route table must contain a route that directs
    // internet-bound traffic to the internet gateway" (Amazon VPC User Guide) — which is what a
    // task given a public address fetches its container images over.
    let gateway_id = ec2_element(
        &ec2(router, "CreateInternetGateway", &[], case).await,
        "internetGatewayId",
        case,
    );
    ec2(
        router,
        "AttachInternetGateway",
        &[("InternetGatewayId", &gateway_id), ("VpcId", &vpc_id)],
        case,
    )
    .await;
    let route_table_id = ec2_element(
        &ec2(router, "CreateRouteTable", &[("VpcId", &vpc_id)], case).await,
        "routeTableId",
        case,
    );
    ec2(
        router,
        "AssociateRouteTable",
        &[("RouteTableId", &route_table_id), ("SubnetId", &subnet_id)],
        case,
    )
    .await;
    ec2(
        router,
        "CreateRoute",
        &[
            ("RouteTableId", &route_table_id),
            ("DestinationCidrBlock", "0.0.0.0/0"),
            ("GatewayId", &gateway_id),
        ],
        case,
    )
    .await;
    Network { subnet_id, vpc_id }
}

/// One security group of `vpc_id`, created over the wire, carrying no rule of its own.
async fn security_group(
    router: &MultiServiceRouter,
    vpc_id: &str,
    group_name: &str,
    case: &str,
) -> String {
    ec2_element(
        &ec2(
            router,
            "CreateSecurityGroup",
            &[
                ("GroupName", group_name),
                ("GroupDescription", "a group this suite decides a reach by"),
                ("VpcId", vpc_id),
            ],
            case,
        )
        .await,
        "groupId",
        case,
    )
}

/// Authorize — or revoke — one inbound rule on `group_id`: TCP on `port`, from `source_group`.
async fn change_ingress(
    router: &MultiServiceRouter,
    action: &str,
    group_id: &str,
    port: i32,
    source_group: &str,
    case: &str,
) {
    let port = port.to_string();
    let params: Vec<(&str, &str)> = vec![
        ("GroupId", group_id),
        ("IpPermissions.1.IpProtocol", "tcp"),
        ("IpPermissions.1.FromPort", &port),
        ("IpPermissions.1.ToPort", &port),
        ("IpPermissions.1.Groups.1.GroupId", source_group),
    ];
    ec2(router, action, &params, case).await;
}

/// Create the log group every container below delivers to.
async fn create_log_group(router: &MultiServiceRouter, case: &str) {
    let (status, body) = logs(
        router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {body}"
    );
}

/// Create the task execution role the revisions name, and answer its ARN.
async fn create_execution_role(router: &MultiServiceRouter, case: &str) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": [ECS_TASKS_PRINCIPAL] },
            "Action": [ASSUME_ROLE],
        }],
    })
    .to_string();
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", EXECUTION_ROLE.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
        case,
    )
    .await;
    let delivery = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["logs:CreateLogStream", "logs:PutLogEvents"],
            "Resource": "*",
        }],
    })
    .to_string();
    iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", EXECUTION_ROLE.to_string()),
            ("PolicyName", "log-delivery".to_string()),
            ("PolicyDocument", delivery),
        ],
        case,
    )
    .await;
    format!("arn:aws:iam::{ACCOUNT}:role/{EXECUTION_ROLE}")
}

/// Register one Fargate-compatible `awsvpc` revision whose single container runs `command` and
/// delivers its output through the `awslogs` driver.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    name: &str,
    command: Vec<String>,
    execution_role: &str,
    case: &str,
) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": execution_role,
            "containerDefinitions": [{
                "name": name,
                "image": IMAGE,
                "essential": true,
                "command": command,
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": LOG_GROUP,
                        "awslogs-region": SIGNED_REGION,
                        "awslogs-stream-prefix": STREAM_PREFIX,
                    },
                },
            }],
        }),
        case,
    )
    .await;
}

/// ONE launch: which revision's container goes into which security group, and what the launch
/// overrides of that container's own definition.
struct Launch<'a> {
    /// The task-definition family to run.
    family: &'a str,
    /// The container of it the overrides name.
    container: &'a str,
    /// The security group the task's own interface carries.
    security_group: &'a str,
    /// The variables the launch sets on that container, and `None` for one whose definition's own
    /// environment stands.
    environment: Option<Vec<(&'a str, String)>>,
    /// The command the launch gives it, and `None` for one whose definition's own command stands.
    command: Option<Vec<String>>,
}

/// Launch that one task and answer its ARN.
async fn run_task(
    router: &MultiServiceRouter,
    network: &Network,
    launch: Launch<'_>,
    case: &str,
) -> String {
    let mut request = json!({
        "cluster": CLUSTER,
        "taskDefinition": launch.family,
        "launchType": "FARGATE",
        "networkConfiguration": {
            "awsvpcConfiguration": {
                "subnets": [network.subnet_id],
                "securityGroups": [launch.security_group],
                // "Whether the task's elastic network interface receives a public IP address"
                // (`AwsVpcConfiguration$assignPublicIp`) — what the images of a task in a public
                // subnet are pulled over.
                "assignPublicIp": "ENABLED",
            },
        },
    });
    if launch.environment.is_some() || launch.command.is_some() {
        let mut override_of = json!({ "name": launch.container });
        if let Some(environment) = launch.environment {
            override_of["environment"] = environment
                .into_iter()
                .map(|(name, value)| json!({ "name": name, "value": value }))
                .collect();
        }
        if let Some(command) = launch.command {
            override_of["command"] = json!(command);
        }
        request["overrides"] = json!({ "containerOverrides": [override_of] });
    }
    let body = ok(router, "RunTask", request, case).await;
    assert!(
        list(&body, "failures", case).is_empty(),
        "case {case:?}: expected RunTask to place the task, got {body}"
    );
    string(&body["tasks"][0], "taskArn", case)
}

/// The stream the `awslogs` driver delivers one container of one task to.
fn stream_of(container: &str, task_arn: &str) -> String {
    let task_id = task_arn.rsplit('/').next().unwrap_or_default();
    format!("{STREAM_PREFIX}/{container}/{task_id}")
}

/// The messages CloudWatch Logs holds in `stream`, oldest first.
async fn delivered(router: &MultiServiceRouter, stream: &str) -> Vec<String> {
    let (status, body) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": stream,
            "startFromHead": true,
        }),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    body["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["message"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The lines `stream` carries once `settled` holds of them, looked for until it does.
async fn lines_until(
    router: &MultiServiceRouter,
    stream: &str,
    what: &str,
    case: &str,
    settled: impl Fn(&[String]) -> bool,
) -> Vec<String> {
    let found = poll_until(
        case,
        what,
        || async { json!({ "delivered": delivered(router, stream).await }) },
        |body| {
            body["delivered"]
                .as_array()
                .is_some_and(|lines| settled(&strings(lines)))
        },
    )
    .await;
    found["delivered"]
        .as_array()
        .map(|lines| strings(lines))
        .unwrap_or_default()
}

/// The strings among `values`.
fn strings(values: &[Value]) -> Vec<String> {
    values
        .iter()
        .filter_map(|value| value.as_str().map(str::to_string))
        .collect()
}

/// The `privateIPv4Address` the elastic network interface attachment of `task` reports.
fn private_address(task: &Value) -> Option<String> {
    task["attachments"]
        .as_array()?
        .iter()
        .filter(|attachment| attachment["type"].as_str() == Some("ElasticNetworkInterface"))
        .flat_map(|attachment| attachment["details"].as_array().into_iter().flatten())
        .find(|detail| detail["name"].as_str() == Some("privateIPv4Address"))
        .and_then(|detail| detail["value"].as_str())
        .map(str::to_string)
}

/// Wait until `task_arn` reports `RUNNING` with the private address of its own interface, and
/// answer that address.
async fn served_address(router: &MultiServiceRouter, task_arn: &str, case: &str) -> String {
    let settled = poll_until(
        case,
        "the task to report RUNNING with the private address of its own interface",
        || {
            ok(
                router,
                "DescribeTasks",
                json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
                case,
            )
        },
        |body| {
            body["tasks"][0]["lastStatus"].as_str() == Some("RUNNING")
                && private_address(&body["tasks"][0]).is_some()
        },
    )
    .await;
    private_address(&settled["tasks"][0])
        .unwrap_or_else(|| panic!("case {case:?}: no private address in {settled}"))
}

/// The SERVER a container's own Python program is: it reports the addresses the task metadata
/// endpoint says its interfaces hold, mints one value for this run and keeps it in its container's
/// own filesystem, answers every request with that value, and writes the source address of each
/// request it answered. A program that serves does not return.
const SERVER_PROGRAM: &str = r#"
import json
import os
import random
import urllib.request
from http.server import BaseHTTPRequestHandler, HTTPServer

NONCE_PATH = "/srv/nonce"


def nonce():
    try:
        with open(NONCE_PATH) as held:
            return held.read()
    except OSError:
        pass
    minted = "nonce-%d" % random.randrange(10 ** 9)
    try:
        os.makedirs("/srv")
    except OSError:
        pass
    with open(NONCE_PATH, "w") as held:
        held.write(minted)
    return minted


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        body = (nonce() + "\n").encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, fmt, *args):
        print("SRVHIT " + self.client_address[0])


task = json.loads(
    urllib.request.urlopen(os.environ["ECS_CONTAINER_METADATA_URI_V4"]).read().decode("utf-8")
)
addresses = []
for network in task.get("Networks") or []:
    addresses.extend(network.get("IPv4Addresses") or [])
print("SRVMETA " + json.dumps(addresses))
print("SRVNONCE " + nonce())
HTTPServer(("0.0.0.0", 8080), Handler).serve_forever()
"#;

/// How many probes the client's program makes, and how long it waits between them.
///
/// THESE NUMBERS ARE THIS SUITE'S: they describe a client that keeps asking for long enough that
/// the rules can be changed twice WHILE IT RUNS. Nothing is asserted about how long a probe took
/// — only about what each one observed, in the order it observed it.
const PROBE_COUNT: i32 = 30;
const PROBE_WAIT_SECONDS: i32 = 1;

/// How many of the client's LAST probes a change has to have taken effect on before this suite
/// reads its verdict: more than one, so what is read is a client settled on what the rules now
/// say rather than one probe that happened to land either side of the change.
const TRAILING_PROBES: usize = 3;

/// The CLIENT a container's own Python program is: it asks the server for its document over and
/// over, writing one line per probe — the value it read back, or the fact that nothing came back
/// at all.
fn client_program() -> String {
    format!(
        r#"
import os
import time
import urllib.request

URL = os.environ["{SERVER_URL_VARIABLE}"]

for attempt in range(1, {PROBE_COUNT} + 1):
    try:
        answered = urllib.request.urlopen(URL, timeout=5)
        print("PROBE %d OK %s" % (attempt, answered.read().decode("utf-8").strip()))
    except Exception as failure:
        reason = getattr(failure, "reason", failure)
        if isinstance(reason, TimeoutError):
            print("PROBE %d FAIL timeout" % attempt)
        else:
            print("PROBE %d FAIL %s %s" % (attempt, type(reason).__name__, reason))
    time.sleep({PROBE_WAIT_SECONDS})
"#
    )
}

/// The probe lines among `lines`, each with its leading ordinal removed — what the client
/// OBSERVED, in the order it observed it.
fn observations(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter_map(|line| line.strip_prefix(PROBE_LINE))
        .map(|line| {
            line.split_once(' ')
                .map_or_else(|| line.to_string(), |(_ordinal, rest)| rest.to_string())
        })
        .collect()
}

/// Whether `lines` carry `wanted` as the last `count` probes the client reported — the shape "the
/// probes it made FROM NOW ON" takes, because what came before the change is still in the stream.
fn settled_on(lines: &[String], wanted: &str, count: usize) -> bool {
    let seen = observations(lines);
    seen.len() >= count && seen[seen.len() - count..].iter().all(|line| line == wanted)
}

/// The program the ONE-SHOT control client runs: it asks the server once and writes what came
/// back, then the status its client exited with.
fn control_command(url: &str) -> Vec<String> {
    vec![
        "/bin/sh".to_string(),
        "-c".to_string(),
        format!(
            ": > /tmp/body; curl -s -o /tmp/body --max-time 5 {url}; S=$?; cat /tmp/body; \
             echo {EXIT_LINE}$S"
        ),
    ]
}

/// Launch ONE control task in `security_group` that asks `url` once, and answer the lines its
/// container delivered — waited for until the status its client exited with is among them.
async fn control_probe(
    router: &MultiServiceRouter,
    network: &Network,
    security_group: &str,
    url: &str,
    case: &str,
) -> Vec<String> {
    let task = run_task(
        router,
        network,
        Launch {
            family: CONTROL_FAMILY,
            container: CONTROL_CONTAINER,
            security_group,
            environment: None,
            command: Some(control_command(url)),
        },
        case,
    )
    .await;
    let stream = stream_of(CONTROL_CONTAINER, &task);
    lines_until(
        router,
        &stream,
        "the control container to report what it observed and the status it exited with",
        case,
        |lines| {
            lines
                .last()
                .is_some_and(|line| line.starts_with(EXIT_LINE))
        },
    )
    .await
}

/// RULE: a client that keeps probing another task's interface address follows the rules of that
/// task's security group as they stand when each probe is made — answered while a rule names its
/// group, answered by nothing at all once that rule is revoked, and answered again once it is
/// authorized anew — while a client another rule still names is untouched.
#[tokio::test]
async fn a_running_client_follows_the_served_tasks_security_group_as_it_changes() {
    let case = "a long-running client revoked and authorized again, beside an untouched one";
    let router = emulator();
    create_cluster(&router, CLUSTER, case).await;
    let network = network(&router, case).await;
    create_log_group(&router, case).await;
    let execution_role = create_execution_role(&router, case).await;
    register(
        &router,
        SERVER_FAMILY,
        SERVER_CONTAINER,
        vec![
            "python3".to_string(),
            "-c".to_string(),
            SERVER_PROGRAM.to_string(),
        ],
        &execution_role,
        case,
    )
    .await;
    register(
        &router,
        CLIENT_FAMILY,
        CLIENT_CONTAINER,
        vec!["python3".to_string(), "-c".to_string(), client_program()],
        &execution_role,
        case,
    )
    .await;
    register(
        &router,
        CONTROL_FAMILY,
        CONTROL_CONTAINER,
        vec!["/bin/sh".to_string(), "-c".to_string(), "true".to_string()],
        &execution_role,
        case,
    )
    .await;
    let server_group = security_group(&router, &network.vpc_id, "eni-loop-server", case).await;
    let first = security_group(&router, &network.vpc_id, "eni-loop-client-one", case).await;
    let second = security_group(&router, &network.vpc_id, "eni-loop-client-two", case).await;
    for client in [&first, &second] {
        change_ingress(
            &router,
            "AuthorizeSecurityGroupIngress",
            &server_group,
            SERVED_PORT,
            client,
            case,
        )
        .await;
    }

    let server_task = run_task(
        &router,
        &network,
        Launch {
            family: SERVER_FAMILY,
            container: SERVER_CONTAINER,
            security_group: &server_group,
            environment: None,
            command: None,
        },
        case,
    )
    .await;
    let address = served_address(&router, &server_task, case).await;
    let server_stream = stream_of(SERVER_CONTAINER, &server_task);
    let started = lines_until(
        &router,
        &server_stream,
        "the serving container to report the value it serves",
        case,
        |lines| lines.iter().any(|line| line.starts_with(NONCE_LINE)),
    )
    .await;
    let reported = started
        .iter()
        .find_map(|line| line.strip_prefix(METADATA_LINE))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a {METADATA_LINE:?} line, got {started:?}")
        });
    let reported: Value = serde_json::from_str(reported).unwrap_or_else(|error| {
        panic!("case {case:?}: expected the reported addresses as JSON, got {reported:?} ({error})")
    });
    assert_eq!(
        reported.as_array().map(Vec::as_slice),
        Some([Value::String(address.clone())].as_slice()),
        "case {case:?}: expected the metadata endpoint to report the task's own interface \
         address {address:?}, got {reported}"
    );
    let minted = started
        .iter()
        .find_map(|line| line.strip_prefix(NONCE_LINE))
        .unwrap_or_default()
        .to_string();
    let answered = format!("{PROBE_OK} {minted}");
    let url = format!("http://{address}:{SERVED_PORT}/");

    // The client in the FIRST group keeps asking for the whole of its run. While a rule of the
    // served task's group names that group, every probe it makes is answered with what the
    // server's own handler computed.
    let client_task = run_task(
        &router,
        &network,
        Launch {
            family: CLIENT_FAMILY,
            container: CLIENT_CONTAINER,
            security_group: &first,
            environment: Some(vec![(SERVER_URL_VARIABLE, url.clone())]),
            command: None,
        },
        case,
    )
    .await;
    let client_stream = stream_of(CLIENT_CONTAINER, &client_task);
    let admitted = lines_until(
        &router,
        &client_stream,
        "the probing container to report a probe the served task answered",
        case,
        |lines| observations(lines).iter().any(|line| line == &answered),
    )
    .await;
    let admitted = observations(&admitted);
    assert!(
        admitted.iter().all(|line| line == &answered),
        "case {case:?}: the running client is named by a rule of the served task's group, so \
         every probe it made must be answered with {answered:?}, got {admitted:?}"
    );

    // The rule naming the FIRST group is revoked while that client is still running: its next
    // probes are answered by nothing at all, which the client reports as a request that timed out
    // rather than as a refusal.
    change_ingress(
        &router,
        "RevokeSecurityGroupIngress",
        &server_group,
        SERVED_PORT,
        &first,
        case,
    )
    .await;
    let after_revoke = lines_until(
        &router,
        &client_stream,
        "the revoked client's next probes to be answered by nothing at all",
        case,
        |lines| settled_on(lines, PROBE_TIMEOUT, TRAILING_PROBES),
    )
    .await;
    let seen = observations(&after_revoke);
    assert!(
        seen.iter()
            .all(|line| line == &answered || line == PROBE_TIMEOUT),
        "case {case:?}: expected the revoked client's probes to be answered or to time out, \
         never refused, got {seen:?}"
    );

    // The revoke named ONE rule, so a client of the group the other rule still names is answered
    // exactly as before — the control that tells a revoked rule from a server that stopped
    // answering.
    let control = control_probe(&router, &network, &second, &url, case).await;
    assert_eq!(
        control,
        vec![minted.clone(), format!("{EXIT_LINE}{CURL_ANSWERED}")],
        "case {case:?}: expected the client the revoke did not name to be answered by the served \
         task, got {control:?}"
    );

    // Authorizing the rule again restores delivery to the running client, mid-run.
    change_ingress(
        &router,
        "AuthorizeSecurityGroupIngress",
        &server_group,
        SERVED_PORT,
        &first,
        case,
    )
    .await;
    let restored = lines_until(
        &router,
        &client_stream,
        "the re-authorized client's next probes to be answered again",
        case,
        |lines| settled_on(lines, &answered, TRAILING_PROBES),
    )
    .await;
    let restored = observations(&restored);
    assert!(
        restored.len() > seen.len()
            && restored
                .iter()
                .all(|line| line == &answered || line == PROBE_TIMEOUT),
        "case {case:?}: expected the re-authorized client to go on probing and be answered again, \
         got {restored:?}"
    );

    // And the server observed its clients' own interface addresses as the sources of the requests
    // it answered, and never its own.
    let observed = lines_until(
        &router,
        &server_stream,
        "the serving container to report the sources of the requests it answered",
        case,
        |lines| lines.iter().any(|line| line.starts_with(HIT_LINE)),
    )
    .await;
    let sources: Vec<&str> = observed
        .iter()
        .filter_map(|line| line.strip_prefix(HIT_LINE))
        .collect();
    assert!(
        !sources.is_empty() && sources.iter().all(|source| *source != address),
        "case {case:?}: expected the server to observe its clients' addresses rather than its \
         own, got {sources:?}"
    );
}
