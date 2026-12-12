// SPDX-License-Identifier: CC0-1.0

//! How `PutTargets` WORDS the refusal of a target that names no `RoleArn` for an
//! invocation EventBridge could only make as one, driven over the wire
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.<Operation>`) through the
//! real `MultiServiceRouter`, so the sentence is read where a client reads it: off
//! the error body of the call.
//!
//! The RULE asserted here: the refusal is `400` `ValidationException`, and its
//! message is worded by the target's CLASS — the Amazon Kinesis DATA STREAM class
//! names the rule the target was submitted for (`Rule <rule> does not have RoleArn
//! assigned to invoke target <arn>.`), and every other class states the member the
//! request has to carry (`RoleArn is required for target <arn>.`), naming the rule
//! nowhere. Both carry the target's ARN exactly as the request gave it, and nothing
//! else is interpolated.
//!
//! The table spans the class rather than one case: the rows differ along the
//! SERVICE and resource type the target names — a Step Functions state machine, an
//! Amazon ECS cluster, an EC2 instance, a Systems Manager automation definition, an
//! event bus, a data stream — and along WHY the role is required (the class is one
//! EventBridge invokes as a role, or the resource belongs to another account),
//! against the positive controls: a target of a class invoked under its own
//! resource-based policy, which is accepted carrying no role, and the same
//! role-less target accepted once it names one.
//!
//! WHICH targets require a role at all is `tests/all/submitted_value_refusals.rs`'s
//! table; this one is about the sentence each is refused with. The harness (the
//! router over one engine and the `awsJson1_1` call) is that suite's.

use serde_json::json;

use crate::submitted_value_refusals::{call, emulator, error_code, given_rule, message};

/// The region every request below is signed for, as the shared harness signs them.
const REGION: &str = "eu-west-2";

/// The pattern the rules below match on.
const PATTERN: &str = r#"{"source":["com.demo.orders"]}"#;

/// An account that is not the one these calls are signed for.
const FOREIGN_ACCOUNT: &str = "210987654321";

/// One row: what the target is, its ARN, and the whole sentence the refusal owes —
/// `None` for a target this operation accepts carrying no role.
struct Row {
    case: &'static str,
    arn: String,
    refusal: Option<String>,
}

/// The refusal every class but the data stream is worded with: the MEMBER the
/// request has to carry and the target it is missing on.
fn member_refusal(arn: &str) -> Option<String> {
    Some(format!("RoleArn is required for target {arn}."))
}

/// The refusal the DATA STREAM class is worded with: the rule the target was
/// submitted for and the target it could not be assigned a role for.
fn rule_refusal(rule: &str, arn: &str) -> Option<String> {
    Some(format!(
        "Rule {rule} does not have RoleArn assigned to invoke target {arn}."
    ))
}

