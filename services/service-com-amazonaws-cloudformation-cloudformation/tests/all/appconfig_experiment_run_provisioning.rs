// SPDX-License-Identifier: CC0-1.0

//! The AWS AppConfig EXPERIMENT RUN a stack declares, end to end: the run exists in AppConfig
//! itself, under the number that service issued for it.
//!
//! RULE: a resource type the "AWS resource and property types reference" publishes is accepted by
//! every operation that submits a template, and a type whose resource this emulator provisions is
//! created by the owning service's own call — so what the stack publishes for it is what that
//! service answered, and every follow-on call a client makes with the published values resolves.
//! `AWS::AppConfig::ExperimentRun` is such a type: `StartExperimentRun` takes the application and
//! the experiment definition as its labels and no identifier for the run, and answers the `Run`
//! number AppConfig issued beside the `Status` it reports the run in
//! (`smithy_query(query="operation",operation="StartExperimentRun")` on that service's model), and
//! every later call on the run — `GetExperimentRun`, `UpdateExperimentRun`, `StopExperimentRun` —
//! addresses it by the application, the definition and that number.
//!
//! The second half of the rule is what a CHANGED declaration does: `UpdateExperimentRun` takes the
//! run's description, its exposure, its treatment overrides and its deployment parameters, so a
//! declaration restating one of them is applied to the run that exists and the stack keeps
//! publishing the same identity — one call, carrying only what the deployment really changes,
//! since that operation refuses a request stating the run's metadata and its deployment
//! attributes together; and a run the deployment REMOVES is stopped, which is the only call
//! AppConfig publishes that ends one.
//!
//! The rows differ along what the rule generalises over: which of the optional members the
//! declaration states, how the exposure is spelled — a JSON number against the text a parameter
//! reference resolves to — and where that exposure sits in the range the model publishes for it.
//! The refusing side is a declaration naming an experiment definition AppConfig holds nothing
//! under: the resource carries that service's own refusal and the stack does not complete.
//!
//! Everything goes over the wire each service speaks through the one router `harness.rs` builds —
//! the CloudFormation calls over its awsQuery wire, the AppConfig reads over that service's own
//! `restJson1` wire — so what is asserted is what a client that deploys the template and then
//! calls AppConfig observes. The stack is always waited for by POLLING its status, never for a
//! span of time.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_estate_provisioning::{
    appconfig, id_of, is_appconfig_id, output, outputs, physical_ids,
    COMPOSITE_IDENTITY_SEPARATOR,
};
use crate::harness::REGION;
use crate::lambda_function_stack_tags::percent_encoded;
use crate::stack_lifecycle::{call, create_stack, member, router, settled_stack, xml_text};

/// The status AppConfig reports a run that is delivering its treatments in, and the one it reports
/// a run that has ended in (`smithy_query(query="shape",shape="ExperimentRunStatus")`).
const RUNNING: &str = "RUNNING";
const DONE: &str = "DONE";

/// The logical ids the templates below declare, which are also what each output names.
const APPLICATION: &str = "Application";
const ENVIRONMENT: &str = "Environment";
const PROFILE: &str = "Profile";
const DEFINITION: &str = "Definition";
const RUN: &str = "Run";

/// The logical ids of the ROLLOUT the run's configuration needs: a run is admitted only where
/// the configuration its definition experiments on has been deployed into the definition's
/// environment, so every template below hosts that configuration and deploys it before the run.
const VERSION: &str = "Version";
const STRATEGY: &str = "Strategy";
const ROLLOUT: &str = "Rollout";

/// The configuration the profile hosts: one feature flag, in the document shape AppConfig's
/// feature-flag profile type stores.
const FEATURE_FLAGS: &str = "{\"version\":\"1\",\"flags\":{\"checkoutflag\":{\"name\":\
                             \"checkoutflag\"}},\"values\":{\"checkoutflag\":{\"enabled\":true}}}";

