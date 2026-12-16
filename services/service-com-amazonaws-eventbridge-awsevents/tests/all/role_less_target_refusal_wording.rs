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
//! The cross-account class is asserted over a second table as well, crossing the
//! RULE the target was submitted for with the FORM of the foreign ARN, so the one
//! sentence it owes is pinned against the rule name AWS's wording omits. A third
//! table crosses the BUS the rule itself lives on with the ACCOUNT and the CLASS of
//! the foreign resource, so neither the rule's name nor the bus it was submitted for
//! reaches that sentence either, against the foreign bus target accepted once it
//! names a role.
//!
//! The Systems Manager AUTOMATION DEFINITION class gets a table of its own for the
//! same reason, crossing the rule with the form of the runbook ARN (the document
//! name, the document version qualifier after it, the Region, the account and the
//! partition), and reading back that the refused target reached no rule — then the
//! same runbook accepted once it names a role and read back off
//! `ListTargetsByRule`.
//!
//! The Amazon ECS CLUSTER class gets one too, crossing the rule with the form of
//! the cluster ARN and with what the target carries beside it (no parameter block,
//! the task definition it runs, a Fargate task on an `awsvpc` network), then the
//! same targets accepted once they name a role and read back off
//! `ListTargetsByRule`.
//!
//! A last table crosses the target's class with how the RULE it was submitted for is
//! DEFINED — a `rate` schedule, a `cron` schedule, a disabled schedule and an event
//! pattern — because the sentence belongs to the target's class alone: neither the
//! rule's trigger nor its state reaches it.
//!
//! WHICH targets require a role at all is `tests/all/submitted_value_refusals.rs`'s
//! table; this one is about the sentence each is refused with. The harness (the
//! router over one engine and the `awsJson1_1` call) is that suite's.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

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

