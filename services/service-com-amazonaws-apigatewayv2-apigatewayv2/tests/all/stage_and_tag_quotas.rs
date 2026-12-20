// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the QUOTAS this service enforces on a stage's variable map and
//! on the tag set a resource is left carrying.
//!
//! Every case drives the real `restJson1` request path — `MultiServiceRouter::dispatch` over a
//! signed `http::Request` — so what is asserted is the wire behaviour a client sees.
//!
//! The rules these cases assert, one level above the recorded cases that filed the issue:
//!
//! > * A stage's `StageVariables` map is a quota'd configuration: it carries at most
//! >   `MAX_STAGE_VARIABLES` entries, each name at most `MAX_STAGE_VARIABLE_NAME_LEN`
//! >   characters and each value at most `MAX_STAGE_VARIABLE_VALUE_LEN`. A request past any of
//! >   those bounds is refused 400 `BadRequestException`, in the service's words for the bound
//! >   it broke, by BOTH writers of a stage — so a refused create leaves no stage for any
//! >   reader to serve and a refused patch leaves the stage exactly as it was.
//! > * A tag write is bounded by the RESULTANT set: a write that would leave the resource
//! >   carrying more than `MAX_USER_TAGS` tags is refused 400 `BadRequestException` with the
//! >   service's one fixed sentence and writes nothing, while a write that only rewrites keys
//! >   the resource already carries is storable however many entries it names.
//!
//! The rows span what the rules generalise over: the count, the name length and the value
//! length (one, the published bound, one past it, far past it), which writer the request goes
//! to, and — for the tag set — how many tags the resource already holds and how many of the
//! written keys are new. The recorded cases that filed the issue (101 variables, a 65-character
//! name, a 513-character value, a 51st tag) are four rows of these tables.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_apigatewayv2_apigatewayv2::state::tag_set_bound::{
    resultant_tag_set_message, MAX_USER_TAGS,
};
use service_com_amazonaws_apigatewayv2_apigatewayv2::state::{
    MAX_STAGE_VARIABLES, MAX_STAGE_VARIABLE_NAME_LEN, MAX_STAGE_VARIABLE_VALUE_LEN,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, error_code, REGION};
use crate::path_label::addressed;

/// Create one HTTP api and answer its `ApiId`.
async fn create_api(emulator: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": name, "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "CreateApi must answer 201, got {status} with {created:?}"
    );
    as_str(&created, "apiId")
}

/// `CreateStage` for `stage_name` carrying `variables`.
async fn create_stage(
    emulator: &MultiServiceRouter,
    api_id: &str,
    stage_name: &str,
    variables: &BTreeMap<String, String>,
) -> (u16, Value) {
    call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({ "stageName": stage_name, "stageVariables": variables })),
    )
    .await
}

/// `UpdateStage` for `stage_name`, replacing its variable map with `variables`.
async fn update_stage(
    emulator: &MultiServiceRouter,
    api_id: &str,
    stage_name: &str,
    variables: &BTreeMap<String, String>,
) -> (u16, Value) {
    call(
        emulator,
        "PATCH",
        &format!("/v2/apis/{api_id}/stages/{stage_name}"),
        Some(json!({ "stageVariables": variables })),
    )
    .await
}

/// `GetStage` for `stage_name`.
async fn read_stage(emulator: &MultiServiceRouter, api_id: &str, stage_name: &str) -> (u16, Value) {
    call(
        emulator,
        "GET",
        &format!("/v2/apis/{api_id}/stages/{stage_name}"),
        None,
    )
    .await
}

/// The `message` a refusal carries.
fn message(body: &Value) -> String {
    as_str(body, "message")
}

/// `count` storable variables, named `var<n>`.
fn variables(count: usize) -> BTreeMap<String, String> {
    (0..count)
        .map(|index| (format!("var{index}"), format!("value{index}")))
        .collect()
}

/// The one variable `name` carrying `value`.
fn one_variable(name: &str, value: &str) -> BTreeMap<String, String> {
    [(name.to_string(), value.to_string())].into_iter().collect()
}

/// `count` tags whose keys start at `first`, named `key<n>`.
fn tags(first: usize, count: usize) -> BTreeMap<String, String> {
    (first..first + count)
        .map(|index| (format!("key{index}"), format!("value{index}")))
        .collect()
}