/// One row of the table: which of the optional members the declared run states, and how.
struct RunShape {
    case: &'static str,
    stack: &'static str,
    /// The `Description` the run is started with, or `None` for a declaration stating none.
    description: Option<&'static str>,
    /// The `ExposurePercentage` as the declaration SPELLS it, or `None` for one stating none —
    /// the member is a float, so a template may state it as a JSON number or as the text a
    /// parameter reference resolves to.
    exposure: Option<Value>,
    /// What that exposure means as a number, for the read that checks the run really carries it.
    /// A run started with no exposure delivers to none of the audience, which is the share
    /// AppConfig records for one ("set to 0 to validate the experiment before exposing production
    /// users").
    exposed: f64,
}

/// The runs the rule is asserted over: the rows differ in which optional member the declaration
/// states, in how the exposure is spelled, and in where it sits in the range the model publishes
/// for that member (`NullablePercentage`, `@range(min: 0, max: 100)`) — both bounds and a
/// fractional value between them.
fn run_shapes() -> Vec<RunShape> {
    vec![
        RunShape {
            case: "a run stating only the resources it runs on",
            stack: "appconfig-run-minimal",
            description: None,
            exposure: None,
            exposed: 0.0,
        },
        RunShape {
            case: "a run with a description and a whole exposure",
            stack: "appconfig-run-described",
            description: Some("the first delivery"),
            exposure: Some(json!(50)),
            exposed: 50.0,
        },
        RunShape {
            case: "a run exposing its whole audience, stated as the text a reference resolved to",
            stack: "appconfig-run-text-exposure",
            description: Some("a text-valued exposure"),
            exposure: Some(json!("100")),
            exposed: 100.0,
        },
        RunShape {
            case: "a run with a fractional exposure and no description",
            stack: "appconfig-run-fractional",
            description: None,
            exposure: Some(json!(12.5)),
            exposed: 12.5,
        },
        RunShape {
            case: "a run exposing none of its audience, stated outright",
            stack: "appconfig-run-unexposed",
            description: Some("a validation pass"),
            exposure: Some(json!(0)),
            exposed: 0.0,
        },
    ]
}

/// The whole estate a declared run needs, with the run itself as the subject: the application, the
/// environment the experiment is scoped to, the feature-flag profile that stores the flag it
/// varies, the definition of the experiment, and the run of it.
///
/// `properties` is the run's own declaration, so one builder serves the create and every update
/// below.
fn run_template(properties: Value) -> String {
    json!({
        "Resources": {
            APPLICATION: { "Type": "AWS::AppConfig::Application" },
            ENVIRONMENT: {
                "Type": "AWS::AppConfig::Environment",
                "Properties": { "ApplicationId": { "Ref": APPLICATION } }
            },
            PROFILE: {
                "Type": "AWS::AppConfig::ConfigurationProfile",
                "Properties": {
                    "ApplicationId": { "Ref": APPLICATION },
                    "LocationUri": "hosted",
                    "Type": "AWS.AppConfig.FeatureFlags"
                }
            },
            DEFINITION: {
                "Type": "AWS::AppConfig::ExperimentDefinition",
                "Properties": {
                    "ApplicationIdentifier": { "Ref": APPLICATION },
                    "ConfigurationProfileIdentifier": { "Ref": PROFILE },
                    "EnvironmentIdentifier": { "Ref": ENVIRONMENT },
                    "FlagKey": "checkoutflag",
                    "AudienceRule": "true",
                    "Control": treatment(false),
                    "Treatments": [treatment(true)]
                }
            },
            VERSION: {
                "Type": "AWS::AppConfig::HostedConfigurationVersion",
                "Properties": {
                    "ApplicationId": { "Ref": APPLICATION },
                    "ConfigurationProfileId": { "Ref": PROFILE },
                    "ContentType": "application/json",
                    "Content": FEATURE_FLAGS
                }
            },
            STRATEGY: {
                "Type": "AWS::AppConfig::DeploymentStrategy",
                "Properties": {
                    "DeploymentDurationInMinutes": 0,
                    "FinalBakeTimeInMinutes": 0,
                    "GrowthFactor": 100,
                    "ReplicateTo": "NONE"
                }
            },
            ROLLOUT: {
                "Type": "AWS::AppConfig::Deployment",
                "Properties": {
                    "ApplicationId": { "Ref": APPLICATION },
                    "EnvironmentId": { "Ref": ENVIRONMENT },
                    "ConfigurationProfileId": { "Ref": PROFILE },
                    "ConfigurationVersion": { "Ref": VERSION },
                    "DeploymentStrategyId": { "Ref": STRATEGY }
                }
            },
            // The run and the rollout deploy into the SAME environment, which takes one
            // deployment at a time, so the template orders them — and the run needs that
            // rollout to have delivered the configuration it experiments on.
            RUN: {
                "Type": "AWS::AppConfig::ExperimentRun",
                "DependsOn": ROLLOUT,
                "Properties": properties
            }
        },
        "Outputs": {
            "AppId": { "Value": { "Ref": APPLICATION } },
            "DefinitionId": { "Value": { "Ref": DEFINITION } },
            "RunRef": { "Value": { "Ref": RUN } },
            "RunNumber": { "Value": { "Fn::GetAtt": [RUN, "Run"] } },
            "RunStatus": { "Value": { "Fn::GetAtt": [RUN, "Status"] } },
            "RunAppId": { "Value": { "Fn::GetAtt": [RUN, "ApplicationId"] } },
            "RunDefinitionId": { "Value": { "Fn::GetAtt": [RUN, "ExperimentDefinitionId"] } },
            "RunStartedAt": { "Value": { "Fn::GetAtt": [RUN, "StartedAt"] } },
            "RunUpdatedAt": { "Value": { "Fn::GetAtt": [RUN, "UpdatedAt"] } }
        }
    })
    .to_string()
}

