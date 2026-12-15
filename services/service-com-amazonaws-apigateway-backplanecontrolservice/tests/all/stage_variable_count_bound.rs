// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for HOW MANY stage variables one stage may carry, and for the refusal a
//! set past that bound earns.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The emulator, the request builder and the
//! `CreateRestApi` / `CreateDeployment` / `CreateStage` / `GetStage` / PATCH helpers are
//! this crate's existing harness, reused from `rest_api_lifecycle`, `stage_lifecycle`,
//! `patch_updates` and the sibling `stage_variable_value_refusal` suite.
//!
//! The RULE under test, asserted over a TABLE of counts rather than one recorded call: the
//! number of stage variables one stage may carry is bounded by API Gateway's own published
//! per-stage quota, so a set of variables AT or under that quota is stored in full and read
//! back entry for entry — and the stage is then a stage like any other, readable and
//! deletable — while a set PAST it is refused with `BadRequestException` (HTTP 400) whose
//! message is a FIXED sentence stating the service's bound, with nothing taken from the
//! request (no count, no variable name), and stores nothing.
//!
//! Rows differ along what the rule generalises over: the NUMBER of variables submitted (none,
//! one, the middle of the range, each side of the bound and well past it), and WHICH call
//! carried them — `CreateStage`, the stage `CreateDeployment` creates, a `/variables/{name}`
//! patch of a live stage, and a canary's `stageVariableOverrides` on either create or a patch
//! of them.

use serde_json::{json, Map, Value};

use crate::patch_updates::patch;
use crate::rest_api_lifecycle::{assert_failure, Answer, Gateway};
use crate::stage_lifecycle::get_stage;
use crate::stage_variable_value_refusal::{api_with_a_deployment, create_stage};

/// API Gateway's published quota "Stage variables per stage: 100", which the service states
/// in its own refusal of a larger set ([`TOO_MANY_STAGE_VARIABLES`]). Written out here
/// rather than imported from the implementation, so a row AT the bound is at the bound AWS
/// publishes rather than at whatever the handler happens to carry.
const MAX_STAGE_VARIABLES: usize = 100;

/// The sentence a set of stage variables past that quota is refused with: FIXED TEXT IN
/// FULL, interpolating nothing from the request — not the count submitted, not a variable's
/// name (the two spaces before "Limit" are API Gateway's own and are served as written).
const TOO_MANY_STAGE_VARIABLES: &str = "Too many stage variables defined.  Limit is 100.";

/// A `variables` map of `count` entries, each name spelled from the word characters a stage
/// variable name is spelled from and each value from the set a value is spelled from
/// (`smithy_query(query="doc", shape="Stage", member="variables")`), so a row's only
/// variable is HOW MANY entries it carries.
fn variables(count: usize) -> Value {
    let mut map = Map::new();
    for index in 0..count {
        map.insert(format!("v{index:03}"), json!(format!("x{index}")));
    }
    Value::Object(map)
}

/// `DeleteStage` for `stage_name` of `api`.
async fn delete_stage(gateway: &Gateway, api: &str, stage_name: &str) -> Answer {
    gateway
        .call(
            "DELETE",
            &format!("/restapis/{api}/stages/{stage_name}"),
            None,
        )
        .await
}

#[tokio::test]
async fn a_stage_carries_every_variable_the_published_quota_allows() {
    let gateway = Gateway::new();
    let (api, deployment) = api_with_a_deployment(&gateway, "variable-count-stored").await;

    // The counts AT or under the quota: none at all, one, the middle of the range, and the
    // two counts either side of the published bound. Each is created, read back, and then
    // deleted — a stage at the quota is a stage like any other.
    let accepted = [
        ("no variables at all", 0),
        ("one variable", 1),
        ("half the quota", MAX_STAGE_VARIABLES / 2),
        ("one past half the quota", MAX_STAGE_VARIABLES / 2 + 1),
        ("one under the quota", MAX_STAGE_VARIABLES - 1),
        ("the quota itself", MAX_STAGE_VARIABLES),
    ];

    for (index, (case, count)) in accepted.into_iter().enumerate() {
        let stage = format!("c{index}");
        let submitted = variables(count);
        let answer = create_stage(
            &gateway,
            &api,
            &stage,
            &deployment,
            json!({ "variables": submitted }),
        )
        .await;
        assert_eq!(
            answer.status, 201,
            "case {case:?} ({count} variables): expected the modelled 201, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.body["variables"], submitted,
            "case {case:?} ({count} variables): CreateStage reported variables {:?}",
            answer.body["variables"]
        );

        // Read back through `GetStage`: every entry is stored, not merely echoed.
        let read = get_stage(&gateway, &api, &stage).await;
        assert_eq!(
            read.status, 200,
            "case {case:?} ({count} variables): expected 200 from GetStage, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.body["variables"], submitted,
            "case {case:?} ({count} variables): GetStage read back variables {:?}",
            read.body["variables"]
        );

        // The stage a quota-sized variables map configured is deletable like any other, and
        // resolves to nothing afterwards.
        let deleted = delete_stage(&gateway, &api, &stage).await;
        assert_eq!(
            deleted.status, 202,
            "case {case:?} ({count} variables): expected the modelled 202 from DeleteStage, \
             got {} with {:?}",
            deleted.status, deleted.body
        );
        assert_failure(
            &get_stage(&gateway, &api, &stage).await,
            404,
            "NotFoundException",
            &format!("{case} / GetStage after the delete"),
        );
    }
}

