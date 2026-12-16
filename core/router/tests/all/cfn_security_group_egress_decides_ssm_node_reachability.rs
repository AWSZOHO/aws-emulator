// SPDX-License-Identifier: CC0-1.0

//! Whether a CloudFormation-deployed managed node still REACHES Systems Manager after a stack
//! update rewrites the outbound rules of the security group its instance runs in.
//!
//! RULE under test: the SSM Agent registers and goes on reporting itself by CALLING Systems
//! Manager over HTTPS, so whether a node is reachable is decided by whether the instance's
//! CURRENT security groups let an outbound TCP flow to port 443 out — the one reading Amazon
//! EC2 makes of its own rules. Three things follow, and they are what this suite pins over the
//! assembled emulator. A revision of an `AWS::EC2::SecurityGroup`'s `SecurityGroupEgress` is
//! applied in place to the group the stack created, so the rules in force after
//! `UPDATE_COMPLETE` are the ones the revision declares. `DescribeInstanceInformation` reports
//! `PingStatus` `Online` for a node exactly while those rules admit that flow — and a node they
//! stop admitting is not reported `Online`, whether the agent's last ping was lost
//! (`ConnectionLost`) or the machine was restarted and never registered again. And a command
//! addressed to a node that is not reporting is refused at `SendCommand` with
//! `InvalidInstanceId` ("SSM Agent isn't running … the managed node isn't in a valid state"),
//! while a node of the same stack whose group was untouched goes on taking commands. The
//! decision is re-made on every read, so restoring the rule makes the identical command serve
//! again — which is what proves the egress rule, rather than an unrelated fluke, was the cause.
//!
//! This suite drives the assembled router, because the decision is derived across four services
//! that each own part of the evidence: CloudFormation deploys and then revises the template,
//! IAM holds the role and the instance profile that let the agent register at all, Amazon EC2
//! holds the instances and the group rules, and Systems Manager reports the node and takes the
//! command. Nothing reaches into a state struct; every fact is written and read through the
//! service that owns it.
//!
//! The rows of the first test differ along what the rule generalises over — which outbound
//! rules the revision declares: a single port that is not the agent's, a port RANGE stopping
//! one port below it, that range widened to cover it, the agent's port named exactly beside
//! another, another protocol on that port, and every protocol — and each row is judged against
//! the untouched control node of the same stack, so a deployment that broke every node's
//! reachability fails its row too.
//!
//! Nothing here waits a fixed time: every span crossed — the stack's provisioning, Amazon EC2's
//! moves between `running` and `stopped`, and the registration — is a stored due instant, so a
//! case LOOKS AGAIN until the condition holds or [`DEADLINE`] passes, and no assertion is made
//! about elapsed time.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The form encoder and the XML readers an awsQuery/ec2Query suite needs live ONCE in the test
// crate, in `query_wire`.
use crate::query_wire::{
    block_of, elements, form_encode, items_of, members_of, opt_element, outputs_of,
};

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The EC2 API version a client sends in an ec2Query body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The CloudFormation API version a client sends in an awsQuery body.
const CFN_API_VERSION: &str = "2010-05-15";

/// How long a case is given for a condition another component's clock owes.
///
/// Generous on purpose: each span is a stored due instant and nothing sleeps for one, so a case
/// looks again until the condition holds. All this bound is for is that a move that never comes
/// fails instead of hanging; nothing asserts on elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one look-again cycle pauses before reading again. Not a bound on anything.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The AWS-managed policy a client attaches to an instance profile's role to let the agent
/// register its node.
const SSM_CORE_POLICY: &str = "arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore";

/// The image the stack's instances are launched from, resolved before the deploy the way a
/// client resolves one: the current Amazon Linux 2023 image, whose guest carries the agent.
const AL2023_NAME_PATTERN: &str = "al2023-ami-2023*x86_64";

