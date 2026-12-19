// SPDX-License-Identifier: CC0-1.0

//! What an action declaration's CONFIGURATION is held to, and which pipeline type an
//! action type can be declared in, end to end over the wire the service speaks
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rules under test, each asserted over a SET of inputs and over BOTH operations that
//! take a whole declaration, because one law may not be worded two ways:
//!
//! * for an action type the SERVICE publishes a parameter table for, that table is the
//!   action's configuration: a declaration may name only keys the table carries
//!   (`ActionConfigurationProperty$name`) and must name every key it marks required
//!   (`$required`), and either defect is refused as a malformed ACTION declaration naming
//!   the action and the key. An action type whose catalog is OPEN (a `Custom` or
//!   `ThirdParty` registration) and a published provider the catalog carries no table for
//!   are held to neither;
//! * an action type the reference page publishes only for V2 pipelines cannot be declared
//!   in a pipeline that states `V1`, which is refused by naming the provider.
//!
//! Each rule is also asserted as an INVARIANT over the WHOLE published catalog, so an entry
//! added later is covered too, and every refusal is shown to change nothing: a refused
//! create mints no pipeline and a refused update leaves the stored structure as it was.
//!
//! The harness comes from `tests/all/pipeline_lifecycle.rs`, so every assertion goes
//! through the same router the production emulator builds.

use serde_json::{json, Value};

use service_com_amazonaws_codepipeline_codepipeline_20150709::state::{
    missing_action_configuration_message, pipeline_not_found_message,
    unknown_action_configuration_message, v2_only_action_type_message, BuiltInActionType,
    PipelineNotFoundWording, BUILT_IN_ACTION_TYPES, V2_ONLY_ACTION_PROVIDERS,
};

use crate::pipeline_lifecycle::{Emulator, ROLE_ARN};

/// The two operations that take a whole `PipelineDeclaration`, so every declaration law is
/// asserted on both.
const DECLARATION_OPERATIONS: [&str; 2] = ["CreatePipeline", "UpdatePipeline"];

/// The name the fixture pipeline carries: `UpdatePipeline` replaces the structure of a
/// pipeline that already exists, so each case creates this one first.
const FIXTURE: &str = "demo";

/// The name a `CreatePipeline` case declares: that operation mints a pipeline, so a case of
/// it may not reuse the stored fixture's name.
const FRESH: &str = "fresh";

/// The artifact the fixture's source stage produces, so an acting action has a produced name
/// to consume.
const SOURCE_ARTIFACT: &str = "SourceOut";

/// The error code a malformed ACTION declaration is refused with.
const BAD_ACTION: &str = "InvalidActionDeclarationException";

/// An `ActionTypeId` as the wire carries it.
fn action_type(category: &str, owner: &str, provider: &str) -> Value {
    json!({
        "category": category,
        "owner": owner,
        "provider": provider,
        // Every action type the service publishes carries version `1`.
        "version": "1",
    })
}

/// A source stage whose action is `Custom`-owned — an owner whose catalog is open, so this
/// stage is held to no configuration rule of its own — producing [`SOURCE_ARTIFACT`].
fn custom_source_stage() -> Value {
    json!({
        "name": "Source",
        "actions": [{
            "name": "Src",
            "actionTypeId": action_type("Source", "Custom", "MySource"),
            "configuration": {"Anything": "at all"},
            "outputArtifacts": [{"name": SOURCE_ARTIFACT}],
        }],
    })
}

/// A `Custom`-owned build stage, for the cases whose action under test is a source action
/// and which therefore still need something to act on what it fetched.
fn custom_build_stage() -> Value {
    json!({
        "name": "Act",
        "actions": [{
            "name": "Compile",
            "actionTypeId": action_type("Build", "Custom", "MyBuilder"),
        }],
    })
}

/// A declaration named `name` over `stages`.
fn pipeline(name: &str, stages: Value) -> Value {
    json!({
        "name": name,
        "roleArn": ROLE_ARN,
        "artifactStore": {"type": "S3", "location": "my-bucket"},
        "stages": stages,
    })
}

