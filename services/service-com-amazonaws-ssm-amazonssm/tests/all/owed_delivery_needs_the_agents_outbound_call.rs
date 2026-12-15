// SPDX-License-Identifier: CC0-1.0

//! Whether a command a node's agent has NOT picked up yet is ever delivered to it, once that
//! agent can no longer reach this service — driven end to end over each service's own wire,
//! with Systems Manager, Amazon EC2 and IAM on one engine
//! ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test: the agent TAKES a command by asking this service for it, over the same
//! outbound HTTPS call it registers with, so a node whose security groups stop letting that
//! call out takes nothing from the instant they do — whatever was already addressed to it. A
//! send that reached such a node while its guest was still coming up therefore leaves its
//! invocation exactly where Run Command leaves one nothing has reached ("Pending: The command
//! hasn't been sent to the managed node", `CommandInvocation$StatusDetails`), with nothing run
//! in that guest, until either the groups let the agent out again — and the agent takes the
//! command it was always holding — or the command's own delivery timeout passes. That is the
//! delivery half of the one connectivity reading this emulator makes of a managed node: the
//! half `SendCommand` applies up front, by refusing a send to a node that is not reporting, is
//! the other.
//!
//! The rows differ along what the rule generalises over: whether the outbound rule in force
//! when the guest comes up admits the agent's own flow (it is taken away, left alone, or taken
//! away and given back), with the guest held down by a stored instant in each — so the only
//! difference between a command that runs and one that does not is the rule.
//!
//! Nothing here waits a fixed time: the guest's boot and the invocation's own move are stored
//! due instants, which a case moves through the store the way this crate's other clock-owed
//! suites do, and every read LOOKS AGAIN until the condition holds or a generous deadline
//! passes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};

/// How long a case looks for an invocation to reach a status, far longer than any span the
/// clock owes one, so the case does not depend on how fast the host runs.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one look-again cycle pauses before reading again.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// How long the guest is held down for, which is long enough that nothing brings it up until
/// the case does.
const GUEST_STAYS_DOWN: Duration = Duration::from_secs(600);

/// How many times a case reads an invocation it expects NOT to move, with a pause between: a
/// delivery that was going to happen has had every chance to by then.
const READS_OF_A_WITHHELD_COMMAND: usize = 4;

/// The all-traffic outbound rule a security group is created with, as the fields of the call
/// that takes it away: "a security group has an outbound rule that allows all outbound traffic"
/// (Amazon VPC User Guide), which on the wire is the `-1` protocol over `0.0.0.0/0`.
const ALL_TRAFFIC_RULE: &[(&str, &str)] = &[
    ("IpPermissions.1.IpProtocol", "-1"),
    ("IpPermissions.1.IpRanges.1.CidrIp", "0.0.0.0/0"),
];

/// The `CommandInvocationStatus` of an invocation no agent has taken yet.
const PENDING: &str = "Pending";

/// The `CommandInvocationStatus` of one whose plugin exited zero.
const SUCCESS: &str = "Success";

/// What the delivered script writes, which is how a case tells a command that ran from one that
/// did not.
const MARKER: &str = "delivery-reached-the-guest";

/// What one row does to the node's outbound rules while its command is waiting to be taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Quarantine {
    /// The rule that lets the agent out is taken away before the guest comes up.
    Withdrawn,
    /// It is left alone.
    Kept,
    /// It is taken away and then given back.
    WithdrawnThenRestored,
}

/// One row: what happens to the rule, and whether the command is ever taken.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    quarantine: Quarantine,
    /// Whether the invocation must reach `Success` with what the script wrote.
    runs: bool,
}

/// RULE: an owed delivery is taken by the agent exactly while the node's groups let that
/// agent's own call out.
#[tokio::test]
async fn an_owed_command_is_taken_only_while_the_group_lets_the_agent_out() {
    let rows: &[Row] = &[
        Row {
            case: "the rule is taken away before the guest comes up",
            quarantine: Quarantine::Withdrawn,
            runs: false,
        },
        Row {
            case: "the rule is left alone",
            quarantine: Quarantine::Kept,
            runs: true,
        },
        Row {
            case: "the rule is taken away and given back",
            quarantine: Quarantine::WithdrawnThenRestored,
            runs: true,
        },
    ];
    for row in rows {
        let emulator = Emulator::new();
        let image = emulator.image(row.case, AL2023_NAME_PATTERN).await;
        let profile = emulator
            .profile(row.case, "owed-delivery-role", &Grant::Attached(SSM_CORE_POLICY_ARN))
            .await;
        let group = open_group(&emulator, row.case).await;
        let instance = launch_in_group(&emulator, row.case, &image, &profile, &group).await;
        // The node is a managed node from its launch, while its guest comes up on Amazon EC2's
        // own clock: held down here, so the send below reaches an agent that has taken nothing.
        emulator.launched_ago(&instance, launched_long_enough_ago());
        emulator.guest_not_up_for(&instance, GUEST_STAYS_DOWN);

        let command_id = send(&emulator, row.case, &instance).await;
        let waiting = invocation(&emulator, row.case, &command_id, &instance).await;
        assert_eq!(
            waiting["Status"].as_str(),
            Some(PENDING),
            "case {:?}: a send to a guest that has not come up must leave the invocation \
             waiting, got {waiting}",
            row.case
        );

        if row.quarantine != Quarantine::Kept {
            revoke_all_traffic(&emulator, row.case, &group).await;
        }
        // Only now does the guest come up, so what decides the delivery is the rule in force.
        emulator.launched_ago(&instance, launched_long_enough_ago());
        if row.quarantine == Quarantine::WithdrawnThenRestored {
            // Read it once while the rule is away, so the restore is what lets the agent take
            // the command rather than the guest's own boot.
            let withheld = withheld_invocation(&emulator, row.case, &command_id, &instance).await;
            assert_eq!(
                withheld["Status"].as_str(),
                Some(PENDING),
                "case {:?}: the command must stay untaken while the rule is away, got {withheld}",
                row.case
            );
            authorize_https(&emulator, row.case, &group).await;
        }

        if row.runs {
            let ran = invocation_when(
                &emulator,
                row.case,
                &command_id,
                &instance,
                |reported| reported["Status"].as_str() == Some(SUCCESS),
                "the agent to take the command and run it",
            )
            .await;
            assert!(
                ran["StandardOutputContent"]
                    .as_str()
                    .unwrap_or_default()
                    .contains(MARKER),
                "case {:?}: the run must report what the script wrote, got {ran}",
                row.case
            );
        } else {
            let withheld = withheld_invocation(&emulator, row.case, &command_id, &instance).await;
            assert_eq!(
                withheld["Status"].as_str(),
                Some(PENDING),
                "case {:?}: a node this service is not reached from must take nothing, got \
                 {withheld}",
                row.case
            );
            assert_eq!(
                withheld["StandardOutputContent"].as_str().unwrap_or_default(),
                "",
                "case {:?}: nothing ran, so the invocation carries no output, got {withheld}",
                row.case
            );
        }
    }
}

