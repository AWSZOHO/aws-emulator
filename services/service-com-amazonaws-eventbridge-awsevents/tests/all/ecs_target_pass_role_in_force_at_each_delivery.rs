// SPDX-License-Identifier: CC0-1.0

//! WHEN the `iam:PassRole` an AMAZON ECS TASK TARGET's delivery needs is decided: at every
//! invocation, against the documents in force on the target's role AT THAT MOMENT — never once,
//! when the target is registered.
//!
//! RULE: a rule target naming an Amazon ECS cluster is invoked by running the task its
//! `EcsParameters` describe, acting as the role the target names, which HANDS Amazon ECS the
//! roles that task assumes — so each delivery needs `iam:PassRole` on each of them ("to pass a
//! role to a service, a user must have permission to pass the role to the service") beside
//! `ecs:RunTask` on the revision, and that question is asked again for every matching event.
//! Therefore ONE stored target, untouched after `PutTargets` accepted it, launches a task whose
//! container's `awslogs` output reaches the configured group for exactly the events published
//! while the hand-over grant stands, and launches nothing at all for the events published while
//! it does not — in BOTH directions, because the decision follows the documents and not the
//! registration: writing the grant makes the next event launch, withdrawing it makes the next
//! event launch nothing, and writing it again launches once more.
//!
//! The sibling suite `ecs_target_pass_role_differential_logs` holds the same rule across TWO
//! targets of one rule, one permitted and one not, and the repair of the gated one; this one
//! holds the other half of "decided at invocation": that the SAME target answers the documents
//! as they stand at each delivery, so a grant that is taken away stops the launches it was
//! allowing. Every service the rule reaches — Amazon ECS, Amazon EC2, IAM and CloudWatch Logs —
//! is mounted beside EventBridge on ONE engine by [`crate::target_dispatch::emulator`], so every
//! value asserted is read back through the owning service's own API.
//!
//! The rows differ along what the rule generalises over: what the documents in force on the one
//! role say at the moment each event is delivered, taken through every transition between the
//! two states (never written, written, withdrawn, written again).

use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::{
    InvocationOutcome, NO_PERMISSIONS, SERVICE_PRINCIPAL,
};

use crate::ecs_task_target_delivery::given_routed_subnet;
use crate::log_group_target_delivery::logs;
use crate::target_dispatch::{
    described, ecs_ok, emulator, events, given_cluster, given_rule, iam, invocations,
    started_by_rule, trust_policy, xml_text, Emulator, DETAIL_TYPE, POLL_INTERVAL, REGION, SOURCE,
    TASK_LAUNCH_BUDGET,
};

/// The two actions one delivery to a task target performs.
const RUN_TASK_ACTION: &str = "ecs:RunTask";
const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The condition keys Amazon ECS and IAM publish for those two actions: the cluster a run places
/// its task in, and the service a role is handed to.
const CLUSTER_CONDITION_KEY: &str = "ecs:cluster";
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";

/// The service principal Amazon ECS assumes a task's roles as.
const TASKS_SERVICE_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";

/// The managed policy AWS publishes for a task execution role, which is how the
/// `logs:CreateLogStream` / `logs:PutLogEvents` the `awslogs` driver is initialised with are
/// granted.
const EXECUTION_ROLE_POLICY_ARN: &str =
    "arn:aws:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy";

/// The estate the one target stands on: the cluster it runs in, the family it runs, that
/// revision's one container, and the group the container's driver delivers into.
const CLUSTER: &str = "passrole-in-force";
const FAMILY: &str = "ebecs-passrole-in-force";
const CONTAINER: &str = "work";
const GROUP: &str = "/ecs/passrole-in-force";

/// The `awslogs-stream-prefix` the container's configuration names, which with the container's
/// name and the task's id is the stream the driver delivers into.
const STREAM_PREFIX: &str = "proof";

