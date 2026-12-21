// SPDX-License-Identifier: CC0-1.0

//! Two rules about the alarms a deployment runs under, end to end over the wire.
//!
//! 1. The alarm configuration a deployment OVERRIDES its group's with has to
//!    carry an alarm list: "The alarm list is null" is one of the causes
//!    `InvalidAlarmConfigException` documents
//!    (`smithy_query(query="doc",shape="InvalidAlarmConfigException")`), so a
//!    `CreateDeployment` whose `overrideAlarmConfiguration` names no `alarms`
//!    member is refused 400 with the fixed sentence, whatever the other members
//!    of that configuration say, and no deployment is created. A configuration
//!    that DOES carry a list — empty while disabled, or naming alarms — is
//!    accepted.
//! 2. A name CloudWatch holds no alarm under stops nothing: the poll answers
//!    that nothing of that name is in `ALARM`, which is not a failure to
//!    retrieve alarm status, so the deployment runs to `Succeeded` and its
//!    alias moves. Once an alarm of that name exists and is in `ALARM`, the
//!    group's next deployment is stopped with `ALARM_ACTIVE` and the sentence
//!    that names it.
//!
//! Both tables drive their rule over a SET of inputs: the first over the forms a
//! configuration carrying no list takes and the forms one carrying a list takes;
//! the second over `ignorePollAlarmFailure` (false, true, and the member left
//! out), because an alarm that does not exist is not the condition that member
//! is about.
//!
//! The alarms are created with `PutMetricAlarm` and forced with `SetAlarmState`,
//! the function and its alias through Lambda's own API, so nothing here reaches
//! into any service's store.

use serde_json::{json, Value};

use crate::alarm_stopped_deployments::{
    alarm_at, listed_deployments, ALARM_ACTIVE_SENTENCE, STATE_ALARM, STATE_OK,
};
use crate::codedeploy_lifecycle::{
    error_code, s3_revision, terminal_deployment_within, Emulator,
};
use crate::lambda_traffic_shifting::{
    alias_reading, appspec_revision, function_with_versions, lambda_group, ALARM_ACTIVE, ALIAS,
    WINDOW_DEADLINE,
};

/// The service role every deployment group here is created with.
const SERVICE_ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// The sentence `InvalidAlarmConfigException` carries for an alarm configuration
/// that names no alarm list at all. Fixed text: it states the member that is
/// missing and nothing of the request.
const ALARM_LIST_NULL: &str = "Alarm list cannot be null.";

/// The error message of a failure body.
fn error_message(body: &Value) -> String {
    body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or("<no message>")
        .to_string()
}

// ---------------------------------------------------------------------------
// The alarm list a deployment's override has to carry
// ---------------------------------------------------------------------------

/// Create a Lambda application and one deployment group of it whose alarm
/// configuration polls `alarm`, answering the application and the group.
async fn group_polling(emulator: &Emulator, slug: &str, alarm: &str) -> (String, String) {
    let application = format!("{slug}-app");
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": "Lambda"}),
        )
        .await;
    let group = format!("{slug}-dg");
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": SERVICE_ROLE,
                "alarmConfiguration": {
                    "enabled": true,
                    "ignorePollAlarmFailure": false,
                    "alarms": [{"name": alarm}],
                },
            }),
        )
        .await;
    (application, group)
}