#[tokio::test]
async fn a_set_of_stage_variables_past_the_quota_is_refused_by_the_services_own_sentence() {
    let gateway = Gateway::new();
    let (api, deployment) = api_with_a_deployment(&gateway, "variable-count-refusal").await;

    // The counts PAST the quota: the first one over it, and well past it — the sentence is
    // the same for every one of them, because no count from the request appears in it.
    let refused = [
        ("one past the quota", MAX_STAGE_VARIABLES + 1),
        ("half again the quota", MAX_STAGE_VARIABLES + MAX_STAGE_VARIABLES / 2),
        ("twice the quota", MAX_STAGE_VARIABLES * 2),
    ];

    for (index, (case, count)) in refused.into_iter().enumerate() {
        let stage = format!("r{index}");
        let answer = create_stage(
            &gateway,
            &api,
            &stage,
            &deployment,
            json!({ "variables": variables(count) }),
        )
        .await;
        assert_failure(
            &answer,
            400,
            "BadRequestException",
            &format!("{case} ({count} variables)"),
        );
        assert_eq!(
            answer.body["message"].as_str(),
            Some(TOO_MANY_STAGE_VARIABLES),
            "case {case:?} ({count} variables): expected {TOO_MANY_STAGE_VARIABLES:?}, got {:?}",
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
async fn every_call_that_sets_stage_variables_is_bounded_by_the_same_quota() {
    let gateway = Gateway::new();
    let (api, deployment) = api_with_a_deployment(&gateway, "variable-count-paths").await;
    let over = variables(MAX_STAGE_VARIABLES + 1);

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
        json!({ "variables": over }),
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
                "stageVariableOverrides": over,
            },
        }),
    )
    .await;
    let deployed = gateway
        .call(
            "POST",
            &format!("/restapis/{api}/deployments"),
            Some(json!({ "stageName": "by_deployment", "variables": over })),
        )
        .await;
    let deployed_canary = gateway
        .call(
            "POST",
            &format!("/restapis/{api}/deployments"),
            Some(json!({
                "stageName": "by_deployment_canary",
                "canarySettings": {
                    "percentTraffic": 10.0,
                    "useStageCache": false,
                    "stageVariableOverrides": over,
                },
            })),
        )
        .await;

    for (case, answer) in [
        ("CreateStage variables", &staged),
        ("CreateStage canarySettings.stageVariableOverrides", &canaried),
        ("CreateDeployment variables", &deployed),
        (
            "CreateDeployment canarySettings.stageVariableOverrides",
            &deployed_canary,
        ),
    ] {
        assert_failure(answer, 400, "BadRequestException", case);
        assert_eq!(
            answer.body["message"].as_str(),
            Some(TOO_MANY_STAGE_VARIABLES),
            "case {case:?}: expected {TOO_MANY_STAGE_VARIABLES:?}, got {:?}",
            answer.body["message"]
        );
    }

    // None of the refused calls wrote anything.
    for stage in [
        "by_create",
        "by_canary",
        "by_deployment",
        "by_deployment_canary",
    ] {
        assert_failure(
            &get_stage(&gateway, &api, stage).await,
            404,
            "NotFoundException",
            &format!("GetStage({stage}) after the refusal"),
        );
    }
}