/// The whole sentence a target of another account carrying no role is refused
/// with, whatever rule it was submitted for: the member the request has to carry
/// and the target it is missing on, with the rule named nowhere.
///
/// The rows differ along the RULE the target is submitted for — the shortest name
/// `RuleName` admits, a name carrying every punctuation character of its pattern,
/// and the longest name it admits (`RuleName`, `@length` 1..64, `@pattern`
/// `^[\.\-_A-Za-z0-9]+$`, read off the `PutTargets` input) — and along the FORM of
/// the foreign ARN: the service it names, a qualifier on the resource, another
/// Region and another partition. None of them reaches the sentence, so a client
/// matching this refusal class reads one string.
#[tokio::test]
async fn the_cross_account_refusal_never_names_the_rule_it_was_submitted_for() {
    let router = emulator();
    // `RuleName` is `@length` 1..64 with `@pattern` ^[\.\-_A-Za-z0-9]+$: the
    // shortest name, one carrying each punctuation character the pattern admits,
    // and the longest.
    let rules = [
        ("the shortest rule name", "r".to_string()),
        ("a punctuated rule name", "orders.settle_v2-1".to_string()),
        ("the longest rule name", "x".repeat(64)),
    ];
    // Foreign targets differing along the service, the resource form, the Region
    // and the partition — the data stream, the one class worded about the rule, is
    // the table above's row.
    let targets = [
        (
            "a function of another account",
            format!("arn:aws:lambda:{REGION}:{FOREIGN_ACCOUNT}:function:settle"),
        ),
        (
            "an aliased function of another account",
            format!("arn:aws:lambda:{REGION}:{FOREIGN_ACCOUNT}:function:settle:live"),
        ),
        (
            "a topic of another account",
            format!("arn:aws:sns:{REGION}:{FOREIGN_ACCOUNT}:settlements"),
        ),
        (
            "a state machine of another account",
            format!("arn:aws:states:{REGION}:{FOREIGN_ACCOUNT}:stateMachine:settle"),
        ),
        (
            "a function of another account in another Region",
            format!("arn:aws:lambda:us-east-1:{FOREIGN_ACCOUNT}:function:settle"),
        ),
        (
            "a function of another account in another partition",
            format!("arn:aws-us-gov:lambda:us-gov-west-1:{FOREIGN_ACCOUNT}:function:settle"),
        ),
    ];
    for (rule_case, rule) in &rules {
        given_rule(&router, rule, PATTERN).await;
        for (target_case, arn) in &targets {
            let (status, body) = call(
                &router,
                "PutTargets",
                &json!({ "Rule": rule, "Targets": [{ "Id": "t1", "Arn": arn }] }),
            )
            .await;
            let case = format!("{rule_case} with {target_case}");
            assert_eq!(
                status, 400,
                "case {case:?}: expected the role-less target to be refused, got {status} {body}"
            );
            let code = error_code(&body);
            assert_eq!(
                code, "ValidationException",
                "case {case:?}: expected ValidationException, got {code:?} in {body}"
            );
            let expected = member_refusal(arn).expect("the refusal this class owes");
            let actual = message(&body);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}

/// The forms the ARN of a Systems Manager automation-definition target takes, as
/// the caller addresses the runbook: the document name, the document version
/// qualifier that follows it (`$DEFAULT`, `$LATEST` or a version number), and the
/// Region, the account and the partition the runbook belongs to. None of them
/// reaches the sentence — the refusal states the missing member and copies the ARN
/// the request gave.
fn automation_definitions(account: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "the default version of a runbook",
            format!("arn:aws:ssm:{REGION}:{account}:automation-definition/patch-now:$DEFAULT"),
        ),
        (
            "the latest version of a runbook",
            format!("arn:aws:ssm:{REGION}:{account}:automation-definition/patch-now:$LATEST"),
        ),
        (
            "a numbered version of a runbook",
            format!("arn:aws:ssm:{REGION}:{account}:automation-definition/patch-now:3"),
        ),
        (
            "a runbook named with no version",
            format!("arn:aws:ssm:{REGION}:{account}:automation-definition/patch-now"),
        ),
        (
            "a punctuated runbook name",
            format!(
                "arn:aws:ssm:{REGION}:{account}:automation-definition/\
                 Restart-Instance_v2.1:$DEFAULT"
            ),
        ),
        (
            "a runbook in another Region",
            format!("arn:aws:ssm:us-east-1:{account}:automation-definition/patch-now:$DEFAULT"),
        ),
        (
            "a runbook of another account",
            format!(
                "arn:aws:ssm:{REGION}:{FOREIGN_ACCOUNT}:automation-definition/patch-now:$DEFAULT"
            ),
        ),
        (
            "a runbook in another partition",
            format!("arn:aws-cn:ssm:cn-north-1:{account}:automation-definition/patch-now:$DEFAULT"),
        ),
    ]
}

