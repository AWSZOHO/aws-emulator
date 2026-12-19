// SPDX-License-Identifier: CC0-1.0

//! An EventBridge rule whose ECS targets launch Fargate tasks, driven against the emulator a
//! customer STARTS: the binary on its own port, every call signed the way an SDK signs it.
//!
//! RULE: for each event a rule matches, every one of its targets naming an Amazon ECS cluster
//! is invoked by RUNNING the task its `EcsParameters` describe in that cluster, acting as the
//! role the target names, with what the target asked to RECEIVE carried as the run's
//! `overrides` — so twin targets of ONE rule that run ONE revision each launch their own task,
//! told apart by the override each of them asked for, and each task's elastic network
//! interface holds a public address exactly when its own target asked for one
//! (`AwsVpcConfiguration$assignPublicIp`, whose default is `DISABLED`).
//!
//! The suite drives the STARTED emulator rather than the in-process router because the
//! delivery a rule makes is an in-process call this emulator makes to ITSELF, signed with its
//! own credentials and verified at its own front door: a rule that delivers when the router is
//! dispatched directly, with authentication off and no timers, says nothing about the rule a
//! client's own `PutEvents` fires. Every assertion quotes the emulator's own log, which is
//! where a delivery it could not make says so.
//!
//! The rows differ along what the rule generalises over: what the target's `AssignPublicIp`
//! says (`ENABLED`, `DISABLED`, the member left out), which is also what decides the address
//! its task's interface holds.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::query_wire::{block_of, element, form_encode, opt_element};
use crate::started_emulator::{Started, LOOK_INTERVAL};

/// The Region every call below is signed for, and so the Region of every resource it makes.
const REGION: &str = "us-west-2";

/// The EC2 API version an ec2Query body declares.
const EC2_API_VERSION: &str = "2016-11-15";

/// The IAM API version an awsQuery body declares.
const IAM_API_VERSION: &str = "2010-05-08";

/// The cluster the targets run their tasks in, and the one container of the revision they run.
const CLUSTER: &str = "started-ebecs";
const CONTAINER: &str = "app";

/// The image that container starts from. Nothing is fetched from it; the reference only has to
/// name a registry a placement could have a path to.
const IMAGE: &str = "public.ecr.aws/docker/library/nginx:alpine";

/// The service principals: the one EventBridge assumes a target's role as, and the one Amazon
/// ECS assumes a task's role as.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";
const ECS_TASKS_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";

/// The actions the target's role is granted: the run itself, and the hand-over of the role the
/// task assumes.
const RUN_TASK: &str = "ecs:RunTask";
const PASS_ROLE: &str = "iam:PassRole";

/// `Task$launchType` every target asks for, and the platform version it names: "If one isn't
/// specified, the LATEST platform version is used" (`EcsParameters$PlatformVersion`).
const FARGATE: &str = "FARGATE";
const PLATFORM_VERSION_LATEST: &str = "LATEST";

/// The environment variable each target's override marks its own run with: the targets run ONE
/// revision, so the override is the only thing telling the task one of them launched from the
/// tasks its twins launched.
const MARKER_VARIABLE: &str = "SIM2REAL_TARGET";

/// `Task$lastStatus` of a task whose containers are up — "the last known status for the task"
/// (`smithy_query(query="doc", shape="Task", member="lastStatus")`).
const TASK_RUNNING: &str = "RUNNING";

/// `Attachment$type` of the interface an `awsvpc` task is allocated, the `Attachment$status` of
/// one that is in place, and the `Attachment$details` entry naming the interface itself.
const ELASTIC_NETWORK_INTERFACE: &str = "ElasticNetworkInterface";
const ATTACHMENT_ATTACHED: &str = "ATTACHED";
const NETWORK_INTERFACE_ID_DETAIL: &str = "networkInterfaceId";

/// How long a poll keeps looking. Generous: every transition a launched task makes is owed by
/// the clock, and this suite runs beside every other test of the workspace.
const POLL_BUDGET: Duration = Duration::from_secs(120);

/// One row of the table: ONE target of the rule, and what the interface of the task it launches
/// must then hold.
struct Row {
    case: &'static str,
    /// `Target$Id`, this target's own within the rule.
    target_id: &'static str,
    /// What this target's override sets [`MARKER_VARIABLE`] to, which is how the task it
    /// launched is told from its twins'.
    marker: &'static str,
    /// The `AssignPublicIp` the target names, or `None` when it leaves the member out.
    assign_public_ip: Option<&'static str>,
    /// Whether the interface of the task it launches must hold a public address, which is
    /// also what decides whether its container's image can be fetched at all: an interface in
    /// a subnet routed to an internet gateway carries traffic only for a task that holds a
    /// public address of its own.
    public_address: bool,
}

