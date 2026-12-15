// SPDX-License-Identifier: CC0-1.0

//! What a RESTART does to the managed node an instance registered, when its agent can no longer
//! reach this service — driven end to end over each service's own wire, with Systems Manager,
//! Amazon EC2 and IAM on one engine ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test: registering is something an agent does ONCE — it is how the machine came
//! under Systems Manager management — while whether that agent is reaching the service is a fact
//! of the moment. So a node that has registered is reported for as long as its machine is up,
//! with `PingStatus` `ConnectionLost` while the agent is not reaching the service and `Online`
//! while it is; a machine that is DOWN is reported as no node at all ("this operation does not
//! return information for nodes that are either Stopped or Terminated"); and the machine coming
//! back reports the SAME managed node, whether or not its agent can reach the service from
//! there. An instance whose agent has never reached the service has never registered, and is
//! reported as no node however often it is restarted — which is what makes the reported node a
//! statement about registration rather than about the last successful ping.
//!
//! The rows differ along what the rule generalises over: whether the instance's agent ever
//! reached the service before the restart, and what the group admits when it comes back.
//!
//! Nothing here waits a fixed time: the registration and Amazon EC2's own moves between
//! `running` and `stopped` are stored due instants, so every read LOOKS AGAIN until the
//! condition holds or a generous deadline passes.

use std::time::{Duration, Instant};

use serde_json::json;

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};

/// How long a case looks for a node to reach a reported state, far longer than any span the
/// clock owes one.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one look-again cycle pauses before reading again.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// How many times a case reads a node it expects to stay unreported, with a pause between: a
/// registration that was going to happen has had every chance to by then.
const READS_OF_AN_UNREGISTERED_NODE: usize = 4;

/// The all-traffic outbound rule a security group is created with, as the fields of the call
/// that takes it away.
const ALL_TRAFFIC_RULE: &[(&str, &str)] = &[
    ("IpPermissions.1.IpProtocol", "-1"),
    ("IpPermissions.1.IpRanges.1.CidrIp", "0.0.0.0/0"),
];

/// The two `PingStatus` values a reported node of this suite carries.
const ONLINE: &str = "Online";
const CONNECTION_LOST: &str = "ConnectionLost";

