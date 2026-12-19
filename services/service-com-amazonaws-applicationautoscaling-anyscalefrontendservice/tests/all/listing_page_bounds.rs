// SPDX-License-Identifier: CC0-1.0

//! How large a page each listing serves, and when it hands out a `NextToken`.
//!
//! Three rules, each about the page a `Describe` answers:
//!
//! * `MaxResults` carries NO modelled constraint — `smithy_query(query="shape",
//!   shape="MaxResults")` is a plain integer with no `@range` — so the 1-to-50 range the
//!   documentation describes is not enforced on the wire: a page size outside it is SERVED,
//!   above the range as the listing's own cap and below it as the page it asks for;
//! * a scaling-policy page is capped at TEN whatever page size the request asks for, so a
//!   target carrying eleven policies answers ten of them plus the token that resumes after the
//!   tenth;
//! * a scheduled-action page the caller's own `MaxResults` truncated ENDS the listing: the
//!   token marks the service's own cap being reached, not the caller's page size.
//!
//! The rows span each rule rather than one page size: every published bound of the documented
//! range, one past each of them, and page sizes below, at and above the stored count.

use serde_json::{json, Value};

use super::emulator::Emulator;

/// The ECS target the scaling-policy rows put their policies on: step scaling is a policy
/// type that namespace supports.
const POLICY_DIMENSION: &str = "ecs:service:DesiredCount";

/// The namespace the scheduled-action rows register their target in.
const SCHEDULE_DIMENSION: &str = "dynamodb:table:ReadCapacityUnits";

/// How many policies the page-cap rows put on ONE scalable target: one past the cap, which is
/// what makes the first page a full one with a token behind it.
const POLICY_COUNT: usize = 11;

/// The cap a scaling-policy page is served at, whatever `MaxResults` asks for — recorded
/// behaviour, which is what this suite pins.
const POLICY_PAGE_CAP: usize = 10;

/// How many scheduled actions the page-token rows store: fewer than any cap, so every page
/// they are read at is one the CALLER's page size truncated.
const ACTION_COUNT: usize = 4;

/// Put `POLICY_COUNT` step-scaling policies on one target and answer its identity.
async fn target_with_policies(emulator: &Emulator) -> Value {
    let target = emulator.given_target(POLICY_DIMENSION, 1, 20).await;
    for index in 0..POLICY_COUNT {
        let mut request = target.clone();
        // Zero-padded, so the names sort in the order they were created and a page can be
        // told from the one after it.
        request["PolicyName"] = json!(format!("step-{index:02}"));
        request["PolicyType"] = json!("StepScaling");
        request["StepScalingPolicyConfiguration"] = json!({
            "AdjustmentType": "ChangeInCapacity",
            "StepAdjustments": [{"MetricIntervalLowerBound": 0.0, "ScalingAdjustment": 1}],
        });
        let (status, body) = emulator.call("PutScalingPolicy", request).await;
        assert_eq!(
            status, 200,
            "case \"policy {index}\": expected PutScalingPolicy to answer 200, got {status} \
             {body:?}"
        );
    }
    target
}

/// Store `ACTION_COUNT` scheduled actions on one target and answer its identity.
async fn target_with_scheduled_actions(emulator: &Emulator) -> Value {
    let target = emulator.given_target(SCHEDULE_DIMENSION, 1, 20).await;
    for index in 0..ACTION_COUNT {
        let mut request = target.clone();
        request["ScheduledActionName"] = json!(format!("action-{index:02}"));
        request["Schedule"] = json!("rate(1 hour)");
        request["ScalableTargetAction"] = json!({"MinCapacity": 1, "MaxCapacity": 5});
        let (status, body) = emulator.call("PutScheduledAction", request).await;
        assert_eq!(
            status, 200,
            "case \"action {index}\": expected PutScheduledAction to answer 200, got {status} \
             {body:?}"
        );
    }
    target
}