#[tokio::test]
async fn a_role_less_target_is_refused_in_the_wording_of_its_own_class() {
    let router = emulator();
    let account = engine::emulator_account_id();
    let rule = "role-less-wording";
    given_rule(&router, rule, PATTERN).await;
    let rows = {
        let state_machine = format!("arn:aws:states:{REGION}:{account}:stateMachine:settle");
        let cluster = format!("arn:aws:ecs:{REGION}:{account}:cluster/orders");
        let instance = format!("arn:aws:ec2:{REGION}:{account}:instance/i-0123456789abcdef0");
        let runbook =
            format!("arn:aws:ssm:{REGION}:{account}:automation-definition/patch-now:$DEFAULT");
        let bus = format!("arn:aws:events:{REGION}:{account}:event-bus/forwarded");
        let foreign_function =
            format!("arn:aws:lambda:{REGION}:{FOREIGN_ACCOUNT}:function:settle");
        let stream = format!("arn:aws:kinesis:{REGION}:{account}:stream/telemetry");
        let foreign_queue = format!("arn:aws:sqs:{REGION}:{FOREIGN_ACCOUNT}:settlements");
        let queue = format!("arn:aws:sqs:{REGION}:{account}:settlements");
        vec![
            Row {
                case: "a Step Functions state machine",
                refusal: member_refusal(&state_machine),
                arn: state_machine,
            },
            Row {
                case: "an Amazon ECS cluster",
                refusal: member_refusal(&cluster),
                arn: cluster,
            },
            Row {
                case: "an EC2 instance",
                refusal: member_refusal(&instance),
                arn: instance,
            },
            Row {
                case: "a Systems Manager automation definition",
                refusal: member_refusal(&runbook),
                arn: runbook,
            },
            Row {
                case: "an event bus",
                refusal: member_refusal(&bus),
                arn: bus,
            },
            Row {
                // The role is required because the resource belongs to ANOTHER
                // account, not because of the class: a function of this account is
                // invoked under its own resource-based policy.
                case: "a function of another account",
                refusal: member_refusal(&foreign_function),
                arn: foreign_function,
            },
            Row {
                case: "a queue of another account",
                refusal: member_refusal(&foreign_queue),
                arn: foreign_queue,
            },
            Row {
                case: "a Kinesis data stream",
                refusal: rule_refusal(rule, &stream),
                arn: stream,
            },
            Row {
                // The positive control: a class invoked under its own
                // resource-based policy needs no role at all.
                case: "a queue of this account",
                refusal: None,
                arn: queue,
            },
        ]
    };

    for row in &rows {
        let target = json!({ "Id": "t1", "Arn": row.arn });
        let (status, body) = call(
            &router,
            "PutTargets",
            &json!({ "Rule": rule, "Targets": [target] }),
        )
        .await;
        let Some(expected) = row.refusal.as_deref() else {
            assert_eq!(
                status, 200,
                "case {:?}: expected a target that needs no role to be accepted, got {status} \
                 {body}",
                row.case
            );
            continue;
        };
        assert_eq!(
            status, 400,
            "case {:?}: expected the role-less target to be refused, got {status} {body}",
            row.case
        );
        let code = error_code(&body);
        assert_eq!(
            code, "ValidationException",
            "case {:?}: expected ValidationException, got {code:?} in {body}",
            row.case
        );
        let actual = message(&body);
        assert_eq!(
            actual, expected,
            "case {:?}: expected {expected:?}, got {actual:?}",
            row.case
        );
        // The sentence names the target's ARN as the request gave it, and the rule
        // only where that class's wording does.
        assert!(
            actual.contains(&row.arn),
            "case {:?}: the refusal must name the target {:?}, got {actual:?}",
            row.case,
            row.arn
        );
    }
}

#[tokio::test]
async fn naming_a_role_admits_the_same_target() {
    let router = emulator();
    let account = engine::emulator_account_id();
    let rule = "role-named-wording";
    given_rule(&router, rule, PATTERN).await;
    let role = format!("arn:aws:iam::{account}:role/events-invoke");
    // The classes the table above refuses, each accepted once it names a role: the
    // refusal is about the MISSING member and nothing else about the target.
    let targets = [
        (
            "a Step Functions state machine",
            format!("arn:aws:states:{REGION}:{account}:stateMachine:settle"),
        ),
        (
            "a Kinesis data stream",
            format!("arn:aws:kinesis:{REGION}:{account}:stream/telemetry"),
        ),
        (
            "a Systems Manager automation definition",
            format!("arn:aws:ssm:{REGION}:{account}:automation-definition/patch-now:$DEFAULT"),
        ),
    ];
    for (case, arn) in &targets {
        let (status, body) = call(
            &router,
            "PutTargets",
            &json!({
                "Rule": rule,
                "Targets": [{ "Id": "t1", "Arn": arn, "RoleArn": role }],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the target naming a role to be accepted, got {status} {body}"
        );
        let failed = body["FailedEntryCount"].as_i64().unwrap_or_default();
        assert_eq!(
            failed, 0,
            "case {case:?}: expected no failed entry, got {failed} in {body}"
        );
    }
}