/// The image that container starts from: a release of the public gallery's `busybox`, whose
/// shell runs the overridden command.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The rule, its one target, and the names IAM holds the two roles under.
const RULE: &str = "ecs-passrole-in-force";
const TARGET_ID: &str = "task";
const TARGET_ROLE_NAME: &str = "events-ecs-passrole-in-force";
const EXECUTION_ROLE_NAME: &str = "ecs-passrole-in-force-execution";

/// The inline document the hand-over grant is written as, so withdrawing it is one call naming
/// it; the run's own grant is written under a name of its own and never touched.
const PASS_POLICY_NAME: &str = "pass";
const RUN_POLICY_NAME: &str = "run";

/// The marker every rendered command echoes, which is what a line in the group is read by.
const MARKER: &str = "in-force";

/// What is done to the target's role before the event of one phase is published.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edit {
    /// Nothing: the role carries whatever the phase before it left on it.
    Nothing,
    /// The hand-over grant is written onto it.
    Grant,
    /// The hand-over grant is taken off it.
    Withdraw,
}

/// One phase: what the documents say when this phase's event is delivered, and what that
/// delivery must therefore do.
struct Phase {
    case: &'static str,
    edit: Edit,
    /// The token this phase's event carries, which its target's transformer renders into the
    /// command of the container the launch runs.
    token: &'static str,
    /// Whether the delivery must launch a task — the verdict the rule gives for the documents
    /// this phase leaves in force.
    launches: bool,
}

/// The phases, taken through every transition between the two states of the one grant.
const PHASES: &[Phase] = &[
    Phase {
        case: "the hand-over grant has never been written",
        edit: Edit::Nothing,
        token: "p1",
        launches: false,
    },
    Phase {
        case: "the hand-over grant stands",
        edit: Edit::Grant,
        token: "p2",
        launches: true,
    },
    Phase {
        case: "the hand-over grant has been withdrawn again",
        edit: Edit::Withdraw,
        token: "p3",
        launches: false,
    },
    Phase {
        case: "the hand-over grant has been written once more",
        edit: Edit::Grant,
        token: "p4",
        launches: true,
    },
];

/// The document allowing the RUN itself: `ecs:RunTask` on every revision of the family, scoped
/// to the one cluster the run places into.
fn run_task_grant(family_arn: &str, cluster_arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": [RUN_TASK_ACTION],
            "Resource": format!("{family_arn}:*"),
            "Condition": { "ArnEquals": { CLUSTER_CONDITION_KEY: cluster_arn } },
        }],
    })
    .to_string()
}

/// The document allowing the HAND-OVER: `iam:PassRole` on the execution role, scoped to the
/// service the run hands it to.
fn pass_role_grant(execution_role_arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": [PASS_ROLE_ACTION],
            "Resource": execution_role_arn,
            "Condition": {
                "StringLike": { PASSED_TO_SERVICE_KEY: TASKS_SERVICE_PRINCIPAL },
            },
        }],
    })
    .to_string()
}

