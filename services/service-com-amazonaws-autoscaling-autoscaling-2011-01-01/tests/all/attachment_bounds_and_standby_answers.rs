// SPDX-License-Identifier: CC0-1.0

//! The per-call bounds of this service's batch updates, and the answer a standby move gives.
//!
//! The rules under test:
//!
//! 1. A call naming more load-balancer attachments than the per-call bound in force is
//!    refused with `ValidationError` and the sentence that names the SHARED limit: the bound
//!    is one bound across a group's Classic Load Balancers, its target groups and the traffic
//!    sources naming either ("you can specify up to 10 load balancers",
//!    `AttachLoadBalancersType$LoadBalancerNames`; "you can specify up to 10 target groups",
//!    `DetachLoadBalancerTargetGroupsType$TargetGroupARNs`), so every one of those batch
//!    updates words it the same way. Nothing is attached or detached.
//! 2. A standby move naming more instances than the twenty one call may name ("you can
//!    specify up to 20 instances", `EnterStandbyQuery$InstanceIds`) is refused with that
//!    MOVE's own sentence rather than with the rendering of a modelled list length, and at
//!    exactly twenty the count passes and membership is what refuses — naming every id the
//!    group does not hold.
//! 3. The `Activity` a standby move answers with carries the members the service populates on
//!    that answer: the group is named by `AutoScalingGroupName`, and the optional
//!    `AutoScalingGroupARN` is left out, so the answer reconciles member for member with a
//!    later read of the same activity.
//!
//! Each table spans what its rule generalises over: every batch update the shared bound holds
//! (attach and detach, of load balancers, of target groups and of traffic sources), both
//! standby moves, and the two counts either side of the standby bound.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ec2_amazonec2::state as ec2;

use crate::support::{borrowed, element_body, emulator, list_members, p, query, tag_value,
    tag_values, xml_unescape, REGION};

/// The launch template every group here launches from, seeded by the shared harness.
const LAUNCH_TEMPLATE: &str = "lt-1";

/// The per-call bound shared by every batch update of a group's load-balancer attachments:
/// "you can specify up to 10 target groups" / "up to 10 load balancers" / "up to 10 traffic
/// sources", one bound across the three.
const MAX_ATTACHMENTS_PER_CALL: usize = 10;

/// The most instances one standby move may name: "you can specify up to 20 instances"
/// (`EnterStandbyQuery$InstanceIds`, `ExitStandbyQuery$InstanceIds`).
const MAX_MOVED_INSTANCES_PER_CALL: usize = 20;

/// How long a clock-owed condition is waited for before the wait becomes a failure. A
/// BACKSTOP, not a schedule: the wait below polls for the condition it needs.
const DEADLINE: Duration = Duration::from_secs(30);

/// How long one poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The Region's first Availability Zone, from Amazon EC2's own catalog.
fn zone() -> String {
    ec2::availability_zones_in_region(REGION)
        .first()
        .expect("the Region has Availability Zones")
        .zone_name
        .clone()
}

/// Create one group with `desired` capacity and assert the create was served.
async fn given_group(router: &MultiServiceRouter, case: &str, name: &str, desired: i32) {
    let params = vec![
        p("AutoScalingGroupName", name),
        p("LaunchTemplate.LaunchTemplateName", LAUNCH_TEMPLATE),
        p("MinSize", "0"),
        p("MaxSize", "2"),
        p("DesiredCapacity", desired.to_string()),
        p("AvailabilityZones.member.1", zone()),
    ];
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group {name:?} must be created, got {status} with {body}"
    );
}

/// POST one action and answer the status, the error code and the message.
async fn call(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String, String) {
    let (status, body) = query(router, action, &borrowed(params)).await;
    (
        status,
        tag_value(&body, "Code"),
        xml_unescape(&tag_value(&body, "Message")),
    )
}

