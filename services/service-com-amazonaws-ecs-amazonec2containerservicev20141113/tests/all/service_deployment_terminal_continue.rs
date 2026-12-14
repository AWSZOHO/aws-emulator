// SPDX-License-Identifier: CC0-1.0

//! A `ContinueServiceDeployment` on a rollout that has reached one of its END STATES, driven
//! end to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! The rule under test: `ContinueServiceDeployment` acts on a rollout that is still under way
//! — "When a service deployment reaches a lifecycle stage that has a `PAUSE` hook configured,
//! the deployment pauses and waits for an explicit action. Use this API to either continue the
//! deployment to the next stage or roll back to the previous service revision" — so a rollout
//! standing in a terminal `ServiceDeploymentStatus` has neither a next stage to go on to nor a
//! release to undo, and the call is refused `InvalidParameterException` with the one sentence
//! that states it. That is a property of the rollout rather than of any hook within it, so it
//! is answered whatever hook the `hookId` beside it names — including the id of the very hook
//! whose action took that rollout to its end, which is the request a client makes when it
//! repeats a continue it is not sure landed. A `hookId` spelled as no id this API hands out is
//! judged before that, since the FORM of the value is a property of the request rather than of
//! the rollout.
//!
//! The table spans the terminal statuses by the WAY each is reached — a rollout that reached
//! the steady state it was deploying, one a later release replaced, and one a rollback undid —
//! beside the control row of a rollout that is still waiting at its hook, which is answered.
//!
//! The docs the rows are read off:
//!
//! * `ContinueServiceDeployment`: "Continues or rolls back an Amazon ECS service deployment
//!   that is paused at a lifecycle hook."
//! * `ContinueServiceDeployment$action`: "CONTINUE - Proceeds the deployment to the next
//!   lifecycle stage. ROLLBACK - Rolls back the deployment to the previous service revision."
//! * `ServiceDeploymentStatus` (`smithy_query(query="shape",shape="ServiceDeploymentStatus")`):
//!   PENDING, SUCCESSFUL, STOPPED, STOP_REQUESTED, IN_PROGRESS, ROLLBACK_REQUESTED,
//!   ROLLBACK_IN_PROGRESS, ROLLBACK_SUCCESSFUL, ROLLBACK_FAILED.
//! * `InvalidParameterException`: "The specified parameter isn't valid."
//!
//! Every case goes through the same front door a client uses, so nothing reaches into the
//! state struct and a response that is not computed from persisted state cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::continue_service_deployment_validation::{
    awaiting_hook, describe_deployment, deployment_awaiting_a_hook,
};
use crate::ecs_wire::{
    cluster_with_capacity, ok, poll_deployment_status, refusal, register_definition, service,
    string,
};

/// The cluster every service below runs in.
const CLUSTER: &str = "terminal-rollouts";

/// The modelled error a rollout that cannot be continued earns.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The whole sentence that refusal carries: fixed text about the rollout's STATE, naming
/// neither the rollout nor the hook the request carried.
const TERMINAL_STATES: &str = "Continuing a service deployment is not allowed for service \
                               deployment in terminal states.";

/// The whole sentence a `hookId` outside the form every hook id is spelled in earns, which is
/// about the VALUE and so is answered before the rollout's state is read.
const HOOK_ID_FORMAT_MESSAGE: &str = "Invalid hookId: hookId must follow the format: \
                                      ecs-{hookType}-{id}";

/// A `hookId` of the form this service hands one out in that belongs to no hook of any
/// rollout.
const UNMINTED_HOOK_ID: &str = "ecs-pause-00000000-0000-0000-0000-0000000000ff";

/// The `ServiceDeploymentLifecycleStage` the rollouts below pause at.
const STAGE: &str = "POST_SCALE_UP";

/// A deployment configuration that pauses a rollout at [`STAGE`].
fn paused_configuration() -> Value {
    json!({
        "strategy": "BLUE_GREEN",
        // "You must provide this parameter when you use the BLUE_GREEN deployment strategy."
        "bakeTimeInMinutes": 1,
        "lifecycleHooks": [{
            "targetType": "PAUSE",
            "lifecycleStages": [STAGE],
        }],
    })
}

