// SPDX-License-Identifier: CC0-1.0

//! The role a target hands EventBridge is the TARGET's own member, driven over the
//! wire (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.<Operation>`) through
//! the real `MultiServiceRouter` — so the refusal is read where a client reads it,
//! off the error body of the call, and what the rule holds afterwards off
//! `ListTargetsByRule`.
//!
//! The RULE asserted here: a target of a class EventBridge can only reach by making
//! an API call as "the Amazon Resource Name (ARN) of the IAM role to be used for
//! this target when the rule is triggered" carries that role ITSELF — "if one rule
//! triggers multiple targets, you can use a different IAM role for each target"
//! (`Target$RoleArn`) — so whatever role the RULE it is submitted for carries, a
//! target naming none is refused, the whole request with it, and the refusal states
//! the member the request has to carry and the ARN of the entry that is missing it
//! (`RoleArn is required for target <arn>.`), naming the rule nowhere. The Amazon
//! Kinesis DATA STREAM class is the one worded about the rule instead, and that
//! split is the shared expectation
//! (`submitted_value_refusals::role_less_message`).
//!
//! `PutTargets` models no client-input error (`ConcurrentModificationException`,
//! `InternalException`, `LimitExceededException`, `ManagedRuleException` and
//! `ResourceNotFoundException` are its modelled errors), so the refusal travels on
//! this service's unmodelled 400 `ValidationException` channel.
//!
//! The table crosses the ROLE THE RULE ITSELF CARRIES (none, one of its own —
//! `PutRule` takes a `RoleArn` too) with the CLASS the target names (a Step
//! Functions state machine, an event bus of the Region the rule lives in, an event
//! bus of another Region, an Amazon ECS cluster, a data stream), against the
//! positive control: the same targets, each naming a role of its own, accepted on a
//! rule that carries none and read back with it.
//!
//! WHICH targets require a role at all is `tests/all/submitted_value_refusals.rs`'s
//! table, and how each class is worded is
//! `tests/all/role_less_target_refusal_wording.rs`'s; this one is about the role
//! being the target's member rather than the rule's. The harness (the router over
//! one engine and the `awsJson1_1` call) is that first suite's.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::submitted_value_refusals::{call, emulator, error_code, message, role_less_message};

/// The region every request below is signed for, as the shared harness signs them.
const REGION: &str = "eu-west-2";

/// The pattern the rule below matches on.
const PATTERN: &str = r#"{"source":["com.demo.orders"]}"#;

/// The rule every row writes its targets onto, and the `Id` of the target it
/// already carries — a queue of this account, a class invoked under its own
/// resource-based policy, so it needs no role.
const RULE: &str = "per-target-role";
const KEPT_TARGET: &str = "kept";

/// A Region that is not the one these calls are signed for.
const OTHER_REGION: &str = "us-east-1";

/// One row of the class table: what the target names, its ARN, and whether its
/// class is the one whose refusal is worded about the rule.
struct Class {
    case: &'static str,
    arn: String,
    worded_about_the_rule: bool,
    /// What the class needs BESIDE the role, so the positive control is accepted on
    /// its own terms: the Amazon ECS class is invoked through its own parameter
    /// block, whose `TaskDefinitionArn` is `@required` (`Target$EcsParameters`).
    parameters: Option<Value>,
}

/// A role ARN as a request names one. No role is created anywhere: whether the
/// account holds one is not what `PutTargets` decides.
fn role_arn(account: &str, name: &str) -> String {
    format!("arn:aws:iam::{account}:role/{name}")
}

/// The ARN of a queue of this account, the target the rule already carries.
fn queue_arn(account: &str) -> String {
    format!("arn:aws:sqs:{REGION}:{account}:settlements")
}

/// The classes EventBridge reaches by making an API call as the role the target
/// names, spanning the services and resource types that requirement covers.
fn classes(account: &str) -> Vec<Class> {
    vec![
        Class {
            case: "a Step Functions state machine",
            arn: format!("arn:aws:states:{REGION}:{account}:stateMachine:settle"),
            worded_about_the_rule: false,
            parameters: None,
        },
        Class {
            case: "an event bus of the Region the rule lives in",
            arn: format!("arn:aws:events:{REGION}:{account}:event-bus/forwarded"),
            worded_about_the_rule: false,
            parameters: None,
        },
        Class {
            case: "an event bus of another Region",
            arn: format!("arn:aws:events:{OTHER_REGION}:{account}:event-bus/forwarded"),
            worded_about_the_rule: false,
            parameters: None,
        },
        Class {
            case: "an Amazon ECS cluster",
            arn: format!("arn:aws:ecs:{REGION}:{account}:cluster/orders"),
            worded_about_the_rule: false,
            parameters: Some(json!({
                "EcsParameters": {
                    "TaskDefinitionArn":
                        format!("arn:aws:ecs:{REGION}:{account}:task-definition/settle:3"),
                },
            })),
        },
        Class {
            case: "a Kinesis data stream",
            arn: format!("arn:aws:kinesis:{REGION}:{account}:stream/telemetry"),
            worded_about_the_rule: true,
            parameters: None,
        },
    ]
}