/// Which member a batch update of a group's load-balancer attachments names them in, and how
/// one entry of that member is spelled.
struct BatchRow {
    case: &'static str,
    action: &'static str,
    /// The parameter path of the member's N-th entry, with `{}` for the position.
    member: &'static str,
    /// One entry's value, with `{}` for the position.
    entry: &'static str,
}

/// Every batch update of a group's load-balancer attachments refuses a call past the shared
/// per-call bound with the one sentence that names that shared limit, and attaches nothing.
#[tokio::test]
async fn a_batch_attachment_update_past_the_bound_names_the_shared_limit() {
    let rows: &[BatchRow] = &[
        BatchRow {
            case: "attaching target groups",
            action: "AttachLoadBalancerTargetGroups",
            member: "TargetGroupARNs.member.{}",
            entry: "arn:aws:elasticloadbalancing:us-west-2:000000000000:targetgroup/tg-{}/0123456789abcdef",
        },
        BatchRow {
            case: "detaching target groups",
            action: "DetachLoadBalancerTargetGroups",
            member: "TargetGroupARNs.member.{}",
            entry: "arn:aws:elasticloadbalancing:us-west-2:000000000000:targetgroup/tg-{}/0123456789abcdef",
        },
        BatchRow {
            case: "attaching Classic Load Balancers",
            action: "AttachLoadBalancers",
            member: "LoadBalancerNames.member.{}",
            entry: "clb-{}",
        },
        BatchRow {
            case: "detaching Classic Load Balancers",
            action: "DetachLoadBalancers",
            member: "LoadBalancerNames.member.{}",
            entry: "clb-{}",
        },
        BatchRow {
            case: "attaching traffic sources",
            action: "AttachTrafficSources",
            member: "TrafficSources.member.{}.Identifier",
            entry: "arn:aws:elasticloadbalancing:us-west-2:000000000000:targetgroup/ts-{}/0123456789abcdef",
        },
        BatchRow {
            case: "detaching traffic sources",
            action: "DetachTrafficSources",
            member: "TrafficSources.member.{}.Identifier",
            entry: "arn:aws:elasticloadbalancing:us-west-2:000000000000:targetgroup/ts-{}/0123456789abcdef",
        },
    ];

    let expected = format!(
        "Trying to update too many Load Balancers/Target Groups at once. The limit is \
         {MAX_ATTACHMENTS_PER_CALL}"
    );

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (router, _engine) = emulator();
        let name = format!("asg-batch-{index}");
        given_group(&router, case, &name, 0).await;

        let mut params = vec![p("AutoScalingGroupName", &name)];
        for position in 1..=(MAX_ATTACHMENTS_PER_CALL + 1) {
            params.push(p(
                &row.member.replace("{}", &position.to_string()),
                row.entry.replace("{}", &position.to_string()),
            ));
        }
        let (status, code, message) = call(&router, row.action, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: {} past the bound must be refused, got {status} with {message:?}",
            row.action
        );
        assert_eq!(
            code, "ValidationError",
            "case {case:?}: expected the ValidationError code, got {code:?}: {message:?}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );

        // Nothing was attached: the group reports no target group and no load balancer.
        let (status, body) = query(
            &router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", name.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAutoScalingGroups expected 200, got {status}: {body}"
        );
        for member in ["TargetGroupARNs", "LoadBalancerNames", "TrafficSources"] {
            let held = element_body(&body, member).unwrap_or_default();
            assert!(
                !held.contains("<member>"),
                "case {case:?}: the refused call must leave {member} empty, got {body}"
            );
        }
    }
}

/// Which standby move a row drives, and the sentence AWS refuses an over-long list of
/// instances for it with.
struct StandbyRow {
    case: &'static str,
    action: &'static str,
    message: &'static str,
}

/// The two moves, each with its own sentence: the refusal says which move the list was too
/// long for.
const STANDBY_ROWS: &[StandbyRow] = &[
    StandbyRow {
        case: "moving instances into Standby",
        action: "EnterStandby",
        message: "List exceeds the maximum number of instances to place into Standby. Please \
                  retry your request with fewer instances.",
    },
    StandbyRow {
        case: "moving them back out of it",
        action: "ExitStandby",
        message: "List exceeds the maximum number of instances to move out of Standby. Please \
                  retry your request with fewer instances.",
    },
];

