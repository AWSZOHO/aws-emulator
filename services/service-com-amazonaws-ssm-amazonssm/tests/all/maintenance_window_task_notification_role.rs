// SPDX-License-Identifier: CC0-1.0

//! WHAT A MAINTENANCE-WINDOW RUN-COMMAND TASK NEEDS TO ASK FOR COMMAND NOTIFICATIONS.
//!
//! RULE under test: **a `RUN_COMMAND` maintenance-window task whose invocation parameters
//! configure notifications has to name, in those same parameters, the role those notifications
//! are published with — so a write (the register or the update) that would leave the task's
//! `TaskInvocationParameters.RunCommand` asking for notifications while naming no
//! `ServiceRoleArn` there is refused 400 `ValidationException`, in the one sentence the service
//! states that cross-member rule in, and nothing is written.**
//!
//! Why those parameters and that member: "the parameters for a `RUN_COMMAND` task type"
//! (`MaintenanceWindowRunCommandParameters`) are the members of the `SendCommand` one dispatch
//! of the task makes, and on a send the role stated beside the notification configuration is
//! "the ARN of the Identity and Access Management (IAM) service role to use to publish Amazon
//! Simple Notification Service (Amazon SNS) notifications for Run Command commands. This role
//! must provide the `sns:Publish` permission for your notification topic"
//! (`SendCommandRequest$ServiceRoleArn`). A task registered without it asks for notifications
//! nothing could ever publish. The task's OWN `ServiceRoleArn` is a different member — the
//! identity Systems Manager runs the task as — and naming it does not name the publisher, so it
//! does not satisfy the rule.
//!
//! The rows differ along what the rule generalises over:
//!
//! * WHICH of the configuration's three members asks for notifications — the topic to publish
//!   to, the events to be notified of, the type of notification — alone and all three together,
//!   beside a configuration that asks for nothing at all and no configuration at all
//!   (`NotificationConfig`'s own members);
//! * WHERE a role is named: nowhere, on the task alone, in the Run Command parameters, and in
//!   both;
//! * WHICH write leaves the task in that state: the register, an update that supplies the
//!   configuration without the role, an update that supplies both, and a replacing update that
//!   restates the configuration without the role.
//!
//! An accepted write is read back through `GetMaintenanceWindowTask` — the parameters and the
//! role it persisted — and a refused one leaves the window's tasks exactly as they were, so no
//! case is asserted on its status alone.
//!
//! Every case goes through the shared harness in `all/parameter_store.rs`, which dispatches
//! `POST /` with `X-Amz-Target: AmazonSSM.<Operation>` through the multi-service router.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call_in_region, error_code, error_message, router, ACCOUNT, REGION};

/// The `TaskArn` of a `RUN_COMMAND` task: "Maintenance Window does not validate the TaskArn when
/// you register a task" (`MaintenanceWindowTask$TaskArn`), so the name of a command document is
/// all this needs to be.
const TASK_ARN: &str = "AWS-RunShellScript";

/// What a write refuses a notification configuration that names no role to publish with: the
/// rule is a cross-member one over the stated structure, which the service models no error for,
/// so it is the shape it answers a request whose members cannot hold together with — the same
/// one the structure's other refusals carry.
const REFUSAL_CODE: &str = "ValidationException";

/// The one sentence the service states that cross-member rule in: fixed text naming the member
/// the block has to carry, the structure it belongs to and the member whose presence requires it.
const ROLE_IS_REQUIRED: &str = "ServiceRoleArn of RunCommandInvocationParameter is required if \
                               NotificationConfig is specified";

/// The topic a configuration publishes to, in this account and the Region the calls reach.
fn topic_arn() -> String {
    format!("arn:aws:sns:{REGION}:{ACCOUNT}:command-status")
}

