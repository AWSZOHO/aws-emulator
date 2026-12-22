// SPDX-License-Identifier: CC0-1.0

//! Cover for how `StartBuild` READS the project its request names, driven over the wire the
//! router serves: `POST /` with `X-Amz-Target: CodeBuild_20161006.StartBuild` on awsJson1_1.
//!
//! The rule under test: **a project identifier member the model types as a plain string
//! takes a project's NAME or its ARN, so the build start reads its `projectName` with the
//! one reading of a project identifier this service has** — the reading the batch read of
//! projects and the per-project listings take (`crate::project_arn_addressing`).
//! `StartBuildInput$projectName` targets `NonEmptyString`
//! (`smithy_query(query="operation",operation="StartBuild")`), exactly as those members do,
//! so the model constrains nothing about its form: a value written as this service's
//! project ARN is parsed before anything is looked up, resolves on the ARN's resource name
//! exactly as the bare name does, and its fields decide the answer — an ARN of another
//! Region is an input error, one of another account is an authorization failure, and a
//! refusal quoting the project states exactly ONE ARN rather than splicing an already-ARN
//! identifier into an ARN template.
//!
//! The table spans the forms an identifier takes: the bare name, the project's own ARN, an
//! ARN of another Region, one whose region field is no Region at all, one of another
//! account, one of a project this account never created, and a value no project could ever
//! be named. Each row states whether a build was started, which is what makes a refusal a
//! refusal: a request CodeBuild does not accept leaves no build behind.

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state;
use smithy_server_runtime::MultiServiceRouter;

use super::project_arn_addressing::{message, project_arn};
use super::project_build_lifecycle::{call, create_project, emulator, error_type, REGION};

/// The project every row addresses, created once for the table.
const HELD_PROJECT: &str = "start-build-identifier-proj";

/// An account that is not the one this emulator serves.
const ANOTHER_ACCOUNT: &str = "210987654321";

/// The `Message` an error body carries — the member the AWS common-error envelope states its
/// sentence in, which is where an authorization refusal carries it.
fn capital_message(body: &Value) -> String {
    body["Message"].as_str().unwrap_or_default().to_string()
}

/// What the build start answers one identifier with.
enum Expected {
    /// The build was started, and its record reports the project's NAME — whichever form
    /// the request named it in.
    Started,
    /// The modelled input error, carrying `message`.
    InvalidInput(String),
    /// The modelled not-found error, quoting the project by the ARN the identifier names.
    NotFound(String),
    /// The authorization refusal for a resource of another account, carrying the
    /// resource-policy sentence in the common-error envelope's capital `Message`.
    Denied(String),
}

/// How many builds the held project holds at the end: one per row that started a build.
fn builds_expected(rows: &[(&str, String, Expected)]) -> usize {
    rows.iter()
        .filter(|(_, _, expected)| matches!(expected, Expected::Started))
        .count()
}

/// Every form a project identifier takes, and what `StartBuild` answers it with.
fn rows() -> Vec<(&'static str, String, Expected)> {
    let account = engine::EMULATOR_ACCOUNT_ID;
    vec![
        (
            "the project's own name",
            HELD_PROJECT.to_string(),
            Expected::Started,
        ),
        (
            "the project's own ARN",
            project_arn(REGION, HELD_PROJECT),
            Expected::Started,
        ),
        (
            "an ARN of another Region",
            project_arn("eu-west-3", HELD_PROJECT),
            Expected::InvalidInput(state::INVALID_PROJECT_ARN_REGION_MESSAGE.to_string()),
        ),
        (
            "an ARN whose region field names no Region",
            project_arn("us-east-9", HELD_PROJECT),
            Expected::InvalidInput("Invalid ARN: region us-east-9 is invalid".to_string()),
        ),
        (
            "an ARN of another account",
            format!("arn:aws:codebuild:{REGION}:{ANOTHER_ACCOUNT}:project/{HELD_PROJECT}"),
            Expected::Denied(format!(
                "arn:aws:codebuild:{REGION}:{ANOTHER_ACCOUNT}:project/{HELD_PROJECT}"
            )),
        ),
        (
            "an ARN of a project this account never created",
            project_arn(REGION, "never-created-by-this-suite"),
            Expected::NotFound(project_arn(REGION, "never-created-by-this-suite")),
        ),
        (
            "a name no project could be created under",
            format!("arn:aws:codepipeline:{REGION}:{account}:{HELD_PROJECT}"),
            Expected::InvalidInput(state::INVALID_PROJECT_NAME_MESSAGE.to_string()),
        ),
    ]
}

