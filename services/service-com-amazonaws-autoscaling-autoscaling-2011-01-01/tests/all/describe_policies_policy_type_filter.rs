// SPDX-License-Identifier: CC0-1.0

//! What `DescribePolicies` answers a read whose `PolicyTypes` names a policy type this service
//! does not serve, over the awsQuery wire.
//!
//! THE RULE UNDER TEST: `PolicyTypes` selects BY the kind of policy a read reports — "One or
//! more policy types. The valid values are SimpleScaling, StepScaling, TargetTrackingScaling,
//! and PredictiveScaling"
//! (`smithy_query(query="doc",shape="DescribePoliciesType",member="PolicyTypes")`) — so an
//! entry outside that set names no kind of policy the account could hold and the read is
//! refused with HTTP 400 `ValidationError` whose message is fixed text followed by the
//! offending value, taken verbatim from the request. That is NOT how the member beside it
//! behaves: "If you specify an unknown policy name, it is ignored with no error"
//! (`DescribePoliciesType$PolicyNames`), which is asserted here too so the two cannot be
//! confused.
//!
//! The table spans what the rule generalises over — the ways a value can be outside the served
//! set (a published type in another case, a published type padded, a plural, a near-miss, a
//! name of the catalog's own, a value carrying a character outside the printable range, the
//! empty-ish and the merely unknown), which position of the list carried it, and how many
//! served types the same read names beside it. The value the message quotes is read back from
//! the row, so nothing in the sentence can be keyed to one particular value. Each refusal is
//! paired with the served read of the same account, so no row passes because this read refuses
//! everything.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;

use crate::support::{borrowed, new_engine, p, query, tag_value, tag_values, xml_unescape};

/// The error code Amazon EC2 Auto Scaling answers a refusal of a request's arguments with.
/// Spelled out here rather than imported, so a wrong constant in the implementation cannot
/// make a row pass.
const VALIDATION_ERROR: &str = "ValidationError";

/// The group the policies of this suite belong to.
const GROUP: &str = "asg-policy-type-filter";

/// The launch source the group is created from — a launch TEMPLATE, because no account can
/// create a launch configuration.
const LAUNCH_SOURCE: (&str, &str) = ("LaunchTemplate.LaunchTemplateName", "lt-1");

/// The policy the account holds, and the type it is stored under.
const POLICY: &str = "simple-1";
const POLICY_TYPE: &str = "SimpleScaling";

/// The policy types this service serves, from the model's own documentation for
/// `PutScalingPolicyType$PolicyType` ("One of the following policy types:
/// TargetTrackingScaling StepScaling SimpleScaling (default) PredictiveScaling"). Written out
/// here rather than imported: a row that re-used the implementation's catalog would assert
/// nothing.
const SERVED_POLICY_TYPES: [&str; 4] = [
    "TargetTrackingScaling",
    "StepScaling",
    "SimpleScaling",
    "PredictiveScaling",
];

/// The whole message a read naming an unserved policy type is refused with: fixed text and the
/// value the request carried.
fn invalid_policy_type_message(policy_type: &str) -> String {
    format!("Invalid policy type while describing policies: {policy_type}")
}

/// A router carrying Amazon EC2 Auto Scaling alone: a simple-scaling policy mints no
/// CloudWatch alarm, so no other service's store is reached by this suite.
fn router() -> MultiServiceRouter {
    let engine = new_engine();
    crate::support::seed_launch_templates(&engine, &[LAUNCH_SOURCE.1]);
    let mut router = MultiServiceRouter::new();
    router.register_service(autoscaling::EmulatedService::new(Arc::clone(&engine)));
    router
}

