// SPDX-License-Identifier: CC0-1.0

//! What a managed node's security groups bear on what Systems Manager can DO with that node —
//! report it, run a script in its guest, open a session to it — driven end to end with Systems
//! Manager, Amazon EC2 and IAM on one engine ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test: Systems Manager reaches a node only through the connection the AGENT INSIDE
//! ITS GUEST opens OUTBOUND to the service ("make sure that the security group … allows HTTPS
//! (port 443) outbound traffic to the Systems Manager endpoints"), and a security group filters
//! the two directions by separate rules, so what a node's groups admit INBOUND bears on nothing
//! this service does with it: whatever inbound rules it carries, the node is reported as the
//! machine Amazon EC2 holds, a Run Command invocation of it is performed in that guest and read
//! back terminal with the guest's own output, and a Session Manager channel opens to it and then
//! terminates. The other half of the same rule is that the OUTBOUND call is the one that
//! decides: an instance whose group admits every packet inbound and nothing outbound is no
//! managed node at all, so each of those calls is refused for it as for a target this endpoint
//! holds nothing for — `InvalidInstanceId` for the send, `TargetNotConnected` for the start.
//!
//! The rows span what the rule generalises over: which inbound rules the node's own group
//! carries (none at all, the remote-login port from the internet, the agent's own protocol and
//! port alone, every protocol) and, in the second case, which direction a group that admits
//! traffic one way only leaves open.
//!
//! Every call goes through the front door — `awsJson1_1` for Systems Manager, an `ec2Query` form
//! POST for Amazon EC2, an `awsQuery` form POST for IAM — so each fact is written and read
//! through the service that owns it; nothing is seeded into a store. Nothing waits a fixed time:
//! the registration span and the invocation's move off `Pending` are stored due instants, which
//! a case moves the way this crate's other clock-owed suites do
//! ([`Emulator::launched_ago`], [`finish_due`]), and the invocation is then LOOKED AT again
//! until it is terminal.

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::parameter_store::error_code;
use super::run_command_in_the_guest::{finish_due, finished, send};

/// The instance type every case launches, so the rows differ in what the rule is about rather
/// than in the hardware.
const INSTANCE_TYPE: &str = "t3.micro";

/// The address a node's own metadata service is published at, which is what the script below
/// reads the machine's identity from — a fact of THAT guest, so each row's output is its own.
const METADATA_ADDRESS: &str = "169.254.169.254";

/// The `IpProtocol` value that stands for every protocol, and so for every port: "use `-1` to
/// specify all protocols" (`IpPermission$IpProtocol`).
const EVERY_PROTOCOL: &str = "-1";

/// The destination and source every rule below names, so the rows differ in the protocol and
/// the ports rather than in who is at the other end.
const EVERY_ADDRESS: &str = "0.0.0.0/0";

/// The all-traffic outbound rule a security group is created with, as the fields of the
/// `RevokeSecurityGroupEgress` that takes it away: "a security group has an outbound rule that
/// allows all outbound traffic" (Amazon VPC User Guide).
const ALL_TRAFFIC_OUTBOUND: &[(&str, Option<(u16, u16)>)] = &[(EVERY_PROTOCOL, None)];

/// Every protocol inbound, which is what the second case's groups carry: the direction that
/// does not decide anything is held wide open in both of its rows.
const EVERY_PROTOCOL_INBOUND: &[(&str, Option<(u16, u16)>)] = &[(EVERY_PROTOCOL, None)];

/// The `PingStatus` of a node whose agent is reporting
/// (`smithy_query(query="shape",shape="PingStatus")`: `Online | ConnectionLost | Inactive`).
const ONLINE: &str = "Online";

/// The `SourceType` of a node whose source resource is an Amazon EC2 instance
/// (`smithy_query(query="shape",shape="SourceType")`: `AWS::EC2::Instance | AWS::IoT::Thing |
/// AWS::SSM::ManagedInstance | Microsoft.Compute/virtualMachines |
/// compute.googleapis.com/Instance`), which is a different member from `ResourceType`.
const SOURCE_TYPE_EC2: &str = "AWS::EC2::Instance";

/// The longest lifetime a metadata token request may state: "the maximum is 21,600 seconds (6
/// hours)".
const LONGEST_TOKEN_LIFETIME: i64 = 21_600;

/// The published document that runs a shell script on a Linux node, which the refused send
/// below names: a send is refused for its TARGET only once the document it names resolves.
const RUN_SHELL_SCRIPT: &str = "AWS-RunShellScript";