/// The estate WITHOUT the run: what a deployment that removes the resource declares.
fn template_without_the_run() -> String {
    let mut template: Value =
        serde_json::from_str(&run_template(json!({}))).expect("the template is JSON");
    if let Some(resources) = template["Resources"].as_object_mut() {
        resources.remove(RUN);
    }
    if let Some(published) = template["Outputs"].as_object_mut() {
        published.retain(|key, _| !key.starts_with(RUN));
    }
    template.to_string()
}

/// One treatment of the declared experiment: the traffic weight with the feature-flag value its
/// users are served stated inline beside it, as `AWS::AppConfig::ExperimentDefinition` declares
/// one. (A treatment's KEY is AppConfig's own to mint, so no declaration states one.)
fn treatment(enabled: bool) -> Value {
    json!({ "Weight": 50, "Enabled": enabled })
}

/// The run's own declaration for one row.
fn declared_run(shape: &RunShape) -> Value {
    let mut properties = json!({
        "ApplicationIdentifier": { "Ref": APPLICATION },
        "ExperimentDefinitionIdentifier": { "Ref": DEFINITION }
    });
    let members = properties
        .as_object_mut()
        .expect("the declaration is an object");
    if let Some(description) = shape.description {
        members.insert("Description".to_string(), json!(description));
    }
    if let Some(exposure) = &shape.exposure {
        members.insert("ExposurePercentage".to_string(), exposure.clone());
    }
    properties
}

/// `GetExperimentRun`'s own report of one run, over AppConfig's own wire.
async fn get_experiment_run(
    router: &MultiServiceRouter,
    application: &str,
    definition: &str,
    run: &str,
) -> (u16, Value) {
    appconfig(
        router,
        "GET",
        &format!(
            "/applications/{application}/experimentdefinitions/{definition}/experimentruns/{run}"
        ),
        None,
    )
    .await
}

/// The three parts of the identity a run is published under, or a panic naming the case.
fn triple(case: &str, identity: &str) -> (String, String, String) {
    let parts: Vec<&str> = identity.split(COMPOSITE_IDENTITY_SEPARATOR).collect();
    assert_eq!(
        parts.len(),
        3,
        "case {case:?}: expected the run to be identified by the triple AppConfig addresses one \
         by, got {identity:?}"
    );
    (
        parts[0].to_string(),
        parts[1].to_string(),
        parts[2].to_string(),
    )
}