/// The build ids the held project holds, through this service's own per-project listing.
async fn builds_of(router: &MultiServiceRouter, project: &str) -> Vec<String> {
    let (status, listed) = call(router, "ListBuildsForProject", json!({"projectName": project}))
        .await;
    assert_eq!(
        status, 200,
        "ListBuildsForProject({project}): expected 200, got {status} with {listed}"
    );
    listed["ids"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|id| id.as_str().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn a_build_starts_for_the_project_its_identifier_names_in_either_form() {
    let router = emulator();
    create_project(&router, HELD_PROJECT, json!({})).await;
    // The principal this emulator's credential speaks for, read from the shared definition
    // of that identity rather than spelled here.
    let principal = service_common::caller_principal::ambient_user_arn();
    let table = rows();

    for (case, identifier, expected) in &table {
        let (status, body) = call(
            &router,
            "StartBuild",
            json!({ "projectName": identifier.clone() }),
        )
        .await;
        match expected {
            Expected::Started => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the build to start, got {status} with {body}"
                );
                // A build's record reports the project's NAME, which is what the store and
                // every per-project index are keyed by, however the request named it.
                assert_eq!(
                    body["build"]["projectName"],
                    json!(HELD_PROJECT),
                    "case {case:?}: expected the build to name the project itself, got {body}"
                );
                assert_eq!(
                    body["build"]["arn"].as_str().map(|arn| arn.contains(':')),
                    Some(true),
                    "case {case:?}: expected the build to carry its own ARN, got {body}"
                );
            }
            Expected::InvalidInput(stated) => {
                assert_eq!(
                    (status, error_type(&body), message(&body)),
                    (400, "InvalidInputException".to_string(), stated.clone()),
                    "case {case:?}: expected the input error {stated:?}, got {status} with {body}"
                );
            }
            Expected::NotFound(arn) => {
                assert_eq!(
                    (status, error_type(&body), message(&body)),
                    (
                        400,
                        "ResourceNotFoundException".to_string(),
                        format!("Project cannot be found: {arn}")
                    ),
                    "case {case:?}: expected the project quoted by its own ARN, got {status} with \
                     {body}"
                );
                // Quoted ONCE: an identifier that is already an ARN is never spliced into an
                // ARN template, which would state an ARN inside an ARN.
                assert_eq!(
                    message(&body).matches("arn:").count(),
                    1,
                    "case {case:?}: the sentence must state exactly one ARN, got {:?}",
                    message(&body)
                );
            }
            Expected::Denied(arn) => {
                assert_eq!(
                    (status, error_type(&body), capital_message(&body)),
                    (
                        400,
                        "AccessDeniedException".to_string(),
                        format!(
                            "User: {principal} is not authorized to perform: codebuild:StartBuild \
                             on resource: {arn} because no resource-based policy allows the \
                             codebuild:StartBuild action"
                        )
                    ),
                    "case {case:?}: expected the resource-policy refusal naming the principal, \
                     the action and the ARN asked for, got {status} with {body}"
                );
            }
        }
    }

    // Every row that started a build left exactly one behind, and no refused row left any:
    // the count is what says so.
    let held = builds_of(&router, HELD_PROJECT).await;
    assert_eq!(
        held.len(),
        builds_expected(&table),
        "expected one build per row that started one and none for the rest, got {held:?}"
    );
    for id in &held {
        assert!(
            id.starts_with(&format!("{HELD_PROJECT}:")),
            "expected every build to be one of the held project's, got {id:?}"
        );
    }
}