/// The ids a row names: `count` ids of the published long form, none of which an allocator
/// would hand out, so none is a member of the group.
fn fabricated_ids(count: usize) -> Vec<String> {
    (1..=count)
        .map(|index| format!("i-{index:017x}"))
        .collect()
}

/// The `ShouldDecrementDesiredCapacity` member, which only the park into `Standby` carries:
/// "indicates whether to decrement the desired capacity … by the number of instances moved to
/// Standby mode" (`EnterStandbyQuery$ShouldDecrementDesiredCapacity`); the return out of
/// `Standby` has no such member.
fn decrement_member(action: &str) -> Vec<(String, String)> {
    match action {
        "EnterStandby" => vec![p("ShouldDecrementDesiredCapacity", "true")],
        _ => Vec::new(),
    }
}

/// A standby move refuses an over-long list with its own sentence, and at exactly the bound
/// the count passes and membership is what refuses — naming every id the group does not hold.
#[tokio::test]
async fn a_standby_move_refuses_an_over_long_list_with_its_own_sentence() {
    for (index, row) in STANDBY_ROWS.iter().enumerate() {
        let case = row.case;
        let (router, _engine) = emulator();
        let name = format!("asg-standby-bound-{index}");
        given_group(&router, case, &name, 0).await;

        // One past the bound: the count is what refuses, in this move's own words.
        let over = fabricated_ids(MAX_MOVED_INSTANCES_PER_CALL + 1);
        let mut params = vec![p("AutoScalingGroupName", &name)];
        params.extend(decrement_member(row.action));
        for (position, id) in over.iter().enumerate() {
            params.push(p(&format!("InstanceIds.member.{}", position + 1), id));
        }
        let (status, code, message) = call(&router, row.action, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: {} past the bound must be refused, got {status} with {message:?}",
            row.action
        );
        assert_eq!(
            code, "ValidationError",
            "case {case:?}: expected the ValidationError code, got {code:?}: {message:?}"
        );
        assert_eq!(
            message, row.message,
            "case {case:?}: expected {:?}, got {message:?}",
            row.message
        );

        // At the bound: the count passes, so MEMBERSHIP is what the call is refused for, and
        // the refusal names every id the group does not hold.
        let at = fabricated_ids(MAX_MOVED_INSTANCES_PER_CALL);
        let mut params = vec![p("AutoScalingGroupName", &name)];
        params.extend(decrement_member(row.action));
        for (position, id) in at.iter().enumerate() {
            params.push(p(&format!("InstanceIds.member.{}", position + 1), id));
        }
        let (status, code, message) = call(&router, row.action, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a call at the bound naming no member must be refused, got {status} \
             with {message:?}"
        );
        assert_eq!(
            code, "ValidationError",
            "case {case:?}: expected the ValidationError code, got {code:?}: {message:?}"
        );
        assert_eq!(
            message,
            format!(
                "The instances {} are not part of Auto Scaling group {name}.",
                at.join(", ")
            ),
            "case {case:?}: expected the membership refusal to name every id, got {message:?}"
        );
    }
}