/// RULE: a stage carries at most [`MAX_STAGE_VARIABLES`] variables; a create past that is
/// refused with the service's count sentence and stores no stage at all — so neither the
/// stage's own reader nor the collection reader reports it.
#[tokio::test]
async fn the_number_of_stage_variables_a_stage_carries_is_bounded() {
    let emulator = emulator();
    let api_id = create_api(&emulator, "variable-count").await;

    // (case, how many variables, storable?)
    let rows: Vec<(String, usize, bool)> = vec![
        ("one variable".to_string(), 1, true),
        (
            format!("one short of the {MAX_STAGE_VARIABLES} bound"),
            MAX_STAGE_VARIABLES - 1,
            true,
        ),
        (
            format!("the {MAX_STAGE_VARIABLES} bound itself"),
            MAX_STAGE_VARIABLES,
            true,
        ),
        (
            "one past the bound".to_string(),
            MAX_STAGE_VARIABLES + 1,
            false,
        ),
        (
            "far past the bound".to_string(),
            MAX_STAGE_VARIABLES * 2,
            false,
        ),
    ];
    let expected = format!("Too many stage variables defined.  Limit is {MAX_STAGE_VARIABLES}.");

    let mut stored_stages: Vec<String> = Vec::new();
    for (index, (case, count, storable)) in rows.into_iter().enumerate() {
        let stage_name = format!("count{index}");
        let (status, body) = create_stage(&emulator, &api_id, &stage_name, &variables(count)).await;
        if storable {
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from CreateStage, got {status} with {body:?}"
            );
            stored_stages.push(stage_name.clone());
            let (status, read_back) = read_stage(&emulator, &api_id, &stage_name).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from GetStage, got {status} with {read_back:?}"
            );
            let reported = read_back
                .get("stageVariables")
                .and_then(Value::as_object)
                .map(serde_json::Map::len);
            assert_eq!(
                reported,
                Some(count),
                "case {case:?}: expected the stage to report {count} variables, got \
                 {read_back:?}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 from CreateStage, got {status} with {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "BadRequestException",
                "case {case:?}: expected BadRequestException, got {body:?}"
            );
            assert_eq!(
                message(&body),
                expected,
                "case {case:?}: expected the count refusal, got {body:?}"
            );
            let (status, read_back) = read_stage(&emulator, &api_id, &stage_name).await;
            assert_eq!(
                status, 404,
                "case {case:?}: a refused create must store no stage, GetStage answered \
                 {status} with {read_back:?}"
            );
        }
    }

    // And the collection reader lists exactly the stages the accepted creates made.
    let (status, listed) = call(&emulator, "GET", &format!("/v2/apis/{api_id}/stages"), None).await;
    assert_eq!(
        status, 200,
        "GetStages must answer 200, got {status} with {listed:?}"
    );
    let names: Vec<String> = listed
        .get("items")
        .and_then(Value::as_array)
        .map(|items| items.iter().map(|item| as_str(item, "stageName")).collect())
        .unwrap_or_default();
    assert_eq!(
        names, stored_stages,
        "GetStages must list exactly the stages the accepted creates made, got {names:?}"
    );
}