/// The two stages a case drives: the action under test — named `Work`, of `id`, carrying
/// exactly `configuration` — and the `Custom`-owned action that makes the declaration a
/// pipeline.
///
/// A `Source` action may only appear in the first stage, so an action under test of that
/// category leads and a `Custom` build acts behind it; every other category acts behind a
/// `Custom` source, consuming the artifact that source produces when its action type takes
/// one at all.
fn stages_naming(id: &Value, configuration: Value, inputs: usize, outputs: usize) -> Value {
    let mut under_test = json!({
        "name": "Work",
        "actionTypeId": id.clone(),
        "configuration": configuration,
    });
    if inputs > 0 {
        under_test["inputArtifacts"] = json!([{"name": SOURCE_ARTIFACT}]);
    }
    if outputs > 0 {
        under_test["outputArtifacts"] = json!([{"name": "WorkOut"}]);
    }
    let stage = json!({
        "name": if id["category"] == json!("Source") { "Source" } else { "Act" },
        "actions": [under_test],
    });
    if id["category"] == json!("Source") {
        json!([stage, custom_build_stage()])
    } else {
        json!([custom_source_stage(), stage])
    }
}

/// An emulator holding the fixture pipeline at version 1, so a case drives `UpdatePipeline`
/// against a stored structure and can read that structure back.
async fn emulator_with_fixture() -> Emulator {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreatePipeline",
            &json!({"pipeline": pipeline(
                FIXTURE,
                json!([custom_source_stage(), custom_build_stage()]),
            )}),
        )
        .await;
    emulator
}

/// What the store holds for `name`: its version and its stage names, so a refused call can
/// be shown to have changed neither — or `None` when the store holds no such pipeline,
/// which is what a refused `CreatePipeline` must leave behind.
async fn stored(emulator: &Emulator, name: &str) -> Option<(Value, Value)> {
    let (status, read) = emulator.call("GetPipeline", &json!({"name": name})).await;
    (status == 200).then(|| {
        (
            read["pipeline"]["version"].clone(),
            read["pipeline"]["stages"].clone(),
        )
    })
}

/// Drive one declaration through both declaration operations and assert the outcome.
///
/// `expected` is `None` for a declaration that must be STORED and `Some(message)` for one
/// that must be refused as a malformed action declaration carrying exactly that message. A
/// refused call is also shown to leave the store as it was, and a refused create to have
/// minted nothing: `GetPipeline` on its name answers the error the model declares for a
/// pipeline the account does not hold.
async fn assert_declaration(
    case: &str,
    stages: Value,
    pipeline_type: Option<&str>,
    expected: Option<String>,
) {
    for operation in DECLARATION_OPERATIONS {
        let emulator = emulator_with_fixture().await;
        let name = if operation == DECLARATION_OPERATIONS[0] {
            FRESH
        } else {
            FIXTURE
        };
        let before = stored(&emulator, name).await;
        let mut declaration = pipeline(name, stages.clone());
        if let Some(pipeline_type) = pipeline_type {
            declaration["pipelineType"] = json!(pipeline_type);
        }
        let body = json!({"pipeline": declaration});
        match &expected {
            None => {
                let (status, answer) = emulator.call(operation, &body).await;
                assert_eq!(
                    status, 200,
                    "case {case:?} on {operation}: a declaration this rule admits is stored, \
                     got {status} with {answer}"
                );
                let after = stored(&emulator, name).await.unwrap_or_else(|| {
                    panic!("case {case:?} on {operation}: the pipeline must be readable")
                });
                assert_eq!(
                    after.1, answer["pipeline"]["stages"],
                    "case {case:?} on {operation}: the stored structure is the one the answer \
                     reported, got {}",
                    after.1
                );
            }
            Some(message) => {
                let (status, code, actual) = emulator.refusal(operation, &body).await;
                assert_eq!(
                    (status, code.as_str(), actual.as_str()),
                    (400, BAD_ACTION, message.as_str()),
                    "case {case:?} on {operation}: expected a 400 {BAD_ACTION} carrying \
                     {message:?}, got {status} {code} ({actual:?})"
                );
                let after = stored(&emulator, name).await;
                assert_eq!(
                    after, before,
                    "case {case:?} on {operation}: a refused declaration changes nothing"
                );
                if operation == DECLARATION_OPERATIONS[0] {
                    let (status, read) =
                        emulator.call("GetPipeline", &json!({"name": name})).await;
                    assert_eq!(
                        (
                            status,
                            read["__type"].as_str().unwrap_or_default().to_string(),
                            read["message"].as_str().unwrap_or_default().to_string(),
                        ),
                        (
                            400,
                            "PipelineNotFoundException".to_string(),
                            pipeline_not_found_message(PipelineNotFoundWording::Definition, name),
                        ),
                        "case {case:?}: a refused create mints nothing, got {status} with \
                         {read}"
                    );
                }
            }
        }
    }
}