/// Write one inline document onto the target's role.
async fn put_role_policy(emulator: &Emulator, case: &str, name: &str, document: &str) {
    let (status, written) = iam(
        emulator,
        "PutRolePolicy",
        &[
            ("RoleName", TARGET_ROLE_NAME),
            ("PolicyName", name),
            ("PolicyDocument", document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy {name} answered {status}: {written}"
    );
}

/// Take one inline document back off the target's role.
async fn delete_role_policy(emulator: &Emulator, case: &str, name: &str) {
    let (status, removed) = iam(
        emulator,
        "DeleteRolePolicy",
        &[("RoleName", TARGET_ROLE_NAME), ("PolicyName", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteRolePolicy {name} answered {status}: {removed}"
    );
}

/// The task execution role every launch below names, carrying AWS's own managed policy for the
/// purpose; answers the ARN IAM minted for it.
async fn given_execution_role(emulator: &Emulator) -> String {
    let document = trust_policy(TASKS_SERVICE_PRINCIPAL);
    let (status, created) = iam(
        emulator,
        "CreateRole",
        &[
            ("RoleName", EXECUTION_ROLE_NAME),
            ("AssumeRolePolicyDocument", &document),
        ],
    )
    .await;
    assert_eq!(status, 200, "setup: CreateRole answered {status}: {created}");
    let arn = xml_text(&created, "Arn").unwrap_or_else(|| panic!("setup: no Arn in {created}"));
    let (status, attached) = iam(
        emulator,
        "AttachRolePolicy",
        &[
            ("RoleName", EXECUTION_ROLE_NAME),
            ("PolicyArn", EXECUTION_ROLE_POLICY_ARN),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: AttachRolePolicy answered {status}: {attached}"
    );
    arn
}

/// The role the target is invoked as, trusting `events.amazonaws.com` and carrying no document
/// of its own yet; answers its ARN.
async fn given_target_role(emulator: &Emulator) -> String {
    let document = trust_policy(SERVICE_PRINCIPAL);
    let (status, created) = iam(
        emulator,
        "CreateRole",
        &[
            ("RoleName", TARGET_ROLE_NAME),
            ("AssumeRolePolicyDocument", &document),
        ],
    )
    .await;
    assert_eq!(status, 200, "setup: CreateRole answered {status}: {created}");
    xml_text(&created, "Arn").unwrap_or_else(|| panic!("setup: no Arn in {created}"))
}

/// One `awsvpc`/Fargate revision whose single container delivers its own output through the
/// `awslogs` driver into [`GROUP`]; answers the ARN it was registered under.
///
/// The revision declares NO command: what the container runs is the override the target hands
/// over, which is what carries the delivered event's own token into the line the group holds.
async fn given_logging_revision(emulator: &Emulator, execution_role: &str) -> String {
    let registered = ecs_ok(
        emulator,
        "setup",
        "RegisterTaskDefinition",
        &json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": execution_role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": GROUP,
                        "awslogs-region": REGION,
                        "awslogs-stream-prefix": STREAM_PREFIX,
                    },
                },
            }],
        }),
    )
    .await;
    registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no taskDefinitionArn in {registered}"))
        .to_string()
}

/// The ARN of the FAMILY one revision ARN belongs to: the revision ARN without its revision
/// number, which is what a grant scoped to every revision of the family names.
fn family_arn(revision_arn: &str) -> String {
    revision_arn
        .rsplit_once(':')
        .map_or_else(|| revision_arn.to_string(), |(family, _)| family.to_string())
}

/// The one target: the cluster, the revision, the routed subnet, the role under test, and the
/// transformer rendering the delivered event's token into the container's command.
fn target(cluster_arn: &str, revision: &str, role: &str, subnet: &str) -> Value {
    json!({
        "Id": TARGET_ID,
        "Arn": cluster_arn,
        "RoleArn": role,
        "InputTransformer": {
            "InputPathsMap": { "token": "$.detail.token" },
            "InputTemplate": json!({
                "containerOverrides": [{
                    "name": CONTAINER,
                    "command": ["sh", "-c", format!("echo {MARKER}-<token>")],
                }],
            })
            .to_string(),
        },
        "EcsParameters": {
            "TaskDefinitionArn": revision,
            "TaskCount": 1,
            "LaunchType": "FARGATE",
            "NetworkConfiguration": {
                "awsvpcConfiguration": {
                    "Subnets": [subnet],
                    // The address the task's own interface holds, which is what lets the
                    // placement reach the registry its container's image is held in.
                    "AssignPublicIp": "ENABLED",
                },
            },
        },
    })
}

/// The line the container launched for the event carrying `token` writes.
fn proof_line(token: &str) -> String {
    format!("{MARKER}-{token}")
}

/// The command the transformer renders for the event carrying `token`.
fn rendered_command(token: &str) -> Vec<String> {
    vec![
        "sh".to_string(),
        "-c".to_string(),
        format!("echo {}", proof_line(token)),
    ]
}