/// Look again until the group reports `wanted` instances in `state`, answering their ids.
async fn instances_in_state(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    state: &str,
    wanted: usize,
) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) = query(
            router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAutoScalingGroups expected 200, got {status}: {body}"
        );
        let ids = tag_values(&body, "InstanceId");
        let states = tag_values(&body, "LifecycleState");
        let matching: Vec<String> = ids
            .iter()
            .zip(states.iter())
            .filter(|(_, held)| held.as_str() == state)
            .map(|(id, _)| id.clone())
            .collect();
        if matching.len() == wanted {
            return matching;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group {name} never reported {wanted} instance(s) in {state}; \
             last read {states:?} in {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The names of the direct child elements of one XML fragment, in document order — the member
/// set of one structure as the wire carries it.
fn member_names(fragment: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut depth = 0usize;
    let mut rest = fragment;
    while let Some(at) = rest.find('<') {
        let after = &rest[at + 1..];
        let Some(close) = after.find('>') else { break };
        let tag = &after[..close];
        rest = &after[close + 1..];
        if tag.starts_with('/') {
            depth = depth.saturating_sub(1);
            continue;
        }
        let self_closing = tag.ends_with('/');
        let name = tag
            .trim_end_matches('/')
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_string();
        if depth == 0 {
            names.push(name);
        }
        if !self_closing {
            depth += 1;
        }
    }
    names
}

/// The member set a standby move's `Activity` carries: the group is named by name, and the
/// optional `AutoScalingGroupARN` is not among them.
const STANDBY_ACTIVITY_MEMBERS: &[&str] = &[
    "ActivityId",
    "AutoScalingGroupName",
    "Cause",
    "Description",
    "Details",
    "Progress",
    "StartTime",
    "StatusCode",
];

/// Of those, the members that are a fact of the activity rather than of its progress, so a
/// later read of the same activity reports them unchanged: its progress (`Progress`,
/// `StatusCode`) carries on after the call that started it answered.
const SETTLED_ACTIVITY_MEMBERS: &[&str] = &[
    "ActivityId",
    "AutoScalingGroupName",
    "Cause",
    "Description",
    "Details",
    "StartTime",
];

/// Both standby moves answer with an activity carrying exactly those members, and the answer
/// reconciles with what a later read of the same activity reports.
#[tokio::test]
async fn a_standby_move_answers_an_activity_a_later_read_reconciles_with() {
    let case = "one member parked and returned";
    let (router, _engine) = emulator();
    let name = "asg-standby-activity";
    given_group(&router, case, name, 1).await;
    let members = instances_in_state(&router, case, name, "InService", 1).await;
    let subject = members
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the group's one member must be reported"));

    for action in ["EnterStandby", "ExitStandby"] {
        if action == "ExitStandby" {
            instances_in_state(&router, case, name, "Standby", 1).await;
        }
        let mut params = vec![
            p("AutoScalingGroupName", name),
            p("InstanceIds.member.1", subject.as_str()),
        ];
        params.extend(decrement_member(action));
        let (status, body) = query(&router, action, &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {action} expected 200, got {status}: {body}"
        );
        let activities = list_members(&body, "Activities");
        assert_eq!(
            activities.len(),
            1,
            "case {case:?}: {action} must answer with the one activity it recorded, got {body}"
        );
        let mut reported = member_names(activities[0]);
        reported.sort();
        let mut expected: Vec<String> = STANDBY_ACTIVITY_MEMBERS
            .iter()
            .map(|member| (*member).to_string())
            .collect();
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {case:?}: {action} must answer the members the service populates, got {:?}",
            activities[0]
        );

        // The same activity, read back: the members that do not move with the clock agree
        // with the answer, so a client can reconcile the two. `Progress` and `StatusCode` are
        // the activity's own progress, which the clock carries on past the call that started
        // it.
        let activity_id = tag_value(activities[0], "ActivityId");
        let (status, read) = query(
            &router,
            "DescribeScalingActivities",
            &[
                ("AutoScalingGroupName", name),
                ("ActivityIds.member.1", activity_id.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeScalingActivities expected 200, got {status}: {read}"
        );
        let described = list_members(&read, "Activities");
        assert_eq!(
            described.len(),
            1,
            "case {case:?}: the read must report the one activity {activity_id}, got {read}"
        );
        for member in SETTLED_ACTIVITY_MEMBERS {
            assert_eq!(
                tag_value(described[0], member),
                tag_value(activities[0], member),
                "case {case:?}: {action}'s answer and the later read must agree about {member}, \
                 got {:?} and {:?}",
                described[0],
                activities[0]
            );
        }
    }
}