/// The ARNs the rule currently carries, as `ListTargetsByRule` reports them.
async fn stored_target_arns(router: &MultiServiceRouter, rule: &str) -> Vec<String> {
    let (status, body) = call(router, "ListTargetsByRule", &json!({ "Rule": rule })).await;
    assert_eq!(
        status, 200,
        "ListTargetsByRule on {rule} answered {status} {body}"
    );
    body["Targets"]
        .as_array()
        .map(|targets| {
            targets
                .iter()
                .map(|target| target["Arn"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// A role-less automation-definition target is refused with the sentence its class
/// owes whatever runbook it names and whatever rule it was submitted for, and the
/// refused target reaches the rule nowhere.
///
/// The rows cross the FORM of the runbook ARN ([`automation_definitions`]) with the
/// RULE the target is submitted for (`RuleName`, `@length` 1..64, `@pattern`
/// `^[\.\-_A-Za-z0-9]+$`, read off the `PutTargets` input: the shortest name it
/// admits and the longest), so neither the runbook's own shape nor the rule's name
/// changes the one string a client matches.
#[tokio::test]
async fn a_role_less_automation_definition_is_refused_whatever_runbook_it_names() {
    let router = emulator();
    let account = engine::emulator_account_id();
    let rules = [
        ("the shortest rule name", "a".to_string()),
        ("the longest rule name", "r".repeat(64)),
    ];
    for (rule_case, rule) in &rules {
        given_rule(&router, rule, PATTERN).await;
        for (target_case, arn) in &automation_definitions(account) {
            let (status, body) = call(
                &router,
                "PutTargets",
                &json!({ "Rule": rule, "Targets": [{ "Id": "runbook", "Arn": arn }] }),
            )
            .await;
            let case = format!("{rule_case} with {target_case}");
            assert_eq!(
                status, 400,
                "case {case:?}: expected the role-less runbook target to be refused, got \
                 {status} {body}"
            );
            let code = error_code(&body);
            assert_eq!(
                code, "ValidationException",
                "case {case:?}: expected ValidationException, got {code:?} in {body}"
            );
            let expected = member_refusal(arn).expect("the refusal this class owes");
            let actual = message(&body);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            let stored = stored_target_arns(&router, rule).await;
            assert!(
                stored.is_empty(),
                "case {case:?}: expected the refused target to reach the rule nowhere, got \
                 {stored:?}"
            );
        }
    }
}

/// The same runbook targets, each accepted once it names a role and read back off
/// `ListTargetsByRule` carrying the ARN and the role the request gave: what the
/// refusal above is about is the missing member and nothing else about the target.
///
/// The rows are the runbook forms of this account and Region
/// ([`automation_definitions`]); where a runbook lives is the refusal table's axis,
/// not this one's.
#[tokio::test]
async fn a_runbook_target_naming_a_role_is_stored_as_the_request_gave_it() {
    let router = emulator();
    let account = engine::emulator_account_id();
    let rule = "runbook-role-named";
    given_rule(&router, rule, PATTERN).await;
    let role = format!("arn:aws:iam::{account}:role/events-run-automation");
    let runbooks: Vec<(&'static str, String)> = automation_definitions(account)
        .into_iter()
        .filter(|(_, arn)| arn.contains(&format!(":ssm:{REGION}:{account}:")))
        .collect();
    assert!(
        runbooks.len() >= 4,
        "expected the runbook table to hold the forms of this account and Region, got {}",
        runbooks.len()
    );
    for (case, arn) in &runbooks {
        let (status, body) = call(
            &router,
            "PutTargets",
            &json!({
                "Rule": rule,
                "Targets": [{ "Id": "runbook", "Arn": arn, "RoleArn": role }],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the runbook naming a role to be accepted, got {status} \
             {body}"
        );
        let failed = body["FailedEntryCount"].as_i64().unwrap_or_default();
        assert_eq!(
            failed, 0,
            "case {case:?}: expected no failed entry, got {failed} in {body}"
        );
        let stored = stored_target_arns(&router, rule).await;
        assert_eq!(
            stored,
            vec![arn.clone()],
            "case {case:?}: expected the rule to carry the runbook the request named, got \
             {stored:?}"
        );
        let (status, listed) = call(&router, "ListTargetsByRule", &json!({ "Rule": rule })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListTargetsByRule answered {status} {listed}"
        );
        let stored_role = listed["Targets"][0]["RoleArn"].as_str().unwrap_or_default();
        assert_eq!(
            stored_role, role,
            "case {case:?}: expected the stored target to carry the role the request named, got \
             {stored_role:?} in {listed}"
        );
    }
}

/// The forms the ARN of an Amazon ECS target takes, as the caller addresses the
/// CLUSTER the task runs in: the cluster name, and the Region, the account and the
/// partition the cluster belongs to. None of them reaches the sentence — the
/// refusal states the missing member and copies the ARN the request gave.
fn ecs_clusters(account: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "a cluster of this account and Region",
            format!("arn:aws:ecs:{REGION}:{account}:cluster/orders"),
        ),
        (
            "a punctuated cluster name",
            format!("arn:aws:ecs:{REGION}:{account}:cluster/orders-settle_v2"),
        ),
        (
            // A cluster of another Region, which the role requirement is stated
            // AHEAD of: `put_targets` judges the role a target names
            // (`target_role_violation`) before the rest of what the target asks
            // for (`target_violation`, which owns the Region-mismatch sentence of
            // `tests/all/ecs_target_region_mismatch_sentence.rs`), so what this
            // row reads is the missing member.
            "a cluster in another Region",
            format!("arn:aws:ecs:us-east-1:{account}:cluster/orders"),
        ),
        (
            "a cluster of another account",
            format!("arn:aws:ecs:{REGION}:{FOREIGN_ACCOUNT}:cluster/orders"),
        ),
        (
            "a cluster in another partition",
            format!("arn:aws-cn:ecs:cn-north-1:{account}:cluster/orders"),
        ),
    ]
}

/// The SHAPES an Amazon ECS target is submitted in beside its ARN: the members
/// carried alongside `Arn`, from none at all through the task definition the
/// delivery runs to a Fargate task on an `awsvpc` network (`Target$EcsParameters`,
/// whose `TaskDefinitionArn` is `@required`, with `TaskCount`, `LaunchType` and the
/// `NetworkConfiguration$awsvpcConfiguration` of
/// `smithy_query(query="shape",shape="EcsParameters")`). What the target carries
/// beside its role does not word the refusal.
fn ecs_target_shapes(account: &str) -> Vec<(&'static str, Value)> {
    let task_definition = format!("arn:aws:ecs:{REGION}:{account}:task-definition/settle:7");
    vec![
        ("carrying no parameter block", json!({})),
        (
            "carrying the task definition it runs",
            json!({ "EcsParameters": { "TaskDefinitionArn": task_definition } }),
        ),
        (
            "carrying a Fargate task on an awsvpc network",
            json!({
                "EcsParameters": {
                    "TaskDefinitionArn": task_definition,
                    "TaskCount": 2,
                    "LaunchType": "FARGATE",
                    "NetworkConfiguration": {
                        "awsvpcConfiguration": {
                            "Subnets": ["subnet-0123456789abcdef0"],
                            "SecurityGroups": ["sg-0123456789abcdef0"],
                            "AssignPublicIp": "ENABLED",
                        },
                    },
                },
            }),
        ),
    ]
}

/// One `Targets` entry: the ARN, the members of `shape` beside it, and the role
/// where the request names one.
fn ecs_target_entry(arn: &str, shape: &Value, role: Option<&str>) -> Value {
    let mut target = json!({ "Id": "cluster", "Arn": arn });
    if let Some(role) = role {
        target["RoleArn"] = json!(role);
    }
    for (member, value) in shape.as_object().into_iter().flatten() {
        target[member.as_str()] = value.clone();
    }
    target
}

/// A role-less Amazon ECS target is refused with the sentence the class owes —
/// the MEMBER the request has to carry and the target it is missing on, with the
/// rule named nowhere — whatever cluster it names, whatever it carries beside its
/// ARN and whatever rule it was submitted for, and the refused target reaches the
/// rule nowhere.
///
/// The rows cross the FORM of the cluster ARN ([`ecs_clusters`]) with the SHAPE of
/// the target ([`ecs_target_shapes`]) and with the RULE it is submitted for
/// (`RuleName`, `@length` 1..64, `@pattern` `^[\.\-_A-Za-z0-9]+$`, read off the
/// `PutTargets` input: the shortest name it admits and the longest), so none of
/// them changes the one string a client matches. The shape rows also pin the
/// PRECEDENCE: a target carrying no `EcsParameters` either is refused for the role
/// it left out, not for the parameter block.
#[tokio::test]
async fn a_role_less_ecs_target_is_refused_whatever_cluster_it_names() {
    let router = emulator();
    let account = engine::emulator_account_id();
    let rules = [
        ("the shortest rule name", "e".to_string()),
        ("the longest rule name", "c".repeat(64)),
    ];
    for (rule_case, rule) in &rules {
        given_rule(&router, rule, PATTERN).await;
        for (cluster_case, arn) in &ecs_clusters(account) {
            for (shape_case, shape) in &ecs_target_shapes(account) {
                let (status, body) = call(
                    &router,
                    "PutTargets",
                    &json!({ "Rule": rule, "Targets": [ecs_target_entry(arn, shape, None)] }),
                )
                .await;
                let case = format!("{rule_case} with {cluster_case} {shape_case}");
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the role-less ECS target to be refused, got \
                     {status} {body}"
                );
                let code = error_code(&body);
                assert_eq!(
                    code, "ValidationException",
                    "case {case:?}: expected ValidationException, got {code:?} in {body}"
                );
                let expected = member_refusal(arn).expect("the refusal this class owes");
                let actual = message(&body);
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected {expected:?}, got {actual:?}"
                );
                let stored = stored_target_arns(&router, rule).await;
                assert!(
                    stored.is_empty(),
                    "case {case:?}: expected the refused target to reach the rule nowhere, got \
                     {stored:?}"
                );
            }
        }
    }
}

/// The accounts AWS writes its own documentation examples with, used here as
/// accounts that are NOT the one these calls are signed for.
const DOCUMENTATION_ACCOUNTS: [&str; 2] = ["111122223333", "444455556666"];

/// The ARNs the rule `rule` of the bus `bus` carries, as `ListTargetsByRule`
/// reports them — the default bus when `bus` is `None`.
async fn stored_arns_on_bus(
    router: &MultiServiceRouter,
    bus: Option<&str>,
    rule: &str,
) -> Vec<String> {
    let mut request = json!({ "Rule": rule });
    if let Some(bus) = bus {
        request["EventBusName"] = json!(bus);
    }
    let (status, body) = call(router, "ListTargetsByRule", &request).await;
    assert_eq!(
        status, 200,
        "ListTargetsByRule on {rule} answered {status} {body}"
    );
    body["Targets"]
        .as_array()
        .map(|targets| {
            targets
                .iter()
                .map(|target| target["Arn"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// A rule matching [`PATTERN`] on `bus` (the default bus when `bus` is `None`),
/// asserted to be written.
async fn given_rule_on_bus(router: &MultiServiceRouter, bus: Option<&str>, rule: &str) {
    let mut request = json!({ "Name": rule, "EventPattern": PATTERN });
    if let Some(bus) = bus {
        let (status, body) = call(router, "CreateEventBus", &json!({ "Name": bus })).await;
        assert_eq!(status, 200, "CreateEventBus {bus} answered {status} {body}");
        request["EventBusName"] = json!(bus);
    }
    let (status, body) = call(router, "PutRule", &request).await;
    assert_eq!(status, 200, "PutRule {rule} answered {status} {body}");
}

/// One class of resource another account owns: what it is, how a target naming it
/// writes its ARN for the account that owns it, and whether a COMPLETE request
/// naming it is admitted at all.
struct ForeignClass {
    case: &'static str,
    arn_of: fn(&str) -> String,
    admitted: bool,
}

/// The foreign classes the table below spans, differing along the SERVICE and the
/// resource form the ARN names.
fn foreign_classes() -> [ForeignClass; 6] {
    [
        ForeignClass {
            case: "a function",
            arn_of: |owner| format!("arn:aws:lambda:{REGION}:{owner}:function:settle"),
            admitted: false,
        },
        ForeignClass {
            case: "an aliased function",
            arn_of: |owner| format!("arn:aws:lambda:{REGION}:{owner}:function:settle:live"),
            admitted: false,
        },
        ForeignClass {
            case: "a topic",
            arn_of: |owner| format!("arn:aws:sns:{REGION}:{owner}:settlements"),
            admitted: false,
        },
        ForeignClass {
            case: "a queue",
            arn_of: |owner| format!("arn:aws:sqs:{REGION}:{owner}:settlements"),
            admitted: false,
        },
        ForeignClass {
            case: "a state machine",
            arn_of: |owner| format!("arn:aws:states:{REGION}:{owner}:stateMachine:settle"),
            admitted: false,
        },
        // The ONE destination of another account a rule reaches: that account's own
        // event bus, which a complete request naming it is admitted for.
        ForeignClass {
            case: "an event bus",
            arn_of: |owner| format!("arn:aws:events:{REGION}:{owner}:event-bus/forwarded"),
            admitted: true,
        },
    ]
}

/// The sentence a cross-account target carrying no `RoleArn` is refused with,
/// whatever BUS the rule it was submitted for lives on: 400 `ValidationException`
/// with `RoleArn is required for target <arn>.`, naming neither the rule nor its
/// bus, and the refused target reaching the rule's target list nowhere.
///
/// The rows cross the BUS the rule lives on (the account's default bus and a custom
/// one) with the ACCOUNT the foreign resource belongs to and the CLASS it belongs to
/// (a function, an aliased function, a topic, a queue, a state machine and the one
/// foreign destination a rule reaches, that account's own event bus), against the
/// positive control that closes each row: the same foreign BUS target accepted once
/// it names a role and read back off `ListTargetsByRule`.
///
/// WHICH foreign destinations a complete request may name — the access verdict the
/// role requirement is stated ahead of — is `tests/all/cross_account_target_role.rs`
/// and `tests/all/cross_account_target_role_precedence.rs`; this table is about the
/// one sentence a client matches and the bus axis those suites do not cross.
#[tokio::test]
async fn the_cross_account_role_refusal_never_names_the_bus_it_was_submitted_for() {
    let router = emulator();
    let account = engine::emulator_account_id();
    let role = format!("arn:aws:iam::{account}:role/events-cross-account");
    let classes = foreign_classes();
    // Whether the rule the targets are submitted for lives on a custom bus or on
    // the account's default one.
    let buses = [("the default bus", false), ("a custom bus", true)];

    for (bus_case, custom) in buses {
        for (index, owner) in DOCUMENTATION_ACCOUNTS.iter().enumerate() {
            let own_bus = format!("orders-{index}");
            let bus = custom.then_some(own_bus.as_str());
            let rule = format!("xacct-{}-{index}", bus.unwrap_or("default"));
            given_rule_on_bus(&router, bus, &rule).await;
            for ForeignClass {
                case: class_case,
                arn_of,
                admitted,
            } in &classes
            {
                let arn = arn_of(owner);
                let case = format!("{class_case} of {owner} on {bus_case}");
                let mut request = json!({
                    "Rule": rule,
                    "Targets": [{ "Id": "t1", "Arn": arn }],
                });
                if let Some(bus) = bus {
                    request["EventBusName"] = json!(bus);
                }
                let (status, body) = call(&router, "PutTargets", &request).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the role-less foreign target to be refused, got \
                     {status} {body}"
                );
                let code = error_code(&body);
                assert_eq!(
                    code, "ValidationException",
                    "case {case:?}: expected ValidationException, got {code:?} in {body}"
                );
                let expected = member_refusal(&arn).expect("the refusal this class owes");
                let actual = message(&body);
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected {expected:?}, got {actual:?}"
                );
                assert!(
                    !actual.contains(rule.as_str()),
                    "case {case:?}: the refusal must name the rule nowhere, got {actual:?}"
                );
                if let Some(bus) = bus {
                    assert!(
                        !actual.contains(bus),
                        "case {case:?}: the refusal must name the rule's bus nowhere, got \
                         {actual:?}"
                    );
                }
                let stored = stored_arns_on_bus(&router, bus, &rule).await;
                assert!(
                    stored.is_empty(),
                    "case {case:?}: expected the refused target to reach the rule nowhere, got \
                     {stored:?}"
                );

                if !*admitted {
                    continue;
                }
                // The positive control: the one foreign destination a rule reaches
                // is installed once the same entry names a role, so no row passes
                // by refusing everything.
                request["Targets"][0]["RoleArn"] = json!(role);
                let (status, body) = call(&router, "PutTargets", &request).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the foreign bus naming a role to be accepted, got \
                     {status} {body}"
                );
                let stored = stored_arns_on_bus(&router, bus, &rule).await;
                assert_eq!(
                    stored,
                    vec![arn.clone()],
                    "case {case:?}: expected the rule to carry the bus the request named, got \
                     {stored:?}"
                );
            }
        }
    }
}

/// The same ECS targets, each accepted once it names a role and read back off
/// `ListTargetsByRule` carrying the ARN, the role and the task definition the
/// request gave: what the refusal above is about is the missing member and nothing
/// else about the target.
///
/// The rows are the clusters of this account ([`ecs_clusters`]) crossed with the
/// shapes that carry the `EcsParameters` such a target is invoked through; where a
/// cluster lives is the refusal table's axis, not this one's.
#[tokio::test]
async fn an_ecs_target_naming_a_role_is_stored_as_the_request_gave_it() {
    let router = emulator();
    let account = engine::emulator_account_id();
    let rule = "ecs-role-named";
    given_rule(&router, rule, PATTERN).await;
    let role = format!("arn:aws:iam::{account}:role/events-run-task");
    let clusters: Vec<(&'static str, String)> = ecs_clusters(account)
        .into_iter()
        .filter(|(_, arn)| arn.contains(&format!(":ecs:{REGION}:{account}:")))
        .collect();
    assert!(
        clusters.len() >= 2,
        "expected the cluster table to hold the forms of this account and Region, got {}",
        clusters.len()
    );
    let parameterised: Vec<(&'static str, Value)> = ecs_target_shapes(account)
        .into_iter()
        .filter(|(_, shape)| shape.get("EcsParameters").is_some())
        .collect();
    for (cluster_case, arn) in &clusters {
        for (shape_case, shape) in &parameterised {
            let case = format!("{cluster_case} {shape_case}");
            let (status, body) = call(
                &router,
                "PutTargets",
                &json!({
                    "Rule": rule,
                    "Targets": [ecs_target_entry(arn, shape, Some(&role))],
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the ECS target naming a role to be accepted, got \
                 {status} {body}"
            );
            let failed = body["FailedEntryCount"].as_i64().unwrap_or_default();
            assert_eq!(
                failed, 0,
                "case {case:?}: expected no failed entry, got {failed} in {body}"
            );
            let stored = stored_target_arns(&router, rule).await;
            assert_eq!(
                stored,
                vec![arn.clone()],
                "case {case:?}: expected the rule to carry the cluster the request named, got \
                 {stored:?}"
            );
            let (status, listed) =
                call(&router, "ListTargetsByRule", &json!({ "Rule": rule })).await;
            assert_eq!(
                status, 200,
                "case {case:?}: ListTargetsByRule answered {status} {listed}"
            );
            let stored_role = listed["Targets"][0]["RoleArn"].as_str().unwrap_or_default();
            assert_eq!(
                stored_role, role,
                "case {case:?}: expected the stored target to carry the role the request named, \
                 got {stored_role:?} in {listed}"
            );
            let expected_definition = shape["EcsParameters"]["TaskDefinitionArn"]
                .as_str()
                .expect("the shape names the task definition it runs");
            let stored_definition = listed["Targets"][0]["EcsParameters"]["TaskDefinitionArn"]
                .as_str()
                .unwrap_or_default();
            assert_eq!(
                stored_definition, expected_definition,
                "case {case:?}: expected the stored target to carry the task definition the \
                 request named, got {stored_definition:?} in {listed}"
            );
        }
    }
}

/// How the rule a target is submitted for is DEFINED: the members `PutRule` is
/// given beside the rule's name — the trigger (a `rate` schedule, a `cron`
/// schedule or an `EventPattern`) and the state the rule is in.
struct Trigger {
    case: &'static str,
    members: Value,
}

/// The trigger forms the table below spans. `ScheduleExpression` documents the two
/// forms a schedule takes ("cron(0 20 * * ? *)" and "rate(5 minutes)"), and `State`
/// the two states a rule is in; a rule may also carry an `EventPattern` instead,
/// which is the axis the tables above hold fixed.
fn triggers() -> Vec<Trigger> {
    vec![
        Trigger {
            case: "a rate schedule",
            members: json!({ "ScheduleExpression": "rate(5 minutes)", "State": "ENABLED" }),
        },
        Trigger {
            case: "a cron schedule",
            members: json!({ "ScheduleExpression": "cron(0 20 * * ? *)", "State": "ENABLED" }),
        },
        Trigger {
            case: "a disabled rate schedule",
            members: json!({ "ScheduleExpression": "rate(1 hour)", "State": "DISABLED" }),
        },
        Trigger {
            case: "an event pattern",
            members: json!({ "EventPattern": PATTERN }),
        },
        Trigger {
            case: "a described event pattern",
            members: json!({ "EventPattern": PATTERN, "Description": "settlement fan-out" }),
        },
    ]
}

/// The sentence a role-less target is refused with does not depend on HOW the rule
/// it was submitted for is defined: a scheduled rule and a pattern-matched rule are
/// refused with the one sentence that target's class owes, and the refused target
/// reaches the rule's target list nowhere.
///
/// The rows cross the rule's trigger ([`triggers`]: a rate schedule, a cron
/// schedule, a disabled schedule, an event pattern and a described pattern) with the
/// target's class — a Step Functions state machine and an Amazon ECS cluster, worded
/// about the missing member, the Kinesis data stream, the one class worded about the
/// rule, and a queue of this account as the positive control a role is not required
/// for at all. Each row closes by accepting the same state machine once it names a
/// role and reading it back off `ListTargetsByRule`, so no row passes by refusing
/// everything.
#[tokio::test]
async fn the_refusal_is_worded_the_same_however_the_rule_is_defined() {
    let router = emulator();
    let account = engine::emulator_account_id();
    let role = format!("arn:aws:iam::{account}:role/events-invoke-target");
    let state_machine = format!("arn:aws:states:{REGION}:{account}:stateMachine:settle");
    let cluster = format!("arn:aws:ecs:{REGION}:{account}:cluster/orders");
    let stream = format!("arn:aws:kinesis:{REGION}:{account}:stream/telemetry");
    let queue = format!("arn:aws:sqs:{REGION}:{account}:settlements");

    for (index, trigger) in triggers().into_iter().enumerate() {
        let rule = format!("triggered-{index}");
        let mut request = json!({ "Name": rule });
        for (member, value) in trigger
            .members
            .as_object()
            .expect("the trigger is written as members")
        {
            request[member] = value.clone();
        }
        let (status, body) = call(&router, "PutRule", &request).await;
        assert_eq!(
            status, 200,
            "case {:?}: PutRule answered {status} {body}",
            trigger.case
        );

        let refused = [
            (
                "a Step Functions state machine",
                &state_machine,
                member_refusal(&state_machine),
            ),
            ("an Amazon ECS cluster", &cluster, member_refusal(&cluster)),
            (
                "a Kinesis data stream",
                &stream,
                rule_refusal(&rule, &stream),
            ),
        ];
        for (class, arn, expected) in refused {
            let case = format!("{} with {class}", trigger.case);
            let expected = expected.expect("the refusal this class owes");
            let (status, body) = call(
                &router,
                "PutTargets",
                &json!({ "Rule": rule, "Targets": [{ "Id": "t1", "Arn": arn }] }),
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
            let actual = message(&body);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            // Nothing about how the rule is defined reaches the sentence: only the
            // class worded about the rule names it at all, and the trigger never does.
            if !expected.starts_with("Rule ") {
                assert!(
                    !actual.contains(rule.as_str()),
                    "case {case:?}: the refusal must name the rule nowhere, got {actual:?}"
                );
            }
            for (_, value) in trigger
                .members
                .as_object()
                .expect("the trigger is written as members")
            {
                let written = value.as_str().unwrap_or_default();
                assert!(
                    !written.is_empty() && !actual.contains(written),
                    "case {case:?}: the refusal must name the rule's {written:?} nowhere, got \
                     {actual:?}"
                );
            }
            let stored = stored_target_arns(&router, &rule).await;
            assert!(
                stored.is_empty(),
                "case {case:?}: expected the refused target to reach the rule nowhere, got \
                 {stored:?}"
            );
        }

        // A class invoked under its own resource-based policy is accepted carrying no
        // role whatever the rule's trigger is.
        let (status, body) = call(
            &router,
            "PutTargets",
            &json!({ "Rule": rule, "Targets": [{ "Id": "q1", "Arn": queue }] }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected a target that needs no role to be accepted, got {status} {body}",
            trigger.case
        );
        // And the refused state machine is installed once the same entry names a role.
        let (status, body) = call(
            &router,
            "PutTargets",
            &json!({
                "Rule": rule,
                "Targets": [{ "Id": "sm1", "Arn": state_machine, "RoleArn": role }],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the state machine naming a role to be accepted, got {status} \
             {body}",
            trigger.case
        );
        let mut stored = stored_target_arns(&router, &rule).await;
        stored.sort();
        let mut wanted = vec![queue.clone(), state_machine.clone()];
        wanted.sort();
        assert_eq!(
            stored, wanted,
            "case {:?}: expected the rule to carry the accepted targets, got {stored:?}",
            trigger.case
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