/// The `PingStatus` of a node whose agent is reaching the service, and the one a node that has
/// registered reports while it is not.
const ONLINE: &str = "Online";
const CONNECTION_LOST: &str = "ConnectionLost";

/// The instance state a client's `instance_running` waiter waits for, and the one its
/// `instance_stopped` waiter does.
const RUNNING: &str = "running";
const STOPPED: &str = "stopped";

/// Where every rule below sends its traffic: every IPv4 address, which is what the outbound
/// rule a new group carries names ("a security group has an outbound rule that allows all
/// outbound traffic", Amazon VPC User Guide).
const ALL_IPV4: &str = "0.0.0.0/0";

/// The protocol value that stands for every protocol: "use `-1` to specify all protocols"
/// (`smithy_query(query="shape",shape="IpPermission")`, member `IpProtocol`).
const ALL_PROTOCOLS: &str = "-1";

/// The document Run Command sends to both nodes, which is AWS's own shell-script document.
const SHELL_DOCUMENT: &str = "AWS-RunShellScript";

/// What the probe script writes, which is what a client reads back out of the invocation.
const PROBE_MARKER: &str = "quarantine-probe";

/// The `CommandInvocationStatus` of an invocation whose plugin exited zero.
const SUCCESS: &str = "Success";

/// The statuses a command invocation is finished in: "this is a terminal state"
/// (`smithy_query(query="shape",shape="CommandInvocation")`, member `StatusDetails`).
const TERMINAL_STATUSES: &[&str] = &["Success", "Failed", "TimedOut", "Cancelled"];

/// The refusal a send to a node that is not reporting carries.
const INVALID_INSTANCE_ID: &str = "InvalidInstanceId";

/// The sentence Systems Manager words that refusal with: fixed text around the ids of the named
/// nodes that cannot take the command and the account those ids were resolved in, so a client can
/// attribute the refusal to a resource. Written out here rather than read off the service, so a
/// wrong wording there cannot make this suite pass.
fn not_in_a_valid_state(node_ids: &[&str]) -> String {
    format!(
        "Instances [[{}]] not in a valid state for account {}",
        node_ids.join(", "),
        engine::emulator_account_id()
    )
}

/// The logical ids the template declares.
const ROLE_LOGICAL: &str = "NodeRole";
const PROFILE_LOGICAL: &str = "NodeProfile";
const CONTROL_GROUP_LOGICAL: &str = "ControlGroup";
const TARGET_GROUP_LOGICAL: &str = "TargetGroup";
const CONTROL_LOGICAL: &str = "Control";
const TARGET_LOGICAL: &str = "Target";