/// The rule over every row: the run the stack reports created really exists in AppConfig under the
/// number that service issued, carrying what the declaration asked for, and the identity the stack
/// publishes is what addresses it.
#[tokio::test]
async fn an_experiment_run_exists_under_the_number_appconfig_issued() {
    for shape in run_shapes() {
        let case = shape.case;
        let stack = shape.stack;
        let router = router();
        let template = run_template(declared_run(&shape));

        let (status, body) = create_stack(&router, stack, &template, &[]).await;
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
        let definition_id = output(case, &published, "DefinitionId");
        let run_number = output(case, &published, "RunNumber");
        assert!(
            is_appconfig_id(&application_id) && is_appconfig_id(&definition_id),
            "case {case:?}: expected the ids AppConfig mints for the application and the \
             definition, got {application_id:?} and {definition_id:?}"
        );
        assert!(
            !run_number.is_empty() && run_number.chars().all(|c| c.is_ascii_digit()),
            "case {case:?}: expected the run number AppConfig issued, got {run_number:?}"
        );
        assert_eq!(
            output(case, &published, "RunStatus"),
            RUNNING,
            "case {case:?}: expected the stack to publish the status AppConfig started the run \
             in, got {published:?}"
        );

        // The identity the stack publishes is the triple that addresses the run, and it is what
        // `DescribeStackResources` reports as the resource's physical id.
        let reported = physical_ids(&router, case, stack).await;
        let identity = id_of(case, &reported, RUN);
        assert_eq!(
            output(case, &published, "RunRef"),
            identity,
            "case {case:?}: expected the Ref to resolve to the resource's physical id, got \
             {published:?}"
        );
        assert_eq!(
            triple(case, &identity),
            (
                application_id.clone(),
                definition_id.clone(),
                run_number.clone()
            ),
            "case {case:?}: expected the run to be identified by its application, its definition \
             and the number AppConfig issued, got {identity:?}"
        );

        // Every value the type publishes is the one AppConfig answered, not the stand-in these
        // rules computed before the run existed: the two ids are the run's own parents and each
        // instant is the ISO 8601 date-time that service keeps.
        assert_eq!(
            (
                output(case, &published, "RunAppId"),
                output(case, &published, "RunDefinitionId")
            ),
            (application_id.clone(), definition_id.clone()),
            "case {case:?}: expected the run to publish the ids AppConfig resolved its labels \
             to, got {published:?}"
        );
        for key in ["RunStartedAt", "RunUpdatedAt"] {
            let instant = output(case, &published, key);
            assert!(
                instant.contains('T') && instant.len() >= "2026-01-01T00:00:00Z".len(),
                "case {case:?}: expected {key:?} to be the ISO 8601 instant AppConfig keeps, got \
                 {instant:?}"
            );
        }

        // ...and the run really exists in AppConfig under those values, carrying what the
        // declaration asked for: the call a client makes with the published values is served.
        let (status, reported_run) =
            get_experiment_run(&router, &application_id, &definition_id, &run_number).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetExperimentRun on the published values to answer 200, got \
             {status} with {reported_run}"
        );
        assert_eq!(
            reported_run.get("Status").and_then(Value::as_str),
            Some(RUNNING),
            "case {case:?}: expected AppConfig to report the run delivering, got {reported_run}"
        );
        assert_eq!(
            reported_run.get("Description").and_then(Value::as_str),
            shape.description,
            "case {case:?}: expected the declared description, got {reported_run}"
        );
        let exposed = reported_run
            .get("ExposurePercentage")
            .and_then(Value::as_f64)
            .unwrap_or_default();
        assert!(
            (exposed - shape.exposed).abs() < f64::EPSILON,
            "case {case:?}: expected the run to expose {} of its audience, got {exposed} in \
             {reported_run}",
            shape.exposed
        );
    }
}

