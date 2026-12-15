// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for how LONG a stage variable's value may be, and for the refusal a
//! longer one earns.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The emulator, the request builder and the
//! `CreateRestApi` / `CreateDeployment` / `CreateStage` / `GetStage` / PATCH helpers are
//! this crate's existing harness, reused from `rest_api_lifecycle`, `stage_lifecycle`,
//! `patch_updates` and the sibling `stage_variable_value_refusal` suite.
//!
//! The RULE under test, asserted over a TABLE of lengths rather than one recorded call: a
//! stage variable's VALUE is bounded by the length the service publishes in its own refusal
//! of a longer one, so a value AT or under that bound is stored verbatim and read back,
//! while a longer one is refused with `BadRequestException` (HTTP 400) whose message names
//! the MAP KEY the over-long value was set under and then the service's own bound — and
//! nothing of the refused call is stored. The key is the only part of the message that comes
//! from the request: the length submitted appears nowhere in it. The NAME half of the member
//! carries the same rule with a bound and a sentence of its own, which the
//! `control_plane_fidelity_rules` suite tables.
//!
//! Rows differ along what the rule generalises over: the LENGTH of the value (one character,
//! each side of the published bound, and well past it), the key it was set under, and WHICH
//! call carried it — `CreateStage`, the stage `CreateDeployment` creates, a
//! `/variables/{name}` patch of a live stage, and a canary's `stageVariableOverrides`.

use serde_json::json;

use crate::patch_updates::patch;
use crate::rest_api_lifecycle::{assert_failure, Gateway};
use crate::stage_lifecycle::get_stage;
use crate::stage_variable_value_refusal::{api_with_a_deployment, create_stage};

/// The longest a stage variable's value may be, as the service publishes the bound in its
/// own refusal of a longer one ([`stage_variable_value_too_long`]). Written out here rather
/// than imported from the implementation, so a row AT the bound is at the bound the service
/// states rather than at whatever the handler happens to carry.
const MAX_VALUE_CHARS: usize = 512;

/// The sentence a value past that bound is refused with: the KEY it was set under is the
/// only part taken from the request, the rest — the bound included — is the service's own
/// fixed text (the two spaces before "The maximum" are API Gateway's own and are served as
/// written).
fn stage_variable_value_too_long(key: &str) -> String {
    format!("The stage variable value of key '{key}' is too long.  The maximum length is 512.")
}

/// A value of `length` characters, spelled from the set a stage variable value is spelled
/// from (`smithy_query(query="doc", shape="Stage", member="variables")`), so a row's only
/// variable is HOW LONG it is.
fn value(length: usize) -> String {
    "v".repeat(length)
}

#[tokio::test]
async fn a_stage_variable_value_is_stored_up_to_the_published_length() {
    let gateway = Gateway::new();
    let (api, deployment) = api_with_a_deployment(&gateway, "variable-value-length").await;

    // The lengths AT or under the bound, each under a key of its own spelling.
    let accepted = [
        ("one character", "one", 1),
        ("one under the bound", "under", MAX_VALUE_CHARS - 1),
        ("the bound itself", "at_the_bound", MAX_VALUE_CHARS),
    ];

    for (index, (case, key, length)) in accepted.into_iter().enumerate() {
        let stage = format!("l{index}");
        let stored = value(length);
        let answer = create_stage(
            &gateway,
            &api,
            &stage,
            &deployment,
            json!({ "variables": { key: stored } }),
        )
        .await;
        assert_eq!(
            answer.status, 201,
            "case {case:?} ({length} characters): expected the modelled 201, got {} with {:?}",
            answer.status, answer.body
        );

        let read = get_stage(&gateway, &api, &stage).await;
        assert_eq!(
            read.body["variables"][key].as_str(),
            Some(stored.as_str()),
            "case {case:?} ({length} characters): GetStage read back a value of {:?} characters",
            read.body["variables"][key].as_str().map(str::len)
        );
    }
}

