// SPDX-License-Identifier: CC0-1.0

//! The deployment queuing a deployment group is configured with, and the
//! priority a deployment is created at: the two members the refreshed model
//! snapshot added to this service's write and read surface.
//!
//! RULE under test: a configuration member a create or an update accepts is
//! stored on the resource it configures and reported by every read of that
//! resource, unchanged until another write names it, and a value outside the
//! member's modelled value set is refused without changing what the resource
//! holds. For a deployment, the priority it reports is the one the creating
//! request asked for — the modelled default for a request that named none, and
//! nothing at all for a deployment no `CreateDeployment` request made, which the
//! model scopes the member away from.
//!
//! Every case goes through the same front door a client uses — the shared
//! [`Emulator`] harness in `codedeploy_lifecycle` — so the awsJson1_1 envelope
//! and the boundary validator are exercised with it.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{
    deployment_id_on_free_group, require_platform_members, s3_revision, seeded_group,
    terminal_deployment, Emulator,
};

/// The service role every deployment group here is created with.
const ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// Every value `DeploymentQueue$status` accepts on the wire, from the model's own
/// value set (`smithy_query(query="shape",shape="DeploymentQueueStatus")`:
/// ENABLED | DISABLED).
const QUEUE_STATUSES: &[&str] = &["ENABLED", "DISABLED"];

/// Every value `CreateDeploymentInput$priority` accepts, from the model's own
/// value set (`smithy_query(query="shape",shape="DeploymentPriority")`: NORMAL |
/// EXPEDITED).
const PRIORITIES: &[&str] = &["NORMAL", "EXPEDITED"];

/// The priority a request that named none runs at, which the model states
/// outright (`smithy_query(query="doc",shape="DeploymentInfo",member="priority")`:
/// "If the request didn't specify a priority, the value is NORMAL").
const DEFAULT_PRIORITY: &str = "NORMAL";

/// Create `application` on `platform` with one deployment group carrying `extra`,
/// answering the group's name.
async fn seed(emulator: &Emulator, application: &str, platform: &str, extra: &Value) -> String {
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
        "serviceRoleArn": ROLE,
    });
    for (member, value) in extra.as_object().into_iter().flatten() {
        request[member] = value.clone();
    }
    require_platform_members(platform, &mut request);
    emulator.ok("CreateDeploymentGroup", request).await;
    group
}

