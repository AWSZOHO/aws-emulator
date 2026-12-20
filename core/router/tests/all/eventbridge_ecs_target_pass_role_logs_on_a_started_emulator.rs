// SPDX-License-Identifier: CC0-1.0

//! The `iam:PassRole` DIFFERENTIAL of two AMAZON ECS TASK TARGETS of one rule, read where a
//! client reads it — the CloudWatch Logs group the launched task's container delivers into —
//! driven against the emulator a customer STARTS: the binary on its own port, every call signed
//! the way an SDK signs it.
//!
//! RULE: a rule target naming an Amazon ECS cluster is invoked by RUNNING the task its
//! `EcsParameters` describe, acting as the role the target names, which HANDS Amazon ECS the
//! roles that task assumes — so the invocation needs `iam:PassRole` on each of them besides
//! `ecs:RunTask` on the revision. Therefore, for every matching event: a target whose role
//! carries both grants launches one task, whose container runs the command the target's input
//! rendered and whose `awslogs` driver sends that container's output to the configured log
//! group, one event per line in that task's OWN stream; an otherwise identical target whose role
//! lacks the hand-over grant launches nothing at all; and granting exactly that permission makes
//! the same target launch for the NEXT event.
//!
//! The suite drives the STARTED emulator rather than the in-process router because the delivery
//! a rule makes, the `RunTask` it makes it with and the `awslogs` driver's own calls are all
//! in-process calls this emulator makes to ITSELF, signed with its own credentials and verified
//! at its own front door: a chain that completes when the router is dispatched directly, with
//! authentication off, says nothing about the chain a client's own `PutEvents` fires. Every
//! assertion quotes the emulator's own log, which is where work it could not do says so.
//!
//! The rows differ along what the rule generalises over: whether the target's role carries the
//! hand-over grant, which decides whether its own marker ever reaches the group — and, for the
//! repaired target, that the same role answers differently once the grant is written.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::query_wire::{element, form_encode};
use crate::started_emulator::{Started, LOOK_INTERVAL};

/// The Region every call below is signed for, and so the Region of every resource it makes.
const REGION: &str = "us-west-2";

/// The API versions the two query-wire services declare.
const EC2_API_VERSION: &str = "2016-11-15";
const IAM_API_VERSION: &str = "2010-05-08";

/// The estate the differential stands on: the cluster both targets run in, the family they run,
/// its one container, and the group that container's driver delivers into.
const CLUSTER: &str = "started-passrole-logs";
const FAMILY: &str = "startedpassrolelogs";
const CONTAINER: &str = "work";
const GROUP: &str = "/ecs/started-passrole-logs";

/// The `awslogs-stream-prefix` the container's configuration names, which with the container's
/// name and the task's id is the stream the driver delivers into.
const STREAM_PREFIX: &str = "proof";

/// The image that container starts from: a release of the public gallery's BusyBox, whose shell
/// runs the overridden command.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:latest";

/// The service principals: the one EventBridge assumes a target's role as, and the one Amazon ECS
/// assumes a task's roles as.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";
const ECS_TASKS_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";

/// The two actions one delivery to a task target performs, and the condition keys Amazon ECS and
/// IAM publish for them.
const RUN_TASK: &str = "ecs:RunTask";
const PASS_ROLE: &str = "iam:PassRole";
const CLUSTER_CONDITION_KEY: &str = "ecs:cluster";
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";

/// The managed policy AWS publishes for a task execution role, which is how the
/// `logs:CreateLogStream` / `logs:PutLogEvents` the `awslogs` driver is initialised with are
/// granted.
const EXECUTION_ROLE_POLICY_ARN: &str =
    "arn:aws:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy";

/// The rule both targets hang off, and the event it matches.
const RULE: &str = "started-passrole-logs";
const SOURCE: &str = "suite.startedpassrolelogs";
const DETAIL_TYPE: &str = "launch request";

/// How long a poll keeps looking. Generous: every transition a launched task makes is owed by the
/// clock, and this suite runs beside every other test of the workspace.
const POLL_BUDGET: Duration = Duration::from_secs(120);

/// One row: ONE target of the rule, told apart by the marker its rendered command echoes.
struct Row {
    case: &'static str,
    /// `Target$Id`, this target's own within the rule.
    target_id: &'static str,
    /// The name IAM holds this target's role under.
    role_name: &'static str,
    /// The marker its command echoes, which is what a line in the group is read by.
    marker: &'static str,
    /// Whether its role carries `iam:PassRole` on the execution role from the start.
    passes_roles: bool,
}