/// The catalog entry for one published identity, so a case states what that action type
/// publishes rather than a table copied by hand.
fn published(category: &str, provider: &str) -> &'static BuiltInActionType {
    BUILT_IN_ACTION_TYPES
        .iter()
        .find(|entry| entry.category == category && entry.provider == provider)
        .unwrap_or_else(|| panic!("the catalog publishes {category}/{provider}"))
}

/// One value per parameter `entry` publishes as REQUIRED, less the ones `without` names.
fn required_configuration(entry: &BuiltInActionType, without: &[&str]) -> Value {
    let mut configuration = serde_json::Map::new();
    for property in entry
        .configuration_properties
        .iter()
        .filter(|property| property.required)
        .filter(|property| !without.contains(&property.name))
    {
        configuration.insert(property.name.to_string(), json!(property.name));
    }
    Value::Object(configuration)
}

/// How many artifacts a case declares on each list for `entry`: one when its action type
/// takes or produces any at all, none when it takes or produces none.
fn artifact_counts(entry: &BuiltInActionType) -> (usize, usize) {
    (
        usize::from(entry.input_artifacts.1 > 0),
        usize::from(entry.output_artifacts.1 > 0),
    )
}

/// RULE: an action's configuration may name only the keys its action type publishes, so a
/// key that table does not carry is refused as a malformed action declaration naming the
/// action and the key — while the same key is accepted on a provider whose table does carry
/// it.
#[tokio::test]
async fn an_action_configuration_names_only_the_keys_its_action_type_publishes() {
    // The rows differ along what the rule generalises over: the category, the owner and the
    // provider of the action type, WHICH key is the unknown one, how many keys the
    // declaration carries, and whether the action type publishes a table at all —
    // including providers the report did not cite (`Source/AWS/CodeCommit`,
    // `Build/AWS/CodeBuild`, `Test/ThirdParty/GhostInspector`).
    // (case, id, configuration, the key the refusal names)
    let rows: Vec<(&str, Value, Value, Option<&str>)> = vec![
        (
            "a polling key on the ECR source, which publishes none",
            action_type("Source", "AWS", "ECR"),
            json!({
                "RepositoryName": "a-repository",
                "ImageTag": "latest",
                "PollForSourceChanges": "false",
            }),
            Some("PollForSourceChanges"),
        ),
        (
            "that same key on the S3 source, which does publish it",
            action_type("Source", "AWS", "S3"),
            json!({
                "S3Bucket": "a-bucket",
                "S3ObjectKey": "app.zip",
                "PollForSourceChanges": "false",
            }),
            None,
        ),
        (
            "another provider's key on the CodeCommit source",
            action_type("Source", "AWS", "CodeCommit"),
            json!({
                "RepositoryName": "a-repository",
                "BranchName": "main",
                "S3Bucket": "a-bucket",
            }),
            Some("S3Bucket"),
        ),
        (
            "an unknown key on a build action",
            action_type("Build", "AWS", "CodeBuild"),
            json!({"ProjectName": "a-project", "Repo": "a-repo"}),
            Some("Repo"),
        ),
        (
            "two unknown keys, the first of them named",
            action_type("Build", "AWS", "CodeBuild"),
            json!({"ProjectName": "a-project", "Zeta": "z", "Alpha": "a"}),
            Some("Alpha"),
        ),
        (
            "an unknown key on a partner's action type",
            action_type("Test", "ThirdParty", "GhostInspector"),
            json!({
                "ClientId": "an-id",
                "ClientToken": "a-token",
                "TestId": "a-test",
                "ProjectName": "a-project",
            }),
            Some("ProjectName"),
        ),
        (
            "any key at all on an owner whose catalog is open",
            action_type("Build", "Custom", "MyBuilder"),
            json!({"Whatever": "the worker reads", "AndMore": "of it"}),
            None,
        ),
        (
            "any key at all on a published provider the catalog carries no table for",
            action_type("Deploy", "AWS", "CodeDeployToECS"),
            json!({"TaskDefinitionTemplateArtifact": "SourceOut", "Whatever": "else"}),
            None,
        ),
    ];

    for (case, id, configuration, unknown) in rows {
        let (inputs, outputs) = match (id["owner"].as_str(), id["category"].as_str()) {
            // An action type the catalog carries decides the artifact lists; an open
            // catalog publishes no bound, so one input from the source stage is admitted.
            (Some("Custom"), _) => (1, 0),
            (_, Some(category)) => artifact_counts(published(
                category,
                id["provider"].as_str().unwrap_or_default(),
            )),
            _ => (0, 0),
        };
        let expected = unknown.map(|key| unknown_action_configuration_message("Work", key));
        assert_declaration(
            case,
            stages_naming(&id, configuration, inputs, outputs),
            None,
            expected,
        )
        .await;
    }
}