/// A changed declaration of the description AND the exposure is REFUSED by AppConfig: one update
/// changes a run's metadata or its deployment attributes and never both, so the stack rolls back
/// with the run keeping both of its old values — and a later update that changes the exposure
/// ALONE is applied to that same run.
#[tokio::test]
async fn a_description_and_an_exposure_changed_together_roll_the_stack_back() {
    let case = "a description and an exposure changed in one update";
    let stack = "appconfig-run-updated";
    let router = router();
    let shape = RunShape {
        case,
        stack,
        description: Some("the first delivery"),
        exposure: Some(json!(10)),
        exposed: 10.0,
    };
    let (status, body) =
        create_stack(&router, stack, &run_template(declared_run(&shape)), &[]).await;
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
    let created = outputs(&router, case, stack).await;
    let application_id = output(case, &created, "AppId");
    let definition_id = output(case, &created, "DefinitionId");
    let run_number = output(case, &created, "RunNumber");

    let both = RunShape {
        description: Some("the delivery the update declares"),
        exposure: Some(json!(75)),
        exposed: 75.0,
        ..shape
    };
    let (status, body) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", &run_template(declared_run(&both))),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateStack answered {status} with {body}"
    );
    let settled = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("UPDATE_ROLLBACK_COMPLETE"),
        "case {case:?}: expected the refused update to roll the stack back, got {settled}"
    );

    // THE RULE: the refusal is AppConfig's own, reported on the run resource as the SDK exception
    // its provider raised — the service, the status, the call's id and how many attempts it took.
    let reason =
        crate::stack_lifecycle::resource_event_reason(&router, stack, RUN, "UPDATE_FAILED").await;
    for part in [
        "Cannot update metadata and deployment attributes in the same request",
        "(Service: AppConfig, Status Code: 400, Request ID: ",
        ") (SDK Attempt Count: ",
    ] {
        assert!(
            reason.contains(part),
            "case {case:?}: expected the failed run's reason to carry {part:?}, got {reason:?}"
        );
    }

    // ...and nothing was written for it: the run still reads the two values it was started with.
    let (status, reported_run) =
        get_experiment_run(&router, &application_id, &definition_id, &run_number).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetExperimentRun to answer 200, got {status} with {reported_run}"
    );
    assert_eq!(
        reported_run.get("Description").and_then(Value::as_str),
        shape.description,
        "case {case:?}: expected the refused update to leave the description, got {reported_run}"
    );
    let exposed = reported_run
        .get("ExposurePercentage")
        .and_then(Value::as_f64)
        .unwrap_or_default();
    assert!(
        (exposed - shape.exposed).abs() < f64::EPSILON,
        "case {case:?}: expected the refused update to leave the exposure {}, got {exposed} in \
         {reported_run}",
        shape.exposed
    );

    // ...while an update that changes the DEPLOYMENT attribute alone is applied to the same run:
    // the deployment carries only what it really changes, so the description it restates
    // unchanged is not part of the call.
    let exposure_alone = RunShape {
        exposure: Some(json!(75)),
        exposed: 75.0,
        ..shape
    };
    let (status, body) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", &run_template(declared_run(&exposure_alone))),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateStack answered {status} with {body}"
    );
    let settled = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("UPDATE_COMPLETE"),
        "case {case:?}: expected the exposure-only update to complete, got {settled}"
    );
    // The update was IN PLACE: the run keeps the number AppConfig issued it, so the identity the
    // stack publishes is the one it published before.
    let updated = outputs(&router, case, stack).await;
    for key in ["RunRef", "RunNumber"] {
        assert_eq!(
            output(case, &updated, key),
            output(case, &created, key),
            "case {case:?}: expected an in-place update to keep the output {key:?}, got \
             {updated:?}"
        );
    }
    let (status, reported_run) =
        get_experiment_run(&router, &application_id, &definition_id, &run_number).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetExperimentRun to answer 200, got {status} with {reported_run}"
    );
    let exposed = reported_run
        .get("ExposurePercentage")
        .and_then(Value::as_f64)
        .unwrap_or_default();
    assert!(
        (exposed - exposure_alone.exposed).abs() < f64::EPSILON,
        "case {case:?}: expected the updated exposure {}, got {exposed} in {reported_run}",
        exposure_alone.exposed
    );
    assert_eq!(
        reported_run.get("Description").and_then(Value::as_str),
        shape.description,
        "case {case:?}: expected the run to keep its description, got {reported_run}"
    );
    assert_eq!(
        reported_run.get("Status").and_then(Value::as_str),
        Some(RUNNING),
        "case {case:?}: expected the updated run to still be delivering, got {reported_run}"
    );
}