/// The two targets: one permitted to hand the execution role over and one not, identical in
/// everything else — the same cluster, the same revision, the same network, the same input shape.
const ROWS: &[Row] = &[
    Row {
        case: "the control target, whose role may hand the execution role over",
        target_id: "good",
        role_name: "startedPassRoleGood",
        marker: "proof-good",
        passes_roles: true,
    },
    Row {
        case: "its twin, whose role may not",
        target_id: "bad",
        role_name: "startedPassRoleBad",
        marker: "proof-bad",
        passes_roles: false,
    },
];

impl Row {
    /// The line this target's container writes for the event carrying `token`.
    fn proof_line(&self, token: &str) -> String {
        format!("{}-{token}", self.marker)
    }

    /// The command its input renders for the event carrying `token`.
    fn rendered_command(&self, token: &str) -> Vec<String> {
        vec![
            "sh".to_string(),
            "-c".to_string(),
            format!("echo {}", self.proof_line(token)),
        ]
    }

    /// The target this row writes: the shared cluster, revision and network, its own role, and
    /// the transformer that renders its own marker and the event's token into the container's
    /// command.
    fn target(&self, cluster_arn: &str, revision: &str, role: &str, network: &Network) -> Value {
        json!({
            "Id": self.target_id,
            "Arn": cluster_arn,
            "RoleArn": role,
            "InputTransformer": {
                "InputPathsMap": { "token": "$.detail.token" },
                "InputTemplate": json!({
                    "containerOverrides": [{
                        "name": CONTAINER,
                        "command": ["sh", "-c", format!("echo {}-<token>", self.marker)],
                    }],
                })
                .to_string(),
            },
            "EcsParameters": {
                "TaskDefinitionArn": revision,
                "TaskCount": 1,
                "LaunchType": "FARGATE",
                "NetworkConfiguration": {
                    "awsvpcConfiguration": {
                        "Subnets": [network.subnet.as_str()],
                        "SecurityGroups": [network.security_group.as_str()],
                        // The address the task's own interface holds, which is what lets the
                        // placement reach the registry its container's image is held in.
                        "AssignPublicIp": "ENABLED",
                    },
                },
            },
        })
    }
}

/// The network the targets place into: one subnet of a VPC built for them, routed to an internet
/// gateway so the placement reaches the registry its container's image is held in, and one
/// security group of that same VPC.
struct Network {
    subnet: String,
    security_group: String,
}

/// The CIDR blocks that VPC and its subnet are given, well inside the private ranges RFC 1918
/// reserves.
const VPC_CIDR: &str = "10.60.0.0/16";
const SUBNET_CIDR: &str = "10.60.1.0/24";

/// This suite's own calls on the emulator the shared harness started.
struct Suite(Started);

impl ::std::ops::Deref for Suite {
    type Target = Started;

    fn deref(&self) -> &Started {
        &self.0
    }
}