/// Create a service whose rollout pauses at [`STAGE`], and answer the ARN of the service
/// deployment that rollout is recorded as with the id of the hook it is waiting at.
async fn paused_rollout(
    router: &MultiServiceRouter,
    name: &str,
    definition: &str,
    case: &str,
) -> (String, String) {
    let body = ok(
        router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": name,
            "taskDefinition": definition,
            "desiredCount": 1,
            "launchType": "EC2",
            "deploymentConfiguration": paused_configuration(),
        }),
        case,
    )
    .await;
    let arn = string(&body["service"], "currentServiceDeployment", case);
    let hook_id = hook_waiting_on(router, &arn, case).await;
    (arn, hook_id)
}

/// The id of the hook the rollout `arn` is waiting at, looked for until it stands there.
async fn hook_waiting_on(router: &MultiServiceRouter, arn: &str, case: &str) -> String {
    let deployment = deployment_awaiting_a_hook(router, arn, case).await;
    string(&awaiting_hook(&deployment, case), "hookId", case)
}

/// Release `definition` on the service `name`, with the deployment configuration `configuration`
/// when the caller wants the new rollout to pause.
async fn release(
    router: &MultiServiceRouter,
    name: &str,
    definition: &str,
    configuration: Option<Value>,
    case: &str,
) -> String {
    let mut request = json!({
        "cluster": CLUSTER,
        "service": name,
        "taskDefinition": definition,
    });
    if let Some(configuration) = configuration {
        request["deploymentConfiguration"] = configuration;
    }
    let body = ok(router, "UpdateService", request, case).await;
    string(&body["service"], "currentServiceDeployment", case)
}