/// The role a notification configuration may name as its publisher.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// Create a maintenance window at [`REGION`]'s endpoint and answer the id it minted.
///
/// The schedule names a weekly instant rather than one that is due, so no run of the window
/// opens while the case runs: every case here is about what the WRITE admits.
async fn window(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, response) = call_in_region(
        router,
        REGION,
        "CreateMaintenanceWindow",
        &json!({
            "Name": name,
            "Schedule": "cron(0 3 ? * SUN *)",
            "Duration": 2,
            "Cutoff": 1,
            "AllowUnassociatedTargets": true,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the window this case registers tasks with must be created, got {status} \
         {response}"
    );
    response["WindowId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a create reports a WindowId, got {response}"))
        .to_string()
}

/// A register body for a `RUN_COMMAND` task carrying `block` as its `RunCommand` invocation
/// parameters and `task_role` as the role the task itself is handed.
fn register_body(window_id: &str, block: &Value, task_role: Option<&str>) -> Value {
    let mut body = json!({
        "WindowId": window_id,
        "TaskType": "RUN_COMMAND",
        "TaskArn": TASK_ARN,
        "MaxConcurrency": "1",
        "MaxErrors": "1",
        "Targets": [{ "Key": "InstanceIds", "Values": ["i-0123456789abcdef0"] }],
        "TaskInvocationParameters": { "RunCommand": block },
    });
    if let Some(task_role) = task_role {
        body["ServiceRoleArn"] = json!(task_role);
    }
    body
}

/// Assert `operation` refuses `body` with 400 [`REFUSAL_CODE`] and the sentence above.
async fn assert_refused(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) {
    let (status, response) = call_in_region(router, REGION, operation, body).await;
    assert_eq!(
        (status, error_code(&response).as_str()),
        (400, REFUSAL_CODE),
        "case {case:?}: expected {operation} to be refused, got {status} {response}"
    );
    assert_eq!(
        error_message(&response),
        ROLE_IS_REQUIRED,
        "case {case:?}: expected the refusal to name the member the configuration needs, got \
         {response}"
    );
}

