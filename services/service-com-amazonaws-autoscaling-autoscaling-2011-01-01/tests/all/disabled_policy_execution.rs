// SPDX-License-Identifier: CC0-1.0

//! Whether a scaling policy a caller DISABLED is performed.
//!
//! The rule under test: `Enabled` "indicates whether the scaling policy is enabled or
//! disabled" (`PutScalingPolicyType$Enabled`), so a disabled policy is one the group does not
//! act on — `ExecutePolicy` against it is refused with HTTP 400 `ValidationError`, naming the
//! policy the request asked for, and the group's capacity does not move. Re-enabling the
//! policy makes the same call succeed.
//!
//! What the table spans: the policy types a caller can perform
//! (`SimpleScaling`, `StepScaling`), the two spellings of the policy a request may name (its
//! name beside the group, and its ARN on its own), and the three states a policy's `Enabled`
//! flag is written in (stated false, stated true, and left out — "the default is enabled").

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ec2_amazonec2::state as ec2;

use crate::support::{borrowed, emulator, p, query, tag_value, xml_unescape, REGION};

/// The launch template every group here launches from, seeded by the shared harness.
const LAUNCH_TEMPLATE: &str = "lt-1";

/// The Region's first Availability Zone, from Amazon EC2's own catalog.
fn zone() -> String {
    ec2::availability_zones_in_region(REGION)
        .first()
        .expect("the Region has Availability Zones")
        .zone_name
        .clone()
}

/// Create one group that maintains one instance, so a performed policy has a capacity to
/// move.
async fn given_group(router: &MultiServiceRouter, case: &str, name: &str) {
    let params = vec![
        p("AutoScalingGroupName", name),
        p("LaunchTemplate.LaunchTemplateName", LAUNCH_TEMPLATE),
        p("MinSize", "0"),
        p("MaxSize", "4"),
        p("DesiredCapacity", "1"),
        p("AvailabilityZones.member.1", zone()),
    ];
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group {name:?} must be created, got {status} with {body}"
    );
}

/// Put one scaling policy, answering the ARN the service minted for it; `enabled` is `None`
/// for a request that states nothing about the flag.
async fn put_policy(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    policy: &str,
    policy_type: &str,
    enabled: Option<bool>,
) -> String {
    let mut params = vec![
        p("AutoScalingGroupName", group),
        p("PolicyName", policy),
        p("PolicyType", policy_type),
    ];
    match policy_type {
        "StepScaling" => {
            params.push(p("AdjustmentType", "ChangeInCapacity"));
            params.push(p("StepAdjustments.member.1.MetricIntervalLowerBound", "0"));
            params.push(p("StepAdjustments.member.1.ScalingAdjustment", "1"));
        }
        _ => {
            params.push(p("AdjustmentType", "ChangeInCapacity"));
            params.push(p("ScalingAdjustment", "1"));
        }
    }
    if let Some(enabled) = enabled {
        params.push(p("Enabled", if enabled { "true" } else { "false" }));
    }
    let (status, body) = query(router, "PutScalingPolicy", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the policy {policy:?} must be put, got {status} with {body}"
    );
    let arn = tag_value(&body, "PolicyARN");
    assert!(
        !arn.is_empty(),
        "case {case:?}: PutScalingPolicy must report the policy's ARN, got {body}"
    );
    arn
}

/// POST one `ExecutePolicy` and answer the status, the error code and the message.
async fn execute(
    router: &MultiServiceRouter,
    params: &[(String, String)],
) -> (u16, String, String) {
    let (status, body) = query(router, "ExecutePolicy", &borrowed(params)).await;
    (
        status,
        tag_value(&body, "Code"),
        xml_unescape(&tag_value(&body, "Message")),
    )
}

/// The `DesiredCapacity` the group reports right now.
async fn desired_capacity(router: &MultiServiceRouter, case: &str, group: &str) -> String {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAutoScalingGroups expected 200, got {status}: {body}"
    );
    tag_value(&body, "DesiredCapacity")
}