/// RULE: an action declares every configuration parameter its action type publishes as
/// required, so a declaration leaving one out is refused as a malformed action declaration
/// naming the action and the parameter.
#[tokio::test]
async fn an_action_declares_every_configuration_parameter_its_action_type_requires() {
    // The rows differ along what the rule generalises over: the category and provider of
    // the action type, WHICH required parameter is left out, how many the table marks
    // required, and the action types that require none at all — including providers the
    // report did not cite (`Deploy/AWS/S3`, `Invoke/AWS/Lambda`,
    // `Source/ThirdParty/GitHub`, `Approval/AWS/Manual`).
    // (case, id, configuration, the parameter the refusal names)
    let rows: Vec<(&str, Value, Value, Option<&str>)> = vec![
        (
            "an ECR source naming no repository",
            action_type("Source", "AWS", "ECR"),
            json!({"ImageTag": "latest"}),
            Some("RepositoryName"),
        ),
        (
            "that same source naming one",
            action_type("Source", "AWS", "ECR"),
            json!({"RepositoryName": "a-repository", "ImageTag": "latest"}),
            None,
        ),
        (
            "an ECR source carrying the required parameter alone",
            action_type("Source", "AWS", "ECR"),
            json!({"RepositoryName": "a-repository"}),
            None,
        ),
        (
            "a build action naming no project",
            action_type("Build", "AWS", "CodeBuild"),
            json!({"PrimarySource": SOURCE_ARTIFACT}),
            Some("ProjectName"),
        ),
        (
            "an S3 deploy that does not say whether it extracts",
            action_type("Deploy", "AWS", "S3"),
            json!({"BucketName": "a-bucket", "ObjectKey": "app.zip"}),
            Some("Extract"),
        ),
        (
            "an invoke action naming no function",
            action_type("Invoke", "AWS", "Lambda"),
            json!({"UserParameters": "launch"}),
            Some("FunctionName"),
        ),
        (
            "a partner source missing the credential it is read with",
            action_type("Source", "ThirdParty", "GitHub"),
            json!({"Owner": "an-owner", "Repo": "a-repo", "Branch": "main"}),
            Some("OAuthToken"),
        ),
        (
            "an approval action, whose parameters are all optional",
            action_type("Approval", "AWS", "Manual"),
            json!({}),
            None,
        ),
        (
            "an action of an owner whose catalog is open, configuring nothing",
            action_type("Build", "Custom", "MyBuilder"),
            json!({}),
            None,
        ),
    ];

    for (case, id, configuration, missing) in rows {
        let (inputs, outputs) = match (id["owner"].as_str(), id["category"].as_str()) {
            (Some("Custom"), _) => (1, 0),
            (_, Some(category)) => artifact_counts(published(
                category,
                id["provider"].as_str().unwrap_or_default(),
            )),
            _ => (0, 0),
        };
        let expected =
            missing.map(|property| missing_action_configuration_message("Work", property));
        assert_declaration(
            case,
            stages_naming(&id, configuration, inputs, outputs),
            None,
            expected,
        )
        .await;
    }
}