/// RULE: a stage variable's NAME is at most [`MAX_STAGE_VARIABLE_NAME_LEN`] characters and its
/// VALUE at most [`MAX_STAGE_VARIABLE_VALUE_LEN`]; one character past either is refused,
/// quoting the offending one and stating the maximum, and stores no stage.
#[tokio::test]
async fn a_stage_variable_name_and_value_are_bounded_in_length() {
    let emulator = emulator();
    let api_id = create_api(&emulator, "variable-lengths").await;

    let name_at_bound = "n".repeat(MAX_STAGE_VARIABLE_NAME_LEN);
    let name_one_past = "n".repeat(MAX_STAGE_VARIABLE_NAME_LEN + 1);
    let name_far_past = "n".repeat(MAX_STAGE_VARIABLE_NAME_LEN * 4);
    let value_at_bound = "v".repeat(MAX_STAGE_VARIABLE_VALUE_LEN);
    let value_one_past = "v".repeat(MAX_STAGE_VARIABLE_VALUE_LEN + 1);
    let value_far_past = "v".repeat(MAX_STAGE_VARIABLE_VALUE_LEN * 4);

    // (case, name, value, the message a refusal carries — `None` for a storable row)
    let rows: Vec<(&str, &str, &str, Option<String>)> = vec![
        ("a one-character name and value", "a", "b", None),
        (
            "a name at the bound",
            name_at_bound.as_str(),
            "backend",
            None,
        ),
        (
            "a name one character past the bound",
            name_one_past.as_str(),
            "backend",
            Some(format!(
                "The stage variable key '{name_one_past}' is too long.  The maximum length is \
                 {MAX_STAGE_VARIABLE_NAME_LEN}."
            )),
        ),
        (
            "a name far past the bound",
            name_far_past.as_str(),
            "backend",
            Some(format!(
                "The stage variable key '{name_far_past}' is too long.  The maximum length is \
                 {MAX_STAGE_VARIABLE_NAME_LEN}."
            )),
        ),
        (
            "a value at the bound",
            "backend",
            value_at_bound.as_str(),
            None,
        ),
        (
            "a value one character past the bound",
            "backend",
            value_one_past.as_str(),
            Some(format!(
                "The stage variable value '{value_one_past}' is too long.  The maximum length \
                 is {MAX_STAGE_VARIABLE_VALUE_LEN}."
            )),
        ),
        (
            "a value far past the bound",
            "backend",
            value_far_past.as_str(),
            Some(format!(
                "The stage variable value '{value_far_past}' is too long.  The maximum length \
                 is {MAX_STAGE_VARIABLE_VALUE_LEN}."
            )),
        ),
    ];

    for (index, (case, name, value, refusal)) in rows.into_iter().enumerate() {
        let stage_name = format!("length{index}");
        let (status, body) =
            create_stage(&emulator, &api_id, &stage_name, &one_variable(name, value)).await;
        match refusal {
            None => {
                assert_eq!(
                    status, 201,
                    "case {case:?}: expected 201 from CreateStage, got {status} with {body:?}"
                );
                let (status, read_back) = read_stage(&emulator, &api_id, &stage_name).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200 from GetStage, got {status} with {read_back:?}"
                );
                let stored = read_back.get("stageVariables").cloned().unwrap_or(Value::Null);
                assert_eq!(
                    stored.get(name),
                    Some(&json!(value)),
                    "case {case:?}: expected the stage to report the variable it was created \
                     with, got {stored:?}"
                );
            }
            Some(expected) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected 400 from CreateStage, got {status} with {body:?}"
                );
                assert_eq!(
                    error_code(&body),
                    "BadRequestException",
                    "case {case:?}: expected BadRequestException, got {body:?}"
                );
                assert_eq!(
                    message(&body),
                    expected,
                    "case {case:?}: expected the length refusal, got {body:?}"
                );
                let (status, read_back) = read_stage(&emulator, &api_id, &stage_name).await;
                assert_eq!(
                    status, 404,
                    "case {case:?}: a refused create must store no stage, GetStage answered \
                     {status} with {read_back:?}"
                );
            }
        }
    }
}

/// RULE's other writer: `UpdateStage` holds the map it replaces the stage's with to exactly
/// the same bounds, and a refused patch leaves the stored map as it was.
#[tokio::test]
async fn a_patch_holds_the_stage_variable_map_to_the_same_bounds() {
    let emulator = emulator();
    let api_id = create_api(&emulator, "variable-patch").await;
    let accepted = one_variable("target", &"v".repeat(MAX_STAGE_VARIABLE_VALUE_LEN));
    let (status, body) = create_stage(&emulator, &api_id, "prod", &accepted).await;
    assert_eq!(
        status, 201,
        "the stage under test must be created, got {status} with {body:?}"
    );

    // (case, the map the patch carries, storable?)
    let rows: Vec<(String, BTreeMap<String, String>, bool)> = vec![
        (
            format!("a value at the {MAX_STAGE_VARIABLE_VALUE_LEN} bound"),
            one_variable("target", &"w".repeat(MAX_STAGE_VARIABLE_VALUE_LEN)),
            true,
        ),
        (
            "a value one character past the bound".to_string(),
            one_variable("target", &"x".repeat(MAX_STAGE_VARIABLE_VALUE_LEN + 1)),
            false,
        ),
        (
            "a name one character past the bound".to_string(),
            one_variable(&"n".repeat(MAX_STAGE_VARIABLE_NAME_LEN + 1), "backend"),
            false,
        ),
        (
            format!("{} variables, one past the bound", MAX_STAGE_VARIABLES + 1),
            variables(MAX_STAGE_VARIABLES + 1),
            false,
        ),
        (
            format!("{MAX_STAGE_VARIABLES} variables, the bound itself"),
            variables(MAX_STAGE_VARIABLES),
            true,
        ),
    ];

    let mut expected_stored = accepted;
    for (case, patch, storable) in rows {
        let (status, body) = update_stage(&emulator, &api_id, "prod", &patch).await;
        if storable {
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from UpdateStage, got {status} with {body:?}"
            );
            expected_stored = patch;
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 from UpdateStage, got {status} with {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "BadRequestException",
                "case {case:?}: expected BadRequestException, got {body:?}"
            );
        }
        // Whatever the patch answered, the stage reports the last map it ACCEPTED.
        let (status, read_back) = read_stage(&emulator, &api_id, "prod").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetStage, got {status} with {read_back:?}"
        );
        let stored = read_back.get("stageVariables").cloned().unwrap_or(Value::Null);
        assert_eq!(
            stored,
            json!(expected_stored),
            "case {case:?}: expected the stage to report the last accepted map, got {stored:?}"
        );
    }
}

