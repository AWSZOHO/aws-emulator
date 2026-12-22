// SPDX-License-Identifier: CC0-1.0

//! WHICH SUBJECT a refusal of this service names, and the sentence it words that
//! subject in, driven over the wire.
//!
//! RULES under test:
//!
//! * `ContinueDeployment` continues a deployment past a wait it is CURRENTLY
//!   HOLDING, so a deployment holding no such wait is refused for the STATUS it is
//!   in — `InvalidDeploymentStatusException`, HTTP 400, and the sentence
//!   `Deployment is not in InProgress state for continueDeployment operation on
//!   <deploymentWaitType>` — rather than for the wait type it named, which is a
//!   member of the model's value set and valid
//!   (`smithy_query(query="shape",shape="DeploymentWaitType")`: READY_WAIT |
//!   TERMINATION_WAIT). A deployment that has already settled still answers its own
//!   `DeploymentAlreadyCompletedException`, worded `The deployment <deploymentId>
//!   is already in state <STATE>` as this operation words it.
//! * A deployment this operation can NEVER continue — its type reroutes no traffic,
//!   or it has already settled — is answered for the DEPLOYMENT ahead of the wait
//!   type the request carried, even where that member states a value outside its
//!   set; a deployment that could be continued is answered for the member.
//! * `ApplicationDoesNotExistException` names the subject THE CALL reports: the
//!   batch read of an application's deployment groups resolves the applications of
//!   an ACCOUNT, so it reports that account (`Applications not found for
//!   <accountId>`) and carries no name from the request, while a reader addressed
//!   to one application names the application it could not find.
//! * `InvalidTargetFilterNameException` LEADS with the filter key the request sent
//!   and ends in the fixed ` is not a valid target filter name.`, trailing period
//!   included, and `InvalidInstanceStatusException` states
//!   `Invalid instance status: <value>` for a status outside `TargetStatus`.
//!
//! Every suite is a TABLE whose rows differ along what its rule generalises over:
//! the compute platform and the blue/green options of the group holding no wait,
//! the form of the name no application uses and the batch sent beside it, and the
//! form of the filter key.
//!
//! The harness (`Emulator`, `error_code`, `refused_sentence`, `s3_revision`,
//! `terminal_deployment`) is
//! the lifecycle suite's, so every case goes through the same front door a client
//! uses.

use serde_json::{json, Value};

use service_com_amazonaws_codedeploy_codedeploy_20141006::state::deployment_internal_state;

use crate::codedeploy_lifecycle::{
    all_at_once_config, error_code, refused_sentence, require_platform_members, s3_revision,
    seeded_group, terminal_deployment, Emulator,
};

/// The service role every deployment group here is created with.
const SERVICE_ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// The fixed text `ContinueDeployment` refuses a deployment holding no such wait
/// with, up to the `deploymentWaitType` the request carried. Spelled out here
/// rather than read from the service, so a later edit to the service's own wording
/// fails this suite instead of passing it.
const NOT_IN_PROGRESS: &str = "Deployment is not in InProgress state for continueDeployment \
                               operation on ";

/// The fixed text the batch read of an application's deployment groups reports a
/// missing application with, up to the account id. Spelled out, as
/// [`NOT_IN_PROGRESS`] is.
const APPLICATIONS_NOT_FOUND: &str = "Applications not found for ";

/// The fixed text an unknown target filter key is refused with, which FOLLOWS the
/// key. Spelled out, as [`NOT_IN_PROGRESS`] is.
const NOT_A_FILTER_NAME: &str = " is not a valid target filter name.";

/// The fixed text `InvalidInstanceStatusException` words a status outside
/// `TargetStatus` with, up to the value the request carried. Spelled out, as
/// [`NOT_IN_PROGRESS`] is.
const INVALID_INSTANCE_STATUS: &str = "Invalid instance status: ";

/// The fixed text `InvalidDeploymentWaitTypeException` words a wait type outside
/// `DeploymentWaitType` with: the value the request carried stands between the two
/// halves. Spelled out, as [`NOT_IN_PROGRESS`] is.
const WAIT_TYPE_INVALID: (&str, &str) = ("Deployment Wait Type: ", " is invalid");

/// Values outside `DeploymentWaitType`
/// (`smithy_query(query="shape",shape="DeploymentWaitType"`): READY_WAIT |
/// TERMINATION_WAIT), which the framework's validating walk refuses before any
/// handler runs: a word of its own, a declared member in the wrong case, and one
/// with a declared member as its prefix.
const OUTSIDE_THE_WAIT_TYPES: &[&str] = &["IDLE_WAIT", "ready_wait", "TERMINATION_WAIT_2"];