/// The rule, carrying `role` when it is given and the one target it already holds,
/// so every refusal below is read against a target list that must not change.
async fn given_rule(router: &MultiServiceRouter, case: &str, role: Option<&str>, account: &str) {
    let mut rule = json!({ "Name": RULE, "EventPattern": PATTERN, "State": "ENABLED" });
    if let Some(role) = role {
        rule["RoleArn"] = json!(role);
    }
    let (status, body) = call(router, "PutRule", &rule).await;
    assert_eq!(status, 200, "case {case:?}: PutRule answered {status} {body}");
    let (status, body) = call(
        router,
        "PutTargets",
        &json!({
            "Rule": RULE,
            "Targets": [{ "Id": KEPT_TARGET, "Arn": queue_arn(account) }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutTargets answered {status} {body}"
    );
}

/// The targets the rule lists, by `Id`, in the order it holds them.
async fn listed_ids(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = call(router, "ListTargetsByRule", &json!({ "Rule": RULE })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTargetsByRule answered {status} {body}"
    );
    body["Targets"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|target| target["Id"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// A target that names no role is refused however the rule it is submitted for is
/// configured: the role belongs to the entry, not to the rule.
#[tokio::test]
async fn a_role_on_the_rule_does_not_stand_in_for_a_role_less_target() {
    let account = engine::emulator_account_id();
    let rule_role = role_arn(account, "events-rule");
    // (case, the role the RULE itself carries) — `PutRule` takes a `RoleArn` of its
    // own, and it answers for the rule rather than for any one target.
    let rules = [
        ("a rule carrying no role", None),
        ("a rule carrying a role of its own", Some(rule_role.as_str())),
    ];

    for (rule_case, role) in rules {
        for class in classes(account) {
            let case = format!("{rule_case} with {}", class.case);
            let router = emulator();
            given_rule(&router, &case, role, account).await;

            let (status, body) = call(
                &router,
                "PutTargets",
                &json!({
                    "Rule": RULE,
                    "Targets": [
                        { "Id": "q", "Arn": queue_arn(account) },
                        { "Id": "t1", "Arn": class.arn },
                    ],
                }),
            )
            .await;

            assert_eq!(
                status, 400,
                "case {case:?}: expected the role-less target to be refused, got {status} {body}"
            );
            let code = error_code(&body);
            assert_eq!(
                code, "ValidationException",
                "case {case:?}: expected ValidationException, got {code:?} in {body}"
            );
            let expected = role_less_message(RULE, &class.arn);
            let actual = message(&body);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            // The sentence is the target's: only the class worded about the rule
            // names it, and neither sentence names the role the rule carries.
            assert_eq!(
                actual.contains(RULE),
                class.worded_about_the_rule,
                "case {case:?}: expected the rule to be named {:?} in {actual:?}",
                class.worded_about_the_rule
            );
            assert!(
                !actual.contains(&rule_role),
                "case {case:?}: the rule's own role must not reach the refusal, got {actual:?}"
            );
            // Refused WHOLE: the valid queue target of the same request is not
            // written either, and the rule still lists what it had.
            let ids = listed_ids(&router, &case).await;
            assert_eq!(
                ids,
                vec![KEPT_TARGET.to_string()],
                "case {case:?}: a refused request leaves the rule's targets alone, got {ids:?}"
            );
        }
    }
}

/// The positive control: each of those targets naming a role of ITS OWN is accepted
/// on a rule that carries none, and is read back with the role it was written with.
#[tokio::test]
async fn a_target_naming_its_own_role_is_accepted_on_a_rule_carrying_none() {
    let account = engine::emulator_account_id();
    let target_role = role_arn(account, "events-target");

    for class in classes(account) {
        let router = emulator();
        given_rule(&router, class.case, None, account).await;

        let mut target = json!({ "Id": "t1", "Arn": class.arn, "RoleArn": target_role });
        if let Some(parameters) = class.parameters.as_ref().and_then(Value::as_object) {
            for (member, value) in parameters {
                target[member] = value.clone();
            }
        }
        let (status, body) = call(
            &router,
            "PutTargets",
            &json!({ "Rule": RULE, "Targets": [target] }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: PutTargets answered {status} {body}",
            class.case
        );
        assert_eq!(
            body["FailedEntryCount"],
            json!(0),
            "case {:?}: PutTargets reported a failed entry: {body}",
            class.case
        );

        let (status, listed) = call(&router, "ListTargetsByRule", &json!({ "Rule": RULE })).await;
        assert_eq!(
            status, 200,
            "case {:?}: ListTargetsByRule answered {status} {listed}",
            class.case
        );
        let stored: Vec<Value> = listed["Targets"].as_array().cloned().unwrap_or_default();
        let written = stored
            .iter()
            .find(|target| target["Id"] == json!("t1"))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected the accepted target to be stored, got {listed}",
                    class.case
                )
            });
        assert_eq!(
            written["Arn"],
            json!(class.arn),
            "case {:?}: expected the target's ARN as the request gave it, got {written}",
            class.case
        );
        assert_eq!(
            written["RoleArn"],
            json!(target_role),
            "case {:?}: expected the target to be read back with its role, got {written}",
            class.case
        );
    }
}