/// The metric members a `StepScaling` policy's execution has to carry, and none for the
/// simple one: "required if the policy type is StepScaling and not supported otherwise"
/// (`ExecutePolicyType$MetricValue`).
fn metric_members(policy_type: &str) -> Vec<(String, String)> {
    match policy_type {
        "StepScaling" => vec![p("MetricValue", "10"), p("BreachThreshold", "5")],
        _ => Vec::new(),
    }
}

/// One row of the disabled-policy table: the policy's type, and whether the request names it
/// by ARN rather than by name beside the group.
struct PolicyRow {
    case: &'static str,
    policy_type: &'static str,
    by_arn: bool,
}

/// A disabled policy is not performed, whatever its type and however the request names it;
/// re-enabling it makes the same call succeed and move the group's capacity.
#[tokio::test]
async fn a_disabled_policy_is_refused_until_it_is_re_enabled() {
    let rows: &[PolicyRow] = &[
        PolicyRow {
            case: "a simple policy named beside its group",
            policy_type: "SimpleScaling",
            by_arn: false,
        },
        PolicyRow {
            case: "a simple policy named by its ARN",
            policy_type: "SimpleScaling",
            by_arn: true,
        },
        PolicyRow {
            case: "a step policy named beside its group",
            policy_type: "StepScaling",
            by_arn: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (router, _engine) = emulator();
        let group = format!("asg-disabled-{index}");
        let policy = format!("scale-out-{index}");
        given_group(&router, case, &group).await;
        let arn = put_policy(
            &router,
            case,
            &group,
            &policy,
            row.policy_type,
            Some(false),
        )
        .await;

        let mut params: Vec<(String, String)> = if row.by_arn {
            vec![p("PolicyName", &arn)]
        } else {
            vec![
                p("AutoScalingGroupName", &group),
                p("PolicyName", &policy),
            ]
        };
        params.extend(metric_members(row.policy_type));

        let (status, code, message) = execute(&router, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: executing the disabled policy must be refused, got {status} with \
             {message:?}"
        );
        assert_eq!(
            code, "ValidationError",
            "case {case:?}: expected the ValidationError code, got {code:?}: {message:?}"
        );
        // The policy the REQUEST named is what the sentence carries, whichever spelling it
        // used.
        let named = if row.by_arn { arn.clone() } else { policy.clone() };
        assert_eq!(
            message,
            format!("Cannot execute a disabled policy. Enable the {named} policy and try again"),
            "case {case:?}: expected the refusal to name the policy the request asked for, got \
             {message:?}"
        );
        let held = desired_capacity(&router, case, &group).await;
        assert_eq!(
            held, "1",
            "case {case:?}: the refused execution must move no capacity, got {held:?}"
        );

        // Re-enabled, the same call is served and the policy's own adjustment is applied.
        put_policy(
            &router,
            case,
            &group,
            &policy,
            row.policy_type,
            Some(true),
        )
        .await;
        let (status, code, message) = execute(&router, &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the re-enabled policy must be performed, got {status} with \
             {code:?}: {message:?}"
        );
        let held = desired_capacity(&router, case, &group).await;
        assert_eq!(
            held, "2",
            "case {case:?}: the performed policy must raise the capacity by its own \
             adjustment, got {held:?}"
        );
    }
}

/// A policy whose write said nothing about the flag is ENABLED — "the default is enabled" —
/// so it is performed.
#[tokio::test]
async fn a_policy_that_states_nothing_about_the_flag_is_performed() {
    let case = "a policy written with no Enabled member at all";
    let (router, _engine) = emulator();
    let group = "asg-enabled-default";
    let policy = "scale-out";
    given_group(&router, case, group).await;
    put_policy(&router, case, group, policy, "SimpleScaling", None).await;

    let params = vec![
        p("AutoScalingGroupName", group),
        p("PolicyName", policy),
    ];
    let (status, code, message) = execute(&router, &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the policy must be performed, got {status} with {code:?}: {message:?}"
    );
    let held = desired_capacity(&router, case, group).await;
    assert_eq!(
        held, "2",
        "case {case:?}: the performed policy must raise the capacity, got {held:?}"
    );
}