/// A deployment that REMOVES the run stops it: AppConfig publishes no call that deletes a run, so
/// the run is still there and that service reports it ended.
#[tokio::test]
async fn removing_the_run_stops_it_in_appconfig() {
    let case = "a run the update no longer declares";
    let stack = "appconfig-run-removed";
    let router = router();
    let shape = RunShape {
        case,
        stack,
        description: Some("the delivery to stop"),
        exposure: Some(json!(5)),
        exposed: 5.0,
    };
    let (status, body) =
        create_stack(&router, stack, &run_template(declared_run(&shape)), &[]).await;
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
    let created = outputs(&router, case, stack).await;
    let application_id = output(case, &created, "AppId");
    let definition_id = output(case, &created, "DefinitionId");
    let run_number = output(case, &created, "RunNumber");

    let (status, body) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", &template_without_the_run()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateStack answered {status} with {body}"
    );
    let settled = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("UPDATE_COMPLETE"),
        "case {case:?}: expected the update to complete, got {settled}"
    );

    // THE RULE: the run the stack removed was STOPPED — AppConfig still holds it, and reports it
    // in the status a run that has ended carries.
    let (status, reported_run) =
        get_experiment_run(&router, &application_id, &definition_id, &run_number).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected AppConfig to still hold the stopped run, got {status} with \
         {reported_run}"
    );
    assert_eq!(
        reported_run.get("Status").and_then(Value::as_str),
        Some(DONE),
        "case {case:?}: expected AppConfig to report the removed run ended, got {reported_run}"
    );
    assert!(
        reported_run
            .get("EndedAt")
            .is_some_and(|ended| !ended.is_null()),
        "case {case:?}: expected the stopped run to carry the instant it ended, got \
         {reported_run}"
    );
}

/// A run declaring an experiment definition AppConfig holds nothing under cannot be started, so
/// the resource reports that service's own refusal and the stack does not complete — nothing is
/// reported created for a delivery that never ran.
#[tokio::test]
async fn a_run_naming_no_definition_fails_the_stack() {
    let case = "an experiment definition id nothing resolves to";
    let stack = "appconfig-run-unknown-definition";
    let router = router();
    // A well-formed identifier the account holds nothing under: inside the modelled `Id` shape
    // (`^[a-z0-9]{4,7}$`), so what refuses the start is the LOOKUP rather than the request's form.
    let mut template: Value = serde_json::from_str(&run_template(json!({
        "ApplicationIdentifier": { "Ref": APPLICATION },
        "ExperimentDefinitionIdentifier": "zzzz999"
    })))
    .expect("the template is JSON");
    // The declared definition is still deployed, so what the run names is a definition that is
    // not there rather than a template whose own reference does not resolve.
    template["Resources"][RUN]["DependsOn"] = json!(DEFINITION);
    let (status, body) = create_stack(&router, stack, &template.to_string(), &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack answered {status} with {body}"
    );
    let settled = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("ROLLBACK_COMPLETE"),
        "case {case:?}: expected the create to be rolled back, got {settled}"
    );
    let reason =
        crate::stack_lifecycle::resource_event_reason(&router, stack, RUN, "CREATE_FAILED").await;
    assert!(
        reason.contains("zzzz999"),
        "case {case:?}: expected the failed resource to carry AppConfig's own refusal naming the \
         definition, got {reason:?}"
    );
    // Nothing was created for it: no run number was issued at all, so the stack reports no
    // physical resource id for the resource.
    let reported = physical_ids(&router, case, stack).await;
    assert!(
        !reported.iter().any(|(logical_id, _)| logical_id == RUN),
        "case {case:?}: expected the refused run to carry no physical resource id, got \
         {reported:?}"
    );
}