#[tokio::test]
async fn a_patch_grows_a_stages_variables_only_up_to_the_quota() {
    let gateway = Gateway::new();
    let (api, deployment) = api_with_a_deployment(&gateway, "variable-count-patch").await;

    // A stage one entry short of the quota: the next NEW name takes it to the quota, and
    // the one after that is refused — the same bound a create is held to.
    let mut held = variables(MAX_STAGE_VARIABLES - 1);
    let created = create_stage(
        &gateway,
        &api,
        "grown",
        &deployment,
        json!({ "variables": held }),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case CreateStage(one under the quota): expected 201, got {} with {:?}",
        created.status, created.body
    );

    let stage_path = format!("/restapis/{api}/stages/grown");
    let filled = patch(
        &gateway,
        &stage_path,
        vec![json!({ "op": "add", "path": "/variables/last", "value": "x" })],
    )
    .await;
    assert_eq!(
        filled.status, 200,
        "case the entry that fills the quota: expected 200, got {} with {:?}",
        filled.status, filled.body
    );
    held.as_object_mut()
        .expect("the variables map the row submitted")
        .insert("last".to_string(), json!("x"));
    assert_eq!(
        filled.body["variables"], held,
        "case the entry that fills the quota: UpdateStage reported variables {:?}",
        filled.body["variables"]
    );

    // One more NEW name would take the stage past the quota: refused, and the stage keeps
    // exactly the variables it held.
    let overfilled = patch(
        &gateway,
        &stage_path,
        vec![json!({ "op": "add", "path": "/variables/overflow", "value": "x" })],
    )
    .await;
    assert_failure(
        &overfilled,
        400,
        "BadRequestException",
        "one entry past the quota",
    );
    assert_eq!(
        overfilled.body["message"].as_str(),
        Some(TOO_MANY_STAGE_VARIABLES),
        "case one entry past the quota: expected {TOO_MANY_STAGE_VARIABLES:?}, got {:?}",
        overfilled.body["message"]
    );

    // A patch that sets a name the stage ALREADY carries grows nothing, so it applies even
    // with the stage at the quota.
    let replaced = patch(
        &gateway,
        &stage_path,
        vec![json!({ "op": "replace", "path": "/variables/last", "value": "y" })],
    )
    .await;
    assert_eq!(
        replaced.status, 200,
        "case a replacement at the quota: expected 200, got {} with {:?}",
        replaced.status, replaced.body
    );
    held.as_object_mut()
        .expect("the variables map the row submitted")
        .insert("last".to_string(), json!("y"));

    let read = get_stage(&gateway, &api, "grown").await;
    assert_eq!(
        read.body["variables"], held,
        "case GetStage after the patches: read back variables {:?}",
        read.body["variables"]
    );
}

#[tokio::test]
async fn a_patch_grows_a_canarys_overrides_only_up_to_the_quota() {
    let gateway = Gateway::new();
    let (api, deployment) = api_with_a_deployment(&gateway, "variable-count-canary-patch").await;

    // A canary carrying the quota's worth of overrides: they ARE stage variables, so the
    // same bound holds for a patch of them as for a patch of the stage's own map.
    let held = variables(MAX_STAGE_VARIABLES);
    let created = create_stage(
        &gateway,
        &api,
        "canaried",
        &deployment,
        json!({
            "canarySettings": {
                "percentTraffic": 10.0,
                "useStageCache": false,
                "stageVariableOverrides": held,
            },
        }),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case CreateStage(a canary at the quota): expected 201, got {} with {:?}",
        created.status, created.body
    );

    let stage_path = format!("/restapis/{api}/stages/canaried");
    let overfilled = patch(
        &gateway,
        &stage_path,
        vec![json!({
            "op": "add",
            "path": "/canarySettings/stageVariableOverrides/overflow",
            "value": "x",
        })],
    )
    .await;
    assert_failure(
        &overfilled,
        400,
        "BadRequestException",
        "one override past the quota",
    );
    assert_eq!(
        overfilled.body["message"].as_str(),
        Some(TOO_MANY_STAGE_VARIABLES),
        "case one override past the quota: expected {TOO_MANY_STAGE_VARIABLES:?}, got {:?}",
        overfilled.body["message"]
    );

    // A patch that sets an override the canary ALREADY carries grows nothing, so it applies
    // with the canary at the quota.
    let replaced = patch(
        &gateway,
        &stage_path,
        vec![json!({
            "op": "replace",
            "path": "/canarySettings/stageVariableOverrides/v000",
            "value": "y",
        })],
    )
    .await;
    assert_eq!(
        replaced.status, 200,
        "case a replaced override at the quota: expected 200, got {} with {:?}",
        replaced.status, replaced.body
    );

    let read = get_stage(&gateway, &api, "canaried").await;
    let overrides = &read.body["canarySettings"]["stageVariableOverrides"];
    assert_eq!(
        overrides["v000"].as_str(),
        Some("y"),
        "case GetStage after the override patches: read back {overrides:?}"
    );
    assert_eq!(
        overrides.as_object().map(serde_json::Map::len),
        Some(MAX_STAGE_VARIABLES),
        "case GetStage after the override patches: the refused patch changed the count, \
         read back {overrides:?}"
    );
}