/// One continue, answered or refused: the HTTP status and the parsed body are read through the
/// helpers that assert each, so a row states which of the two it expects.
#[tokio::test]
async fn a_continue_on_a_rollout_in_a_terminal_status_is_refused() {
    let case = "terminal rollouts";
    let router = service();
    cluster_with_capacity(&router, CLUSTER, case).await;

    // A rollout that reached the steady state it was deploying: its hook's own CONTINUE took
    // it there, so the row that repeats that continue is the request a client retrying makes.
    let completed_definition = register_definition(&router, "completed", case).await;
    let (completed, completed_hook) =
        paused_rollout(&router, "completed-service", &completed_definition, case).await;
    ok(
        &router,
        "ContinueServiceDeployment",
        json!({
            "serviceDeploymentArn": completed,
            "hookId": completed_hook,
            "action": "CONTINUE",
        }),
        case,
    )
    .await;
    poll_deployment_status(&router, &completed, "SUCCESSFUL", case).await;

    // A rollout a LATER release replaced while it was still waiting at its hook: it ends
    // without ever getting an action.
    let superseded_definition = register_definition(&router, "superseded", case).await;
    let (superseded, superseded_hook) =
        paused_rollout(&router, "superseded-service", &superseded_definition, case).await;
    let next_definition = register_definition(&router, "superseded", case).await;
    release(
        &router,
        "superseded-service",
        &next_definition,
        None,
        case,
    )
    .await;
    poll_deployment_status(&router, &superseded, "STOPPED", case).await;

    // A rollout a ROLLBACK undid: the service has an earlier revision to put back, because
    // its create released one before this rollout did.
    let rolled_back_definition = register_definition(&router, "rolled-back", case).await;
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": "rolled-back-service",
            "taskDefinition": rolled_back_definition,
            "desiredCount": 1,
            "launchType": "EC2",
        }),
        case,
    )
    .await;
    let second_definition = register_definition(&router, "rolled-back", case).await;
    let rolled_back = release(
        &router,
        "rolled-back-service",
        &second_definition,
        Some(paused_configuration()),
        case,
    )
    .await;
    let rolled_back_hook = hook_waiting_on(&router, &rolled_back, case).await;
    ok(
        &router,
        "ContinueServiceDeployment",
        json!({
            "serviceDeploymentArn": rolled_back,
            "hookId": rolled_back_hook,
            "action": "ROLLBACK",
        }),
        case,
    )
    .await;
    poll_deployment_status(&router, &rolled_back, "ROLLBACK_SUCCESSFUL", case).await;

    // Every one of those rollouts refuses a continue, whichever action the request asks for
    // and whatever the hookId beside it spells: the hook that took the action which ended the
    // rollout, a hook of another rollout, and a value naming no hook at all.
    let rows: Vec<(&str, &str, &str, Option<&str>)> = vec![
        (
            "the hook whose CONTINUE completed the rollout",
            &completed,
            &completed_hook,
            Some("CONTINUE"),
        ),
        (
            "the same rollout with no action named",
            &completed,
            &completed_hook,
            None,
        ),
        (
            "the hook a replaced rollout never got an action on",
            &superseded,
            &superseded_hook,
            Some("CONTINUE"),
        ),
        (
            "a replaced rollout asked to roll back",
            &superseded,
            &superseded_hook,
            Some("ROLLBACK"),
        ),
        (
            "the hook whose ROLLBACK undid the rollout",
            &rolled_back,
            &rolled_back_hook,
            Some("ROLLBACK"),
        ),
        (
            "an ended rollout named with a hook of another rollout",
            &rolled_back,
            &completed_hook,
            Some("CONTINUE"),
        ),
        (
            "an ended rollout named with a hookId of no hook at all",
            &superseded,
            UNMINTED_HOOK_ID,
            Some("CONTINUE"),
        ),
    ];
    for (row, arn, hook_id, action) in rows {
        let mut request = json!({ "serviceDeploymentArn": arn, "hookId": hook_id });
        if let Some(action) = action {
            request["action"] = json!(action);
        }
        let (code, message) = refusal(&router, "ContinueServiceDeployment", request, row).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, TERMINAL_STATES),
            "case {row:?}: expected the terminal-state refusal, got {code} with {message:?}"
        );
    }

    // A `hookId` the API could never have handed out is judged before the rollout's state: the
    // form of the value is the request's own property, so the same ended rollout answers about
    // the identifier rather than about where it stands.
    let row = "an ended rollout named with a hookId outside the minted form";
    let (code, message) = refusal(
        &router,
        "ContinueServiceDeployment",
        json!({
            "serviceDeploymentArn": &superseded,
            "hookId": "not-a-paused-hook",
            "action": "CONTINUE",
        }),
        row,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (INVALID_PARAMETER, HOOK_ID_FORMAT_MESSAGE),
        "case {row:?}: expected the hookId form refusal, got {code} with {message:?}"
    );

    // And the refusals changed nothing: each rollout still reports the end it reached.
    for (row, arn, status) in [
        ("the completed rollout", &completed, "SUCCESSFUL"),
        ("the replaced rollout", &superseded, "STOPPED"),
        ("the rolled-back rollout", &rolled_back, "ROLLBACK_SUCCESSFUL"),
    ] {
        let deployment = describe_deployment(&router, arn, row).await;
        assert_eq!(
            string(&deployment, "status", row),
            status,
            "case {row:?}: expected the refused continue to leave the rollout where it ended"
        );
    }

    // The control: a rollout that is STILL waiting at its hook is continued, so the rows above
    // are refused for the state their rollout stands in and not for asking at all.
    let ongoing_definition = register_definition(&router, "ongoing", case).await;
    let (ongoing, ongoing_hook) =
        paused_rollout(&router, "ongoing-service", &ongoing_definition, case).await;
    let answered = ok(
        &router,
        "ContinueServiceDeployment",
        json!({
            "serviceDeploymentArn": ongoing,
            "hookId": ongoing_hook,
            "action": "CONTINUE",
        }),
        case,
    )
    .await;
    assert_eq!(
        string(&answered, "serviceDeploymentArn", case),
        ongoing,
        "case {case:?}: expected the waiting rollout's own ARN back, got {answered}"
    );
}
