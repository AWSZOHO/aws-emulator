// SPDX-License-Identifier: CC0-1.0

//! An AWS AppConfig experiment RUN declared in the same stack as the ROLLOUT of the
//! configuration it experiments on — the whole estate a feature-flag experiment is deployed
//! with, end to end.
//!
//! RULE: delivering an experiment run's treatments and rolling a configuration version out are
//! both DEPLOYMENTS of the one environment the experiment is scoped to, and AppConfig takes one
//! deployment of an environment at a time (`StartExperimentRun` and `StartDeployment` are each
//! refused `ConflictException` while that environment is still working on one) — so a stack that
//! declares both reaches `CREATE_COMPLETE` only when the run is started after the rollout it
//! shares an environment with has finished. A template that orders the two gets both resources,
//! each existing in AppConfig under the number that service issued for it.
//!
//! `appconfig_experiment_run_provisioning.rs` is the suite for what one run publishes and what a
//! changed declaration does to it; this one is the suite for the run deployed BESIDE a rollout,
//! which is how an experiment over a hosted feature-flag configuration is declared. The rollout
//! here is paced by a strategy that reaches every target at once and bakes for no time at all, so
//! nothing in this suite waits on a rollout window.
//!
//! Everything goes over the wire each service speaks through the one router `harness.rs` builds,
//! and the stack is waited for by POLLING its status, never for a span of time.

use serde_json::{json, Value};

use crate::appconfig_estate_provisioning::{appconfig, output, outputs};
use crate::stack_lifecycle::{create_stack, router, settled_stack, xml_text};

/// The `DeploymentState` AppConfig reports a rollout that carried its configuration all the way
/// out in, and the `ExperimentRunStatus` it reports a run that is delivering in.
const DEPLOYMENT_COMPLETE: &str = "COMPLETE";
const RUNNING: &str = "RUNNING";

/// The configuration the profile hosts: one feature flag, in the document shape AppConfig's
/// feature-flag profile type stores.
const FEATURE_FLAGS: &str = "{\"version\":\"1\",\"flags\":{\"checkoutflag\":{\"name\":\
                             \"checkoutflag\"}},\"values\":{\"checkoutflag\":{\"enabled\":true}}}";

/// The whole estate: the application, the environment the experiment runs in, the feature-flag
/// profile that stores the flag, the hosted version of that configuration, the strategy the
/// rollout follows, the rollout itself, the experiment definition over the flag, and the run of
/// it — which is declared to follow the rollout, the two sharing the environment they deploy
/// into.
fn estate_template() -> String {
    json!({
        "Resources": {
            "App": { "Type": "AWS::AppConfig::Application" },
            "Env": {
                "Type": "AWS::AppConfig::Environment",
                "Properties": { "ApplicationId": { "Ref": "App" } }
            },
            "Flags": {
                "Type": "AWS::AppConfig::ConfigurationProfile",
                "Properties": {
                    "ApplicationId": { "Ref": "App" },
                    "LocationUri": "hosted",
                    "Type": "AWS.AppConfig.FeatureFlags"
                }
            },
            "FlagsV1": {
                "Type": "AWS::AppConfig::HostedConfigurationVersion",
                "Properties": {
                    "ApplicationId": { "Ref": "App" },
                    "ConfigurationProfileId": { "Ref": "Flags" },
                    "ContentType": "application/json",
                    "Content": FEATURE_FLAGS
                }
            },
            "Strategy": {
                "Type": "AWS::AppConfig::DeploymentStrategy",
                "Properties": {
                    "DeploymentDurationInMinutes": 0,
                    "FinalBakeTimeInMinutes": 0,
                    "GrowthFactor": 100,
                    "ReplicateTo": "NONE"
                }
            },
            "Rollout": {
                "Type": "AWS::AppConfig::Deployment",
                "Properties": {
                    "ApplicationId": { "Ref": "App" },
                    "EnvironmentId": { "Ref": "Env" },
                    "ConfigurationProfileId": { "Ref": "Flags" },
                    // The version a `Ref` to the hosted version resolves to is the number
                    // AppConfig minted for it, which is what this member takes.
                    "ConfigurationVersion": { "Ref": "FlagsV1" },
                    "DeploymentStrategyId": { "Ref": "Strategy" }
                }
            },
            "Trial": {
                "Type": "AWS::AppConfig::ExperimentDefinition",
                "Properties": {
                    "ApplicationIdentifier": { "Ref": "App" },
                    "ConfigurationProfileIdentifier": { "Ref": "Flags" },
                    "EnvironmentIdentifier": { "Ref": "Env" },
                    "FlagKey": "checkoutflag",
                    "AudienceRule": "true",
                    "Control": { "Weight": 50, "Enabled": false },
                    "Treatments": [{ "Weight": 50, "Enabled": true }]
                }
            },
            "Pass": {
                "Type": "AWS::AppConfig::ExperimentRun",
                // The run and the rollout deploy into the SAME environment, which takes one
                // deployment at a time, so the template orders them.
                "DependsOn": "Rollout",
                "Properties": {
                    "ApplicationIdentifier": { "Ref": "App" },
                    "ExperimentDefinitionIdentifier": { "Ref": "Trial" },
                    "Description": "the checkout experiment",
                    "ExposurePercentage": 10
                }
            }
        },
        "Outputs": {
            "AppId": { "Value": { "Ref": "App" } },
            "EnvId": { "Value": { "Ref": "Env" } },
            "ProfileId": { "Value": { "Ref": "Flags" } },
            "VersionNumber": { "Value": { "Ref": "FlagsV1" } },
            "DeploymentNumber": { "Value": { "Fn::GetAtt": ["Rollout", "DeploymentNumber"] } },
            "DeploymentState": { "Value": { "Fn::GetAtt": ["Rollout", "State"] } },
            "DefinitionId": { "Value": { "Ref": "Trial" } },
            "RunNumber": { "Value": { "Fn::GetAtt": ["Pass", "Run"] } },
            "RunStatus": { "Value": { "Fn::GetAtt": ["Pass", "Status"] } }
        }
    })
    .to_string()
}