/// The rows: the two twins of the differential and a third leaving `AssignPublicIp` out, whose
/// default the member's own doc fixes at `DISABLED`.
const ROWS: &[Row] = &[
    Row {
        case: "the target asking for a public address",
        target_id: "public",
        marker: "public",
        assign_public_ip: Some("ENABLED"),
        public_address: true,
    },
    Row {
        case: "its twin asking for none",
        target_id: "private",
        marker: "private",
        assign_public_ip: Some("DISABLED"),
        public_address: false,
    },
    Row {
        case: "a twin leaving AssignPublicIp out",
        target_id: "omitted",
        marker: "omitted",
        assign_public_ip: None,
        public_address: false,
    },
];

impl Row {
    /// The override document this target hands over: the marker alone, so the container runs
    /// the command its revision registered.
    fn override_document(&self) -> Value {
        json!({
            "containerOverrides": [{
                "name": CONTAINER,
                "environment": [{ "name": MARKER_VARIABLE, "value": self.marker }],
            }],
        })
    }

    /// The target this row writes: the shared revision, the shared network, its own constant
    /// `Input`, and only the network members it names.
    fn target(&self, cluster_arn: &str, task_definition: &str, role: &str, network: &Network) -> Value {
        let mut awsvpc = json!({
            "Subnets": [network.subnet.as_str()],
            "SecurityGroups": [network.security_group.as_str()],
        });
        if let Some(assign) = self.assign_public_ip {
            awsvpc["AssignPublicIp"] = json!(assign);
        }
        json!({
            "Id": self.target_id,
            "Arn": cluster_arn,
            "RoleArn": role,
            "Input": self.override_document().to_string(),
            "EcsParameters": {
                "TaskDefinitionArn": task_definition,
                "TaskCount": 1,
                "LaunchType": FARGATE,
                "PlatformVersion": PLATFORM_VERSION_LATEST,
                "NetworkConfiguration": { "awsvpcConfiguration": awsvpc },
            },
        })
    }
}

/// The network the targets place into: one subnet of the network the account has held since it
/// existed and one security group of that same VPC, which is what a client that builds no
/// network of its own names.
struct Network {
    subnet: String,
    security_group: String,
}

/// This suite's own calls on the emulator the shared harness started
/// ([`crate::started_emulator::Started`], which spawns the binary, reads back the files it
/// publishes and signs each request).
struct Suite(Started);

impl ::std::ops::Deref for Suite {
    type Target = Started;

    fn deref(&self) -> &Started {
        &self.0
    }
}