/// Publish one matching event carrying `token`.
async fn publish_token(emulator: &Emulator, case: &str, token: &str) {
    let (status, body) = events(
        emulator,
        "PutEvents",
        &json!({
            "Entries": [{
                "Source": SOURCE,
                "DetailType": DETAIL_TYPE,
                "Detail": json!({ "token": token }).to_string(),
            }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutEvents answered {status} {body}"
    );
    assert_eq!(
        body["FailedEntryCount"],
        json!(0),
        "case {case:?}: PutEvents reported a failed entry: {body}"
    );
}

/// Every event the group holds, as `(stream, message)` pairs, read the way a consumer of the
/// group reads it.
async fn group_lines(emulator: &Emulator) -> Vec<(String, String)> {
    let (status, body) = logs(
        emulator,
        "FilterLogEvents",
        &json!({ "logGroupName": GROUP }),
    )
    .await;
    if status != 200 {
        // The group holds no stream until a container's driver opens one, which is the poll's
        // own business rather than a failure of this read.
        return Vec::new();
    }
    body["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| {
            Some((
                event["logStreamName"].as_str()?.to_string(),
                event["message"].as_str()?.to_string(),
            ))
        })
        .collect()
}

/// Look again until the group carries a line whose message is EXACTLY `wanted`, and answer the
/// stream it arrived in.
///
/// The wait is for the CONDITION — the launch, the container's start and the driver's delivery
/// are all owed by the clock — and the budget is generous: what is asserted is that the line
/// arrives, never how fast this host runs.
async fn delivered_stream(emulator: &Emulator, case: &str, wanted: &str) -> String {
    let deadline = Instant::now() + TASK_LAUNCH_BUDGET;
    loop {
        let lines = group_lines(emulator).await;
        if let Some((stream, _)) = lines.iter().find(|(_, message)| message == wanted) {
            return stream.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a line {wanted:?} in {GROUP} within \
             {TASK_LAUNCH_BUDGET:?}, got {lines:?}; EventBridge recorded {:?}",
            invocations(emulator)
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every task the rule's deliveries placed in the cluster, described — across both desired
/// statuses, because a container that echoes one line has ended by the time a reader looks, and
/// a task that RAN is still a task the rule launched.
async fn launched_tasks(emulator: &Emulator, case: &str, cluster: &str) -> Vec<Value> {
    let mut tasks: Vec<Value> = Vec::new();
    for desired in ["RUNNING", "STOPPED"] {
        let listed = ecs_ok(
            emulator,
            case,
            "ListTasks",
            &json!({
                "cluster": cluster,
                "startedBy": started_by_rule(RULE),
                "desiredStatus": desired,
            }),
        )
        .await;
        let arns: Vec<String> = listed["taskArns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|arn| arn.as_str().map(str::to_string))
            .collect();
        if arns.is_empty() {
            continue;
        }
        tasks.extend(described(emulator, case, cluster, &arns).await);
    }
    tasks
}

/// The commands one task's container overrides carry, one list per overridden container.
fn overridden_commands(task: &Value) -> Vec<Vec<String>> {
    task["overrides"]["containerOverrides"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| {
            entry["command"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|word| word.as_str().map(str::to_string))
                .collect()
        })
        .collect()
}

#[tokio::test]
async fn the_pass_role_grant_in_force_at_each_delivery_decides_that_delivery() {
    let emulator = emulator();
    let setup = "the estate the one target stands on";
    let subnet = given_routed_subnet(&emulator, setup).await;
    let cluster = given_cluster(&emulator, setup, CLUSTER).await;
    let (status, created) = logs(
        &emulator,
        "CreateLogGroup",
        &json!({ "logGroupName": GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateLogGroup answered {status}: {created}"
    );
    let execution_role = given_execution_role(&emulator).await;
    let revision = given_logging_revision(&emulator, &execution_role).await;
    let role = given_target_role(&emulator).await;

    // The run itself is granted once and never touched: the one document the phases move is the
    // hand-over, so nothing but it can account for a delivery answering differently.
    put_role_policy(
        &emulator,
        setup,
        RUN_POLICY_NAME,
        &run_task_grant(&family_arn(&revision), &cluster),
    )
    .await;
    let pass_grant = pass_role_grant(&execution_role);

    // The target is STORED once, with the role carrying no hand-over grant at all: the decision
    // is taken when the rule fires, not when the target is written (`given_rule` asserts
    // `FailedEntryCount` 0).
    given_rule(
        &emulator,
        RULE,
        json!([target(&cluster, &revision, &role, &subnet)]),
    )
    .await;

    let mut streams: Vec<String> = Vec::new();
    let mut launched: Vec<&str> = Vec::new();
    for (index, phase) in PHASES.iter().enumerate() {
        let case = phase.case;
        match phase.edit {
            Edit::Nothing => {}
            Edit::Grant => put_role_policy(&emulator, case, PASS_POLICY_NAME, &pass_grant).await,
            Edit::Withdraw => delete_role_policy(&emulator, case, PASS_POLICY_NAME).await,
        }
        publish_token(&emulator, case, phase.token).await;

        // Each matching event was handed to the one target, and what came of THAT handover is
        // what the documents then in force say.
        let recorded = invocations(&emulator);
        assert_eq!(
            recorded.len(),
            index + 1,
            "case {case:?}: every matching event must be handed to the target exactly once, \
             got {recorded:?}"
        );
        let outcome = &recorded[index].2;
        if phase.launches {
            assert_eq!(
                *outcome,
                InvocationOutcome::Invoked,
                "case {case:?}: the delivery must be made while the grant stands, got {outcome:?}"
            );
            launched.push(phase.token);
            // The launched container wrote its own line, in a stream of its own: each delivery
            // launches its own task, so no two lines share a stream.
            let stream = delivered_stream(&emulator, case, &proof_line(phase.token)).await;
            assert!(
                !streams.contains(&stream),
                "case {case:?}: each delivery launches its own task, so its line arrives in its \
                 own stream, got {stream:?} again among {streams:?}"
            );
            streams.push(stream);
        } else {
            match outcome {
                InvocationOutcome::Failed { code, message } => {
                    assert_eq!(
                        code, NO_PERMISSIONS,
                        "case {case:?}: a delivery the documents bar is refused for want of a \
                         permission, got {code:?} with {message:?}"
                    );
                    assert!(
                        message.contains(PASS_ROLE_ACTION) && message.contains(&execution_role),
                        "case {case:?}: the refusal must name the hand-over it is about \
                         ({PASS_ROLE_ACTION} on {execution_role}), got {message:?}"
                    );
                }
                other => panic!(
                    "case {case:?}: a delivery the documents bar must be refused, got {other:?}"
                ),
            }
            let lines = group_lines(&emulator).await;
            assert!(
                !lines
                    .iter()
                    .any(|(_, message)| message == &proof_line(phase.token)),
                "case {case:?}: no line of the barred delivery may reach {GROUP}, got {lines:?}"
            );
        }

        // Whatever the phase, the tasks the rule has placed are exactly the ones its permitted
        // deliveries account for: nothing is launched retroactively when the grant is written,
        // and nothing already launched is taken away when it is withdrawn.
        let placed = launched_tasks(&emulator, case, &cluster).await;
        let mut commands: Vec<Vec<Vec<String>>> =
            placed.iter().map(overridden_commands).collect();
        commands.sort();
        let mut expected: Vec<Vec<Vec<String>>> = launched
            .iter()
            .map(|token| vec![rendered_command(token)])
            .collect();
        expected.sort();
        assert_eq!(
            commands, expected,
            "case {case:?}: the rule's tasks must be exactly the ones its permitted deliveries \
             launched, each carrying the command its own event rendered; EventBridge recorded \
             {:?}",
            invocations(&emulator)
        );
    }
}