/// An account holding ONE simple-scaling policy, so a served read has something to report.
async fn seeded() -> MultiServiceRouter {
    let router = router();
    let (status, body) = query(
        &router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", GROUP),
            LAUNCH_SOURCE,
            ("MinSize", "0"),
            ("MaxSize", "4"),
            ("DesiredCapacity", "0"),
            ("AvailabilityZones.member.1", "us-west-2a"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the group must be created, got {status} with {body:?}"
    );
    let (status, body) = query(
        &router,
        "PutScalingPolicy",
        &[
            ("AutoScalingGroupName", GROUP),
            ("PolicyName", POLICY),
            ("PolicyType", POLICY_TYPE),
            ("AdjustmentType", "ChangeInCapacity"),
            ("ScalingAdjustment", "1"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the policy must be put, got {status} with {body:?}"
    );
    router
}

/// POST one `DescribePolicies` naming `policy_types` at the positions given, and answer its
/// status and body.
async fn describe(router: &MultiServiceRouter, policy_types: &[String]) -> (u16, String) {
    let params: Vec<(String, String)> = policy_types
        .iter()
        .enumerate()
        .map(|(index, policy_type)| {
            p(
                &format!("PolicyTypes.member.{}", index + 1),
                policy_type.clone(),
            )
        })
        .collect();
    query(router, "DescribePolicies", &borrowed(&params)).await
}

/// RULE: an entry of `PolicyTypes` outside the set this service serves refuses the read,
/// naming that value.
#[tokio::test]
async fn a_policy_type_the_service_does_not_serve_refuses_the_read() {
    let router = seeded().await;

    // (case, the value outside the served set)
    let unserved: [(&str, String); 8] = [
        ("a served type in another case", "simplescaling".to_string()),
        (
            "a served type padded with a leading space",
            format!(" {POLICY_TYPE}"),
        ),
        ("a served type in the plural", format!("{POLICY_TYPE}s")),
        ("a near miss of a served type", "StepScalling".to_string()),
        (
            "a name the service publishes for another catalog",
            "ChangeInCapacity".to_string(),
        ),
        (
            "a served type carrying a character outside the printable range",
            format!("{POLICY_TYPE}\u{FFFD}"),
        ),
        ("a value naming nothing at all", "Nonesuch".to_string()),
        ("a single character", "S".to_string()),
    ];

    for (case, value) in unserved {
        assert!(
            !SERVED_POLICY_TYPES.contains(&value.as_str()),
            "case {case:?}: the row must name a type outside the served set, got {value:?}"
        );
        // The rows differ in which position of the list carried the value and how many served
        // types the read names beside it.
        let selections: [(&str, Vec<String>); 3] = [
            ("on its own", vec![value.clone()]),
            (
                "after a served type",
                vec![POLICY_TYPE.to_string(), value.clone()],
            ),
            (
                "before a served type",
                vec![value.clone(), POLICY_TYPE.to_string()],
            ),
        ];
        for (position, policy_types) in selections {
            let row = format!("{case} {position}");
            let (status, body) = describe(&router, &policy_types).await;
            assert_eq!(
                status, 400,
                "case {row:?}: expected HTTP 400, got {status} with {body:?}"
            );
            let code = tag_value(&body, "Code");
            assert_eq!(
                code, VALIDATION_ERROR,
                "case {row:?}: expected {VALIDATION_ERROR}, got {code:?} with {body:?}"
            );
            let expected = invalid_policy_type_message(&value);
            let message = xml_unescape(&tag_value(&body, "Message"));
            assert_eq!(
                message, expected,
                "case {row:?}: expected the message {expected:?}, got {message:?}"
            );
            // Nothing was reported beside the refusal: a refused read answers no policies.
            let reported = tag_values(&body, "PolicyName");
            assert!(
                reported.is_empty(),
                "case {row:?}: a refused read reports no policy, got {reported:?}"
            );
        }
    }
}

/// RULE, the other side of it: every type the service serves is SELECTED rather than refused —
/// the one the account's policy carries reports it, and the three it does not select nothing —
/// and an unknown policy NAME is still ignored with no error.
#[tokio::test]
async fn every_served_policy_type_selects_rather_than_refuses() {
    let router = seeded().await;

    for policy_type in SERVED_POLICY_TYPES {
        let (status, body) = describe(&router, &[policy_type.to_string()]).await;
        assert_eq!(
            status, 200,
            "case {policy_type:?}: expected HTTP 200, got {status} with {body:?}"
        );
        let reported = tag_values(&body, "PolicyName");
        let expected: Vec<String> = if policy_type == POLICY_TYPE {
            vec![POLICY.to_string()]
        } else {
            Vec::new()
        };
        assert_eq!(
            reported, expected,
            "case {policy_type:?}: expected the policies {expected:?}, got {reported:?}"
        );
    }

    // Every served type at once selects the policy the account holds exactly once.
    let every: Vec<String> = SERVED_POLICY_TYPES
        .iter()
        .map(|policy_type| (*policy_type).to_string())
        .collect();
    let (status, body) = describe(&router, &every).await;
    assert_eq!(
        status, 200,
        "naming every served type: expected HTTP 200, got {status} with {body:?}"
    );
    let reported = tag_values(&body, "PolicyName");
    assert_eq!(
        reported,
        vec![POLICY.to_string()],
        "naming every served type must select the account's policy once, got {reported:?}"
    );

    // The member beside it keeps its own documented behaviour: a name nothing answers to
    // selects nothing and is not refused.
    let (status, body) = query(
        &router,
        "DescribePolicies",
        &[("PolicyNames.member.1", "no-such-policy")],
    )
    .await;
    assert_eq!(
        status, 200,
        "an unknown policy name is ignored with no error, got {status} with {body:?}"
    );
    let reported = tag_values(&body, "PolicyName");
    assert!(
        reported.is_empty(),
        "an unknown policy name selects nothing, got {reported:?}"
    );
}