impl Suite {
    /// One signed call, answered with its status and body text.
    fn call(
        &self,
        signing_name: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> (u16, String) {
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

    /// One form-encoded query call, which must answer 200, as its XML body.
    fn query(&self, signing_name: &str, action: &str, version: &str, members: &[(&str, &str)]) -> String {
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

    /// Create a role trusting `principal` with the inline document `document`, and answer the
    /// ARN IAM minted for it.
    fn given_role(&self, name: &str, principal: &str, document: &Value) -> String {
        let trust = json!({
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
        self.iam(
            "PutRolePolicy",
            &[
                ("RoleName", name),
                ("PolicyName", "granted"),
                ("PolicyDocument", document.to_string().as_str()),
            ],
        );
        element(&created, "Arn")
    }

    /// Every task of the cluster the rule launched, by the marker its overrides carry.
    fn marked_tasks(&self) -> Vec<(String, Value)> {
        let mut marked: Vec<(String, Value)> = Vec::new();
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
            let described = self.ecs(
                "DescribeTasks",
                &json!({ "cluster": CLUSTER, "tasks": arns }),
            );
            for task in described["tasks"].as_array().into_iter().flatten() {
                if let Some(marker) = marker_of(task) {
                    marked.push((marker, task.clone()));
                }
            }
        }
        marked
    }
}

/// What [`MARKER_VARIABLE`] is set to in the overrides `task` runs under, and `None` for a task
/// no override marked.
fn marker_of(task: &Value) -> Option<String> {
    task["overrides"]["containerOverrides"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["environment"].as_array())
        .flatten()
        .find(|pair| pair["name"].as_str() == Some(MARKER_VARIABLE))
        .and_then(|pair| pair["value"].as_str().map(str::to_string))
}

/// The interface the task's `ElasticNetworkInterface` attachment names, or `None` while Amazon
/// ECS has not attached one yet.
fn attached_interface(task: &Value) -> Option<String> {
    task["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|attachment| {
            attachment["type"].as_str() == Some(ELASTIC_NETWORK_INTERFACE)
                && attachment["status"].as_str() == Some(ATTACHMENT_ATTACHED)
        })
        .filter_map(|attachment| attachment["details"].as_array())
        .flatten()
        .find(|detail| detail["name"].as_str() == Some(NETWORK_INTERFACE_ID_DETAIL))
        .and_then(|detail| detail["value"].as_str().map(str::to_string))
}

/// Whether `address` is a public IPv4 address — one reachable from the internet, as opposed to
/// an address out of a private or otherwise non-routable block.
fn globally_routable(address: &str) -> bool {
    let Ok(parsed) = address.parse::<std::net::Ipv4Addr>() else {
        return false;
    };
    let [first, second, ..] = parsed.octets();
    !(parsed.is_private()
        || parsed.is_loopback()
        || parsed.is_link_local()
        || parsed.is_unspecified()
        || parsed.is_broadcast()
        || parsed.is_documentation()
        || parsed.is_multicast()
        // The shared address space carriers put behind their own NAT (RFC 6598), and the
        // reserved space above the multicast range.
        || (first == 100 && (64..128).contains(&second))
        || first >= 240)
}

#[test]
fn an_ecs_rule_targets_launch_the_tasks_their_overrides_mark_on_a_started_emulator() {
    let suite = Suite(Started::start("eventbridge-ecs-target"));

    // The estate: the cluster the targets run in, the network a client that built none of its
    // own places into, the role the task assumes and the role EventBridge acts as.
    let created = suite.ecs("CreateCluster", &json!({ "clusterName": CLUSTER }));
    let cluster_arn = created["cluster"]["clusterArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no cluster ARN in {created}"))
        .to_string();
    let subnets = suite.ec2("DescribeSubnets", &[]);
    let network = Network {
        subnet: element(&subnets, "subnetId"),
        security_group: element(
            &suite.ec2(
                "CreateSecurityGroup",
                &[
                    ("GroupName", "started-ebecs"),
                    ("GroupDescription", "the group a launched task runs under"),
                    ("VpcId", element(&subnets, "vpcId").as_str()),
                ],
            ),
            "groupId",
        ),
    };
    let task_role = suite.given_role(
        "startedEbecsTask",
        ECS_TASKS_PRINCIPAL,
        &json!({ "Version": "2012-10-17", "Statement": [] }),
    );
    let role = suite.given_role(
        "startedEbecsEvents",
        EVENTS_PRINCIPAL,
        &json!({
            "Version": "2012-10-17",
            "Statement": [
                { "Effect": "Allow", "Action": [RUN_TASK], "Resource": "*" },
                { "Effect": "Allow", "Action": [PASS_ROLE], "Resource": task_role },
            ],
        }),
    );

    // ONE revision for every target, so nothing but the override each target asked for tells
    // the task it launched from its twins'.
    let registered = suite.ecs(
        "RegisterTaskDefinition",
        &json!({
            "family": "startedebecs",
            "cpu": "256",
            "memory": "512",
            "networkMode": "awsvpc",
            "requiresCompatibilities": [FARGATE],
            "taskRoleArn": task_role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
            }],
        }),
    );
    let task_definition = registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no revision ARN in {registered}"))
        .to_string();

    let source = "suite.startedebecs";
    suite.events(
        "PutRule",
        &json!({
            "Name": "started-ebecs",
            "EventPattern": json!({ "source": [source] }).to_string(),
            "State": "ENABLED",
        }),
    );
    let targets: Vec<Value> = ROWS
        .iter()
        .map(|row| row.target(&cluster_arn, &task_definition, &role, &network))
        .collect();
    let added = suite.events(
        "PutTargets",
        &json!({ "Rule": "started-ebecs", "Targets": targets }),
    );
    assert_eq!(
        added["FailedEntryCount"],
        json!(0),
        "every target must be stored, got {added}; the log:\n{}",
        suite.log()
    );
    let published = suite.events(
        "PutEvents",
        &json!({
            "Entries": [{
                "Source": source,
                "DetailType": "deploy",
                "Detail": "{}",
            }],
        }),
    );
    assert_eq!(
        published["FailedEntryCount"],
        json!(0),
        "the event must be accepted, got {published}; the log:\n{}",
        suite.log()
    );