/// The tags a run carries are the set the stack is the source of, in force on the ARN AppConfig
/// addresses the run by — and a changed declaration moves them on the run that exists, which is
/// how AppConfig's own tagging calls work (no call that acts on an existing run carries a tag).
#[tokio::test]
async fn the_runs_tags_are_the_set_the_stack_declares() {
    let case = "a run's tags, declared and then moved";
    let stack = "appconfig-run-tags";
    let router = router();
    let declared_before = json!([{ "Key": "Stage", "Value": "beta" }]);
    let declared_after = json!([
        { "Key": "Stage", "Value": "prod" },
        { "Key": "Owner", "Value": "payments" }
    ]);
    let run_properties = |tags: Value| {
        json!({
            "ApplicationIdentifier": { "Ref": APPLICATION },
            "ExperimentDefinitionIdentifier": { "Ref": DEFINITION },
            "Description": "a tagged delivery",
            "ExposurePercentage": 20,
            "Tags": tags
        })
    };

    let (status, body) = create_stack(
        &router,
        stack,
        &run_template(run_properties(declared_before)),
        &[],
    )
    .await;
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
    let arn = run_arn(
        &output(case, &published, "AppId"),
        &output(case, &published, "DefinitionId"),
        &output(case, &published, "RunNumber"),
    );

    // The tags the START wrote are in force on the run's own ARN, which is what says the ARN
    // AppConfig addresses the run by is the one the run really has.
    assert_eq!(
        held_tags(&router, case, &arn).await,
        [("Stage".to_string(), "beta".to_string())]
            .into_iter()
            .collect::<BTreeMap<String, String>>(),
        "case {case:?}: expected the declared tag set on {arn:?}"
    );

    let (status, body) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", stack),
            member(
                "TemplateBody",
                &run_template(run_properties(declared_after)),
            ),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateStack answered {status} with {body}"
    );
    let settled = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("UPDATE_COMPLETE"),
        "case {case:?}: expected the update to complete, got {settled}"
    );

    // THE RULE: the re-valued key is in force, the added one is there, and nothing else is —
    // reconciled onto the run the create started rather than onto a replacement of it.
    assert_eq!(
        held_tags(&router, case, &arn).await,
        [
            ("Owner".to_string(), "payments".to_string()),
            ("Stage".to_string(), "prod".to_string())
        ]
        .into_iter()
        .collect::<BTreeMap<String, String>>(),
        "case {case:?}: expected the updated tag set on {arn:?}"
    );
}

/// The key the table below declares its one tag under.
const TAG_KEY: &str = "run-owner";

/// The estate with the application declared under a NAME of its own, which is what lets a tag
/// value coincide with the name a resource of the same stack was declared under.
fn run_template_naming_the_application(application_name: &str, properties: Value) -> String {
    let mut template: Value =
        serde_json::from_str(&run_template(properties)).expect("the template is JSON");
    template["Resources"][APPLICATION]["Properties"] = json!({ "Name": application_name });
    template.to_string()
}

/// THE RULE: a value a declaration WRITES OUT reaches the owning service exactly as written, and
/// only a value an intrinsic function produced carries the identifier the service that owns the
/// resource it reads really minted.
///
/// The rows differ along what the rule generalises over: a literal that coincides with the name
/// another resource of the same stack was declared under, one that coincides with nothing, and a
/// `Ref` that really does read that resource — and the subject is a tag value, which is caller
/// data the owning service stores as given
/// (`smithy_query(query="operation",operation="StartExperimentRun")`: `Tags`, "the tags to assign
/// to the experiment run").
#[tokio::test]
async fn a_declared_tag_value_is_stored_as_the_template_wrote_it() {
    // (case, stack, the name the application is declared under, the `Value` the tag declares, the
    //  literal AppConfig must hold for the key — `None` where it must hold the id AppConfig minted
    //  for the application instead)
    let rows: [(&str, &str, &str, Value, Option<&str>); 3] = [
        (
            "a tag value that is the name the application was declared under",
            "appconfig-run-tag-coinciding",
            "appconfig-run-tag-coinciding-app",
            json!("appconfig-run-tag-coinciding-app"),
            Some("appconfig-run-tag-coinciding-app"),
        ),
        (
            "a tag value that coincides with nothing in the stack",
            "appconfig-run-tag-literal",
            "appconfig-run-tag-literal-app",
            json!("owned by payments"),
            Some("owned by payments"),
        ),
        (
            "a tag value that READS the application it belongs to",
            "appconfig-run-tag-reference",
            "appconfig-run-tag-reference-app",
            json!({ "Ref": APPLICATION }),
            None,
        ),
    ];
    for (case, stack, application_name, declared, literal) in rows {
        let router = router();
        let template = run_template_naming_the_application(
            application_name,
            json!({
                "ApplicationIdentifier": { "Ref": APPLICATION },
                "ExperimentDefinitionIdentifier": { "Ref": DEFINITION },
                "Description": "a tagged delivery",
                "ExposurePercentage": 15,
                "Tags": [{ "Key": TAG_KEY, "Value": declared }]
            }),
        );
        let (status, body) = create_stack(&router, stack, &template, &[]).await;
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
        assert!(
            is_appconfig_id(&application_id),
            "case {case:?}: expected the id AppConfig minted for the application, got \
             {application_id:?}"
        );
        let arn = run_arn(
            &application_id,
            &output(case, &published, "DefinitionId"),
            &output(case, &published, "RunNumber"),
        );
        let held = held_tags(&router, case, &arn).await;
        let expected = literal.map_or_else(|| application_id.clone(), str::to_string);
        assert_eq!(
            held.get(TAG_KEY),
            Some(&expected),
            "case {case:?}: expected {TAG_KEY:?} to be held as {expected:?} on {arn:?}, got \
             {held:?}"
        );
    }
}