/// The state `DescribeSessions` reports a session that is still open under
/// (`smithy_query(query="shape",shape="SessionState")`: `Active | History`).
const ACTIVE: &str = "Active";

/// One inbound rule a row authorizes on its group: the protocol it names and, for a protocol
/// that carries one, its port range.
type Rule = (&'static str, Option<(u16, u16)>);

/// One row of the inbound table: what the node's own group admits inbound.
struct Inbound {
    case: &'static str,
    /// The name the row's group and role are built under, which has to be its own.
    name: &'static str,
    /// The inbound rules authorized on that group, beyond the none a new group carries.
    rules: &'static [Rule],
}

/// The inbound table: the rows differ in which inbound rules the node's group carries, and the
/// rule says each of them comes to the same thing.
const INBOUND_ROWS: &[Inbound] = &[
    Inbound {
        case: "a group carrying no inbound rule at all",
        name: "no-ingress",
        rules: &[],
    },
    Inbound {
        case: "the remote-login port admitted from the internet",
        name: "ssh-ingress",
        rules: &[("tcp", Some((22, 22)))],
    },
    Inbound {
        case: "the agent's own protocol and port admitted inbound alone",
        name: "https-ingress",
        rules: &[("tcp", Some((443, 443)))],
    },
    Inbound {
        case: "every protocol admitted inbound",
        name: "all-ingress",
        rules: EVERY_PROTOCOL_INBOUND,
    },
];

/// Create a security group — which carries the all-traffic OUTBOUND rule and no inbound rule —
/// authorize `inbound` on it, and take its outbound rule away unless `lets_the_agent_out`.
/// Answers the group id Amazon EC2 minted.
async fn group_admitting(
    emulator: &Emulator,
    case: &str,
    name: &str,
    inbound: &[Rule],
    lets_the_agent_out: bool,
) -> String {
    let created = emulator
        .ec2(
            case,
            "CreateSecurityGroup",
            &[
                ("GroupName", name),
                ("GroupDescription", "the group of a managed node"),
            ],
        )
        .await;
    let group = Emulator::answered(&created, "groupId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSecurityGroup must mint a group: {created}"));
    for rule in inbound {
        emulator
            .ec2(
                case,
                "AuthorizeSecurityGroupIngress",
                &borrowed(&rule_fields(&group, rule)),
            )
            .await;
    }
    if !lets_the_agent_out {
        emulator
            .ec2(
                case,
                "RevokeSecurityGroupEgress",
                &borrowed(&rule_fields(&group, &ALL_TRAFFIC_OUTBOUND[0])),
            )
            .await;
    }
    group
}

/// One rule as the `ec2Query` fields of the call that authorizes or revokes it on `group`.
fn rule_fields(group: &str, rule: &Rule) -> Vec<(String, String)> {
    let (protocol, ports) = rule;
    let mut fields = vec![
        ("GroupId".to_string(), group.to_string()),
        (
            "IpPermissions.1.IpProtocol".to_string(),
            (*protocol).to_string(),
        ),
    ];
    if let Some((from, to)) = ports {
        fields.push(("IpPermissions.1.FromPort".to_string(), from.to_string()));
        fields.push(("IpPermissions.1.ToPort".to_string(), to.to_string()));
    }
    fields.push((
        "IpPermissions.1.IpRanges.1.CidrIp".to_string(),
        EVERY_ADDRESS.to_string(),
    ));
    fields
}

/// Owned form fields as the borrowed pairs the harness takes.
fn borrowed(fields: &[(String, String)]) -> Vec<(&str, &str)> {
    fields
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect()
}