#[tokio::test]
async fn a_stage_variable_value_past_the_published_length_is_refused_by_its_key() {
    let gateway = Gateway::new();
    let (api, deployment) = api_with_a_deployment(&gateway, "variable-value-too-long").await;

    // The lengths PAST the bound, under keys of different spellings: the sentence names the
    // key and the service's bound, and never the length submitted — so every row past the
    // bound earns the same sentence for its own key.
    let refused = [
        ("one past the bound", "payload", MAX_VALUE_CHARS + 1),
        ("twice the bound", "lambda_arn_2", MAX_VALUE_CHARS * 2),
        ("a long value beside well-formed ones", "s", MAX_VALUE_CHARS * 4),
    ];

    for (index, (case, key, length)) in refused.into_iter().enumerate() {
        let stage = format!("t{index}");
        let answer = create_stage(
            &gateway,
            &api,
            &stage,
            &deployment,
            json!({ "variables": { "table": "pets", key: value(length) } }),
        )
        .await;
        assert_failure(
            &answer,
            400,
            "BadRequestException",
            &format!("{case} ({length} characters)"),
        );
        let expected = stage_variable_value_too_long(key);
        assert_eq!(
            answer.body["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?} ({length} characters): expected {expected:?}, got {:?}",
            answer.body["message"]
        );

        // The refused create stored nothing: the stage it named resolves to nothing.
        assert_failure(
            &get_stage(&gateway, &api, &stage).await,
            404,
            "NotFoundException",
            &format!("{case} / GetStage after the refusal"),
        );
    }
}

#[tokio::test]
async fn every_call_that_sets_a_stage_variable_states_the_length_bound_the_same_way() {
    let gateway = Gateway::new();
    let (api, deployment) = api_with_a_deployment(&gateway, "variable-value-length-paths").await;
    let key = "payload";
    let expected = stage_variable_value_too_long(key);
    let over = value(MAX_VALUE_CHARS + 1);

    // A stage that already exists, for the patch paths to address.
    let live = create_stage(&gateway, &api, "live", &deployment, json!({})).await;
    assert_eq!(
        live.status, 201,
        "case CreateStage(live): expected 201, got {} with {:?}",
        live.status, live.body
    );

    let staged = create_stage(
        &gateway,
        &api,
        "by_create",
        &deployment,
        json!({ "variables": { key: over } }),
    )
    .await;
    let canaried = create_stage(
        &gateway,
        &api,
        "by_canary",
        &deployment,
        json!({
            "canarySettings": {
                "percentTraffic": 10.0,
                "useStageCache": false,
                "stageVariableOverrides": { key: over },
            },
        }),
    )
    .await;
    let deployed = gateway
        .call(
            "POST",
            &format!("/restapis/{api}/deployments"),
            Some(json!({ "stageName": "by_deployment", "variables": { key: over } })),
        )
        .await;
    let patched = patch(
        &gateway,
        &format!("/restapis/{api}/stages/live"),
        vec![json!({ "op": "replace", "path": format!("/variables/{key}"), "value": over })],
    )
    .await;
    let patched_canary = patch(
        &gateway,
        &format!("/restapis/{api}/stages/live"),
        vec![json!({
            "op": "add",
            "path": format!("/canarySettings/stageVariableOverrides/{key}"),
            "value": over,
        })],
    )
    .await;

    for (case, answer) in [
        ("CreateStage variables", &staged),
        ("CreateStage canarySettings.stageVariableOverrides", &canaried),
        ("CreateDeployment variables", &deployed),
        ("UpdateStage /variables/{name}", &patched),
        (
            "UpdateStage /canarySettings/stageVariableOverrides/{name}",
            &patched_canary,
        ),
    ] {
        assert_failure(answer, 400, "BadRequestException", case);
        assert_eq!(
            answer.body["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.body["message"]
        );
    }

    // None of the refused calls wrote anything.
    for stage in ["by_create", "by_canary", "by_deployment"] {
        assert_failure(
            &get_stage(&gateway, &api, stage).await,
            404,
            "NotFoundException",
            &format!("GetStage({stage}) after the refusal"),
        );
    }
    let read = get_stage(&gateway, &api, "live").await;
    assert!(
        read.body["variables"][key].is_null()
            && read.body["canarySettings"]["stageVariableOverrides"][key].is_null(),
        "case GetStage(live): a refused patch wrote {:?} / {:?}",
        read.body["variables"],
        read.body["canarySettings"]
    );
}