/// The ARN AWS AppConfig's own tagging calls address one run by: that service's `/`-separated
/// path, rooted at the application and ending in the run number it issued.
fn run_arn(application: &str, definition: &str, run: &str) -> String {
    format!(
        "arn:aws:appconfig:{REGION}:{}:application/{application}/experimentdefinition/\
         {definition}/experimentrun/{run}",
        emulator_server::EMULATOR_ACCOUNT_ID
    )
}

/// `appconfig:ListTagsForResource(ResourceArn)` as the map a client reads: the tags AppConfig
/// holds on the resource right now. An ARN that addresses nothing is exactly the defect this
/// asserts against, so the read must answer 200.
async fn held_tags(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> BTreeMap<String, String> {
    let (status, read) = appconfig(
        router,
        "GET",
        &format!("/tags/{}", percent_encoded(arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTagsForResource({arn:?}) must answer 200, got {status} with {read}"
    );
    read.get("Tags")
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| {
                    (key.clone(), value.as_str().unwrap_or_default().to_string())
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The type's own catalogue entries agree with what the stack publishes for it: the attributes
/// `Fn::GetAtt` reads, the identity being the owning service's to assign, and the properties a
/// changed declaration REPLACES the resource over.
#[test]
fn the_experiment_run_type_publishes_what_its_resource_reports() {
    use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::is_recognized;
    use service_com_amazonaws_cloudformation_cloudformation::state::template::{
        composite_identity_properties, identity_is_service_assigned, published_attribute_names,
        replacement_properties, APPCONFIG_EXPERIMENT_RUN,
    };

    assert!(
        is_recognized(APPCONFIG_EXPERIMENT_RUN),
        "case \"the published type\": expected the catalogue to carry it"
    );
    assert_eq!(
        published_attribute_names(APPCONFIG_EXPERIMENT_RUN),
        [
            "ApplicationId",
            "ExperimentDefinitionId",
            "Run",
            "StartedAt",
            "Status",
            "UpdatedAt"
        ],
        "case \"the published return values\": got {:?}",
        published_attribute_names(APPCONFIG_EXPERIMENT_RUN)
    );
    assert!(
        identity_is_service_assigned(APPCONFIG_EXPERIMENT_RUN),
        "case \"the identity\": expected it to be the owning service's to assign"
    );
    assert_eq!(
        composite_identity_properties(APPCONFIG_EXPERIMENT_RUN),
        [
            "ApplicationIdentifier",
            "ExperimentDefinitionIdentifier",
            "Run"
        ],
        "case \"the primary identifier\": got {:?}",
        composite_identity_properties(APPCONFIG_EXPERIMENT_RUN)
    );
    // The resources a run is OF are fixed when it is started — neither is a member of
    // `UpdateExperimentRun` — while the members that call takes are applied in place.
    let replaced = replacement_properties(APPCONFIG_EXPERIMENT_RUN);
    for property in ["ApplicationIdentifier", "ExperimentDefinitionIdentifier"] {
        assert!(
            replaced.contains(&property),
            "case \"a restated {property}\": expected it to replace the resource, got {replaced:?}"
        );
    }
    for property in [
        "Description",
        "ExposurePercentage",
        "TreatmentOverrides",
        "DeploymentParameters",
    ] {
        assert!(
            !replaced.contains(&property),
            "case \"a restated {property}\": expected it to be applied in place, got {replaced:?}"
        );
    }
}