/// The emulator this suite drives: the four services that own the evidence, mounted on ONE
/// engine exactly as `core/router/src/lib.rs` mounts them.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not what this suite is about; the router still reads the SigV4
        // credential scope, which is where each call's Region comes from.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// One request at `signing_name`'s endpoint, as `(status, body)`.
    async fn send(
        &self,
        signing_name: &str,
        content_type: &str,
        target: Option<&str>,
        body: String,
    ) -> (u16, String) {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let mut builder = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/"))
            .header("host", host)
            .header("content-type", content_type)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                     aws4_request, SignedHeaders=host, Signature=deadbeef"
                ),
            );
        if let Some(target) = target {
            builder = builder.header("x-amz-target", target);
        }
        let request = builder
            .body(bytes::Bytes::from(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (
            status,
            String::from_utf8_lossy(response.body()).to_string(),
        )
    }

    /// A form body carrying `action`, `version` and the parameters as written.
    fn form_body(action: &str, version: &str, parameters: &[(&str, &str)]) -> String {
        let mut body = format!("Action={action}&Version={version}");
        for (name, value) in parameters {
            body.push('&');
            body.push_str(&form_encode(name));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        body
    }

    /// One awsQuery CloudFormation action.
    async fn cloudformation(&self, action: &str, members: &[(&str, &str)]) -> (u16, String) {
        self.send(
            "cloudformation",
            "application/x-www-form-urlencoded",
            None,
            Self::form_body(action, CFN_API_VERSION, members),
        )
        .await
    }

    /// One CloudFormation action that must be served, as its XML body.
    async fn cloudformation_ok(
        &self,
        case: &str,
        action: &str,
        members: &[(&str, &str)],
    ) -> String {
        let (status, body) = self.cloudformation(action, members).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CloudFormation {action} must be served, got {status} with {body}"
        );
        body
    }

    /// One ec2Query action of Amazon EC2 that must be served, as its XML body.
    async fn ec2_ok(&self, case: &str, action: &str, parameters: &[(&str, &str)]) -> String {
        let (status, body) = self
            .send(
                "ec2",
                "application/x-www-form-urlencoded",
                None,
                Self::form_body(action, EC2_API_VERSION, parameters),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: Amazon EC2 {action} must be served, got {status} with {body}"
        );
        body
    }

    /// One Systems Manager operation over its awsJson1_1 wire, as `(status, parsed body)`.
    async fn ssm(&self, operation: &str, body: &Value) -> (u16, Value) {
        let (status, text) = self
            .send(
                "ssm",
                "application/x-amz-json-1.1",
                Some(&format!("AmazonSSM.{operation}")),
                body.to_string(),
            )
            .await;
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    /// One Systems Manager operation that must be served, as its parsed body.
    async fn ssm_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self.ssm(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: Systems Manager {operation} must be served, got {status} with \
             {parsed}"
        );
        parsed
    }
}

/// One outbound rule as a template's `SecurityGroupEgress` entry states it (source: the
/// `Egress` property type of `AWS::EC2::SecurityGroup` in AWS's resource and property
/// reference, whose members are `AuthorizeSecurityGroupEgress`'s own).
fn egress(protocol: &str, ports: Option<(u16, u16)>) -> Value {
    let mut entry = json!({ "IpProtocol": protocol, "CidrIp": ALL_IPV4 });
    if let Some((from, to)) = ports {
        entry["FromPort"] = json!(from);
        entry["ToPort"] = json!(to);
    }
    entry
}

/// The outbound rules a group that lets everything out carries.
fn unrestricted_egress() -> Value {
    json!([egress(ALL_PROTOCOLS, None)])
}

/// The template the suite deploys: the role an agent registers with, the instance profile
/// carrying it, one security group per instance, and the two instances — a CONTROL whose group
/// is never revised, and a TARGET whose group carries `target_egress`.
///
/// `target_egress` is `None` for a declaration that states NO outbound rules at all, which is
/// the group Amazon EC2 leaves carrying its own all-traffic rule.
fn template(image_id: &str, target_egress: Option<&Value>) -> String {
    let instance = |profile_group: &str| {
        json!({
            "Type": "AWS::EC2::Instance",
            "Properties": {
                "ImageId": image_id,
                "InstanceType": "t3.micro",
                "IamInstanceProfile": { "Ref": PROFILE_LOGICAL },
                "SecurityGroupIds": [ { "Ref": profile_group } ],
            },
        })
    };
    let mut target_group = json!({
        "Type": "AWS::EC2::SecurityGroup",
        "Properties": { "GroupDescription": "the quarantined node" },
    });
    if let Some(declared) = target_egress {
        target_group["Properties"]["SecurityGroupEgress"] = declared.clone();
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            ROLE_LOGICAL: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [ {
                            "Effect": "Allow",
                            "Principal": { "Service": "ec2.amazonaws.com" },
                            "Action": "sts:AssumeRole",
                        } ],
                    },
                    "ManagedPolicyArns": [ SSM_CORE_POLICY ],
                },
            },
            PROFILE_LOGICAL: {
                "Type": "AWS::IAM::InstanceProfile",
                "Properties": { "Roles": [ { "Ref": ROLE_LOGICAL } ] },
            },
            CONTROL_GROUP_LOGICAL: {
                "Type": "AWS::EC2::SecurityGroup",
                "Properties": {
                    "GroupDescription": "the control node",
                    "SecurityGroupEgress": unrestricted_egress(),
                },
            },
            TARGET_GROUP_LOGICAL: target_group,
            CONTROL_LOGICAL: instance(CONTROL_GROUP_LOGICAL),
            TARGET_LOGICAL: instance(TARGET_GROUP_LOGICAL),
        },
        "Outputs": {
            "ControlId": { "Value": { "Ref": CONTROL_LOGICAL } },
            "TargetId": { "Value": { "Ref": TARGET_LOGICAL } },
            "TargetGroupId": { "Value": { "Ref": TARGET_GROUP_LOGICAL } },
        },
    })
    .to_string()
}