/// The `deploymentGroupInfo` `GetDeploymentGroup` answers for `group`.
async fn read_group(emulator: &Emulator, application: &str, group: &str) -> Value {
    emulator
        .ok(
            "GetDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await["deploymentGroupInfo"]
        .clone()
}

/// The same group as the BATCH reader describes it.
async fn batch_read_group(emulator: &Emulator, application: &str, group: &str) -> Value {
    emulator
        .ok(
            "BatchGetDeploymentGroups",
            json!({"applicationName": application, "deploymentGroupNames": [group]}),
        )
        .await["deploymentGroupsInfo"][0]
        .clone()
}

/// The `deploymentInfo` `GetDeployment` answers for `deployment_id`.
async fn read_deployment(emulator: &Emulator, deployment_id: &str) -> Value {
    emulator
        .ok("GetDeployment", json!({"deploymentId": deployment_id}))
        .await["deploymentInfo"]
        .clone()
}

/// RULE: a group reports the queuing configuration it was created with, by every
/// operation that describes a group, and nothing at all for a group created
/// without one.
///
/// Rows differ along what the rule generalises over: each value the modelled
/// status set carries, the absence of the member, and the compute platform of the
/// application the group belongs to.
#[tokio::test]
async fn a_group_reports_the_queue_configuration_it_was_created_with() {
    let emulator = Emulator::new();
    // (case, platform, the `deploymentQueue` the create carried)
    let mut cases: Vec<(String, &str, Value)> = Vec::new();
    for status in QUEUE_STATUSES {
        for platform in ["Server", "Lambda", "ECS"] {
            cases.push((
                format!("a {platform} group created with queuing {status}"),
                platform,
                json!({"status": status}),
            ));
        }
    }
    cases.push((
        "a Server group created with no queuing configuration".to_string(),
        "Server",
        Value::Null,
    ));

    for (index, (case, platform, configured)) in cases.iter().enumerate() {
        let application = format!("queue-created-{index:02}");
        let extra = match configured {
            Value::Null => json!({}),
            queue => json!({"deploymentQueue": queue}),
        };
        let group = seed(&emulator, &application, platform, &extra).await;

        let info = read_group(&emulator, &application, &group).await;
        assert_eq!(
            info["deploymentQueue"], *configured,
            "case {case:?}: expected the queuing configuration the create carried, got {:?} in \
             {info:?}",
            info["deploymentQueue"]
        );

        // A second read reports the same record: nothing about the member is
        // minted per read.
        let again = read_group(&emulator, &application, &group).await;
        assert_eq!(
            again, info,
            "case {case:?}: a second read must report the same record, got {again:?}"
        );

        // The batch reader describes the group as the single read does, so a
        // group does not describe itself differently per operation.
        let batched = batch_read_group(&emulator, &application, &group).await;
        assert_eq!(
            batched, info,
            "case {case:?}: the batch must describe the group as the single read does, got \
             {batched:?}"
        );
    }
}

/// RULE: an update replaces the queuing configuration only when it NAMES one, and
/// leaves it alone otherwise, so the member a group holds is what the last write
/// that named it gave it.
///
/// Rows are successive updates on ONE group, differing along what the update
/// carries: each value of the modelled status set, and an update that names
/// another member instead.
#[tokio::test]
async fn an_update_replaces_the_queue_configuration_only_when_it_names_one() {
    let emulator = Emulator::new();
    let application = "queue-updated";
    let group = seed(
        &emulator,
        application,
        "Server",
        &json!({"deploymentQueue": {"status": "ENABLED"}}),
    )
    .await;
    assert_eq!(
        read_group(&emulator, application, &group).await["deploymentQueue"],
        json!({"status": "ENABLED"}),
        "the created group must report the queuing it was created with"
    );

    // (case, the update's patch, the queuing the group holds afterwards)
    let cases: &[(&str, Value, Value)] = &[
        (
            "the service role changed, the queuing untouched",
            json!({"serviceRoleArn": "arn:aws:iam::123456789012:role/OtherCodeDeployRole"}),
            json!({"status": "ENABLED"}),
        ),
        (
            "queuing turned off",
            json!({"deploymentQueue": {"status": "DISABLED"}}),
            json!({"status": "DISABLED"}),
        ),
        (
            "an unrelated member changed, the replacement untouched",
            json!({"terminationHookEnabled": true}),
            json!({"status": "DISABLED"}),
        ),
        (
            "queuing turned back on",
            json!({"deploymentQueue": {"status": "ENABLED"}}),
            json!({"status": "ENABLED"}),
        ),
    ];

    for (case, patch, expected) in cases {
        let mut request = json!({
            "applicationName": application,
            "currentDeploymentGroupName": group,
        });
        for (member, value) in patch.as_object().into_iter().flatten() {
            request[member] = value.clone();
        }
        emulator.ok("UpdateDeploymentGroup", request).await;

        let info = read_group(&emulator, application, &group).await;
        assert_eq!(
            info["deploymentQueue"], *expected,
            "case {case:?}: expected the queuing {expected:?}, got {:?} in {info:?}",
            info["deploymentQueue"]
        );
    }
}

/// RULE: a status outside the member's modelled value set is refused, and the
/// group keeps what it held — the refusal happens before anything is stored.
///
/// Rows are values just outside the set: a member of it in the wrong case, a
/// status of another enum of this service, and the empty string.
#[tokio::test]
async fn a_queue_status_outside_the_modelled_set_is_refused_and_stores_nothing() {
    let emulator = Emulator::new();
    let application = "queue-refused";
    let group = seed(
        &emulator,
        application,
        "Server",
        &json!({"deploymentQueue": {"status": "ENABLED"}}),
    )
    .await;
    let before = read_group(&emulator, application, &group).await;

    for status in ["enabled", "Queued", ""] {
        let case = format!("a queue status of {status:?}");
        let (http_status, body) = emulator
            .call(
                "UpdateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "currentDeploymentGroupName": group,
                    "deploymentQueue": {"status": status},
                }),
            )
            .await;
        assert_eq!(
            http_status, 400,
            "case {case:?}: expected the request to be refused, got {http_status} {body:?}"
        );

        let after = read_group(&emulator, application, &group).await;
        assert_eq!(
            after, before,
            "case {case:?}: expected the refusal to leave the group untouched, got {after:?}"
        );
    }
}

