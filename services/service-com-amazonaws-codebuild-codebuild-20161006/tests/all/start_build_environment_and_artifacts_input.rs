// SPDX-License-Identifier: CC0-1.0

//! The INPUT a `StartBuild` may carry for the environment and the artifacts a build runs
//! with, driven over the wire the router serves: `POST /` with
//! `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1.
//!
//! RULE: an `environmentVariablesOverride` is what the build's environment is given, and an
//! environment holds ONE value per variable name — so a list that names one variable twice is
//! refused with 400 `InvalidInputException` worded `EnvironmentVariable name cannot be
//! duplicated`, and NO build is started for it: the project then lists exactly the builds it
//! had. And the access a build's artifacts grant the bucket's owner is `BucketOwnerAccess`
//! (`NONE`, `READ_ONLY`, `FULL`): a value outside that set is refused with CodeBuild's own
//! artifacts sentence, `Invalid artifacts: BucketOwnerAccess must be NONE, READ_ONLY, or
//! FULL` — the whole string fixed, naming neither the rejected value nor the member path it
//! arrived on — wherever an artifacts destination is overridden, the primary one and each
//! secondary one alike.
//!
//! The rows differ along what the rule generalises over: how many variables the list carries
//! and where the repeat falls, which destination carries the value outside the enum and which
//! value it is, and the near-misses that are accepted.

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::ops::types::BUCKET_OWNER_ACCESS_VALUES;
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{
    call, create_project, emulator, error_type, listed_ids, read_until_complete,
};

/// A project whose source carries an inline buildspec, so a start that is accepted really
/// runs something. Written as JSON — a buildspec is YAML, and YAML reads JSON — which is the
/// form a client that composes one programmatically sends.
const BUILDSPEC: &str =
    r#"{"version": 0.2, "phases": {"build": {"commands": ["echo built"]}}}"#;

/// One environment variable of an override list.
fn variable(name: &str, value: &str) -> Value {
    json!({"name": name, "value": value, "type": "PLAINTEXT"})
}

/// The builds `ListBuildsForProject` reports for `project`.
async fn builds_of(router: &MultiServiceRouter, project: &str) -> Vec<String> {
    let (status, answer) = call(
        router,
        "ListBuildsForProject",
        json!({"projectName": project}),
    )
    .await;
    assert_eq!(
        status, 200,
        "ListBuildsForProject {project:?}: expected 200, got {status} with {answer}"
    );
    listed_ids(&answer)
}

/// RULE: an override list may name each variable once, and a list that names one twice starts
/// no build.
#[tokio::test]
async fn an_environment_override_naming_one_variable_twice_starts_no_build() {
    let router = emulator();
    create_project(
        &router,
        "override-proj",
        json!({"source": {"type": "NO_SOURCE", "buildspec": BUILDSPEC}}),
    )
    .await;

    /// One row: the case, the override list, and whether the start is refused.
    type Row = (&'static str, Vec<Value>, bool);

    let rows: Vec<Row> = vec![
        ("no overrides at all", vec![], false),
        ("two variables of different names", vec![variable("A", "1"), variable("B", "2")], false),
        // Two spellings that differ in case are two variables to a shell and to the service.
        ("names differing in case", vec![variable("PICKED", "1"), variable("picked", "2")], false),
        (
            "the same name twice, adjacent",
            vec![variable("PICKED", "first"), variable("PICKED", "second")],
            true,
        ),
        (
            "the same name twice, apart",
            vec![
                variable("PICKED", "first"),
                variable("OTHER", "value"),
                variable("PICKED", "second"),
            ],
            true,
        ),
        (
            "the same name twice with the same value",
            vec![variable("PICKED", "same"), variable("PICKED", "same")],
            true,
        ),
    ];

    let mut started = builds_of(&router, "override-proj").await.len();
    for (case, overrides, refused) in rows {
        let body = json!({
            "projectName": "override-proj",
            "environmentVariablesOverride": overrides,
        });
        let (status, answer) = call(&router, "StartBuild", body.clone()).await;
        if refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 from StartBuild, got {status} with {answer}"
            );
            assert_eq!(
                error_type(&answer),
                "InvalidInputException",
                "case {case:?}: expected InvalidInputException, got {answer}"
            );
            assert_eq!(
                answer["message"].as_str().unwrap_or_default(),
                "EnvironmentVariable name cannot be duplicated",
                "case {case:?}: unexpected refusal wording, got {answer}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected StartBuild to be accepted, got {status} with {answer}"
            );
            started += 1;
        }
        // A refused start leaves no build behind, and an accepted one leaves exactly one.
        let listed = builds_of(&router, "override-proj").await;
        assert_eq!(
            listed.len(),
            started,
            "case {case:?}: expected the project to hold {started} build(s), got {listed:?}"
        );
    }
}