/// RULE: a tag write is bounded by the RESULTANT set — the tags the resource is left carrying —
/// so a create carrying more than [`MAX_USER_TAGS`] mints nothing, a `TagResource` that would
/// add a key past the bound writes nothing and the reader still reports the accepted set, and a
/// write that only rewrites keys the resource already carries is storable.
#[tokio::test]
async fn the_resultant_tag_set_of_a_resource_is_bounded() {
    let emulator = emulator();
    let api_id = create_api(&emulator, "tag-quota").await;

    // A create carrying one tag past the bound mints no stage at all.
    let (status, body) = call(
        &emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({ "stageName": "over", "tags": tags(0, MAX_USER_TAGS + 1) })),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"a create carrying one tag past the bound\": expected 400, got {status} with \
         {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "BadRequestException",
        "case \"a create carrying one tag past the bound\": expected BadRequestException, got \
         {body:?}"
    );
    assert_eq!(
        message(&body),
        resultant_tag_set_message(),
        "case \"a create carrying one tag past the bound\": expected the resultant-set refusal, \
         got {body:?}"
    );
    let (status, read_back) = read_stage(&emulator, &api_id, "over").await;
    assert_eq!(
        status, 404,
        "case \"a create carrying one tag past the bound\": a refused create must store no \
         stage, GetStage answered {status} with {read_back:?}"
    );

    // A create carrying the bound itself is accepted, and the tag plane then weighs what the
    // stage is left holding.
    let at_bound = tags(0, MAX_USER_TAGS);
    let (status, body) = call(
        &emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({ "stageName": "prod", "tags": at_bound })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case \"a create carrying the bound\": expected 201, got {status} with {body:?}"
    );

    let arn = format!("arn:aws:apigateway:{REGION}::/apis/{api_id}/stages/prod");
    let tag_plane = format!("/v2/tags/{}", addressed(&arn));

    // (case, the entries the write carries, storable?)
    let rows: Vec<(&str, BTreeMap<String, String>, bool)> = vec![
        (
            "a write rewriting one key the resource already carries",
            tags(0, 1),
            true,
        ),
        (
            "a write rewriting every key the resource carries",
            tags(0, MAX_USER_TAGS),
            true,
        ),
        (
            "a write adding one key past the bound",
            tags(MAX_USER_TAGS, 1),
            false,
        ),
        (
            "a write adding several keys past the bound",
            tags(MAX_USER_TAGS, 5),
            false,
        ),
    ];

    for (case, written, storable) in rows {
        let (status, body) = call(
            &emulator,
            "POST",
            &tag_plane,
            Some(json!({ "tags": written })),
        )
        .await;
        if storable {
            assert_eq!(
                status, 204,
                "case {case:?}: expected 204 from TagResource, got {status} with {body:?}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 from TagResource, got {status} with {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "BadRequestException",
                "case {case:?}: expected BadRequestException, got {body:?}"
            );
            assert_eq!(
                message(&body),
                resultant_tag_set_message(),
                "case {case:?}: expected the resultant-set refusal, got {body:?}"
            );
        }

        // Whatever the write answered, the reader reports a set of exactly the bound: a
        // refused write added nothing and an accepted one only rewrote values.
        let (status, reported) = call(&emulator, "GET", &tag_plane, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetTags, got {status} with {reported:?}"
        );
        let held = reported.get("tags").and_then(Value::as_object);
        assert_eq!(
            held.map(serde_json::Map::len),
            Some(MAX_USER_TAGS),
            "case {case:?}: expected the resource to hold {MAX_USER_TAGS} tags, got {reported:?}"
        );
        let added_key = format!("key{MAX_USER_TAGS}");
        assert_eq!(
            held.and_then(|held| held.get(&added_key)),
            None,
            "case {case:?}: a refused write must add no key, got {reported:?}"
        );
    }
}
