// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two rules a usage plan's API-STAGE association is held to.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. [`Gateway`] and friends are this crate's one wire-test
//! harness, reused from the sibling `usage_plan_lifecycle`, `api_key_lifecycle` and
//! `api_key_import` suites.
//!
//! The RULES under test, each asserted over a SET of inputs rather than one recorded call:
//!
//! * An API key reaches one API stage through AT MOST ONE usage plan: whichever call would
//!   give it a second plan over a stage it already reaches — `CreateUsagePlanKey`,
//!   `UpdateUsagePlan`'s `apiStages` add, or a row of an `ImportApiKeys` payload — is refused
//!   and writes nothing, while the same call over a stage the key does NOT reach is admitted.
//! * One entry of an `apiStages` entry's per-method `throttle` map names one METHOD of the
//!   API the entry names, `{resource_path}/{http_method}`: a key naming a method that API
//!   does not have is refused 400 before anything is stored, by the create and by the
//!   update's patch path alike — and a limit stated for a method that DOES exist is applied
//!   to that method and to no other when the stage serves a request.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::api_key_import::{import, imported_ids};
use crate::api_key_lifecycle::create_key;
use crate::rest_api_lifecycle::{
    assert_failure, create_api, create_resource, page_items, string_member, Answer, Gateway,
};
use crate::stage_lifecycle::create_deployed_stage;
use crate::usage_plan_key_lifecycle::create_usage_plan_key;
use crate::usage_plan_lifecycle::{create_usage_plan, get_usage_plan};

/// The one key type a `UsagePlanKey` takes: "Currently, the valid key type is `API_KEY`"
/// (`smithy_query(query="doc", shape="UsagePlanKey", member="type")`).
const API_KEY_TYPE: &str = "API_KEY";

/// The modelled 409 a write that would break the one-plan-per-stage invariant earns.
const CONFLICT: &str = "ConflictException";

/// The modelled 400 a request naming a method the API does not have earns.
const BAD_REQUEST: &str = "BadRequestException";

/// AWS's published minimum length for a caller-supplied API key value, spelled out here as
/// the sibling suites do: 20 characters.
const MIN_VALUE_CHARS: usize = 20;

/// The region the invoke host is addressed in; any region is served, so one is enough.
const REGION: &str = "us-east-1";

/// A caller-supplied API key value distinct per `tag`: a key's value is unique per account,
/// so no two keys of one case may carry the same one.
fn key_value(tag: &str) -> String {
    let padding = MIN_VALUE_CHARS.saturating_sub(tag.len());
    format!("{tag}{}", "v".repeat(padding))
}

/// The `warnings` an import answered with, or an empty list when it reported none.
fn warnings_of(body: &Value, case: &str) -> Vec<String> {
    match &body["warnings"] {
        Value::Null => Vec::new(),
        Value::Array(warnings) => warnings
            .iter()
            .map(|warning| {
                warning
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case}: expected a string warning, got {body:?}")
                    })
                    .to_owned()
            })
            .collect(),
        other => panic!("case {case}: expected warnings to be a list, got {other:?}"),
    }
}

/// `CreateApiKey` for a key named `tag`, answering its id.
async fn api_key(gateway: &Gateway, tag: &str) -> String {
    let created = create_key(
        gateway,
        tag,
        json!({ "name": tag, "value": key_value(tag), "enabled": true }),
    )
    .await;
    string_member(&created, "id", tag)
}

/// `CreateUsagePlan` over `api_stages`, answering the plan id.
async fn plan_over(gateway: &Gateway, tag: &str, api_stages: Value) -> String {
    let created = create_usage_plan(
        gateway,
        tag,
        json!({ "name": format!("plan-{tag}"), "apiStages": api_stages }),
    )
    .await;
    string_member(&created, "id", tag)
}

/// One `apiStages` entry naming `stage` of `api`.
fn api_stage(api: &str, stage: &str) -> Value {
    json!([{ "apiId": api, "stage": stage }])
}

/// `UpdateUsagePlan` adding the API stage `api`:`stage` to `plan`.
async fn add_stage(gateway: &Gateway, plan: &str, api: &str, stage: &str) -> Answer {
    gateway
        .call(
            "PATCH",
            &format!("/usageplans/{plan}"),
            Some(json!({
                "patchOperations": [
                    { "op": "add", "path": "/apiStages", "value": format!("{api}:{stage}") },
                ],
            })),
        )
        .await
}