/// The modelled maximum length of an application name: `ApplicationName` is
/// `@length(min: 1, max: 100)`
/// (`smithy_query(query="operation",operation="BatchGetDeploymentGroups")`), so a
/// row can send a name AT the bound and still be answered for the application
/// rather than for its size.
const MAX_NAME_LENGTH: usize = 100;

/// Create an application and one BLUE/GREEN deployment group on it, carrying
/// `blue_green` when that is not null, and answer the group name.
///
/// No case here is about the pacing a deployment configuration gives a deployment,
/// so the group names the configuration that cuts over in a single step.
async fn blue_green_group(
    emulator: &Emulator,
    application: &str,
    platform: &str,
    blue_green: &Value,
) -> String {
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": platform}),
        )
        .await;
    let group = format!("{application}-dg");
    let mut request = json!({
        "applicationName": application,
        "deploymentGroupName": group,
        "serviceRoleArn": SERVICE_ROLE,
        "deploymentStyle": {
            "deploymentType": "BLUE_GREEN",
            "deploymentOption": "WITH_TRAFFIC_CONTROL",
        },
    });
    if let Some(config) = all_at_once_config(platform) {
        request["deploymentConfigName"] = json!(config);
    }
    if !blue_green.is_null() {
        request["blueGreenDeploymentConfiguration"] = blue_green.clone();
    }
    require_platform_members(platform, &mut request);
    emulator.ok("CreateDeploymentGroup", request).await;
    group
}

/// Create a deployment on `application`/`group`, answering its id.
async fn deploy(emulator: &Emulator, application: &str, group: &str) -> String {
    emulator
        .ok(
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "revision": s3_revision("artifacts", "app.zip"),
            }),
        )
        .await["deploymentId"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The `blueGreenDeploymentConfiguration` of a group that KEEPS the original
/// environment's instances alive, waiting `minutes` before terminating nothing.
///
/// A configuration a group may carry has to state when the replacement environment
/// takes traffic; rerouting it straight away leaves each case about the
/// termination wait alone.
fn keeps_the_original_alive(minutes: u32) -> Value {
    json!({
        "terminateBlueInstancesOnDeploymentSuccess": {
            "action": "KEEP_ALIVE",
            "terminationWaitTimeInMinutes": minutes,
        },
        "deploymentReadyOption": {
            "actionOnTimeout": "CONTINUE_DEPLOYMENT",
            "waitTimeInMinutes": 0,
        },
    })
}

/// RULE: a deployment is continued past a wait it is CURRENTLY HOLDING, so one
/// that holds no such wait is refused for the status it is in —
/// `InvalidDeploymentStatusException` with
/// `Deployment is not in InProgress state for continueDeployment operation on
/// <deploymentWaitType>` — and the wait type it named, a valid member of the value
/// set, is not what the refusal is about. Once the deployment settles, the refusal
/// is its own already-completed one.
#[tokio::test]
async fn a_deployment_holding_no_termination_wait_is_refused_for_its_status() {
    /// A blue/green deployment group whose deployments terminate nothing.
    struct Row<'a> {
        case: &'a str,
        application: &'a str,
        platform: &'a str,
        /// The group's `blueGreenDeploymentConfiguration`, absent when null.
        blue_green: Value,
    }
    // Rows differ along the compute platform the group deploys to and along the
    // options it carries: the KEEP_ALIVE action with no wait and with one far
    // longer than this suite, and a group carrying no blue/green options at all.
    let rows: &[Row] = &[
        Row {
            case: "an EC2/on-premises group that keeps the original environment alive",
            application: "kept-alive-server",
            platform: "Server",
            blue_green: keeps_the_original_alive(0),
        },
        Row {
            case: "the same group with a long configured wait beside KEEP_ALIVE",
            application: "kept-alive-server-long-wait",
            platform: "Server",
            blue_green: keeps_the_original_alive(2880),
        },
        Row {
            case: "a Lambda group carrying no blue/green options at all",
            application: "kept-alive-lambda",
            platform: "Lambda",
            blue_green: Value::Null,
        },
    ];

    let expected = format!("{NOT_IN_PROGRESS}TERMINATION_WAIT");
    for row in rows {
        let emulator = Emulator::new();
        let group = blue_green_group(&emulator, row.application, row.platform, &row.blue_green)
            .await;
        // The deployment is in flight for the span the clock owes it, which is
        // where a deployment holding a termination wait would be holding one.
        let deployment_id = deploy(&emulator, row.application, &group).await;
        let request = json!({
            "deploymentId": deployment_id,
            "deploymentWaitType": "TERMINATION_WAIT",
        });

        let actual = refused_sentence(
            &emulator,
            row.case,
            "ContinueDeployment",
            request.clone(),
            "InvalidDeploymentStatusException",
        )
        .await;
        assert_eq!(
            actual, expected,
            "case {:?}: expected {expected:?}, got {actual:?}",
            row.case
        );
        // The sentence reports the status required and the wait asked for, and
        // nothing else about the request: the deployment the call names is
        // already its subject.
        assert!(
            !actual.contains(deployment_id.as_str()),
            "case {:?}: the sentence must not carry the deployment id, got {actual:?}",
            row.case
        );

        // The refusal changed nothing, so the settled deployment answers the
        // refusal its own state earns.
        terminal_deployment(&emulator, &deployment_id, row.case).await;
        let settled = refused_sentence(
            &emulator,
            row.case,
            "ContinueDeployment",
            request,
            "DeploymentAlreadyCompletedException",
        )
        .await;
        assert!(
            settled.contains(deployment_id.as_str()),
            "case {:?}: expected the settled deployment to be named, got {settled:?}",
            row.case
        );
    }
}