/// One security group carrying the all-traffic outbound rule Amazon EC2 gives a new group,
/// which is what lets the agent's own call out — the group every row starts from.
async fn open_group(emulator: &Emulator, case: &str) -> String {
    let created = emulator
        .ec2(
            case,
            "CreateSecurityGroup",
            &[
                ("GroupName", "owed-delivery-group"),
                ("GroupDescription", "the node the command waits for"),
            ],
        )
        .await;
    Emulator::answered(&created, "groupId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSecurityGroup must mint a group: {created}"))
}

/// Take the all-traffic rule away from `group`, which is how a client quarantines a node.
async fn revoke_all_traffic(emulator: &Emulator, case: &str, group: &str) {
    let mut fields = vec![("GroupId", group)];
    fields.extend(ALL_TRAFFIC_RULE.iter().copied());
    emulator
        .ec2(case, "RevokeSecurityGroupEgress", &fields)
        .await;
}

/// Give `group` back a rule that names exactly the agent's own flow.
async fn authorize_https(emulator: &Emulator, case: &str, group: &str) {
    emulator
        .ec2(
            case,
            "AuthorizeSecurityGroupEgress",
            &[
                ("GroupId", group),
                ("IpPermissions.1.IpProtocol", "tcp"),
                ("IpPermissions.1.FromPort", "443"),
                ("IpPermissions.1.ToPort", "443"),
                ("IpPermissions.1.IpRanges.1.CidrIp", "0.0.0.0/0"),
            ],
        )
        .await;
}

/// Launch one instance running as `profile` in `group`, as the instance id EC2 minted.
async fn launch_in_group(
    emulator: &Emulator,
    case: &str,
    image_id: &str,
    profile: &str,
    group: &str,
) -> String {
    let body = emulator
        .ec2(
            case,
            "RunInstances",
            &[
                ("ImageId", image_id),
                ("InstanceType", "t3.micro"),
                ("MinCount", "1"),
                ("MaxCount", "1"),
                ("IamInstanceProfile.Name", profile),
                ("SecurityGroupId.1", group),
            ],
        )
        .await;
    Emulator::answered(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must mint an instance: {body}"))
}

/// Send the probe script to `instance_id` and answer the command id Run Command minted.
async fn send(emulator: &Emulator, case: &str, instance_id: &str) -> String {
    let (status, answered) = emulator
        .ssm(
            REGION,
            "SendCommand",
            &json!({
                "DocumentName": "AWS-RunShellScript",
                "InstanceIds": [instance_id],
                "Parameters": { "commands": [format!("echo {MARKER}")] },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the send must be served while the node is reported Online, got {status}: \
         {answered}"
    );
    answered["Command"]["CommandId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a served send must mint a command: {answered}"))
        .to_string()
}

/// One read of the node's invocation of `command_id`.
async fn invocation(
    emulator: &Emulator,
    case: &str,
    command_id: &str,
    instance_id: &str,
) -> Value {
    let (status, answered) = emulator
        .ssm(
            REGION,
            "GetCommandInvocation",
            &json!({ "CommandId": command_id, "InstanceId": instance_id }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetCommandInvocation must be served, got {status}: {answered}"
    );
    answered
}

/// The invocation of a command a case expects NOT to be taken: read several times with a pause
/// between, so a delivery that was going to happen has had every chance to, and answered as the
/// last of those reads.
async fn withheld_invocation(
    emulator: &Emulator,
    case: &str,
    command_id: &str,
    instance_id: &str,
) -> Value {
    let mut last = invocation(emulator, case, command_id, instance_id).await;
    for _ in 1..READS_OF_A_WITHHELD_COMMAND {
        tokio::time::sleep(POLL_PAUSE).await;
        last = invocation(emulator, case, command_id, instance_id).await;
    }
    last
}

/// Look at the invocation until `settled` holds, or [`DEADLINE`] passes.
async fn invocation_when(
    emulator: &Emulator,
    case: &str,
    command_id: &str,
    instance_id: &str,
    settled: impl Fn(&Value) -> bool,
    waiting_for: &str,
) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let reported = invocation(emulator, case, command_id, instance_id).await;
        if settled(&reported) {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {waiting_for} with nothing but the clock running, still \
             {reported}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}