impl Suite {
    /// One signed call, answered with its status and body text.
    fn call(&self, signing_name: &str, headers: &[(&str, &str)], body: Vec<u8>) -> (u16, String) {
        let uri = format!("https://127.0.0.1:{}/", self.port());
        let mut request = http::Request::builder().method("POST").uri(uri);
        request = request.header("host", format!("{signing_name}.{REGION}.amazonaws.com"));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&body));
        request = request.header("x-amz-content-sha256", digest);
        let request = request.body(body).expect("a well-formed request");
        let signed = self.signed(request, signing_name, REGION);
        let response = self
            .client()
            .execute(signed.try_into().expect("a request reqwest can send"))
            .expect("the emulator answers");
        let status = response.status().as_u16();
        (status, response.text().unwrap_or_default())
    }

    /// One `X-Amz-Target` RPC call, parsed as JSON.
    fn rpc(&self, signing_name: &str, target: &str, body: &Value) -> (u16, Value) {
        let (status, text) = self.call(
            signing_name,
            &[
                ("content-type", "application/x-amz-json-1.1"),
                ("x-amz-target", target),
            ],
            body.to_string().into_bytes(),
        );
        let parsed = if text.is_empty() {
            json!({})
        } else {
            serde_json::from_str(&text).unwrap_or_else(|_| json!({ "__unparsed": text }))
        };
        (status, parsed)
    }

    /// One Amazon ECS call, which must answer 200.
    fn ecs(&self, operation: &str, body: &Value) -> Value {
        let (status, answered) = self.rpc(
            "ecs",
            &format!("AmazonEC2ContainerServiceV20141113.{operation}"),
            body,
        );
        assert_eq!(
            status, 200,
            "Amazon ECS {operation} must answer 200, got {status} with {answered}; the log:\n{}",
            self.log()
        );
        answered
    }

    /// One EventBridge call, which must answer 200.
    fn events(&self, operation: &str, body: &Value) -> Value {
        let (status, answered) = self.rpc("events", &format!("AWSEvents.{operation}"), body);
        assert_eq!(
            status, 200,
            "EventBridge {operation} must answer 200, got {status} with {answered}; the log:\n{}",
            self.log()
        );
        answered
    }

    /// One CloudWatch Logs call, answered with its status and body.
    fn logs(&self, operation: &str, body: &Value) -> (u16, Value) {
        self.rpc("logs", &format!("Logs_20140328.{operation}"), body)
    }

    /// One form-encoded query call, which must answer 200, as its XML body.
    fn query(
        &self,
        signing_name: &str,
        action: &str,
        version: &str,
        members: &[(&str, &str)],
    ) -> String {
        let mut body = format!("Action={action}&Version={version}");
        for (name, value) in members {
            body.push('&');
            body.push_str(&form_encode(name));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let (status, text) = self.call(
            signing_name,
            &[("content-type", "application/x-www-form-urlencoded")],
            body.into_bytes(),
        );
        assert_eq!(
            status, 200,
            "{signing_name} {action} must answer 200, got {status} with {text}; the log:\n{}",
            self.log()
        );
        text
    }

    /// One Amazon EC2 call, as its XML body.
    fn ec2(&self, action: &str, members: &[(&str, &str)]) -> String {
        self.query("ec2", action, EC2_API_VERSION, members)
    }

    /// One IAM call, as its XML body.
    fn iam(&self, action: &str, members: &[(&str, &str)]) -> String {
        self.query("iam", action, IAM_API_VERSION, members)
    }

    /// A VPC with one subnet in it, that subnet ROUTED to the internet through an internet
    /// gateway — the placement a Fargate task that pulls a public image has to be made into — and
    /// one security group of that same VPC, which governs the interface the task is allocated.
    fn given_network(&self) -> Network {
        let vpc = element(&self.ec2("CreateVpc", &[("CidrBlock", VPC_CIDR)]), "vpcId");
        let subnet = element(
            &self.ec2(
                "CreateSubnet",
                &[("VpcId", vpc.as_str()), ("CidrBlock", SUBNET_CIDR)],
            ),
            "subnetId",
        );
        let gateway = element(
            &self.ec2("CreateInternetGateway", &[]),
            "internetGatewayId",
        );
        self.ec2(
            "AttachInternetGateway",
            &[
                ("VpcId", vpc.as_str()),
                ("InternetGatewayId", gateway.as_str()),
            ],
        );
        // The VPC's own (main) route table, which is the table a subnet with no association of
        // its own uses: the default route to the gateway goes in there.
        let table = element(
            &self.ec2(
                "DescribeRouteTables",
                &[("Filter.1.Name", "vpc-id"), ("Filter.1.Value.1", vpc.as_str())],
            ),
            "routeTableId",
        );
        self.ec2(
            "CreateRoute",
            &[
                ("RouteTableId", table.as_str()),
                ("DestinationCidrBlock", "0.0.0.0/0"),
                ("GatewayId", gateway.as_str()),
            ],
        );
        let security_group = element(
            &self.ec2(
                "CreateSecurityGroup",
                &[
                    ("GroupName", "started-passrole-logs"),
                    ("GroupDescription", "the group a launched task runs under"),
                    ("VpcId", vpc.as_str()),
                ],
            ),
            "groupId",
        );
        Network {
            subnet,
            security_group,
        }
    }

    /// A role trusting `principal` with no document of its own yet; answers the ARN IAM minted.
    fn given_role(&self, name: &str, principal: &str) -> String {        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "Service": [principal] },
                "Action": ["sts:AssumeRole"],
            }],
        })
        .to_string();
        let created = self.iam(
            "CreateRole",
            &[
                ("RoleName", name),
                ("AssumeRolePolicyDocument", trust.as_str()),
            ],
        );
        element(&created, "Arn")
    }

    /// Write one inline document onto a role.
    fn put_role_policy(&self, role_name: &str, name: &str, document: &Value) {
        self.iam(
            "PutRolePolicy",
            &[
                ("RoleName", role_name),
                ("PolicyName", name),
                ("PolicyDocument", document.to_string().as_str()),
            ],
        );
    }

    /// Every event the group holds, as `(stream, message)` pairs — read the way a consumer of the
    /// group reads it.
    fn group_lines(&self) -> Vec<(String, String)> {
        let (status, body) = self.logs("FilterLogEvents", &json!({ "logGroupName": GROUP }));
        if status != 200 {
            // The group holds no stream until a container's driver opens one, which is the
            // poll's own business rather than a failure of this read.
            return Vec::new();
        }
        body["events"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|event| {
                Some((
                    event["logStreamName"].as_str()?.to_string(),
                    event["message"].as_str()?.to_string(),
                ))
            })
            .collect()
    }

    /// Look again until the group carries a line whose message is EXACTLY `wanted`, and answer the
    /// stream it arrived in.
    fn delivered_stream(&self, case: &str, wanted: &str) -> String {
        let deadline = Instant::now() + POLL_BUDGET;
        loop {
            let lines = self.group_lines();
            if let Some((stream, _)) = lines.iter().find(|(_, message)| message == wanted) {
                return stream.clone();
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected a line {wanted:?} in {GROUP} within {POLL_BUDGET:?}, got \
                 {lines:?}; the log:\n{}",
                self.log()
            );
            std::thread::sleep(LOOK_INTERVAL);
        }
    }

    /// Every task the cluster holds, described — across both desired statuses, because a container
    /// that echoes one line has ended by the time a reader looks, and a task that RAN is still a
    /// task the rule launched.
    fn placed_tasks(&self) -> Vec<Value> {
        let mut tasks: Vec<Value> = Vec::new();
        for desired in ["RUNNING", "STOPPED"] {
            let listed = self.ecs(
                "ListTasks",
                &json!({ "cluster": CLUSTER, "desiredStatus": desired }),
            );
            let arns: Vec<String> = listed["taskArns"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|arn| arn.as_str().map(str::to_string))
                .collect();
            if arns.is_empty() {
                continue;
            }
            let described = self.ecs("DescribeTasks", &json!({ "cluster": CLUSTER, "tasks": arns }));
            tasks.extend(described["tasks"].as_array().into_iter().flatten().cloned());
        }
        tasks
    }

    /// Publish one matching event carrying `token`.
    fn publish(&self, token: &str) {
        let published = self.events(
            "PutEvents",
            &json!({
                "Entries": [{
                    "Source": SOURCE,
                    "DetailType": DETAIL_TYPE,
                    "Detail": json!({ "token": token }).to_string(),
                }],
            }),
        );
        assert_eq!(
            published["FailedEntryCount"],
            json!(0),
            "the event must be accepted, got {published}; the log:\n{}",
            self.log()
        );
    }
}