/// RULE: a `CreateDeployment` whose `overrideAlarmConfiguration` carries no
/// `alarms` member is refused 400 `InvalidAlarmConfigException` with the fixed
/// sentence and creates nothing, whatever that configuration's other members
/// say; one that carries a list is accepted.
#[tokio::test]
async fn an_override_alarm_configuration_must_carry_an_alarm_list() {
    let emulator = Emulator::with_cloudwatch();
    let alarm = "override-list-alarm";
    alarm_at(&emulator, alarm, STATE_OK).await;

    // Rows differ along WHICH members the override carries beside the absent
    // list (nothing at all, each boolean, both) and, for the accepted half,
    // along the list it carries (empty while disabled, one alarm, one alarm
    // while disabled).
    let cases: &[(&str, Value, bool)] = &[
        ("nothing but enabled false", json!({"enabled": false}), false),
        ("nothing but enabled true", json!({"enabled": true}), false),
        ("no member at all", json!({}), false),
        (
            "ignorePollAlarmFailure alone",
            json!({"ignorePollAlarmFailure": true}),
            false,
        ),
        (
            "both booleans and no list",
            json!({"enabled": true, "ignorePollAlarmFailure": false}),
            false,
        ),
        (
            "an empty list while disabled",
            json!({"enabled": false, "alarms": []}),
            true,
        ),
        (
            "a list naming one alarm",
            json!({"enabled": true, "alarms": [{"name": "override-list-alarm"}]}),
            true,
        ),
        (
            "a list naming one alarm while disabled",
            json!({"enabled": false, "alarms": [{"name": "override-list-alarm"}]}),
            true,
        ),
    ];

    for (index, (case, configuration, accepted)) in cases.iter().enumerate() {
        let (application, group) =
            group_polling(&emulator, &format!("override-list-{index}"), alarm).await;
        let before = listed_deployments(&emulator, &application, &group).await;
        let (status, body) = emulator
            .call(
                "CreateDeployment",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": group,
                    "revision": s3_revision("override-bucket", "app.zip"),
                    "overrideAlarmConfiguration": configuration,
                }),
            )
            .await;
        let after = listed_deployments(&emulator, &application, &group).await;
        if *accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the override carrying a list to be accepted, got \
                 {status} {body:?}"
            );
            let deployment_id = body["deploymentId"].as_str().unwrap_or_default();
            assert!(
                after.contains(&deployment_id.to_string()),
                "case {case:?}: expected {deployment_id:?} among the group's deployments, got \
                 {after:?}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidAlarmConfigException"),
            "case {case:?}: expected 400 InvalidAlarmConfigException, got {status} {body:?}"
        );
        assert_eq!(
            error_message(&body),
            ALARM_LIST_NULL,
            "case {case:?}: expected the message {ALARM_LIST_NULL:?}, got {body:?}"
        );
        assert_eq!(
            after, before,
            "case {case:?}: expected the refused create to leave the group's deployments at \
             {before:?}, got {after:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// An alarm CloudWatch does not hold yet
// ---------------------------------------------------------------------------

/// The version the alias invokes before anything is deployed.
const ORIGINAL_VERSION: &str = "1";
/// The version the deployment under a MISSING alarm moves the alias to.
const RELEASED_VERSION: &str = "2";
/// The version the deployment under the alarm, once it exists and is sounding,
/// never reaches.
const BLOCKED_VERSION: &str = "3";

/// Create a deployment of `revision` on `group`, answering the id CodeDeploy
/// minted.
async fn deploy(emulator: &Emulator, application: &str, group: &str, revision: &Value) -> String {
    emulator
        .ok(
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "revision": revision,
            }),
        )
        .await["deploymentId"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// RULE: a deployment group naming an alarm CloudWatch holds nothing under
/// deploys — `Succeeded`, no error information, the alias on the AppSpec's
/// `TargetVersion` — and only once an alarm of that name exists and is in
/// `ALARM` is the group's next deployment stopped with `ALARM_ACTIVE` and the
/// sentence naming it.
#[tokio::test]
async fn an_alarm_cloudwatch_does_not_hold_stops_nothing_until_it_exists_in_alarm() {
    // Rows differ along `ignorePollAlarmFailure`: an alarm that does not exist
    // is not alarm status that could not be RETRIEVED, so every row behaves the
    // same, including the one leaving the member out altogether.
    let cases: &[(&str, Option<bool>)] = &[
        ("ignorePollAlarmFailure false", Some(false)),
        ("ignorePollAlarmFailure true", Some(true)),
        ("ignorePollAlarmFailure left out", None),
    ];

    for (index, (case, ignore_poll_alarm_failure)) in cases.iter().enumerate() {
        let emulator = Emulator::with_lambda_and_cloudwatch();
        let slug = format!("late-alarm-{index}");
        let function = format!("{slug}-fn");
        let application = format!("{slug}-app");
        // The alarm the group polls: CloudWatch holds nothing under this name
        // until the second half of the row creates it.
        let alarm = format!("{slug}-alarm");
        function_with_versions(&emulator, &function, 3).await;
        let mut configuration = json!({"enabled": true, "alarms": [{"name": alarm}]});
        if let Some(ignore) = ignore_poll_alarm_failure {
            configuration["ignorePollAlarmFailure"] = json!(ignore);
        }
        let group = lambda_group(
            &emulator,
            &application,
            None,
            &json!({"alarmConfiguration": configuration}),
        )
        .await;

        // HALF ONE: the alarm does not exist, so nothing stops the deployment.
        let released = deploy(
            &emulator,
            &application,
            &group,
            &appspec_revision(&function, ALIAS, ORIGINAL_VERSION, RELEASED_VERSION),
        )
        .await;
        let info = terminal_deployment_within(&emulator, &released, case, WINDOW_DEADLINE).await;
        assert_eq!(
            (
                info["status"].as_str(),
                info["errorInformation"]["code"].as_str()
            ),
            (Some("Succeeded"), None),
            "case {case:?}: expected an alarm CloudWatch does not hold to stop nothing, got \
             {info:?}"
        );
        let moved = alias_reading(&emulator, &function).await;
        assert_eq!(
            moved,
            (RELEASED_VERSION.to_string(), Vec::new()),
            "case {case:?}: expected the alias moved to version {RELEASED_VERSION}, got {moved:?}"
        );

        // HALF TWO: the one thing that changes is that CloudWatch now holds an
        // alarm of that name, and it is sounding.
        alarm_at(&emulator, &alarm, STATE_ALARM).await;
        let blocked = deploy(
            &emulator,
            &application,
            &group,
            &appspec_revision(&function, ALIAS, RELEASED_VERSION, BLOCKED_VERSION),
        )
        .await;
        let stopped = terminal_deployment_within(&emulator, &blocked, case, WINDOW_DEADLINE).await;
        assert_eq!(
            (
                stopped["status"].as_str(),
                stopped["errorInformation"]["code"].as_str(),
                stopped["errorInformation"]["message"].as_str(),
            ),
            (
                Some("Stopped"),
                Some(ALARM_ACTIVE),
                Some(format!("{ALARM_ACTIVE_SENTENCE}<{alarm}>").as_str()),
            ),
            "case {case:?}: expected the sounding alarm to stop the deployment with the \
             sentence naming it, got {stopped:?}"
        );
        let after = alias_reading(&emulator, &function).await;
        assert_eq!(
            after,
            (RELEASED_VERSION.to_string(), Vec::new()),
            "case {case:?}: expected the stopped deployment to leave the alias on version \
             {RELEASED_VERSION}, got {after:?}"
        );
    }
}