/// RULE: a deployment reports the priority its creating request asked for, and
/// the modelled default when the request named none — by every operation that
/// describes a deployment.
///
/// Rows differ along what the rule generalises over: each value the modelled
/// priority set carries, and the absence of the member.
#[tokio::test]
async fn a_deployment_reports_the_priority_it_was_created_with() {
    let emulator = Emulator::new();
    // (case, the `priority` the create carried, the priority reported)
    let mut cases: Vec<(String, Option<&str>, &str)> = PRIORITIES
        .iter()
        .map(|priority| {
            (
                format!("a deployment created at {priority}"),
                Some(*priority),
                *priority,
            )
        })
        .collect();
    cases.push((
        "a deployment created without a priority".to_string(),
        None,
        DEFAULT_PRIORITY,
    ));

    for (index, (case, requested, expected)) in cases.iter().enumerate() {
        // Each row gets its own group: a group runs one deployment at a time.
        let application = format!("priority-{index:02}");
        let group = seeded_group(&emulator, &application, "Server").await;
        let mut request = json!({
            "applicationName": application,
            "deploymentGroupName": group,
            "revision": s3_revision("priority-bucket", "app.zip"),
        });
        if let Some(priority) = requested {
            request["priority"] = json!(priority);
        }
        let deployment_id = deployment_id_on_free_group(&emulator, request).await;

        let info = read_deployment(&emulator, &deployment_id).await;
        assert_eq!(
            info["priority"].as_str(),
            Some(*expected),
            "case {case:?}: expected the priority {expected:?}, got {:?} in {info:?}",
            info["priority"]
        );

        // The batch reader describes the deployment as the single read does.
        let batched = emulator
            .ok(
                "BatchGetDeployments",
                json!({"deploymentIds": [deployment_id]}),
            )
            .await["deploymentsInfo"][0]
            .clone();
        assert_eq!(
            batched["priority"].as_str(),
            Some(*expected),
            "case {case:?}: expected the batch to report the same priority, got {batched:?}"
        );
    }
}

/// RULE: the priority is the CREATING request's, so a deployment no request
/// created reports none — the model scopes the member away from a rollback — and
/// the deployment that triggered the rollback keeps reporting its own.
#[tokio::test]
async fn a_rollback_reports_no_priority_of_its_own() {
    let emulator = Emulator::new();
    let application = "priority-rollback";
    let group = seeded_group(&emulator, application, "Server").await;
    let first = s3_revision("priority-bucket", "first.zip");
    let second = s3_revision("priority-bucket", "second.zip");

    // Something to roll back TO: a deployment of its own, run out to a terminal
    // status so the group is free for the next one.
    let deployed = deployment_id_on_free_group(
        &emulator,
        json!({
            "applicationName": application,
            "deploymentGroupName": group,
            "revision": first,
            "priority": "NORMAL",
        }),
    )
    .await;
    terminal_deployment(&emulator, &deployed, "the first deployment").await;

    let stopped = deployment_id_on_free_group(
        &emulator,
        json!({
            "applicationName": application,
            "deploymentGroupName": group,
            "revision": second,
            "priority": "EXPEDITED",
        }),
    )
    .await;
    emulator
        .ok(
            "StopDeployment",
            json!({"deploymentId": stopped, "autoRollbackEnabled": true}),
        )
        .await;

    let stopped_info = read_deployment(&emulator, &stopped).await;
    assert_eq!(
        stopped_info["priority"].as_str(),
        Some("EXPEDITED"),
        "expected the stopped deployment to keep the priority it was created at, got \
         {stopped_info:?}"
    );
    let rollback_id = stopped_info["rollbackInfo"]["rollbackDeploymentId"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| panic!("expected a rollback deployment, got {stopped_info:?}"));

    let rollback = read_deployment(&emulator, &rollback_id).await;
    assert!(
        rollback["priority"].is_null(),
        "expected the rollback to report no priority of its own, got {:?} in {rollback:?}",
        rollback["priority"]
    );
    assert_eq!(
        rollback["creator"].as_str(),
        Some("codeDeployRollback"),
        "expected the service as the rollback's creator, got {rollback:?}"
    );
}