/// RULE: a deployment this operation can NEVER continue — one whose type reroutes
/// no traffic between two environments, and one that has already settled — is
/// answered for the DEPLOYMENT, ahead of the `deploymentWaitType` the request
/// carried, even where that member states a value outside its set. A deployment
/// that could be continued, and an id no deployment has, are answered for the
/// member instead.
#[tokio::test]
async fn a_deployment_that_cannot_be_continued_is_answered_before_the_wait_type() {
    let emulator = Emulator::new();

    // A blue/green deployment a caller STOPPED, whose internal state name is not
    // its API status.
    let stopped_app = "cannot-continue-stopped";
    let stopped_group =
        blue_green_group(&emulator, stopped_app, "Server", &keeps_the_original_alive(0)).await;
    let stopped = deploy(&emulator, stopped_app, &stopped_group).await;
    emulator
        .ok(
            "StopDeployment",
            json!({"deploymentId": stopped, "autoRollbackEnabled": false}),
        )
        .await;
    // A blue/green deployment the CLOCK settled, which reaches its own outcome.
    let settled_app = "cannot-continue-settled";
    let settled_group =
        blue_green_group(&emulator, settled_app, "Server", &keeps_the_original_alive(0)).await;
    let settled = deploy(&emulator, settled_app, &settled_group).await;
    let settled_status = terminal_deployment(&emulator, &settled, "a deployment the clock settled")
        .await["status"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    // An IN-PLACE deployment: a deployment's type is fixed when it is created, so
    // this one can never be continued however far it has got.
    let in_place_app = "cannot-continue-in-place";
    let in_place_group = seeded_group(&emulator, in_place_app, "Server").await;
    let in_place = deploy(&emulator, in_place_app, &in_place_group).await;

    /// One deployment a row names, and the answer it earns.
    struct Row {
        case: &'static str,
        deployment_id: String,
        /// The error code the DEPLOYMENT itself earns, or `None` where the
        /// request's own member is what the service answers for.
        code: Option<&'static str>,
        /// The sentence that code carries; unread where `code` is `None`.
        message: String,
    }
    // Rows differ along WHY the deployment cannot be continued — it settled by a
    // caller's stop, it settled on its own, its type was never continuable — and
    // along there being no such deployment at all, which is answered for the
    // member.
    let rows: Vec<Row> = vec![
        Row {
            case: "a deployment a caller stopped",
            deployment_id: stopped.clone(),
            code: Some("DeploymentAlreadyCompletedException"),
            message: format!(
                "The deployment {stopped} is already in state {}",
                deployment_internal_state("Stopped")
            ),
        },
        Row {
            case: "a deployment the clock settled",
            deployment_id: settled.clone(),
            code: Some("DeploymentAlreadyCompletedException"),
            message: format!(
                "The deployment {settled} is already in state {}",
                deployment_internal_state(&settled_status)
            ),
        },
        Row {
            case: "an in-place deployment",
            deployment_id: in_place.clone(),
            code: Some("UnsupportedActionForDeploymentTypeException"),
            message: format!(
                "Operation is not supported for the deployment {in_place} of type IN_PLACE."
            ),
        },
        Row {
            case: "a well-formed id no deployment has",
            deployment_id: "d-ZZZZZZZZZ".to_string(),
            code: None,
            message: String::new(),
        },
    ];

    for value in OUTSIDE_THE_WAIT_TYPES {
        for row in &rows {
            let case = format!("{} asked to continue {value:?}", row.case);
            let (code, message) = match row.code {
                Some(code) => (code, row.message.clone()),
                None => (
                    "InvalidDeploymentWaitTypeException",
                    format!("{}{value}{}", WAIT_TYPE_INVALID.0, WAIT_TYPE_INVALID.1),
                ),
            };
            let actual = refused_sentence(
                &emulator,
                &case,
                "ContinueDeployment",
                json!({
                    "deploymentId": row.deployment_id,
                    "deploymentWaitType": value,
                }),
                code,
            )
            .await;
            assert_eq!(
                actual, message,
                "case {case:?}: expected {message:?}, got {actual:?}"
            );
        }
    }

    // A deployment that COULD be continued is answered for the member: the layer
    // that resolves the deployment first claims nothing it has no answer for.
    let running_app = "cannot-continue-running";
    let running_group =
        blue_green_group(&emulator, running_app, "Server", &keeps_the_original_alive(0)).await;
    let running = deploy(&emulator, running_app, &running_group).await;
    let case = "a blue/green deployment in flight";
    let actual = refused_sentence(
        &emulator,
        case,
        "ContinueDeployment",
        json!({"deploymentId": running, "deploymentWaitType": OUTSIDE_THE_WAIT_TYPES[0]}),
        "InvalidDeploymentWaitTypeException",
    )
    .await;
    let expected = format!(
        "{}{}{}",
        WAIT_TYPE_INVALID.0, OUTSIDE_THE_WAIT_TYPES[0], WAIT_TYPE_INVALID.1
    );
    assert_eq!(
        actual, expected,
        "case {case:?}: expected {expected:?}, got {actual:?}"
    );
}

/// RULE: the batch read of an application's deployment groups resolves the
/// applications of an ACCOUNT, so a batch matching none reports that account —
/// `Applications not found for <accountId>`, carrying no name from the request —
/// while a reader addressed to one application names the application it could not
/// find.
#[tokio::test]
async fn a_batch_read_reports_the_account_its_applications_were_resolved_for() {
    let emulator = Emulator::new();
    let account = engine::emulator_account_id();
    // An application the account DOES hold, so the batch that resolves one is
    // still answered.
    let held = "batch-subject-app";
    let group = seeded_group(&emulator, held, "Server").await;

    let at_bound = "g".repeat(MAX_NAME_LENGTH);
    let past_bound = "n".repeat(MAX_NAME_LENGTH + 1);
    // Rows differ along the form of the name no application uses — short, at the
    // modelled maximum length, and built from the punctuation `ApplicationName`'s
    // pattern allows — and along the batch sent beside it: one name, several, and
    // one past its own modelled length bound, which the application is resolved
    // ahead of.
    let rows: Vec<(&str, String, Value)> = vec![
        ("a short name", "batch-subject-ghost".to_string(), json!(["dg"])),
        (
            "a name at the modelled maximum length",
            at_bound,
            json!(["dg"]),
        ),
        (
            "a name of the punctuation the pattern allows",
            "ghost+=,.@_-".to_string(),
            json!(["dg"]),
        ),
        (
            "several deployment group names",
            "batch-subject-many".to_string(),
            json!(["a", "b", "c"]),
        ),
        (
            "a deployment group name past its own length bound",
            "batch-subject-bound".to_string(),
            json!([past_bound]),
        ),
    ];

    let expected = format!("{APPLICATIONS_NOT_FOUND}{account}");
    for (case, ghost, names) in &rows {
        let actual = refused_sentence(
            &emulator,
            case,
            "BatchGetDeploymentGroups",
            json!({"applicationName": ghost, "deploymentGroupNames": names}),
            "ApplicationDoesNotExistException",
        )
        .await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            !actual.contains(ghost.as_str()),
            "case {case:?}: the batch must report the account rather than the name {ghost:?}, got \
             {actual:?}"
        );
    }

    // The reader addressed to ONE application still names that application, so the
    // two subjects cannot be confused for one another.
    let ghost = &rows[0].1;
    let named = refused_sentence(
        &emulator,
        "the single application reader",
        "GetApplication",
        json!({"applicationName": ghost}),
        "ApplicationDoesNotExistException",
    )
    .await;
    assert_eq!(
        named,
        format!("No application found for name: {ghost}"),
        "case {:?}: expected the application to be named, got {named:?}",
        "the single application reader"
    );

    // The batch that DOES resolve its application is answered, so the refusal is
    // not a blanket one.
    let answered = emulator
        .ok(
            "BatchGetDeploymentGroups",
            json!({"applicationName": held, "deploymentGroupNames": [group]}),
        )
        .await;
    assert_eq!(
        answered["deploymentGroupsInfo"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default(),
        1,
        "case {:?}: expected the held application's group to be answered, got {answered:?}",
        "an application the account holds"
    );
}

/// RULE: an unknown target filter key LEADS the sentence that refuses it, which
/// then ends in the fixed ` is not a valid target filter name.`; a key the model
/// does declare is not refused for its name at all.
#[tokio::test]
async fn an_unknown_target_filter_key_leads_the_sentence() {
    let emulator = Emulator::new();
    let application = "filter-subject-app";
    let group = seeded_group(&emulator, application, "Server").await;
    let deployment_id = deploy(&emulator, application, &group).await;
    // The targets of a deployment are reported once it has started, which the
    // clock owes it; waiting for the outcome waits for the condition rather than
    // for a span of time.
    terminal_deployment(&emulator, &deployment_id, "a settled deployment").await;

    // Rows differ along the FORM of the key no target property has: a word of its
    // own, a declared name in the wrong case, a near miss of each declared name, a
    // name with a space in it, and the empty key.
    let keys: &[(&str, &str)] = &[
        ("a word no target property has", "InstanceColor"),
        ("a declared name in the wrong case", "targetStatus"),
        ("a near miss of the status name", "TargetStatuses"),
        ("a near miss of the label name", "ServerInstanceLabels"),
        ("a name with a space in it", "Target Status"),
        ("the empty key", ""),
    ];

    for (case, key) in keys {
        let actual = refused_sentence(
            &emulator,
            case,
            "ListDeploymentTargets",
            json!({"deploymentId": deployment_id, "targetFilters": {*key: ["Succeeded"]}}),
            "InvalidTargetFilterNameException",
        )
        .await;
        let expected = format!("{key}{NOT_A_FILTER_NAME}");
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // Both names the model DOES declare
    // (`smithy_query(query="shape",shape="TargetFilterName")`: TargetStatus |
    // ServerInstanceLabel) are read as filter names: the status filter narrows the
    // page, and the label filter — which only a blue/green deployment OF HOSTS has
    // a property for — is refused for the DEPLOYMENT rather than for its name.
    //
    // The status rows also span the VALUES `TargetStatus` carries
    // (`smithy_query(query="shape",shape="TargetStatus")`: Pending | InProgress |
    // Succeeded | Failed | Skipped | Unknown | Ready): a declared one narrows the
    // page, and one outside the set is refused for the VALUE, with the sentence
    // `InvalidInstanceStatusException` words that class with.
    for status_value in ["Succeeded", "Ready"] {
        let (status, body) = emulator
            .call(
                "ListDeploymentTargets",
                json!({
                    "deploymentId": deployment_id,
                    "targetFilters": {"TargetStatus": [status_value]},
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {status_value:?}: expected a declared status to be answered, got {status} \
             {body:?}"
        );
    }
    // Rows differ along the value outside the set: a status no target holds, a
    // declared one in the wrong case, and one beside a declared one.
    let values: &[(&str, Value, &str)] = &[
        (
            "a status no target holds",
            json!(["Paused"]),
            "Paused",
        ),
        (
            "a declared status in the wrong case",
            json!(["succeeded"]),
            "succeeded",
        ),
        (
            "a status outside the set beside a declared one",
            json!(["Succeeded", "Paused"]),
            "Paused",
        ),
    ];
    for (case, filter, refused_value) in values {
        let actual = refused_sentence(
            &emulator,
            case,
            "ListDeploymentTargets",
            json!({"deploymentId": deployment_id, "targetFilters": {"TargetStatus": filter}}),
            "InvalidInstanceStatusException",
        )
        .await;
        let expected = format!("{INVALID_INSTANCE_STATUS}{refused_value}");
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
    let (status, body) = emulator
        .call(
            "ListDeploymentTargets",
            json!({
                "deploymentId": deployment_id,
                "targetFilters": {"ServerInstanceLabel": ["Blue"]},
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "InvalidDeploymentInstanceTypeException"),
        "case {:?}: expected the declared label filter to be refused for the deployment, got \
         {status} {body:?}",
        "the declared label filter"
    );
}