/// The `apiStages` a plan reports, each rendered `<apiId>:<stageName>`.
async fn reported_stages(gateway: &Gateway, plan: &str, case: &str) -> Vec<String> {
    let answer = get_usage_plan(gateway, plan).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected GetUsagePlan to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["apiStages"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected an apiStages array, got {:?}", answer.body))
        .iter()
        .map(|entry| {
            format!(
                "{}:{}",
                entry["apiId"].as_str().unwrap_or_default(),
                entry["stage"].as_str().unwrap_or_default()
            )
        })
        .collect()
}

/// The ids of the keys a plan meters, as `GetUsagePlanKeys` reports them.
async fn metered_keys(gateway: &Gateway, plan: &str, case: &str) -> Vec<String> {
    let answer = gateway
        .call("GET", &format!("/usageplans/{plan}/keys"), None)
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected GetUsagePlanKeys to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    page_items(&answer.body, case)
        .iter()
        .map(|item| item["id"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[tokio::test]
async fn an_api_key_reaches_one_api_stage_through_one_usage_plan_only() {
    let gateway = Gateway::new();

    // One API deployed to three stages, so a plan can cover a stage the key reaches and a
    // stage it does not.
    let (api, _root) = create_api(&gateway, "plan-stage-exclusivity").await;
    for stage in ["blue", "red", "green", "amber"] {
        create_deployed_stage(&gateway, &api, stage).await;
    }

    // The key is metered by `held` over the `blue` stage, which is the association every
    // row below is asked to overlap or to leave alone.
    let key = api_key(&gateway, "exclusive").await;
    let held = plan_over(&gateway, "held", api_stage(&api, "blue")).await;
    let added = create_usage_plan_key(&gateway, &held, &key, API_KEY_TYPE).await;
    assert_eq!(
        added.status, 201,
        "case the first association: expected 201, got {} with {:?}",
        added.status, added.body
    );

    // Rows differ along the stage the second plan covers: the very stage the key already
    // reaches, another stage of the same API, and a stage the key reaches through nothing.
    // `None` is the admitted row; `Some(())` the refused one.
    let rows: [(&str, &str, bool); 2] = [
        ("the stage the key already reaches", "blue", false),
        ("another stage of the same api", "red", true),
    ];
    for (case, stage, admitted) in rows {
        let second = plan_over(&gateway, &format!("second-{stage}"), api_stage(&api, stage)).await;
        let answer = create_usage_plan_key(&gateway, &second, &key, API_KEY_TYPE).await;
        if admitted {
            assert_eq!(
                answer.status, 201,
                "case {case:?}: expected 201, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                metered_keys(&gateway, &second, case).await,
                vec![key.clone()],
                "case {case:?}: expected the admitted plan to meter the key"
            );
            continue;
        }
        assert_failure(&answer, 409, CONFLICT, case);
        assert_eq!(
            answer.body["message"].as_str(),
            Some(
                format!(
                    "Usage Plan {second} cannot be added because API Key {key} cannot reference \
                     multiple Usage Plans with the same API Stage: {api}:{stage}"
                )
                .as_str()
            ),
            "case {case:?}: expected the refusal to name the plan, the key and the API stage, \
             got {:?}",
            answer.body
        );
        assert!(
            metered_keys(&gateway, &second, case).await.is_empty(),
            "case {case:?}: expected the refused plan to meter no key"
        );
    }

    // The same invariant on the UPDATE path: a stage the plan's own key already reaches
    // through another plan cannot be added to it, while any other stage can — and a refused
    // update leaves the stored apiStages exactly as they were.
    let reaching = plan_over(&gateway, "reaching", api_stage(&api, "amber")).await;
    let moved = create_usage_plan_key(&gateway, &reaching, &key, API_KEY_TYPE).await;
    assert_eq!(
        moved.status, 201,
        "case the second-stage association: expected 201, got {} with {:?}",
        moved.status, moved.body
    );
    let refused = add_stage(&gateway, &reaching, &api, "blue").await;
    assert_failure(&refused, 409, CONFLICT, "adding a stage the key already reaches");
    assert_eq!(
        refused.body["message"].as_str(),
        Some(
            format!(
                "Usage Plan {reaching} cannot be added because API Key {key} cannot reference \
                 multiple Usage Plans with the same API Stage: {api}:blue"
            )
            .as_str()
        ),
        "case adding a stage the key already reaches: expected the refusal to name the plan, \
         the key and the API stage, got {:?}",
        refused.body
    );
    assert_eq!(
        reported_stages(&gateway, &reaching, "the refused update").await,
        vec![format!("{api}:amber")],
        "case the refused update: expected the stored apiStages to be unchanged"
    );
    // A stage the key reaches through no other plan is added, so the refusal is the
    // overlap and not the patch itself.
    let admitted = add_stage(&gateway, &reaching, &api, "green").await;
    assert_eq!(
        admitted.status, 200,
        "case adding a stage the key reaches through nothing: expected 200, got {} with {:?}",
        admitted.status, admitted.body
    );
}

#[tokio::test]
async fn an_import_row_naming_two_plans_over_one_stage_adds_only_one_of_them() {
    let gateway = Gateway::new();

    let (api, _root) = create_api(&gateway, "import-plan-exclusivity").await;
    for stage in ["live", "next"] {
        create_deployed_stage(&gateway, &api, stage).await;
    }
    let overlapping = [
        plan_over(&gateway, "import-one", api_stage(&api, "live")).await,
        plan_over(&gateway, "import-two", api_stage(&api, "live")).await,
    ];
    let disjoint = plan_over(&gateway, "import-three", api_stage(&api, "next")).await;

    // Rows differ along the plans ONE row names: two plans over one stage (refused), two
    // plans over different stages, and one plan on its own (both admitted).
    let rows: [(&str, [&str; 2], bool); 3] = [
        (
            "two plans over one stage",
            [overlapping[0].as_str(), overlapping[1].as_str()],
            false,
        ),
        (
            "two plans over different stages",
            [overlapping[0].as_str(), disjoint.as_str()],
            true,
        ),
        (
            "one plan on its own",
            [overlapping[1].as_str(), overlapping[1].as_str()],
            true,
        ),
    ];
    for (index, (case, plans, admitted)) in rows.into_iter().enumerate() {
        let value = key_value(&format!("imported-{index}-"));
        let document = format!(
            "key,name,usageplanIds\n{value},imported-{index},\"{}\"\n",
            plans.join(",")
        );
        let answer = import(&gateway, &document, false).await;
        assert_eq!(
            answer.status, 201,
            "case {case:?}: expected 201 without failOnWarnings, got {} with {:?}",
            answer.status, answer.body
        );
        let warnings = warnings_of(&answer.body, case);
        if admitted {
            assert!(
                warnings.is_empty(),
                "case {case:?}: expected no warning, got {warnings:?}"
            );
            continue;
        }
        // The reported row names the plan the import could not add, the key the row
        // carries and the API stage both plans cover; which of the two plans could not be
        // added depends on the order their ids sort in, so either sentence is the one
        // report.
        let created = imported_ids(&answer.body, case);
        let key_id = created
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected the row's key id"));
        let named = |plan: &str| {
            format!(
                "Skipped invalid record: 1. Usage Plan {plan} cannot be added because API Key \
                 {key_id} cannot reference multiple Usage Plans with the same API Stage: \
                 {api}:live"
            )
        };
        let expected = [named(&overlapping[0]), named(&overlapping[1])];
        assert!(
            warnings.len() == 1 && expected.contains(&warnings[0]),
            "case {case:?}: expected one of {expected:?}, got {warnings:?}"
        );
        // Only ONE of the two plans meters the row's key: the overlap is what the import
        // did not write, so the key reaches the stage through one plan and no more.
        let mut metered = 0usize;
        for plan in plans {
            if metered_keys(&gateway, plan, case).await.contains(key_id) {
                metered += 1;
            }
        }
        assert_eq!(
            metered, 1,
            "case {case:?}: expected exactly one of the two plans to meter the row's key"
        );
    }

    // The same payload with `failOnWarnings` is refused outright, which is how a caller
    // asks for the row to be an error rather than a warning.
    let value = key_value("imported-refused-");
    let document = format!(
        "key,name,usageplanIds\n{value},imported-refused,\"{},{}\"\n",
        overlapping[0], overlapping[1]
    );
    let refused = import(&gateway, &document, true).await;
    assert_failure(&refused, 400, BAD_REQUEST, "the import refused on warnings");
    // The row's key is still created — an import is not transactional, so `failOnWarnings`
    // gates the ANSWER — and the refusal names that key, the plan it could not add and the
    // API stage both plans cover.
    let listed = gateway
        .call("GET", "/apikeys?includeValues=true", None)
        .await;
    let key_id = page_items(&listed.body, "the refused payload")
        .iter()
        .find(|item| item["value"].as_str() == Some(value.as_str()))
        .map(|item| string_member(item, "id", "the refused payload"))
        .unwrap_or_else(|| panic!("the refused payload's key was not created: {:?}", listed.body));
    let named = |plan: &str| {
        format!(
            "Warnings found during import:\n\tSkipped invalid record: 1. Usage Plan {plan} \
             cannot be added because API Key {key_id} cannot reference multiple Usage Plans \
             with the same API Stage: {api}:live"
        )
    };
    let expected = [named(&overlapping[0]), named(&overlapping[1])];
    let message = refused.body["message"].as_str().unwrap_or_default().to_string();
    assert!(
        expected.contains(&message),
        "case the import refused on warnings: expected one of {expected:?}, got {message:?}"
    );
}

/// `PutMethod`, `PutIntegration` and the 200 responses of a `MOCK` GET method on a child
/// resource `path_part` of `root`, answering nothing: what the stage serves is the body.
async fn mock_method(gateway: &Gateway, api: &str, root: &str, path_part: &str) {
    let resource = string_member(
        &create_resource(gateway, api, root, path_part).await,
        "id",
        path_part,
    );
    for (what, uri, request) in [
        (
            "PutMethod",
            format!("/restapis/{api}/resources/{resource}/methods/GET"),
            json!({ "authorizationType": "NONE", "apiKeyRequired": true }),
        ),
        (
            "PutIntegration",
            format!("/restapis/{api}/resources/{resource}/methods/GET/integration"),
            json!({ "type": "MOCK", "requestTemplates": { "application/json": "{\"statusCode\":200}" } }),
        ),
        (
            "PutMethodResponse",
            format!("/restapis/{api}/resources/{resource}/methods/GET/responses/200"),
            json!({}),
        ),
        (
            "PutIntegrationResponse",
            format!(
                "/restapis/{api}/resources/{resource}/methods/GET/integration/responses/200"
            ),
            json!({ "responseTemplates": { "application/json": format!("{{\"served\":\"{path_part}\"}}") } }),
        ),
    ] {
        let answer = gateway.call("PUT", &uri, Some(request)).await;
        assert_eq!(
            answer.status, 201,
            "case {what}({path_part}): expected 201, got {} with {:?}",
            answer.status, answer.body
        );
    }
}

/// One unsigned GET of `path` on `api`'s own invoke endpoint, presenting `key_value`.
async fn invoke(gateway: &Gateway, api: &str, path: &str, key_value: &str) -> u16 {
    let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("x-api-key", key_value)
        .body(Bytes::new())
        .expect("the invoke request is well formed");
    gateway.send(request).await.status().as_u16()
}

#[tokio::test]
async fn a_per_method_throttle_names_a_method_the_api_has_and_limits_that_method_only() {
    let gateway = Gateway::new();

    let (api, root) = create_api(&gateway, "api-stage-method-throttle").await;
    mock_method(&gateway, &api, &root, "metered").await;
    mock_method(&gateway, &api, &root, "spared").await;
    create_deployed_stage(&gateway, &api, "live").await;

    // Rows differ along the method the key names: methods the api has (both resources, and
    // the wildcard that names every one of them), a verb a resource does not carry, a
    // resource the api does not have, and a key that is no method path at all. `None` is an
    // accepted key; `Some(reference)` the refusal that key earns, naming the two halves of
    // the reference the request sent.
    let rows: [(&str, &str, Option<&str>); 7] = [
        ("a method the api has", "/metered/GET", None),
        ("the other resource's method", "/spared/GET", None),
        ("every method of every resource", "/*/*", None),
        (
            "a verb the resource does not carry",
            "/metered/DELETE",
            Some("{resourcePath: /metered,method: DELETE}"),
        ),
        (
            "a resource the api does not have",
            "/missing/GET",
            Some("{resourcePath: /missing,method: GET}"),
        ),
        (
            "a nested resource the api does not have",
            "/metered/photos/GET",
            Some("{resourcePath: /metered/photos,method: GET}"),
        ),
        (
            "a key that is no method path",
            "metered",
            Some("{resourcePath: ,method: metered}"),
        ),
    ];
    for (case, method, refusal) in rows {
        let request = json!({
            "name": format!("throttled-{method}"),
            "apiStages": [{
                "apiId": api,
                "stage": "live",
                "throttle": { method: { "burstLimit": 1, "rateLimit": 1.0 } },
            }],
        });
        let answer = gateway.call("POST", "/usageplans", Some(request)).await;
        match refusal {
            None => assert_eq!(
                answer.status, 201,
                "case {case:?}: expected 201, got {} with {:?}",
                answer.status, answer.body
            ),
            Some(reference) => {
                assert_failure(&answer, 400, BAD_REQUEST, case);
                assert_eq!(
                    answer.body["message"].as_str(),
                    Some(format!("Invalid method {reference} specified").as_str()),
                    "case {case:?}: expected the refusal to state the reference, got {:?}",
                    answer.body
                );
            }
        }
    }

    // The update's patch path applies the same rule to the key it writes.
    let plan = plan_over(&gateway, "patched", api_stage(&api, "live")).await;
    for (case, method, refused) in [
        ("a method the api has", "/metered/GET", false),
        ("a method the api does not have", "/missing/GET", true),
    ] {
        let path = format!("/apiStages/{api}:live/throttle{method}/rateLimit");
        let answer = gateway
            .call(
                "PATCH",
                &format!("/usageplans/{plan}"),
                Some(json!({
                    "patchOperations": [{ "op": "replace", "path": path, "value": "5" }],
                })),
            )
            .await;
        if refused {
            assert_failure(&answer, 400, BAD_REQUEST, case);
            assert_eq!(
                answer.body["message"].as_str(),
                Some("Invalid method {resourcePath: /missing,method: GET} specified"),
                "case {case:?}: expected the patch to be refused, got {:?}",
                answer.body
            );
        } else {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected 200, got {} with {:?}",
                answer.status, answer.body
            );
        }
    }

    // And the limit a stage states for ONE method is what a call of that method is held to,
    // while every other method of the stage is held to the plan's own throttle: a plan
    // whose `/metered/GET` burst is one admits one call of it and sheds the next, and the
    // `spared` method of the same stage keeps answering.
    //
    // The per-method rate is far below one request per second, so the bucket cannot refill
    // between two calls however slowly the host runs them; the plan's own limits are left
    // generous for the same reason.
    let key = api_key(&gateway, "throttled").await;
    let metering = create_usage_plan(
        &gateway,
        "metering",
        json!({
            "name": "plan-metering",
            "apiStages": [{
                "apiId": api,
                "stage": "live",
                "throttle": { "/metered/GET": { "burstLimit": 1, "rateLimit": 0.001 } },
            }],
            "throttle": { "burstLimit": 10_000, "rateLimit": 10_000.0 },
        }),
    )
    .await;
    let metering = string_member(&metering, "id", "metering");
    let added = create_usage_plan_key(&gateway, &metering, &key, API_KEY_TYPE).await;
    assert_eq!(
        added.status, 201,
        "case metering the key: expected 201, got {} with {:?}",
        added.status, added.body
    );

    let presented = key_value("throttled");
    let first = invoke(&gateway, &api, "/live/metered", &presented).await;
    assert_eq!(
        first, 200,
        "case the first call of the throttled method: expected 200, got {first}"
    );
    let second = invoke(&gateway, &api, "/live/metered", &presented).await;
    assert_eq!(
        second, 429,
        "case the second call of the throttled method: expected 429, got {second}"
    );
    for round in 0..3 {
        let spared = invoke(&gateway, &api, "/live/spared", &presented).await;
        assert_eq!(
            spared, 200,
            "case call {round} of the method the throttle does not name: expected 200, got \
             {spared}"
        );
    }
}
