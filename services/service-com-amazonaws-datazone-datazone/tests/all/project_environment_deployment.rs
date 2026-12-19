// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the environment deployment a project created from a project
//! profile reports.
//!
//! The rule under test: a project created from a project profile deploys the environment
//! configurations that profile carries, so every answer that reports such a project carries
//! `environmentDeploymentDetails` with an `overallDeploymentStatus` from the modelled enum —
//! non-terminal while the deployment the create started is still owed by the clock, then
//! terminal, with `environmentFailureReasons` naming each environment that failed — while a
//! project created without a project profile configures no environments and carries no such
//! member at all.
//!
//! Each case drives the service the way a client does — a real `restJson1` request through
//! the router, with only the response body as evidence — and reuses the `Emulator` harness
//! from [`crate::harness`], so nothing here reaches into `crate::state` and a handler
//! answering from a hardcoded value would fail. The rows differ along what the rule
//! generalises over: whether a project profile is named at all, how many environment
//! configurations the profile carries (0, 1 and 3), whether a configuration brought an id of
//! its own, and whether the environment blueprint a configuration names is one the domain
//! really holds.

use crate::harness::Emulator;
use serde_json::{json, Value};
use std::time::{Duration, Instant};
// The service's own constants, so a drift between them and the values on the wire fails
// here.
use service_com_amazonaws_datazone_datazone::state::{
    ResourceKind, OVERALL_DEPLOYMENT_STATUS_FAILED_DEPLOYMENT,
    OVERALL_DEPLOYMENT_STATUS_FAILED_VALIDATION, OVERALL_DEPLOYMENT_STATUS_IN_PROGRESS,
    OVERALL_DEPLOYMENT_STATUS_PENDING_DEPLOYMENT, OVERALL_DEPLOYMENT_STATUS_SUCCESSFUL,
};

/// Every member of the modelled `OverallDeploymentStatus` enum (SOURCE:
/// `smithy_query(query="shape", shape="OverallDeploymentStatus")`), so a reported status
/// outside it fails here whatever else the case expects.
const OVERALL_DEPLOYMENT_STATUSES: &[&str] = &[
    OVERALL_DEPLOYMENT_STATUS_PENDING_DEPLOYMENT,
    OVERALL_DEPLOYMENT_STATUS_IN_PROGRESS,
    OVERALL_DEPLOYMENT_STATUS_SUCCESSFUL,
    OVERALL_DEPLOYMENT_STATUS_FAILED_VALIDATION,
    OVERALL_DEPLOYMENT_STATUS_FAILED_DEPLOYMENT,
];

/// The statuses a deployment STOPS at: it has succeeded, or it has failed. What a client
/// waiting for a project's environments to finish deploying polls for.
const TERMINAL_STATUSES: &[&str] = &[
    OVERALL_DEPLOYMENT_STATUS_SUCCESSFUL,
    OVERALL_DEPLOYMENT_STATUS_FAILED_VALIDATION,
    OVERALL_DEPLOYMENT_STATUS_FAILED_DEPLOYMENT,
];

/// A GENEROUS deadline for the deployment the clock owes a project: far longer than the span
/// the service gives one step of it, so a loaded host still reaches it. A wait is for the
/// CONDITION; this only bounds how long it is looked for.
const DEPLOYMENT_DEADLINE: Duration = Duration::from_secs(120);

/// How long to wait between two looks at a condition the clock owes.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// An `EnvironmentBlueprintId` the domain really holds, read from the blueprints Amazon
/// DataZone registers with every domain.
async fn a_blueprint_id(dz: &Emulator, domain: &str) -> String {
    let listed = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/environment-blueprints"),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "listing the blueprints of {domain:?}: expected 200, got {} {:?}",
        listed.status, listed.body
    );
    listed.body["items"][0]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("a domain holds managed blueprints, got {:?}", listed.body))
        .to_string()
}

/// Create one project profile, which must be admitted, and answer the record it reports —
/// including the `EnvironmentConfigurationId` each of its environment configurations is
/// known by, which is what the project's deployment reports a failed environment against.
async fn create_profile(dz: &Emulator, domain: &str, label: &str, body: Value) -> Value {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/project-profiles"),
            Some(body),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case {label:?}: creating the profile: expected 201, got {} {:?}",
        created.status, created.body
    );
    created.body
}

/// The `EnvironmentConfigurationId` the profile knows its environment configuration `name`
/// by, read off the profile as its own create reported it.
fn configuration_id(profile: &Value, name: &str) -> String {
    profile["environmentConfigurations"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|configuration| configuration["name"].as_str() == Some(name))
        .and_then(|configuration| configuration["id"].as_str())
        .unwrap_or_else(|| panic!("the profile configures an environment {name:?}: {profile:?}"))
        .to_string()
}