/// RULE as an INVARIANT over the WHOLE published catalog: the parameter table an entry
/// publishes IS the configuration a declaration naming it is held to — an action carrying
/// exactly the required keys is stored, and the same action with one of them dropped is
/// refused naming that key.
///
/// The entries are read off the catalog itself, so an entry added later is covered too.
#[tokio::test]
async fn the_table_an_entry_publishes_is_the_configuration_a_declaration_is_held_to() {
    let emulator = emulator_with_fixture().await;

    for entry in BUILT_IN_ACTION_TYPES
        .iter()
        // A provider published only for V2 pipelines is declarable here: the fixture states
        // no pipeline type, so it is created as the type the service defaults to.
        .filter(|entry| !entry.configuration_properties.is_empty())
    {
        let case = format!("{}/{}/{}", entry.category, entry.owner, entry.provider);
        let id = action_type(entry.category, entry.owner, entry.provider);
        let (inputs, outputs) = artifact_counts(entry);

        let body = json!({"pipeline": pipeline(
            FIXTURE,
            stages_naming(&id, required_configuration(entry, &[]), inputs, outputs),
        )});
        let (status, answer) = emulator.call(DECLARATION_OPERATIONS[1], &body).await;
        assert_eq!(
            status, 200,
            "case {case}: an action carrying the required parameters is stored, got {status} \
             with {answer}"
        );

        for property in entry
            .configuration_properties
            .iter()
            .filter(|property| property.required)
        {
            let body = json!({"pipeline": pipeline(
                FIXTURE,
                stages_naming(
                    &id,
                    required_configuration(entry, &[property.name]),
                    inputs,
                    outputs,
                ),
            )});
            let (status, code, message) =
                emulator.refusal(DECLARATION_OPERATIONS[1], &body).await;
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (
                    400,
                    BAD_ACTION,
                    missing_action_configuration_message("Work", property.name).as_str()
                ),
                "case {case}: leaving out {} is refused naming it, got {status} {code} \
                 ({message:?})",
                property.name
            );
        }
    }
}

/// RULE: an action type the service publishes only for V2 pipelines cannot be declared in a
/// pipeline that states `V1`, and the refusal names the provider.
#[tokio::test]
async fn an_action_type_published_only_for_v2_pipelines_is_refused_in_a_v1_pipeline() {
    // The rows differ along what the rule generalises over: the provider, the category it
    // is published in, and the pipeline type the declaration states — including the
    // `Commands` provider the report did not cite, and an action type published for both
    // pipeline types.
    // (case, category, provider, pipelineType, refused)
    let rows: Vec<(&str, &str, &str, Option<&str>, bool)> = vec![
        (
            "a build-and-publish action in a V1 pipeline",
            "Build",
            "ECRBuildAndPublish",
            Some("V1"),
            true,
        ),
        (
            "the same provider in its other category",
            "Invoke",
            "ECRBuildAndPublish",
            Some("V1"),
            true,
        ),
        (
            "the same action in a V2 pipeline",
            "Build",
            "ECRBuildAndPublish",
            Some("V2"),
            false,
        ),
        (
            "the same action in a pipeline that states no type",
            "Build",
            "ECRBuildAndPublish",
            None,
            false,
        ),
        (
            "the commands action in a V1 pipeline",
            "Build",
            "Commands",
            Some("V1"),
            true,
        ),
        (
            "the commands action in its own category",
            "Compute",
            "Commands",
            Some("V1"),
            true,
        ),
        (
            "the commands action in a V2 pipeline",
            "Compute",
            "Commands",
            Some("V2"),
            false,
        ),
        (
            "an action type published for either pipeline type, in a V1 pipeline",
            "Build",
            "CodeBuild",
            Some("V1"),
            false,
        ),
    ];

    for (case, category, provider, pipeline_type, refused) in rows {
        let id = action_type(category, "AWS", provider);
        // The `Commands` provider is one of the few the catalog carries no detail for, so
        // its artifact lists are held to no bound of this service's.
        let (inputs, outputs) = if provider == "Commands" {
            (1, 0)
        } else {
            artifact_counts(published(category, provider))
        };
        let configuration = match provider {
            "Commands" => json!({"Commands": "make build"}),
            _ => required_configuration(published(category, provider), &[]),
        };
        let expected = refused.then(|| v2_only_action_type_message(provider));
        assert_declaration(
            case,
            stages_naming(&id, configuration, inputs, outputs),
            pipeline_type,
            expected,
        )
        .await;
    }

    // The sentence itself, spelled out once for each provider the service publishes only
    // for V2 pipelines: its fixed text exactly, with the provider the declaration named.
    for provider in V2_ONLY_ACTION_PROVIDERS {
        assert_eq!(
            v2_only_action_type_message(provider),
            format!("{provider} Action can only be used with V2 pipelines."),
            "expected the sentence this refusal states for {provider}"
        );
    }
}
