// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the SENTENCE a stage variable NAME the service does not
//! accept is refused with.
//!
//! The rule: a stage variable's name is held to the WORD-CHARACTER rule the member
//! documents — "Variable names can have alphanumeric and underscore characters"
//! (`Stage$StageVariables`) — and a name carrying anything else is refused 400
//! `BadRequestException` with the service's own sentence for that rule: it names the kind
//! of thing that was invalid, quotes the offending name from the request, and states the
//! rule as the remedy to apply. Both writers of the map (`CreateStage` and `UpdateStage`)
//! refuse through one gate, so the wording cannot drift between them, and a name made only
//! of word characters is STORED and read back.
//!
//! The rows span what the rule generalises over: which non-word character the name carries
//! (hyphen, dot, space, colon, slash, a selection-expression `$`, a non-ASCII letter) and
//! where in the name it sits, against accepted names spanning the whole admitted alphabet
//! (letters in both cases, digits, underscore alone, a single character). The recorded case
//! that filed the issue — a hyphenated name — is ONE row.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// AWS's sentence for a stage variable name outside the word-character rule: fixed text
/// naming the kind of thing that was invalid, the offending name taken from the request,
/// and the rule to apply (the doubled space before "Please" is the service's own). Written
/// out here rather than taken from the service, so the cases assert the rule.
fn invalid_stage_variable_name(name: &str) -> String {
    format!("Invalid stage variable name: {name}.  Please use names with only word characters.")
}

/// A value every row carries, so each case turns only on the NAME: it is within the
/// documented value pattern `[A-Za-z0-9-._~:/?#&=,]+`.
const VALUE: &str = "upstream.example.com";

/// Create one HTTP api and answer its `ApiId`.
async fn api(emulator: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": name, "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {name:?}: expected 201 from CreateApi, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// Names carrying a character the word-character rule excludes, with the position of the
/// offending character varied.
fn refused_names() -> Vec<&'static str> {
    vec![
        // The recorded case.
        "backend-host",
        "backend.host",
        "backend host",
        "backend:host",
        "backend/host",
        "$backend",
        "backend!",
        // A letter outside ASCII: "alphanumeric" is the ASCII alphabet the service's own
        // sentence calls word characters.
        "backendhöst",
    ]
}

/// Names made only of word characters, spanning the admitted alphabet.
fn accepted_names() -> Vec<&'static str> {
    vec!["backend_host", "BackendHost", "backend2", "_", "b"]
}

/// The `stageVariables` map a stage reports, or `Value::Null`.
fn reported_variables(stage: &Value) -> Value {
    stage
        .get("stageVariables")
        .cloned()
        .unwrap_or(Value::Null)
}

#[tokio::test]
async fn a_stage_variable_name_outside_the_word_character_rule_is_refused_with_its_sentence() {
    let emulator = emulator();
    let api_id = api(&emulator, "stage-variable-name-sentence").await;
    let stages = format!("/v2/apis/{api_id}/stages");

    // One stage both legs of every row address: the create leg takes a name of its own, and
    // the patch leg patches this one, which carries a valid variable to begin with.
    let patched_stage = "patched";
    let (status, created) = call(
        &emulator,
        "POST",
        &stages,
        Some(json!({
            "stageName": patched_stage,
            "stageVariables": { "backend_host": VALUE }
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected 201 creating the stage the patch leg addresses, got {status} {created}"
    );

    for (index, name) in refused_names().into_iter().enumerate() {
        let expected = invalid_stage_variable_name(name);

        // The create leg.
        let (status, body) = call(
            &emulator,
            "POST",
            &stages,
            Some(json!({
                "stageName": format!("created{index}"),
                "stageVariables": { name: VALUE }
            })),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {name:?}: expected 400 from CreateStage, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "BadRequestException",
            "case {name:?}: expected BadRequestException from CreateStage, got {body}"
        );
        let message = as_str(&body, "message");
        assert_eq!(
            message, expected,
            "case {name:?}: expected CreateStage to answer {expected:?}, got {message:?}"
        );

        // The patch leg answers the SAME sentence: the words belong to the rule, not to the
        // operation that received the map.
        let (status, body) = call(
            &emulator,
            "PATCH",
            &format!("{stages}/{patched_stage}"),
            Some(json!({ "stageVariables": { name: VALUE } })),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {name:?}: expected 400 from UpdateStage, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "BadRequestException",
            "case {name:?}: expected BadRequestException from UpdateStage, got {body}"
        );
        let message = as_str(&body, "message");
        assert_eq!(
            message, expected,
            "case {name:?}: expected UpdateStage to answer {expected:?}, got {message:?}"
        );

        // Neither refusal wrote anything: the create took no stage name, and the patch left
        // the stage's own variables as they were.
        let (status, missing) = call(
            &emulator,
            "GET",
            &format!("{stages}/created{index}"),
            None,
        )
        .await;
        assert_eq!(
            status, 404,
            "case {name:?}: expected the refused create to have stored no stage, got \
             {status} {missing}"
        );
        let (status, stage) = call(
            &emulator,
            "GET",
            &format!("{stages}/{patched_stage}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected the patched stage to read back, got {status} {stage}"
        );
        assert_eq!(
            reported_variables(&stage),
            json!({ "backend_host": VALUE }),
            "case {name:?}: expected the refused patch to have stored no variable, got \
             {stage}"
        );
    }
}

/// A name of word characters alone is what the rule ADMITS, so each is stored and read
/// back: the refusals above are the rule's edge, not a blanket refusal of the map.
#[tokio::test]
async fn a_stage_variable_name_of_word_characters_is_stored() {
    let emulator = emulator();
    let api_id = api(&emulator, "stage-variable-name-accepted").await;
    let stages = format!("/v2/apis/{api_id}/stages");

    for (index, name) in accepted_names().into_iter().enumerate() {
        let stage_name = format!("accepted{index}");
        let (status, created) = call(
            &emulator,
            "POST",
            &stages,
            Some(json!({
                "stageName": stage_name,
                "stageVariables": { name: VALUE }
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {name:?}: expected 201 from CreateStage, got {status} {created}"
        );
        assert_eq!(
            reported_variables(&created),
            json!({ name: VALUE }),
            "case {name:?}: expected the created stage to report the variable, got {created}"
        );

        let (status, read) = call(&emulator, "GET", &format!("{stages}/{stage_name}"), None).await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected 200 from GetStage, got {status} {read}"
        );
        assert_eq!(
            reported_variables(&read),
            json!({ name: VALUE }),
            "case {name:?}: expected GetStage to report the stored variable, got {read}"
        );
    }
}

/// A name with no character at all carries no word character either, so it is refused by
/// the same rule. Only the class of the refusal is asserted here: the sentence a name of
/// zero characters is quoted in is the table's above.
#[tokio::test]
async fn a_stage_variable_with_no_name_is_refused() {
    let emulator = emulator();
    let api_id = api(&emulator, "stage-variable-name-empty").await;

    let (status, body) = call(
        &emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({ "stageName": "unnamed", "stageVariables": { "": VALUE } })),
    )
    .await;
    assert_eq!(
        status, 400,
        "expected 400 from CreateStage for a variable with no name, got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "BadRequestException",
        "expected BadRequestException for a variable with no name, got {body}"
    );
}