/// One row of the table: the project profile a project is created from (none at all for the
/// row that names none), and what the deployment of that project must look like.
struct DeploymentCase {
    label: &'static str,
    /// The `environmentConfigurations` the profile is created with, or `None` for a case
    /// that creates no profile and so names none on the project.
    configurations: Option<Vec<Value>>,
    /// The status the CREATE must report, before the clock has moved anything on: `None`
    /// where the project carries no deployment and the member must be absent.
    created_status: Option<&'static str>,
    /// The status the deployment must settle on.
    terminal_status: Option<&'static str>,
    /// The environment names whose configurations cannot be deployed, so the terminal answer
    /// must carry a failure reason for each of them and for no other environment.
    failed_environments: &'static [&'static str],
}

/// `blueprint` is an `EnvironmentBlueprintId` the addressed domain really holds, read from
/// `ListEnvironmentBlueprints`; `UNHELD_BLUEPRINT` is one it holds none of.
///
/// SOURCE for the members and bounds the configurations use:
/// `smithy_query(query="shape", shape="EnvironmentConfiguration,DeploymentMode")`.
fn deployment_cases(blueprint: &str) -> Vec<DeploymentCase> {
    vec![
        DeploymentCase {
            label: "a project created without a project profile",
            configurations: None,
            created_status: None,
            terminal_status: None,
            failed_environments: &[],
        },
        DeploymentCase {
            label: "a profile that configures no environment at all",
            configurations: Some(vec![]),
            // Nothing is deployed, so the deployment is finished the moment it is recorded.
            created_status: Some(OVERALL_DEPLOYMENT_STATUS_SUCCESSFUL),
            terminal_status: Some(OVERALL_DEPLOYMENT_STATUS_SUCCESSFUL),
            failed_environments: &[],
        },
        DeploymentCase {
            label: "one environment on a blueprint the domain holds",
            configurations: Some(vec![json!({ "name": "lake", "environmentBlueprintId": blueprint })]),
            created_status: Some(OVERALL_DEPLOYMENT_STATUS_PENDING_DEPLOYMENT),
            terminal_status: Some(OVERALL_DEPLOYMENT_STATUS_SUCCESSFUL),
            failed_environments: &[],
        },
        DeploymentCase {
            label: "three environments, one carrying an id of its own",
            configurations: Some(vec![
                json!({
                    "name": "on create",
                    "environmentBlueprintId": blueprint,
                    "deploymentMode": "ON_CREATE",
                }),
                json!({
                    "name": "on demand",
                    // `EnvironmentConfigurationId` is `^[a-zA-Z0-9_-]{1,36}$`: a
                    // configuration the request identifies itself.
                    "id": "cfg-on-demand",
                    "environmentBlueprintId": blueprint,
                    "deploymentMode": "ON_DEMAND",
                }),
                json!({ "name": "pooled", "environmentBlueprintId": blueprint }),
            ]),
            created_status: Some(OVERALL_DEPLOYMENT_STATUS_PENDING_DEPLOYMENT),
            terminal_status: Some(OVERALL_DEPLOYMENT_STATUS_SUCCESSFUL),
            failed_environments: &[],
        },
        DeploymentCase {
            label: "one environment on a blueprint the domain holds none of",
            configurations: Some(vec![json!({
                "name": "stray",
                "environmentBlueprintId": UNHELD_BLUEPRINT,
            })]),
            created_status: Some(OVERALL_DEPLOYMENT_STATUS_PENDING_DEPLOYMENT),
            terminal_status: Some(OVERALL_DEPLOYMENT_STATUS_FAILED_VALIDATION),
            failed_environments: &["stray"],
        },
        DeploymentCase {
            label: "two environments, one of them on a blueprint the domain holds none of",
            configurations: Some(vec![
                json!({ "name": "good", "environmentBlueprintId": blueprint }),
                json!({ "name": "bad", "environmentBlueprintId": UNHELD_BLUEPRINT }),
            ]),
            created_status: Some(OVERALL_DEPLOYMENT_STATUS_PENDING_DEPLOYMENT),
            terminal_status: Some(OVERALL_DEPLOYMENT_STATUS_FAILED_VALIDATION),
            failed_environments: &["bad"],
        },
    ]
}

/// An `EnvironmentBlueprintId` that satisfies the modelled `^[a-zA-Z0-9_-]{1,36}$` pattern
/// and names no blueprint any domain of this store holds.
const UNHELD_BLUEPRINT: &str = "no-such-blueprint";

/// The `overallDeploymentStatus` an answer reports, or `None` when it carries no
/// `environmentDeploymentDetails` at all.
fn reported_status(body: &Value) -> Option<String> {
    body.get("environmentDeploymentDetails")?
        .get("overallDeploymentStatus")?
        .as_str()
        .map(str::to_string)
}