    // Every target launched its own task, told from its twins' by the override it asked for.
    let wanted: Vec<&str> = ROWS.iter().map(|row| row.marker).collect();
    let deadline = Instant::now() + POLL_BUDGET;
    let marked = loop {
        let marked = suite.marked_tasks();
        if wanted
            .iter()
            .all(|marker| marked.iter().any(|(held, _)| held == marker))
        {
            break marked;
        }
        assert!(
            Instant::now() < deadline,
            "within {POLL_BUDGET:?} the rule must launch one task per target, carrying {wanted:?}; \
             the markers seen were {:?}; the log:\n{}",
            marked.iter().map(|(marker, _)| marker).collect::<Vec<_>>(),
            suite.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    };

    for row in ROWS {
        let case = row.case;
        let found: Vec<&(String, Value)> = marked
            .iter()
            .filter(|(marker, _)| marker == row.marker)
            .collect();
        assert_eq!(
            found.len(),
            1,
            "case {case:?}: expected exactly one task carrying {MARKER_VARIABLE}={:?}, got {:?}; \
             the log:\n{}",
            row.marker,
            marked.iter().map(|(marker, _)| marker).collect::<Vec<_>>(),
            suite.log()
        );
        let arn = found[0].1["taskArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no task ARN in {}", found[0].1))
            .to_string();

        // The interface Amazon ECS allocates the task is in place: the attachment reaches
        // ATTACHED and names the interface, whatever the task's containers then do.
        let deadline = Instant::now() + POLL_BUDGET;
        let interface_id = loop {
            let described = suite.ecs(
                "DescribeTasks",
                &json!({ "cluster": CLUSTER, "tasks": [arn.as_str()] }),
            );
            let task = described["tasks"][0].clone();
            if let Some(interface_id) = attached_interface(&task) {
                break interface_id;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: within {POLL_BUDGET:?} the launched task must report an \
                 {ATTACHMENT_ATTACHED} {ELASTIC_NETWORK_INTERFACE}, got {task}; the log:\n{}",
                suite.log()
            );
            std::thread::sleep(LOOK_INTERVAL);
        };

        // A task that holds a public address of its own reaches the registry its image is held
        // in through the gateway its subnet is routed to, so it COMES UP: the launch an event
        // made is work a client can wait for, not a record that stops.
        if row.public_address {
            let deadline = Instant::now() + POLL_BUDGET;
            loop {
                let described = suite.ecs(
                    "DescribeTasks",
                    &json!({ "cluster": CLUSTER, "tasks": [arn.as_str()] }),
                );
                let task = described["tasks"][0].clone();
                if task["lastStatus"].as_str() == Some(TASK_RUNNING) {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: within {POLL_BUDGET:?} the launched task must reach \
                     {TASK_RUNNING}, got {task}; the log:\n{}",
                    suite.log()
                );
                std::thread::sleep(LOOK_INTERVAL);
            }
        }

        // And that interface is Amazon EC2's own, in the subnet the target named, holding a
        // public address exactly when THIS target asked for one.
        let body = suite.ec2(
            "DescribeNetworkInterfaces",
            &[("NetworkInterfaceId.1", interface_id.as_str())],
        );
        let item = block_of(&body, "networkInterfaceSet").unwrap_or_else(|| {
            panic!("case {case:?}: no <networkInterfaceSet> for {interface_id} in {body}")
        });
        // The interface's OWN members are read past the attachment block, which carries members
        // of those names too; the association the public address sits in is read off the whole
        // item.
        let own = item
            .split_once("</attachment>")
            .map_or(item, |(_, rest)| rest);
        assert_eq!(
            opt_element(own, "subnetId").as_deref(),
            Some(network.subnet.as_str()),
            "case {case:?}: the interface sits in the subnet the target named, got {item}"
        );
        let public_ip = opt_element(item, "publicIp");
        assert_eq!(
            public_ip.is_some(),
            row.public_address,
            "case {case:?}: a public address is held exactly when the target asked for one \
             (AssignPublicIp {:?}), got {public_ip:?}",
            row.assign_public_ip
        );
        if let Some(address) = public_ip.as_deref() {
            assert!(
                globally_routable(address),
                "case {case:?}: expected a public IPv4 address reachable from the internet, got \
                 {address:?}"
            );
        }
    }
}