/// The `(items, NextToken)` one listing call answers.
async fn page(emulator: &Emulator, operation: &str, request: Value, member: &str) -> (Vec<Value>, Option<String>) {
    let (status, body) = emulator.call(operation, request.clone()).await;
    assert_eq!(
        status, 200,
        "case {request}: expected {operation} to answer 200, got {status} {body:?}"
    );
    let items = body[member]
        .as_array()
        .unwrap_or_else(|| panic!("case {request}: expected a {member} list, got {body:?}"))
        .clone();
    let token = body["NextToken"].as_str().map(ToString::to_string);
    (items, token)
}

#[tokio::test]
async fn a_scaling_policy_page_is_capped_at_ten_whatever_page_size_is_asked_for() {
    let emulator = Emulator::empty();
    let target = target_with_policies(&emulator).await;
    let listing = json!({
        "ServiceNamespace": target["ServiceNamespace"],
        "ResourceId": target["ResourceId"],
        "ScalableDimension": target["ScalableDimension"],
    });

    // (case, the `MaxResults` the request names, how many policies the page carries)
    let rows: &[(&str, Option<i64>, usize)] = &[
        ("no page size at all", None, POLICY_PAGE_CAP),
        ("the documented maximum", Some(50), POLICY_PAGE_CAP),
        ("one past the documented maximum", Some(51), POLICY_PAGE_CAP),
        ("exactly the stored count", Some(11), POLICY_PAGE_CAP),
        ("the cap itself", Some(10), POLICY_PAGE_CAP),
        ("a page size below the cap", Some(3), 3),
        ("the documented minimum", Some(1), 1),
    ];
    for (case, max_results, expected) in rows {
        let mut request = listing.clone();
        if let Some(size) = max_results {
            request["MaxResults"] = json!(size);
        }
        let (policies, token) = page(&emulator, "DescribeScalingPolicies", request, "ScalingPolicies").await;
        assert_eq!(
            policies.len(),
            *expected,
            "case {case:?}: expected {expected} policies on the page, got {policies:?}"
        );
        assert!(
            token.is_some(),
            "case {case:?}: expected a NextToken while policies remain beyond the page"
        );
    }

    // The continuation of the capped page carries the one policy left, and ends the listing.
    let (first, token) = page(
        &emulator,
        "DescribeScalingPolicies",
        listing.clone(),
        "ScalingPolicies",
    )
    .await;
    let mut resumed = listing.clone();
    resumed["NextToken"] = json!(token.expect("the capped page carries a token"));
    let (second, token) = page(&emulator, "DescribeScalingPolicies", resumed, "ScalingPolicies").await;
    assert_eq!(
        second.len(),
        POLICY_COUNT - POLICY_PAGE_CAP,
        "case \"the continuation\": expected the remaining policies, got {second:?}"
    );
    assert!(
        token.is_none(),
        "case \"the continuation\": expected no NextToken on the final page"
    );
    let mut names: Vec<String> = first
        .iter()
        .chain(second.iter())
        .map(|policy| policy["PolicyName"].as_str().unwrap_or_default().to_string())
        .collect();
    let walked = names.clone();
    names.sort();
    names.dedup();
    assert_eq!(
        names.len(),
        POLICY_COUNT,
        "case \"the whole walk\": expected every policy exactly once, got {walked:?}"
    );
}