/// The configuration ids an answer reports a failure reason against, in order.
fn reported_failure_keys(body: &Value) -> Vec<String> {
    let mut keys: Vec<String> = body
        .get("environmentDeploymentDetails")
        .and_then(|details| details.get("environmentFailureReasons"))
        .and_then(Value::as_object)
        .map(|reasons| reasons.keys().cloned().collect())
        .unwrap_or_default();
    keys.sort();
    keys
}

/// Look again at `GetProject` until the project's deployment has reached a terminal status,
/// or a generous deadline passes. Waits for the CONDITION the clock owes, never for a fixed
/// time, and answers the project body as it then stands.
async fn await_settled_deployment(dz: &Emulator, domain: &str, project: &str, label: &str) -> Value {
    let started = Instant::now();
    loop {
        let answer = dz
            .call("GET", &format!("/v2/domains/{domain}/projects/{project}"), None)
            .await;
        assert_eq!(
            answer.status, 200,
            "case {label:?}: reading the project back: expected 200, got {} {:?}",
            answer.status, answer.body
        );
        let status = reported_status(&answer.body);
        if let Some(status) = status.as_deref() {
            assert!(
                OVERALL_DEPLOYMENT_STATUSES.contains(&status),
                "case {label:?}: expected an OverallDeploymentStatus member, got {status:?}"
            );
            if TERMINAL_STATUSES.contains(&status) {
                return answer.body;
            }
        }
        assert!(
            started.elapsed() < DEPLOYMENT_DEADLINE,
            "case {label:?}: the deployment never settled: last status {status:?} in {:?}",
            answer.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn a_project_created_from_a_project_profile_reports_its_environment_deployment() {
    let dz = Emulator::new();
    let domain = dz.available_domain("project-deployment").await;
    let blueprint = a_blueprint_id(&dz, &domain).await;

    // Every project is created FIRST, so the deployments the creates started run alongside
    // each other and the waits below look at conditions that are already being worked on.
    let mut started: Vec<(DeploymentCase, String, Value)> = Vec::new();
    for case in deployment_cases(&blueprint) {
        let mut body = json!({ "name": format!("deployment {}", started.len()) });
        let mut profile_record = Value::Null;
        if let Some(configurations) = case.configurations.clone() {
            profile_record = create_profile(
                &dz,
                &domain,
                case.label,
                json!({
                    "name": format!("profile {}", started.len()),
                    "environmentConfigurations": configurations,
                }),
            )
            .await;
            body["projectProfileId"] = json!(profile_record["id"].as_str().unwrap_or_default());
        }
        let created = dz
            .call("POST", &format!("/v2/domains/{domain}/projects"), Some(body))
            .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: creating the project: expected 201, got {} {:?}",
            case.label, created.status, created.body
        );

        // The CREATE already reports where the deployment is: the member a project with no
        // environments to deploy carries none of, the non-terminal status a deployment that
        // has just been recorded is in, or the settled status of a deployment with nothing to
        // do.
        assert_eq!(
            reported_status(&created.body).as_deref(),
            case.created_status,
            "case {:?}: expected CreateProject to report overallDeploymentStatus {:?}, got {:?}",
            case.label,
            case.created_status,
            created.body.get("environmentDeploymentDetails")
        );
        let project = created.s("id");
        started.push((case, project, profile_record));
    }

    for (case, project, profile_record) in started {
        let Some(terminal) = case.terminal_status else {
            // A project created without a project profile never gains a deployment: the
            // member stays absent however long the clock runs.
            let read_back = dz
                .call("GET", &format!("/v2/domains/{domain}/projects/{project}"), None)
                .await;
            assert_eq!(
                reported_status(&read_back.body),
                None,
                "case {:?}: expected no environmentDeploymentDetails, got {:?}",
                case.label,
                read_back.body.get("environmentDeploymentDetails")
            );
            continue;
        };

        let settled = await_settled_deployment(&dz, &domain, &project, case.label).await;
        assert_eq!(
            reported_status(&settled).as_deref(),
            Some(terminal),
            "case {:?}: expected the deployment to settle on {terminal:?}, got {:?}",
            case.label,
            settled.get("environmentDeploymentDetails")
        );

        // Each environment that could not be deployed is reported with a reason of its own,
        // keyed by the configuration it was deployed from, and no environment that deployed
        // is.
        let mut expected_keys: Vec<String> = case
            .failed_environments
            .iter()
            .map(|name| configuration_id(&profile_record, name))
            .collect();
        expected_keys.sort();
        assert_eq!(
            reported_failure_keys(&settled),
            expected_keys,
            "case {:?}: expected environmentFailureReasons for {expected_keys:?}, got {:?}",
            case.label,
            settled.get("environmentDeploymentDetails")
        );
        for key in &expected_keys {
            let reasons = &settled["environmentDeploymentDetails"]["environmentFailureReasons"][key];
            // The reason an environment whose blueprint the domain holds none of failed is
            // the service's own wording for that missing resource, so a drift between the two
            // fails here.
            let expected = ResourceKind::EnvironmentBlueprint.not_found_message();
            assert_eq!(
                reasons[0]["message"].as_str(),
                Some(expected.as_str()),
                "case {:?}: expected the failure reason for {key:?} to be {expected:?}, got \
                 {reasons:?}",
                case.label
            );
        }

        // A read does not move the deployment on: once settled, it stays where it is.
        let again = dz
            .call("GET", &format!("/v2/domains/{domain}/projects/{project}"), None)
            .await;
        assert_eq!(
            again.body.get("environmentDeploymentDetails"),
            settled.get("environmentDeploymentDetails"),
            "case {:?}: expected a settled deployment to be reported unchanged, got {:?}",
            case.label,
            again.body.get("environmentDeploymentDetails")
        );
    }
}

#[tokio::test]
async fn an_update_reports_the_project_deployment_the_create_started() {
    let dz = Emulator::new();
    let domain = dz.available_domain("project-deployment-update").await;
    let blueprint = a_blueprint_id(&dz, &domain).await;
    let profile = create_profile(
        &dz,
        &domain,
        "an update",
        json!({
            "name": "updatable profile",
            "environmentConfigurations": [
                { "name": "lake", "environmentBlueprintId": blueprint },
            ],
        }),
    )
    .await;
    let profile_id = profile["id"].as_str().unwrap_or_default().to_string();

    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/projects"),
            Some(json!({ "name": "updatable project", "projectProfileId": profile_id })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating the project: expected 201, got {} {:?}",
        created.status, created.body
    );
    let project = created.s("id");
    let settled = await_settled_deployment(&dz, &domain, &project, "an update").await;

    // An update of the project's own members changes nothing about its deployment, and
    // reports the same deployment the read does.
    let updated = dz
        .call(
            "PATCH",
            &format!("/v2/domains/{domain}/projects/{project}"),
            Some(json!({ "description": "renamed after deploying" })),
        )
        .await;
    assert_eq!(
        updated.status, 200,
        "updating the project: expected 200, got {} {:?}",
        updated.status, updated.body
    );
    assert_eq!(
        updated.body.get("environmentDeploymentDetails"),
        settled.get("environmentDeploymentDetails"),
        "expected UpdateProject to report the stored deployment {:?}, got {:?}",
        settled.get("environmentDeploymentDetails"),
        updated.body.get("environmentDeploymentDetails")
    );
    assert_eq!(
        reported_status(&updated.body).as_deref(),
        Some(OVERALL_DEPLOYMENT_STATUS_SUCCESSFUL),
        "expected the deployed project to report {OVERALL_DEPLOYMENT_STATUS_SUCCESSFUL:?}, got {:?}",
        updated.body.get("environmentDeploymentDetails")
    );
}

#[tokio::test]
async fn two_projects_from_one_profile_each_deploy_their_own_environments() {
    let dz = Emulator::new();
    let domain = dz.available_domain("project-deployment-sharing").await;
    let profile = create_profile(
        &dz,
        &domain,
        "a shared profile",
        json!({
            "name": "shared profile",
            // The blueprint is one the domain holds none of, so both projects deploy an
            // environment that cannot be validated: the deployment is the PROJECT's, so each
            // of them reports its own failure rather than one being reported for the other.
            "environmentConfigurations": [
                { "name": "stray", "environmentBlueprintId": UNHELD_BLUEPRINT },
            ],
        }),
    )
    .await;
    let profile_id = profile["id"].as_str().unwrap_or_default().to_string();
    let stray = configuration_id(&profile, "stray");

    let mut projects: Vec<String> = Vec::new();
    for index in 0..2 {
        let created = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/projects"),
                Some(json!({
                    "name": format!("shared project {index}"),
                    "projectProfileId": profile_id,
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "creating project {index}: expected 201, got {} {:?}",
            created.status, created.body
        );
        projects.push(created.s("id"));
    }

    for (index, project) in projects.iter().enumerate() {
        let settled = await_settled_deployment(&dz, &domain, project, "a shared profile").await;
        assert_eq!(
            reported_status(&settled).as_deref(),
            Some(OVERALL_DEPLOYMENT_STATUS_FAILED_VALIDATION),
            "project {index}: expected {OVERALL_DEPLOYMENT_STATUS_FAILED_VALIDATION:?}, got {:?}",
            settled.get("environmentDeploymentDetails")
        );
        assert_eq!(
            reported_failure_keys(&settled),
            vec![stray.clone()],
            "project {index}: expected the stray environment reported as failed, got {:?}",
            settled.get("environmentDeploymentDetails")
        );
    }
}