/// The published AMI whose name matches `pattern`, resolved the way a client resolves one
/// before a launch.
async fn image_id(emulator: &Emulator, case: &str) -> String {
    let body = emulator
        .ec2_ok(
            case,
            "DescribeImages",
            &[
                ("Owner.1", "amazon"),
                ("Filter.1.Name", "name"),
                ("Filter.1.Value.1", AL2023_NAME_PATTERN),
                ("Filter.2.Name", "state"),
                ("Filter.2.Value.1", "available"),
            ],
        )
        .await;
    elements(&body, "imageId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: no current AMI matches {AL2023_NAME_PATTERN:?}"))
}

/// Deploy `body` through `action` and look again until the stack reaches a terminal status,
/// which must be `expected`; answer its outputs.
async fn deploy(
    emulator: &Emulator,
    case: &str,
    stack: &str,
    action: &str,
    body: &str,
    expected: &str,
) -> BTreeMap<String, String> {
    emulator
        .cloudformation_ok(
            case,
            action,
            &[
                ("StackName", stack),
                ("TemplateBody", body),
                // The template declares an IAM role and an instance profile, which
                // CloudFormation creates only under an acknowledgement.
                ("Capabilities.member.1", "CAPABILITY_IAM"),
            ],
        )
        .await;
    let until = Instant::now() + DEADLINE;
    loop {
        let described = emulator
            .cloudformation_ok(case, "DescribeStacks", &[("StackName", stack)])
            .await;
        let reported = elements(&described, "StackStatus")
            .first()
            .cloned()
            .unwrap_or_default();
        if !reported.ends_with("_IN_PROGRESS") {
            let events = emulator
                .cloudformation_ok(case, "DescribeStackEvents", &[("StackName", stack)])
                .await;
            assert_eq!(
                reported, expected,
                "case {case:?}: the stack must reach {expected}, got {reported}; what failed was \
                 {:?}",
                failures(&events)
            );
            return outputs_of(&described);
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: the stack must reach a terminal status, and it reported {reported}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// What a stack event says FAILED: the resource and the reason its own provider reported, for
/// the one assertion a stack that did not settle as expected has to name.
fn failures(events: &str) -> Vec<(String, String)> {
    members_of(events)
        .into_iter()
        .filter(|event| {
            elements(event, "ResourceStatus")
                .iter()
                .any(|status| status.ends_with("_FAILED"))
        })
        .filter_map(|event| {
            let logical_id = elements(event, "LogicalResourceId").into_iter().next()?;
            let reason = elements(event, "ResourceStatusReason")
                .into_iter()
                .next()
                .unwrap_or_default();
            Some((logical_id, reason))
        })
        .collect()
}

/// One stack output, or a panic naming what the stack reported.
fn output(outputs: &BTreeMap<String, String>, case: &str, key: &str) -> String {
    outputs
        .get(key)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the stack must report {key}, got {outputs:?}"))
}

/// The `PingStatus` Systems Manager reports for `instance_id`, or `None` when it reports no
/// node for it at all — read through the filter a client narrows the report with.
async fn ping_status(emulator: &Emulator, case: &str, instance_id: &str) -> Option<String> {
    let reported = emulator
        .ssm_ok(
            case,
            "DescribeInstanceInformation",
            &json!({ "Filters": [{ "Key": "InstanceIds", "Values": [instance_id] }] }),
        )
        .await;
    reported["InstanceInformationList"]
        .as_array()
        .and_then(|listed| listed.first())
        .and_then(|node| node["PingStatus"].as_str())
        .map(str::to_string)
}

/// Look at the node's reported ping status until `settled` holds, or [`DEADLINE`] passes.
async fn ping_status_until(
    emulator: &Emulator,
    case: &str,
    instance_id: &str,
    settled: impl Fn(&Option<String>) -> bool,
    waiting_for: &str,
) -> Option<String> {
    let until = Instant::now() + DEADLINE;
    loop {
        let reported = ping_status(emulator, case, instance_id).await;
        if settled(&reported) {
            return reported;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected {waiting_for} for {instance_id} with nothing but the clock \
             running, still {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until Amazon EC2 reports `instance_id` in `state` — the ground truth a client's
/// own waiter gates on.
async fn instance_when(emulator: &Emulator, case: &str, instance_id: &str, state: &str) {
    let until = Instant::now() + DEADLINE;
    loop {
        let described = emulator
            .ec2_ok(case, "DescribeInstances", &[("InstanceId.1", instance_id)])
            .await;
        let reported = block_of(&described, "instanceState")
            .unwrap_or_default()
            .to_string();
        if elements(&reported, "name").iter().any(|name| name == state) {
            return;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected Amazon EC2 to report {instance_id} {state}, got {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The outbound rules Amazon EC2 itself holds for `group_id`, as `protocol from-port:to-port`
/// strings — what the stack update really left on the group.
async fn outbound_rules(emulator: &Emulator, case: &str, group_id: &str) -> Vec<String> {
    let described = emulator
        .ec2_ok(
            case,
            "DescribeSecurityGroupRules",
            &[
                ("Filter.1.Name", "group-id"),
                ("Filter.1.Value.1", group_id),
            ],
        )
        .await;
    items_of_rules(&described)
}

/// The egress rules of a `DescribeSecurityGroupRules` answer, rendered for an assertion.
fn items_of_rules(described: &str) -> Vec<String> {
    items_of(described)
        .into_iter()
        .filter(|item| opt_element(item, "isEgress").as_deref() == Some("true"))
        .map(|item| {
            format!(
                "{} {}:{}",
                opt_element(item, "ipProtocol").unwrap_or_default(),
                opt_element(item, "fromPort").unwrap_or_default(),
                opt_element(item, "toPort").unwrap_or_default()
            )
        })
        .collect()
}

/// One row of the table: the outbound rules a revision declares for the target's group, and
/// whether its agent still reaches Systems Manager under them.
struct Row {
    case: &'static str,
    /// The `SecurityGroupEgress` the revision states.
    egress: Value,
    /// Whether the node is expected to be reported `Online` under them.
    reachable: bool,
}

/// The class the rule covers, as revisions of ONE stack's target group. Each row is an
/// `UpdateStack` whose only change is the outbound rules of that group, so a deployment that
/// applied only the recorded kind of change — or a reachability reading keyed to it — fails a
/// later row.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a single port that is not the agent's",
            egress: json!([egress("tcp", Some((22, 22)))]),
            reachable: false,
        },
        Row {
            case: "a range stopping one port below the agent's",
            egress: json!([egress("tcp", Some((80, 442)))]),
            reachable: false,
        },
        Row {
            case: "that range widened to cover the agent's port",
            egress: json!([egress("tcp", Some((80, 443)))]),
            reachable: true,
        },
        Row {
            case: "another protocol on the agent's port",
            egress: json!([egress("udp", Some((443, 443)))]),
            reachable: false,
        },
        Row {
            case: "the agent's port named exactly, beside another rule",
            egress: json!([
                egress("tcp", Some((22, 22))),
                egress("tcp", Some((443, 443))),
            ]),
            reachable: true,
        },
        Row {
            case: "every protocol, so every port",
            egress: unrestricted_egress(),
            reachable: true,
        },
    ]
}

/// RULE, read from the other end: a group whose declaration states NO outbound rules carries
/// the all-traffic rule Amazon EC2 gives it, so its node reaches the service — and a revision
/// that states outbound rules REPLACES that rule, so a revision naming anything but the agent's
/// flow leaves the node unreachable. This is the form a template takes when it never mentions
/// egress until the change that restricts it.
#[tokio::test]
async fn a_group_declared_without_outbound_rules_loses_the_agents_flow_when_one_is_declared() {
    let stack = "cfn-ssm-egress-default-rule";
    let case = "the group created with no declared outbound rules";
    let emulator = Emulator::new();
    let image = image_id(&emulator, case).await;

    let outputs = deploy(
        &emulator,
        case,
        stack,
        "CreateStack",
        &template(&image, None),
        "CREATE_COMPLETE",
    )
    .await;
    let target = output(&outputs, case, "TargetId");
    let target_group = output(&outputs, case, "TargetGroupId");
    let reported = ping_status_until(
        &emulator,
        case,
        &target,
        |status| status.as_deref() == Some(ONLINE),
        "the node to be reported Online",
    )
    .await;
    assert_eq!(
        reported.as_deref(),
        Some(ONLINE),
        "case {case:?}: a node whose group carries the all-traffic rule must report Online, got \
         {reported:?}"
    );

    let narrowed = json!([egress("tcp", Some((22, 22)))]);
    deploy(
        &emulator,
        case,
        stack,
        "UpdateStack",
        &template(&image, Some(&narrowed)),
        "UPDATE_COMPLETE",
    )
    .await;
    let held = outbound_rules(&emulator, case, &target_group).await;
    assert_eq!(
        held,
        vec!["tcp 22:22".to_string()],
        "case {case:?}: the declared rule must REPLACE the all-traffic rule the group was \
         created with, got {held:?}"
    );
    let blocked = ping_status_until(
        &emulator,
        case,
        &target,
        |status| status.as_deref() != Some(ONLINE),
        "the node to stop being reported Online",
    )
    .await;
    assert_ne!(
        blocked.as_deref(),
        Some(ONLINE),
        "case {case:?}: expected the node not reported Online once only SSH is let out"
    );
}

/// RULE: a stack update's outbound rules decide whether the node it deployed reaches Systems
/// Manager, and the untouched node of the same stack is unaffected.
#[tokio::test]
async fn a_stack_revised_egress_decides_whether_its_node_is_reported_online() {
    let stack = "cfn-ssm-egress-reachability";
    let setup = "the stack's create, with every node reaching the service";
    let emulator = Emulator::new();
    let image = image_id(&emulator, setup).await;

    let outputs = deploy(
        &emulator,
        setup,
        stack,
        "CreateStack",
        &template(&image, Some(&unrestricted_egress())),
        "CREATE_COMPLETE",
    )
    .await;
    let control = output(&outputs, setup, "ControlId");
    let target = output(&outputs, setup, "TargetId");
    let target_group = output(&outputs, setup, "TargetGroupId");

    for node in [&control, &target] {
        let reported = ping_status_until(
            &emulator,
            setup,
            node,
            |status| status.as_deref() == Some(ONLINE),
            "the node to be reported Online",
        )
        .await;
        assert_eq!(
            reported.as_deref(),
            Some(ONLINE),
            "case {setup:?}: every node of the created stack must report Online, and {node} \
             reported {reported:?}"
        );
    }

    for row in rows() {
        deploy(
            &emulator,
            row.case,
            stack,
            "UpdateStack",
            &template(&image, Some(&row.egress)),
            "UPDATE_COMPLETE",
        )
        .await;
        // What the update really left on the group, read from the service that holds the rules:
        // the reachability reading below is only about the node if the rules moved at all.
        let held = outbound_rules(&emulator, row.case, &target_group).await;
        assert_eq!(
            held.len(),
            row.egress.as_array().map(Vec::len).unwrap_or_default(),
            "case {:?}: the group must carry exactly the declared outbound rules, got {held:?}",
            row.case
        );

        let reported = ping_status_until(
            &emulator,
            row.case,
            &target,
            |status| (status.as_deref() == Some(ONLINE)) == row.reachable,
            if row.reachable {
                "the node to be reported Online"
            } else {
                "the node to stop being reported Online"
            },
        )
        .await;
        if row.reachable {
            assert_eq!(
                reported.as_deref(),
                Some(ONLINE),
                "case {:?}: expected the target reported Online, got {reported:?}",
                row.case
            );
        } else {
            assert_ne!(
                reported.as_deref(),
                Some(ONLINE),
                "case {:?}: expected the target not reported Online",
                row.case
            );
        }

        // The control's group was not revised, so the control is reported Online throughout:
        // what the rows change is one node's reachability, not every node's.
        let control_status = ping_status(&emulator, row.case, &control).await;
        assert_eq!(
            control_status.as_deref(),
            Some(ONLINE),
            "case {:?}: the untouched control node must stay Online, got {control_status:?}",
            row.case
        );
    }
}

/// RULE: a node the current rules do not let the agent out of is not reported `Online` after a
/// restart either, and a command addressed to it is refused `InvalidInstanceId` — while the
/// control takes the same command, and restoring the rule makes the target take it again.
#[tokio::test]
async fn a_restarted_node_behind_blocked_egress_takes_no_command_until_the_rule_is_restored() {
    let stack = "cfn-ssm-egress-quarantine";
    let case = "the target restarted with no outbound HTTPS";
    let emulator = Emulator::new();
    let image = image_id(&emulator, case).await;

    let outputs = deploy(
        &emulator,
        case,
        stack,
        "CreateStack",
        &template(&image, Some(&unrestricted_egress())),
        "CREATE_COMPLETE",
    )
    .await;
    let control = output(&outputs, case, "ControlId");
    let target = output(&outputs, case, "TargetId");
    for node in [&control, &target] {
        ping_status_until(
            &emulator,
            case,
            node,
            |status| status.as_deref() == Some(ONLINE),
            "the node to be reported Online",
        )
        .await;
    }

    // The one change: the target's group is revised to let only SSH out.
    deploy(
        &emulator,
        case,
        stack,
        "UpdateStack",
        &template(&image, Some(&json!([egress("tcp", Some((22, 22)))]))),
        "UPDATE_COMPLETE",
    )
    .await;

    // …and the machine is stopped and started, so its agent must open a FRESH connection.
    emulator
        .ec2_ok(case, "StopInstances", &[("InstanceId.1", target.as_str())])
        .await;
    instance_when(&emulator, case, &target, STOPPED).await;
    emulator
        .ec2_ok(case, "StartInstances", &[("InstanceId.1", target.as_str())])
        .await;
    instance_when(&emulator, case, &target, RUNNING).await;

    let reported = ping_status_until(
        &emulator,
        case,
        &target,
        |status| status.as_deref() != Some(ONLINE),
        "the restarted node to stay off Online",
    )
    .await;
    assert_eq!(
        reported.as_deref(),
        Some(CONNECTION_LOST),
        "case {case:?}: a restarted node whose group lets no HTTPS out is the managed node it \
         registered, reported with its connection lost, got {reported:?}"
    );

    // The command the check sends to each node: the control takes it, the target is refused.
    let script = json!({
        "DocumentName": SHELL_DOCUMENT,
        "InstanceIds": [target.clone()],
        "Parameters": { "commands": [format!("echo {PROBE_MARKER}")] },
    });
    let (status, refused) = emulator.ssm("SendCommand", &script).await;
    assert_eq!(
        status, 400,
        "case {case:?}: a send to an unreachable node must be refused, got {status} with \
         {refused}"
    );
    assert!(
        refused["__type"]
            .as_str()
            .unwrap_or_default()
            .ends_with(INVALID_INSTANCE_ID),
        "case {case:?}: expected {INVALID_INSTANCE_ID}, got {refused}"
    );
    assert_eq!(
        refusal_message(&refused),
        Some(not_in_a_valid_state(&[target.as_str()])),
        "case {case:?}: expected the documented sentence, got {refused}"
    );

    let mut to_control = script.clone();
    to_control["InstanceIds"] = json!([control.clone()]);
    let served = emulator.ssm_ok(case, "SendCommand", &to_control).await;
    let on_control = command_id(&served, case);
    // The control's own invocation settles on a terminal status with what its script wrote:
    // the node the stack left alone goes on taking commands and running them.
    let ran = invocation_when_terminal(&emulator, case, &on_control, &control).await;
    assert_eq!(
        ran["Status"].as_str(),
        Some(SUCCESS),
        "case {case:?}: the untouched control node must run the command to Success, got {ran}"
    );
    assert!(
        ran["StandardOutputContent"]
            .as_str()
            .unwrap_or_default()
            .contains(PROBE_MARKER),
        "case {case:?}: the control's invocation must carry what its script wrote, got {ran}"
    );

    // And back: the identical send is served once the stack restores the rule, which is what
    // proves the outbound rule was what withheld it.
    deploy(
        &emulator,
        case,
        stack,
        "UpdateStack",
        &template(&image, Some(&unrestricted_egress())),
        "UPDATE_COMPLETE",
    )
    .await;
    let again = ping_status_until(
        &emulator,
        case,
        &target,
        |status| status.as_deref() == Some(ONLINE),
        "the node to be reported Online again",
    )
    .await;
    assert_eq!(
        again.as_deref(),
        Some(ONLINE),
        "case {case:?}: expected the target reported Online again, got {again:?}"
    );
    let served = emulator.ssm_ok(case, "SendCommand", &script).await;
    let on_target = command_id(&served, case);
    let ran = invocation_when_terminal(&emulator, case, &on_target, &target).await;
    assert_eq!(
        ran["Status"].as_str(),
        Some(SUCCESS),
        "case {case:?}: the identical send must run to Success once egress is restored, got {ran}"
    );
    assert!(
        ran["StandardOutputContent"]
            .as_str()
            .unwrap_or_default()
            .contains(PROBE_MARKER),
        "case {case:?}: the restored node's invocation must carry what its script wrote, got \
         {ran}"
    );
}

/// The command id a send that must have been served answers.
fn command_id(served: &Value, case: &str) -> String {
    served["Command"]["CommandId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a served send must mint a command: {served}"))
        .to_string()
}

/// The refusal sentence of a failure body, whichever casing the wire carries the member in.
fn refusal_message(body: &Value) -> Option<String> {
    body["Message"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .map(str::to_string)
}

/// Look again until the node's invocation of `command_id` reports a TERMINAL status, or
/// [`DEADLINE`] passes — the read a client polls a command's outcome through.
async fn invocation_when_terminal(
    emulator: &Emulator,
    case: &str,
    command_id: &str,
    instance_id: &str,
) -> Value {
    let until = Instant::now() + DEADLINE;
    loop {
        let (status, reported) = emulator
            .ssm(
                "GetCommandInvocation",
                &json!({ "CommandId": command_id, "InstanceId": instance_id }),
            )
            .await;
        if status == 200
            && reported["Status"]
                .as_str()
                .is_some_and(|reached| TERMINAL_STATUSES.contains(&reached))
        {
            return reported;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected the invocation of {command_id} on {instance_id} to reach a \
             terminal status, got {status} with {reported}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