/// RULE: a node that registered is reported again after its machine is restarted, with its
/// connection lost while the group no longer lets the agent out — and reports `Online` again
/// once it does.
#[tokio::test]
async fn a_registered_node_comes_back_from_a_restart_with_its_connection_lost() {
    let case = "the node restarted behind a closed group";
    let emulator = Emulator::new();
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(case, "restart-reach-role", &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    let group = open_group(&emulator, case, "restart-reach-group").await;
    let instance = launch_in_group(&emulator, case, &image, &profile, &group).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    let registered = status_until(
        &emulator,
        case,
        &instance,
        |status| status.as_deref() == Some(ONLINE),
        "the node to register and report Online",
    )
    .await;
    assert_eq!(
        registered.as_deref(),
        Some(ONLINE),
        "case {case:?}: the node must register before its group is closed, got {registered:?}"
    );

    // The quarantine: the rule that lets the agent's own call out is taken away.
    revoke_all_traffic(&emulator, case, &group).await;
    let lost = status_until(
        &emulator,
        case,
        &instance,
        |status| status.as_deref() == Some(CONNECTION_LOST),
        "the node to report its connection lost",
    )
    .await;
    assert_eq!(
        lost.as_deref(),
        Some(CONNECTION_LOST),
        "case {case:?}: expected the node reported {CONNECTION_LOST}, got {lost:?}"
    );

    // The machine goes down, so there is no node to report at all …
    emulator
        .ec2(case, "StopInstances", &[("InstanceId.1", instance.as_str())])
        .await;
    let down = status_until(
        &emulator,
        case,
        &instance,
        Option::is_none,
        "the stopped machine to be reported as no node",
    )
    .await;
    assert_eq!(
        down, None,
        "case {case:?}: a machine that is down is reported as no node, got {down:?}"
    );

    // … and the machine coming back is the SAME managed node, reported with its connection
    // lost: its agent registered once, and from this boot it cannot reach the service.
    stopped_in_ec2(&emulator, case, &instance).await;
    emulator
        .ec2(case, "StartInstances", &[("InstanceId.1", instance.as_str())])
        .await;
    let back = status_until(
        &emulator,
        case,
        &instance,
        Option::is_some,
        "the restarted machine's node to be reported again",
    )
    .await;
    assert_eq!(
        back.as_deref(),
        Some(CONNECTION_LOST),
        "case {case:?}: expected the restarted node reported {CONNECTION_LOST}, got {back:?}"
    );

    // And back: a group that lets the agent out again leaves the same node reporting.
    authorize_https(&emulator, case, &group).await;
    let again = status_until(
        &emulator,
        case,
        &instance,
        |status| status.as_deref() == Some(ONLINE),
        "the node to be reported Online again",
    )
    .await;
    assert_eq!(
        again.as_deref(),
        Some(ONLINE),
        "case {case:?}: expected the node reported {ONLINE} again, got {again:?}"
    );
}

/// RULE, the other half: an instance whose agent has NEVER reached the service has registered
/// nothing, so a restart reports no node — the restart is not what registers one.
#[tokio::test]
async fn an_instance_that_never_registered_reports_no_node_after_a_restart() {
    let case = "the instance that never reached the service";
    let emulator = Emulator::new();
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(case, "restart-closed-role", &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    let group = open_group(&emulator, case, "restart-closed-group").await;
    // Closed before the launch, so this instance's agent never reaches the service at all.
    revoke_all_traffic(&emulator, case, &group).await;
    let instance = launch_in_group(&emulator, case, &image, &profile, &group).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    let unreported = settled_absence(&emulator, case, &instance).await;
    assert_eq!(
        unreported, None,
        "case {case:?}: an instance whose agent cannot reach the service registers no node, got \
         {unreported:?}"
    );

    emulator
        .ec2(case, "StopInstances", &[("InstanceId.1", instance.as_str())])
        .await;
    status_until(
        &emulator,
        case,
        &instance,
        Option::is_none,
        "the stopped machine to be reported as no node",
    )
    .await;
    stopped_in_ec2(&emulator, case, &instance).await;
    emulator
        .ec2(case, "StartInstances", &[("InstanceId.1", instance.as_str())])
        .await;
    let after = settled_absence(&emulator, case, &instance).await;
    assert_eq!(
        after, None,
        "case {case:?}: a restart registers no node for an instance that never registered one, \
         got {after:?}"
    );
}

/// One security group carrying the all-traffic outbound rule Amazon EC2 gives a new group,
/// which is what lets the agent's own call out.
async fn open_group(emulator: &Emulator, case: &str, name: &str) -> String {
    let created = emulator
        .ec2(
            case,
            "CreateSecurityGroup",
            &[
                ("GroupName", name),
                ("GroupDescription", "the restarted node"),
            ],
        )
        .await;
    Emulator::answered(&created, "groupId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSecurityGroup must mint a group: {created}"))
}

/// Take the all-traffic rule away from `group`.
async fn revoke_all_traffic(emulator: &Emulator, case: &str, group: &str) {
    let mut fields = vec![("GroupId", group)];
    fields.extend(ALL_TRAFFIC_RULE.iter().copied());
    emulator
        .ec2(case, "RevokeSecurityGroupEgress", &fields)
        .await;
}

/// Give `group` a rule naming exactly the agent's own flow.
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

/// Look again until Amazon EC2 reports `instance_id` `stopped` — the state a machine has to
/// reach before it can be started again (`StartInstances`, else `IncorrectInstanceState`).
async fn stopped_in_ec2(emulator: &Emulator, case: &str, instance_id: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = emulator
            .ec2(case, "DescribeInstances", &[("InstanceId.1", instance_id)])
            .await;
        if described.contains("<name>stopped</name>") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected Amazon EC2 to report {instance_id} stopped, got {described}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The `PingStatus` this service reports for `instance_id`, or `None` when it reports no node
/// for it at all.
async fn reported_status(emulator: &Emulator, case: &str, instance_id: &str) -> Option<String> {
    let (status, answered) = emulator
        .ssm(
            REGION,
            "DescribeInstanceInformation",
            &json!({"Filters": [{"Key": "InstanceIds", "Values": [instance_id]}]}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstanceInformation must be served, got {status}: {answered}"
    );
    answered["InstanceInformationList"]
        .as_array()
        .and_then(|reported| reported.first())
        .and_then(|node| node["PingStatus"].as_str())
        .map(str::to_string)
}

/// Look at the reported status until `settled` holds, or [`DEADLINE`] passes.
async fn status_until(
    emulator: &Emulator,
    case: &str,
    instance_id: &str,
    settled: impl Fn(&Option<String>) -> bool,
    waiting_for: &str,
) -> Option<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let reported = reported_status(emulator, case, instance_id).await;
        if settled(&reported) {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {waiting_for} with nothing but the clock running, still \
             {reported:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// What this service reports for an instance a case expects NO node for: read several times
/// with a pause between, so a registration that was going to fall due has been materialised by
/// a read before the absence is asserted.
async fn settled_absence(emulator: &Emulator, case: &str, instance_id: &str) -> Option<String> {
    let mut last = reported_status(emulator, case, instance_id).await;
    for _ in 1..READS_OF_AN_UNREGISTERED_NODE {
        tokio::time::sleep(POLL_PAUSE).await;
        last = reported_status(emulator, case, instance_id).await;
    }
    last
}