#[tokio::test]
async fn a_scheduled_action_page_the_caller_truncated_ends_the_listing() {
    let emulator = Emulator::empty();
    let target = target_with_scheduled_actions(&emulator).await;
    let listing = json!({
        "ServiceNamespace": target["ServiceNamespace"],
        "ResourceId": target["ResourceId"],
        "ScalableDimension": target["ScalableDimension"],
    });

    // (case, the `MaxResults` the request names, how many actions the page carries)
    let rows: &[(&str, Option<i64>, usize)] = &[
        ("no page size at all", None, ACTION_COUNT),
        ("the documented minimum", Some(1), 1),
        ("a page size below the stored count", Some(3), 3),
        ("exactly the stored count", Some(4), ACTION_COUNT),
        ("the documented maximum", Some(50), ACTION_COUNT),
        ("one past the documented maximum", Some(51), ACTION_COUNT),
        ("one below the documented minimum", Some(0), 0),
    ];
    for (case, max_results, expected) in rows {
        let mut request = listing.clone();
        if let Some(size) = max_results {
            request["MaxResults"] = json!(size);
        }
        let (actions, token) = page(
            &emulator,
            "DescribeScheduledActions",
            request,
            "ScheduledActions",
        )
        .await;
        assert_eq!(
            actions.len(),
            *expected,
            "case {case:?}: expected {expected} scheduled actions, got {actions:?}"
        );
        assert!(
            token.is_none(),
            "case {case:?}: expected no NextToken on a page the caller's own page size cut, \
             got {token:?}"
        );
        let mut names: Vec<String> = actions
            .iter()
            .map(|action| {
                action["ScheduledActionName"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        let served = names.clone();
        names.sort();
        names.dedup();
        assert_eq!(
            names.len(),
            served.len(),
            "case {case:?}: expected each action once on the page, got {served:?}"
        );
    }
}

#[tokio::test]
async fn a_page_size_outside_the_documented_range_is_served_by_every_listing() {
    let emulator = Emulator::empty();
    // One row for every listing: a registered target, a policy on it, a scheduled action of
    // it, and the capacity movement a raised floor records.
    let target = emulator.given_target(SCHEDULE_DIMENSION, 1, 20).await;
    let mut policy = target.clone();
    policy["PolicyName"] = json!("tracker");
    policy["PolicyType"] = json!("TargetTrackingScaling");
    policy["TargetTrackingScalingPolicyConfiguration"] = json!({
        "TargetValue": 50.0,
        "PredefinedMetricSpecification": {
            "PredefinedMetricType": "DynamoDBReadCapacityUtilization"
        },
    });
    let (status, body) = emulator.call("PutScalingPolicy", policy).await;
    assert_eq!(
        status, 200,
        "case \"the policy\": expected PutScalingPolicy to answer 200, got {status} {body:?}"
    );
    let mut action = target.clone();
    action["ScheduledActionName"] = json!("nightly");
    action["Schedule"] = json!("rate(1 hour)");
    action["ScalableTargetAction"] = json!({"MinCapacity": 1, "MaxCapacity": 5});
    let (status, body) = emulator.call("PutScheduledAction", action).await;
    assert_eq!(
        status, 200,
        "case \"the scheduled action\": expected PutScheduledAction to answer 200, got {status} \
         {body:?}"
    );
    let mut raised = target.clone();
    raised["MinCapacity"] = json!(3);
    let (status, body) = emulator.call("RegisterScalableTarget", raised).await;
    assert_eq!(
        status, 200,
        "case \"the raised floor\": expected RegisterScalableTarget to answer 200, got {status} \
         {body:?}"
    );

    // Every listing of this service, by the member its page carries, and whether it takes the
    // single-resource filter (the scalable-target listing names its resources in a plural
    // member instead, so it is asked by namespace alone).
    let listings: &[(&str, &str, bool)] = &[
        ("DescribeScalableTargets", "ScalableTargets", false),
        ("DescribeScalingPolicies", "ScalingPolicies", true),
        ("DescribeScheduledActions", "ScheduledActions", true),
        ("DescribeScalingActivities", "ScalingActivities", true),
    ];
    // Each published bound of the range the documentation describes, and one past each.
    for size in [0_i64, 1, 50, 51] {
        for (operation, member, filtered) in listings {
            let mut request = json!({"ServiceNamespace": target["ServiceNamespace"]});
            if *filtered {
                request["ResourceId"] = target["ResourceId"].clone();
                request["ScalableDimension"] = target["ScalableDimension"].clone();
            }
            request["MaxResults"] = json!(size);
            let (items, token) = page(&emulator, operation, request, member).await;
            assert_eq!(
                items.is_empty(),
                size == 0,
                "case \"{operation} at MaxResults {size}\": expected the page size to be \
                 served, got {items:?}"
            );
            assert!(
                token.is_none(),
                "case \"{operation} at MaxResults {size}\": expected no NextToken over a set \
                 inside one page, got {token:?}"
            );
        }
    }
}