/// RULE: the access an artifacts destination grants the bucket's owner is refused with
/// CodeBuild's own artifacts sentence when it is outside the enumerated set, and accepted for
/// every value in it — on the primary destination and on each secondary one.
#[tokio::test]
async fn an_artifacts_bucket_owner_access_outside_the_enum_is_refused_as_codebuild_words_it() {
    let router = emulator();
    create_project(
        &router,
        "owner-access-proj",
        json!({"source": {"type": "NO_SOURCE", "buildspec": BUILDSPEC}}),
    )
    .await;

    /// The destination a row overrides, with `access` as its `bucketOwnerAccess`.
    fn destination(identifier: Option<&str>, access: &str) -> Value {
        let mut artifacts = json!({
            "type": "S3",
            "location": "owner-access-bucket",
            "bucketOwnerAccess": access,
        });
        if let (Value::Object(target), Some(identifier)) = (&mut artifacts, identifier) {
            target.insert("artifactIdentifier".to_string(), json!(identifier));
        }
        artifacts
    }

    // (case, the StartBuild members the row overrides, whether the start is refused)
    let rows: Vec<(String, Value, bool)> = vec![
        (
            "a value outside the enum on the primary destination".to_string(),
            json!({"artifactsOverride": destination(None, "WRITE")}),
            true,
        ),
        (
            "a value outside the enum on a secondary destination".to_string(),
            json!({"secondaryArtifactsOverride": [destination(Some("second"), "WRITE")]}),
            true,
        ),
        (
            "a value outside the enum on the second of two secondary destinations".to_string(),
            json!({"secondaryArtifactsOverride": [
                destination(Some("first"), "NONE"),
                destination(Some("second"), "READ"),
            ]}),
            true,
        ),
        (
            // A value of the right set written in the wrong case is still outside it.
            "a value of the set written in lower case".to_string(),
            json!({"artifactsOverride": destination(None, "full")}),
            true,
        ),
    ];
    // Every value the model's own enumerated set holds is accepted, each on a destination of
    // its own: the set is read from the model rather than written out here.
    let accepted: Vec<(String, Value, bool)> = BUCKET_OWNER_ACCESS_VALUES
        .iter()
        .map(|value| {
            (
                format!("the enumerated value {value}"),
                json!({"artifactsOverride": destination(None, value)}),
                false,
            )
        })
        .collect();

    for (case, overrides, refused) in rows.into_iter().chain(accepted) {
        let mut body = json!({"projectName": "owner-access-proj"});
        if let (Value::Object(target), Value::Object(more)) = (&mut body, overrides) {
            target.extend(more);
        }
        let (status, answer) = call(&router, "StartBuild", body.clone()).await;
        if refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 from StartBuild, got {status} with {answer}"
            );
            assert_eq!(
                error_type(&answer),
                "InvalidInputException",
                "case {case:?}: expected InvalidInputException, got {answer}"
            );
            assert_eq!(
                answer["message"].as_str().unwrap_or_default(),
                "Invalid artifacts: BucketOwnerAccess must be NONE, READ_ONLY, or FULL",
                "case {case:?}: unexpected refusal wording, got {answer}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected StartBuild to be accepted, got {status} with {answer}"
            );
            // A start the service ACCEPTED runs a build, and that build reaches a terminal
            // status: an accepted destination leaves nothing in flight for ever.
            let id = answer["build"]["id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a build id, got {answer}"))
                .to_string();
            let settled = read_until_complete(&router, &id).await;
            assert_ne!(
                settled["buildStatus"],
                json!("IN_PROGRESS"),
                "case {case:?}: expected the build to have ended, got {settled}"
            );
        }
    }
}