/// The commands one task's container overrides carry, one list per overridden container.
fn overridden_commands(task: &Value) -> Vec<Vec<String>> {
    task["overrides"]["containerOverrides"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| {
            entry["command"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|word| word.as_str().map(str::to_string))
                .collect()
        })
        .collect()
}

/// Whether `task` was launched by the target of `row`, which its own rendered command says.
fn launched_by(row: &Row, task: &Value) -> bool {
    overridden_commands(task)
        .iter()
        .flatten()
        .any(|word| word.contains(row.marker))
}

/// The ARN of the FAMILY one revision ARN belongs to: the revision ARN without its revision
/// number, which is what a grant scoped to every revision of the family names.
fn family_arn(revision_arn: &str) -> String {
    revision_arn
        .rsplit_once(':')
        .map_or_else(|| revision_arn.to_string(), |(family, _)| family.to_string())
}

#[test]
fn the_pass_role_grant_decides_which_ecs_target_logs_its_task_on_a_started_emulator() {
    let suite = Suite(Started::start("eventbridge-ecs-passrole-logs"));

    // The estate both targets share: the cluster, the group their container delivers into, and
    // the network a client that built none of its own places into.
    let created = suite.ecs("CreateCluster", &json!({ "clusterName": CLUSTER }));
    let cluster_arn = created["cluster"]["clusterArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no cluster ARN in {created}"))
        .to_string();
    let (status, answered) = suite.logs("CreateLogGroup", &json!({ "logGroupName": GROUP }));
    assert_eq!(
        status, 200,
        "CreateLogGroup must answer 200, got {status} with {answered}; the log:\n{}",
        suite.log()
    );
    let network = suite.given_network();

    // The execution role the `awslogs` driver's own calls are made as, carrying AWS's own managed
    // policy for the purpose.
    let execution_role = suite.given_role("startedPassRoleExecution", ECS_TASKS_PRINCIPAL);
    suite.iam(
        "AttachRolePolicy",
        &[
            ("RoleName", "startedPassRoleExecution"),
            ("PolicyArn", EXECUTION_ROLE_POLICY_ARN),
        ],
    );

    // ONE revision for both targets, declaring NO command: what the container runs is the
    // override each target hands over.
    let registered = suite.ecs(
        "RegisterTaskDefinition",
        &json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": execution_role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": GROUP,
                        "awslogs-region": REGION,
                        "awslogs-stream-prefix": STREAM_PREFIX,
                    },
                },
            }],
        }),
    );
    let revision = registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no revision ARN in {registered}"))
        .to_string();

    // The two roles differ in ONE statement, and in nothing else.
    let run_grant = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": [RUN_TASK],
            "Resource": format!("{}:*", family_arn(&revision)),
            "Condition": { "ArnEquals": { CLUSTER_CONDITION_KEY: cluster_arn.as_str() } },
        }],
    });
    let pass_grant = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": [PASS_ROLE],
            "Resource": execution_role.as_str(),
            "Condition": { "StringLike": { PASSED_TO_SERVICE_KEY: ECS_TASKS_PRINCIPAL } },
        }],
    });
    let mut roles: Vec<String> = Vec::new();
    for row in ROWS {
        roles.push(suite.given_role(row.role_name, EVENTS_PRINCIPAL));
        suite.put_role_policy(row.role_name, "run", &run_grant);
        if row.passes_roles {
            suite.put_role_policy(row.role_name, "pass", &pass_grant);
        }
    }

    // Both targets are STORED: the hand-over is decided when the rule fires, not when a target is
    // written.
    suite.events(
        "PutRule",
        &json!({
            "Name": RULE,
            "EventPattern": json!({
                "source": [SOURCE],
                "detail-type": [DETAIL_TYPE],
            })
            .to_string(),
            "State": "ENABLED",
        }),
    );
    let targets: Vec<Value> = ROWS
        .iter()
        .zip(roles.iter())
        .map(|(row, role)| row.target(&cluster_arn, &revision, role, &network))
        .collect();
    let added = suite.events("PutTargets", &json!({ "Rule": RULE, "Targets": targets }));
    assert_eq!(
        added["FailedEntryCount"],
        json!(0),
        "both targets must be stored, got {added}; the log:\n{}",
        suite.log()
    );

    // The control target launched a task that wrote its own line into the group, and a second
    // event launched ANOTHER task — so its line arrived in another stream.
    let control = &ROWS[0];
    suite.publish("t1");
    let first = suite.delivered_stream(control.case, &control.proof_line("t1"));
    suite.publish("t2");
    let second = suite.delivered_stream(control.case, &control.proof_line("t2"));
    assert_ne!(
        first, second,
        "case {:?}: each delivery launches its own task, so each line arrives in its own stream, \
         got {first:?} twice",
        control.case
    );

    // The gated target launched NOTHING for either event: no line of its marker, and no task.
    let gated = &ROWS[1];
    let lines = suite.group_lines();
    assert!(
        !lines
            .iter()
            .any(|(_, message)| message.contains(gated.marker)),
        "case {:?}: no line of {:?} may reach {GROUP} before the grant, got {lines:?}",
        gated.case,
        gated.marker
    );
    let tasks = suite.placed_tasks();
    let gated_tasks: Vec<&Value> = tasks.iter().filter(|task| launched_by(gated, task)).collect();
    assert!(
        gated_tasks.is_empty(),
        "case {:?}: no task may be placed for the gated target before the grant, got \
         {gated_tasks:?}",
        gated.case
    );
    let control_tasks = tasks.iter().filter(|task| launched_by(control, task)).count();
    assert_eq!(
        control_tasks, 2,
        "case {:?}: the two events must have launched one task each, got {control_tasks}",
        control.case
    );

    // Granting exactly the missing statement makes the SAME target launch for the next event, and
    // only for it: no pre-repair token is launched retroactively.
    suite.put_role_policy(gated.role_name, "pass", &pass_grant);
    suite.publish("t3");
    suite.delivered_stream(gated.case, &gated.proof_line("t3"));
    let repaired: Vec<Vec<Vec<String>>> = suite
        .placed_tasks()
        .iter()
        .filter(|task| launched_by(gated, task))
        .map(overridden_commands)
        .collect();
    assert_eq!(
        repaired,
        vec![vec![gated.rendered_command("t3")]],
        "case {:?}: exactly the post-repair event must have launched one task, carrying the \
         command its own input rendered",
        gated.case
    );
}