/// The task `window_task_id` is held as, as `GetMaintenanceWindowTask` reports it.
async fn read_task(
    router: &MultiServiceRouter,
    case: &str,
    window_id: &str,
    window_task_id: &str,
) -> Value {
    let (status, response) = call_in_region(
        router,
        REGION,
        "GetMaintenanceWindowTask",
        &json!({ "WindowId": window_id, "WindowTaskId": window_task_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the read of {window_task_id:?} must succeed, got {status} {response}"
    );
    response
}

/// The ids of the tasks a window holds, as `DescribeMaintenanceWindowTasks` reports them.
async fn task_ids_of(router: &MultiServiceRouter, case: &str, window_id: &str) -> Vec<String> {
    let (status, response) = call_in_region(
        router,
        REGION,
        "DescribeMaintenanceWindowTasks",
        &json!({ "WindowId": window_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the describe of {window_id:?}'s tasks must succeed, got {status} \
         {response}"
    );
    let mut ids: Vec<String> = response["Tasks"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|task| task["WindowTaskId"].as_str().unwrap_or_default().to_string())
        .collect();
    ids.sort();
    ids
}

/// The notification configurations a `RUN_COMMAND` block may state, and whether each ASKS for
/// notifications: one row per member of `NotificationConfig` that asks for them, the three
/// together, a configuration stating none of them, and no configuration at all.
fn configurations() -> Vec<(&'static str, Option<Value>, bool)> {
    vec![
        (
            "a topic to publish to",
            Some(json!({ "NotificationArn": topic_arn() })),
            true,
        ),
        (
            "the events to be notified of",
            Some(json!({ "NotificationEvents": ["Success", "Failed"] })),
            true,
        ),
        (
            "the type of notification",
            Some(json!({ "NotificationType": "Command" })),
            true,
        ),
        (
            "all three members together",
            Some(json!({
                "NotificationArn": topic_arn(),
                "NotificationEvents": ["All"],
                "NotificationType": "Invocation",
            })),
            true,
        ),
        ("a configuration asking for nothing", Some(json!({})), false),
        ("no configuration at all", None, false),
    ]
}

/// RULE on the REGISTER: a `RUN_COMMAND` task configuring notifications is registered only when
/// its Run Command parameters name the role they are published with — a role on the TASK is a
/// different member and does not stand in for it — and a refused register writes nothing.
#[tokio::test]
async fn run_command_notifications_are_registered_only_with_the_role_that_publishes_them() {
    let router = router();
    let case = "the register table";
    let window_id = window(&router, case, "notification-role-register").await;
    let publisher = role_arn("SSMNotificationRole");
    let task_role = role_arn("MaintenanceWindowRole");
    let mut accepted: Vec<String> = Vec::new();

    // Where a role is named: nowhere, on the task alone (the member that says what Systems
    // Manager runs the task as), in the Run Command parameters (the member that says who
    // publishes), and in both.
    let placements: Vec<(&str, Option<&str>, Option<&str>)> = vec![
        ("no role anywhere", None, None),
        ("a role on the task alone", Some(task_role.as_str()), None),
        (
            "the role in the Run Command parameters",
            None,
            Some(publisher.as_str()),
        ),
        (
            "a role on the task and in the Run Command parameters",
            Some(task_role.as_str()),
            Some(publisher.as_str()),
        ),
    ];

    for (why_config, config, asks) in configurations() {
        for (why_role, task_role, publishing_role) in &placements {
            let mut block = json!({ "Comment": "the maintenance run" });
            if let Some(config) = &config {
                block["NotificationConfig"] = config.clone();
            }
            if let Some(publishing_role) = publishing_role {
                block["ServiceRoleArn"] = json!(publishing_role);
            }
            let body = register_body(&window_id, &block, *task_role);
            let case = format!("{why_config} with {why_role}");

            if asks && publishing_role.is_none() {
                assert_refused(&router, &case, "RegisterTaskWithMaintenanceWindow", &body).await;
                continue;
            }

            let (status, response) =
                call_in_region(&router, REGION, "RegisterTaskWithMaintenanceWindow", &body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the register {body} must succeed, got {status} {response}"
            );
            let window_task_id = response["WindowTaskId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a register reports a WindowTaskId, got {response}")
                })
                .to_string();
            // What it persisted: the block as stated, and — where the request named one — the
            // role the task itself runs as.
            let read = read_task(&router, &case, &window_id, &window_task_id).await;
            assert_eq!(
                read["TaskInvocationParameters"],
                json!({ "RunCommand": block }),
                "case {case:?}: expected the read to report the block the register stated"
            );
            if let Some(task_role) = task_role {
                assert_eq!(
                    read["ServiceRoleArn"].as_str(),
                    Some(*task_role),
                    "case {case:?}: expected the task to run as the role it was handed, got \
                     {read}"
                );
            }
            accepted.push(window_task_id);
        }
    }

    // Nothing a refusal touched was written: the window holds exactly the tasks the accepted
    // registers minted.
    accepted.sort();
    assert_eq!(
        task_ids_of(&router, case, &window_id).await,
        accepted,
        "case {case:?}: expected only the accepted registers to have written a task"
    );
}

/// RULE on the UPDATE: it is read against the parameters the update would LEAVE, so an update
/// that supplies a notification configuration without the role that publishes it is refused,
/// one that supplies both is served, and a replacing update restating the configuration without
/// the role is refused too — each refusal leaving the task exactly as it was.
#[tokio::test]
async fn an_update_may_not_leave_notifications_without_the_role_that_publishes_them() {
    let router = router();
    let case = "the update case";
    let window_id = window(&router, case, "notification-role-update").await;
    let publisher = role_arn("SSMNotificationRole");
    let task_role = role_arn("MaintenanceWindowRole");
    let quiet = json!({ "Comment": "the maintenance run" });
    let notifying = json!({
        "Comment": "the maintenance run",
        "NotificationConfig": { "NotificationArn": topic_arn() },
    });
    let published = json!({
        "Comment": "the maintenance run",
        "NotificationConfig": { "NotificationArn": topic_arn() },
        "ServiceRoleArn": publisher,
    });

    // A task asking for no notifications, registered with a role of its own — which says what
    // Systems Manager runs it as, not who publishes for it.
    let (status, response) = call_in_region(
        &router,
        REGION,
        "RegisterTaskWithMaintenanceWindow",
        &register_body(&window_id, &quiet, Some(task_role.as_str())),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the task the update rows edit must be registered, got {status} {response}"
    );
    let window_task_id = response["WindowTaskId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: a register reports a WindowTaskId, got {response}")
        })
        .to_string();

    // Supplying the configuration alone leaves the task asking for notifications nothing could
    // publish, however the task's own role is set: refused, and the task keeps what it held.
    for (why, body) in [
        (
            "an update supplying the configuration alone",
            json!({
                "WindowId": window_id,
                "WindowTaskId": window_task_id,
                "TaskInvocationParameters": { "RunCommand": notifying },
            }),
        ),
        (
            "an update supplying the configuration and a role on the task",
            json!({
                "WindowId": window_id,
                "WindowTaskId": window_task_id,
                "ServiceRoleArn": task_role,
                "TaskInvocationParameters": { "RunCommand": notifying },
            }),
        ),
    ] {
        assert_refused(&router, why, "UpdateMaintenanceWindowTask", &body).await;
        let read = read_task(&router, why, &window_id, &window_task_id).await;
        assert_eq!(
            read["TaskInvocationParameters"],
            json!({ "RunCommand": quiet }),
            "case {why:?}: expected the refused update to have written nothing"
        );
    }

    // Supplying the publishing role beside the configuration is the same update made whole:
    // served, and read back as what it persisted.
    let why = "an update supplying the configuration and the role that publishes it";
    let (status, response) = call_in_region(
        &router,
        REGION,
        "UpdateMaintenanceWindowTask",
        &json!({
            "WindowId": window_id,
            "WindowTaskId": window_task_id,
            "TaskInvocationParameters": { "RunCommand": published },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {why:?}: the update stating the role beside the configuration must succeed, got \
         {status} {response}"
    );
    assert_eq!(
        read_task(&router, why, &window_id, &window_task_id).await["TaskInvocationParameters"],
        json!({ "RunCommand": published }),
        "case {why:?}: expected the read to report what the accepted update persisted"
    );

    // A PATCH that supplies no parameters at all leaves the task notifying under the role it
    // already holds, so it is served: the rule is about the parameters the update leaves, not
    // about what the request mentions.
    let why = "a patch supplying no invocation parameters";
    let (status, response) = call_in_region(
        &router,
        REGION,
        "UpdateMaintenanceWindowTask",
        &json!({
            "WindowId": window_id,
            "WindowTaskId": window_task_id,
            "Description": "edited without touching the parameters",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {why:?}: expected the patch to be served, got {status} {response}"
    );

    // "The values you don't specify again are removed": a REPLACING update restating the
    // configuration without the role drops the publisher, which is the same task the register
    // refuses.
    let why = "a replacing update restating the configuration without the role";
    assert_refused(
        &router,
        why,
        "UpdateMaintenanceWindowTask",
        &json!({
            "WindowId": window_id,
            "WindowTaskId": window_task_id,
            "Replace": true,
            "TaskArn": TASK_ARN,
            "TaskInvocationParameters": { "RunCommand": notifying },
        }),
    )
    .await;
    assert_eq!(
        read_task(&router, why, &window_id, &window_task_id).await["TaskInvocationParameters"],
        json!({ "RunCommand": published }),
        "case {why:?}: expected the refused replacement to leave the task exactly as it was"
    );

    // A replacing update that drops the configuration WITH the role asks for no notifications,
    // so it is served.
    let why = "a replacing update dropping both the configuration and the role";
    let (status, response) = call_in_region(
        &router,
        REGION,
        "UpdateMaintenanceWindowTask",
        &json!({
            "WindowId": window_id,
            "WindowTaskId": window_task_id,
            "Replace": true,
            "TaskArn": TASK_ARN,
            "TaskInvocationParameters": { "RunCommand": quiet },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {why:?}: expected the replacement asking for no notifications to be served, got \
         {status} {response}"
    );
    assert_eq!(
        read_task(&router, why, &window_id, &window_task_id).await["TaskInvocationParameters"],
        json!({ "RunCommand": quiet }),
        "case {why:?}: expected the replacement to have dropped the configuration"
    );
}

/// RULE as the TEXT a client branches on: the refusal states the cross-member rule — the member
/// the configuration needs, the structure that member belongs to and the member whose presence
/// requires it — and carries no VALUE of the request: not the window, not the task, not the
/// topic, not either role. It is not the sentence these writes answer for the OTHER fault of the
/// same structure, and it is not the shape this service answers an unservable notification
/// TARGET with on a send.
#[tokio::test]
async fn the_refusal_states_the_rule_and_carries_no_value_of_the_request() {
    let router = router();
    let case = "the refusal-text case";
    let window_id = window(&router, case, "notification-role-text").await;
    let body = register_body(
        &window_id,
        &json!({
            "Comment": "the maintenance run",
            "NotificationConfig": { "NotificationArn": topic_arn() },
        }),
        Some(role_arn("MaintenanceWindowRole").as_str()),
    );
    assert_refused(&router, case, "RegisterTaskWithMaintenanceWindow", &body).await;

    // The names the sentence does carry are names of the MODEL the rule is about, not values of
    // this request.
    for name in ["ServiceRoleArn", "NotificationConfig"] {
        assert!(
            ROLE_IS_REQUIRED.contains(name),
            "case {name:?}: expected the refusal to state the rule's members, got \
             {ROLE_IS_REQUIRED:?}"
        );
    }
    for part in [
        window_id.as_str(),
        topic_arn().as_str(),
        TASK_ARN,
        "RUN_COMMAND",
        "NotificationArn",
        role_arn("MaintenanceWindowRole").as_str(),
    ] {
        assert!(
            !ROLE_IS_REQUIRED.contains(part),
            "case {part:?}: expected the refusal to carry no value of the request, got \
             {ROLE_IS_REQUIRED:?}"
        );
    }

    // And it is not the sentence these writes answer for a structure whose blocks do not match
    // the task's type, so a client reading the text can tell the two apart.
    const MISMATCH_MESSAGE: &str = "Task Invocation Parameters must contain an entry only for \
                                    the Task Type specified in the Window Task.";
    assert_ne!(
        ROLE_IS_REQUIRED, MISMATCH_MESSAGE,
        "case {case:?}: expected the two refusals of one structure to differ"
    );
    let (status, response) = call_in_region(
        &router,
        REGION,
        "RegisterTaskWithMaintenanceWindow",
        &json!({
            "WindowId": window_id,
            "TaskType": "RUN_COMMAND",
            "TaskArn": TASK_ARN,
            "MaxConcurrency": "1",
            "MaxErrors": "1",
            "Targets": [{ "Key": "InstanceIds", "Values": ["i-0123456789abcdef0"] }],
            "TaskInvocationParameters": { "Lambda": { "Qualifier": "$LATEST" } },
        }),
    )
    .await;
    assert_eq!(
        (
            status,
            error_code(&response).as_str(),
            error_message(&response)
        ),
        (400, "ValidationException", MISMATCH_MESSAGE.to_string()),
        "case {case:?}: expected the OTHER fault of this structure to keep its own code and \
         sentence, got {status} {response}"
    );

    // A SEND whose notification configuration names no topic to publish to is a different fault
    // — an unservable notification TARGET rather than a task the window could not dispatch — so
    // it keeps the shape and the sentence this service answers that with, and the
    // maintenance-window refusal above is neither.
    let case = "a send whose configuration names no topic";
    let (status, response) = call_in_region(
        &router,
        REGION,
        "SendCommand",
        &json!({
            "DocumentName": "AWS-RunShellScript",
            "InstanceIds": ["i-0123456789abcdef0"],
            "NotificationConfig": { "NotificationEvents": ["All"] },
        }),
    )
    .await;
    assert_eq!(
        (
            status,
            error_code(&response).as_str(),
            error_message(&response)
        ),
        (
            400,
            "InvalidNotificationConfig",
            "NotificationArn is a required parameter to enable notification.".to_string()
        ),
        "case {case:?}: expected the unservable notification target to keep its own code and \
         sentence, got {status} {response}"
    );
}