/// The rule: the whole estate deploys, and both the rollout and the run exist in AppConfig under
/// the numbers that service issued — the run delivering the experiment's treatments into the
/// environment the rollout had just finished deploying into.
#[tokio::test]
async fn an_experiment_run_deploys_beside_the_rollout_of_its_configuration() {
    let case = "a feature-flag experiment over a rolled-out configuration";
    let stack = "appconfig-run-beside-rollout";
    let router = router();

    let (status, body) = create_stack(&router, stack, &estate_template(), &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack answered {status} with {body}"
    );
    let settled = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create to complete, got {settled}"
    );

    let published = outputs(&router, case, stack).await;
    let application_id = output(case, &published, "AppId");
    let environment_id = output(case, &published, "EnvId");
    let definition_id = output(case, &published, "DefinitionId");
    let version_number = output(case, &published, "VersionNumber");
    let deployment_number = output(case, &published, "DeploymentNumber");
    let run_number = output(case, &published, "RunNumber");

    // The ROLLOUT carried the declared version out: the state the stack publishes is the
    // terminal one, and AppConfig says the same about the deployment it holds.
    assert_eq!(
        output(case, &published, "DeploymentState"),
        DEPLOYMENT_COMPLETE,
        "case {case:?}: expected the settled rollout's state, got {published:?}"
    );
    let (status, deployment) = appconfig(
        &router,
        "GET",
        &format!(
            "/applications/{application_id}/environments/{environment_id}\
             /deployments/{deployment_number}"
        ),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetDeployment on the published values to answer 200, got \
         {status} with {deployment}"
    );
    assert_eq!(
        deployment.get("ConfigurationVersion").and_then(Value::as_str),
        Some(version_number.as_str()),
        "case {case:?}: expected the rollout to have deployed the declared version, got \
         {deployment}"
    );

    // ...and the RUN is delivering the experiment's treatments: AppConfig holds it under the
    // number it issued, in the status the stack published for it.
    assert_eq!(
        output(case, &published, "RunStatus"),
        RUNNING,
        "case {case:?}: expected the stack to publish the run's status, got {published:?}"
    );
    let (status, run) = appconfig(
        &router,
        "GET",
        &format!(
            "/applications/{application_id}/experimentdefinitions/{definition_id}\
             /experimentruns/{run_number}"
        ),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetExperimentRun on the published values to answer 200, got \
         {status} with {run}"
    );
    assert_eq!(
        run.get("Status").and_then(Value::as_str),
        Some(RUNNING),
        "case {case:?}: expected AppConfig to report the run delivering, got {run}"
    );
    assert_eq!(
        run.get("ExperimentDefinitionId").and_then(Value::as_str),
        Some(definition_id.as_str()),
        "case {case:?}: expected the run to belong to the declared definition, got {run}"
    );
}