/// Launch one instance from `image`, running as `profile` and in `group`, with the instant its
/// launch is reckoned from moved far enough back that everything that launch owes is due —
/// answering the instance id Amazon EC2 minted.
async fn launch_in_group(
    emulator: &Emulator,
    case: &str,
    image: &str,
    profile: &str,
    group: &str,
) -> String {
    let launched = emulator
        .ec2(
            case,
            "RunInstances",
            &[
                ("ImageId", image),
                ("InstanceType", INSTANCE_TYPE),
                ("MinCount", "1"),
                ("MaxCount", "1"),
                ("IamInstanceProfile.Name", profile),
                ("SecurityGroupId.1", group),
            ],
        )
        .await;
    let instance = Emulator::answered(&launched, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must mint an instance: {launched}"));
    emulator.launched_ago(&instance, launched_long_enough_ago());
    instance
}

/// The managed node this service reports for `instance`, or `None` when it reports none.
async fn reported_node(emulator: &Emulator, case: &str, instance: &str) -> Option<Value> {
    emulator.nodes(case, REGION).await.get(instance).cloned()
}

/// The script every served row runs: the machine's own identity, read inside the guest from the
/// node's metadata service with the session token such a read presents — so what it writes is a
/// fact of THAT guest whatever the launch said about unauthenticated reads.
fn reads_its_own_id() -> Vec<String> {
    vec![
        format!(
            "T=$(curl -s -X PUT -H 'X-aws-ec2-metadata-token-ttl-seconds: \
             {LONGEST_TOKEN_LIFETIME}' http://{METADATA_ADDRESS}/latest/api/token)"
        ),
        format!(
            "curl -s -H \"X-aws-ec2-metadata-token: $T\" \
             http://{METADATA_ADDRESS}/latest/meta-data/instance-id"
        ),
    ]
}

/// Run one script in `instance`'s guest and answer what the guest wrote on standard output,
/// with the invocation asserted to have reached `Success` with the exit code a shell answers
/// for a script that ran to its end.
async fn guest_output(emulator: &Emulator, case: &str, instance: &str, script: &[String]) -> String {
    let commands: Vec<&str> = script.iter().map(String::as_str).collect();
    let command_id = send(emulator, case, instance, &commands).await;
    // The move off `Pending` is a stored due instant; a case about WHAT the guest answered
    // makes it due instead of waiting the span out.
    finish_due(emulator, &command_id);
    let invocation = finished(emulator, case, &command_id, instance).await;
    assert_eq!(
        invocation["Status"].as_str(),
        Some("Success"),
        "case {case:?}: expected the invocation to succeed in the guest, got {invocation}"
    );
    assert_eq!(
        invocation["ResponseCode"].as_i64(),
        Some(0),
        "case {case:?}: expected the exit code of a script that ran to its end, got {invocation}"
    );
    invocation["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The session ids this endpoint reports in `state`.
async fn sessions_in(emulator: &Emulator, case: &str, state: &str) -> Vec<String> {
    let (status, answered) = emulator
        .ssm(REGION, "DescribeSessions", &json!({"State": state}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeSessions must be served, got {status}: {answered}"
    );
    answered["Sessions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|session| session["SessionId"].as_str().map(str::to_string))
        .collect()
}

/// Open a Session Manager channel to `target` and close it again, holding each half to what the
/// model says it answers: the start mints a session this endpoint then holds open, with a token
/// and a stream URL that names it, and the termination closes that very session.
async fn a_session_opens_and_terminates(emulator: &Emulator, case: &str, target: &str) {
    let (status, started) = emulator
        .ssm(REGION, "StartSession", &json!({"Target": target}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartSession must be served for a connected node, got {status}: {started}"
    );
    let session_id = started["SessionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the start must mint a session id: {started}"))
        .to_string();
    assert!(
        started["TokenValue"]
            .as_str()
            .is_some_and(|token| !token.is_empty()),
        "case {case:?}: expected the token the start hands the caller, got {started}"
    );
    assert!(
        started["StreamUrl"]
            .as_str()
            .is_some_and(|url| url.contains(&session_id)),
        "case {case:?}: expected a stream URL of session {session_id}, got {started}"
    );
    let open = sessions_in(emulator, case, ACTIVE).await;
    assert!(
        open.contains(&session_id),
        "case {case:?}: expected session {session_id} held open, got {open:?}"
    );

    let (status, ended) = emulator
        .ssm(
            REGION,
            "TerminateSession",
            &json!({"SessionId": session_id}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: TerminateSession must be served, got {status}: {ended}"
    );
    assert_eq!(
        ended["SessionId"].as_str(),
        Some(session_id.as_str()),
        "case {case:?}: expected the session it closed, got {ended}"
    );
    let open = sessions_in(emulator, case, ACTIVE).await;
    assert!(
        !open.contains(&session_id),
        "case {case:?}: expected session {session_id} closed, and it is still held open: \
         {open:?}"
    );
}

/// RULE: the agent reaches this service by calling OUT of the guest, so whatever a node's groups
/// admit inbound, the node is reported as the machine Amazon EC2 holds, a script of it runs in
/// that guest, and a session opens to it and terminates.
#[tokio::test]
async fn a_nodes_inbound_rules_bear_on_nothing_this_service_does_with_it() {
    let emulator = Emulator::new();
    let image = emulator
        .image("the inbound table", AL2023_NAME_PATTERN)
        .await;

    // Launch every row first, each in its own group, so the registration spans run side by side.
    let mut launched: Vec<(&Inbound, String)> = Vec::new();
    for row in INBOUND_ROWS {
        let profile = emulator
            .profile(row.case, row.name, &Grant::Attached(SSM_CORE_POLICY_ARN))
            .await;
        let group = group_admitting(&emulator, row.case, row.name, row.rules, true).await;
        let instance = launch_in_group(&emulator, row.case, &image, &profile, &group).await;
        launched.push((row, instance));
    }

    for (row, instance) in &launched {
        let case = row.case;

        // The node is reported, and it is the machine Amazon EC2 holds: the row it carries
        // names that instance as its own source.
        let node = reported_node(&emulator, case, instance)
            .await
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected {instance} reported as a managed node, and this \
                        service reported none")
            });
        assert_eq!(
            node["PingStatus"].as_str(),
            Some(ONLINE),
            "case {case:?}: expected PingStatus {ONLINE}, got {node}"
        );
        assert_eq!(
            node["SourceId"].as_str(),
            Some(instance.as_str()),
            "case {case:?}: expected the node's source to be {instance}, got {node}"
        );
        assert_eq!(
            node["SourceType"].as_str(),
            Some(SOURCE_TYPE_EC2),
            "case {case:?}: expected SourceType {SOURCE_TYPE_EC2}, got {node}"
        );

        // A script of it runs in THAT guest: what it writes is the machine's own identity, read
        // inside the guest from the node's metadata service.
        let written = guest_output(&emulator, case, instance, &reads_its_own_id()).await;
        assert_eq!(
            written.trim(),
            instance.as_str(),
            "case {case:?}: expected the guest of {instance} to answer its own id, got \
             {written:?}"
        );

        // And a session opens to it and terminates, with no inbound rule for it anywhere.
        a_session_opens_and_terminates(&emulator, case, instance).await;
    }
}

/// RULE: it is the OUTBOUND call that decides, so an instance whose group admits every packet
/// inbound and nothing outbound is no managed node — a send names no node it can reach and a
/// start no target it can connect to — while an instance launched beside it whose group lets
/// the agent out takes both.
#[tokio::test]
async fn an_instance_whose_group_lets_nothing_out_is_no_node_for_a_command_or_a_session() {
    let case = "a group admitting every packet inbound and nothing outbound";
    let control_case = "a group admitting every packet in both directions";
    let emulator = Emulator::new();
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(case, "outbound-role", &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;

    // The starved instance first, so by the time the control below has been observed registered
    // the starved one's own registration span has passed too — which is what makes its absence
    // an answer rather than a span still to run.
    let closed = group_admitting(&emulator, case, "nothing-out", EVERY_PROTOCOL_INBOUND, false).await;
    let starved = launch_in_group(&emulator, case, &image, &profile, &closed).await;
    let open = group_admitting(
        &emulator,
        control_case,
        "everything-out",
        EVERY_PROTOCOL_INBOUND,
        true,
    )
    .await;
    let control = launch_in_group(&emulator, control_case, &image, &profile, &open).await;

    // The control registers: the two differ in one rule, in one direction.
    let node = reported_node(&emulator, control_case, &control)
        .await
        .unwrap_or_else(|| {
            panic!("case {control_case:?}: expected {control} reported as a managed node, and \
                    this service reported none")
        });
    assert_eq!(
        node["PingStatus"].as_str(),
        Some(ONLINE),
        "case {control_case:?}: expected PingStatus {ONLINE}, got {node}"
    );
    let starved_node = reported_node(&emulator, case, &starved).await;
    assert_eq!(
        starved_node, None,
        "case {case:?}: expected no managed node for {starved}, got {starved_node:?}"
    );

    // A send that names it is refused for its target, and so is a session start.
    let (status, refused) = emulator
        .ssm(
            REGION,
            "SendCommand",
            &json!({
                "DocumentName": RUN_SHELL_SCRIPT,
                "InstanceIds": [starved],
                "Parameters": {"commands": ["echo never"]},
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the send refused, got {status}: {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "InvalidInstanceId",
        "case {case:?}: expected the refusal to be about the node, got {refused}"
    );
    let (status, refused) = emulator
        .ssm(REGION, "StartSession", &json!({"Target": starved}))
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the start refused, got {status}: {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "TargetNotConnected",
        "case {case:?}: expected the refusal to be about the target, got {refused}"
    );

    // Nothing of the two refusals above is about the request's SHAPE: the control, named the
    // same way, takes a script in its guest and a session.
    let written = guest_output(&emulator, control_case, &control, &reads_its_own_id()).await;
    assert_eq!(
        written.trim(),
        control.as_str(),
        "case {control_case:?}: expected the guest of {control} to answer its own id, got \
         {written:?}"
    );
    a_session_opens_and_terminates(&emulator, control_case, &control).await;
}
