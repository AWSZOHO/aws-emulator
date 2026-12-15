// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of how a listing RESOLVES the blueprint ARN it is handed.
//!
//! RULE: an operation handed a blueprint ARN to resolve — in the URI, in a filter, or as
//! the listing's own `blueprintArn` — refuses `404 ResourceNotFoundException` with this
//! service's one fixed sentence for an unresolved blueprint when the ARN names an
//! ACCOUNT-owned blueprint this store holds none of, rather than answering as if the
//! reference had simply matched nothing; an ARN whose account field names AWS's own
//! resources is not refused, because this store holds no catalog of those, and a stage
//! SELECTOR over the listing narrows the page without unmaking a blueprint the store
//! does hold.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch`
//! with a signed-looking request — so routing, HTTP binding, constraint validation, the
//! handler and response serialization are all exercised, exactly as an AWS SDK
//! `bedrock-data-automation` client would.
//!
//! The suites are TABLE-driven: the rows differ along what the rule generalises over —
//! the ARN's partition, region, account and resource-id length, whether the blueprint
//! was never minted or was minted and released, which stage selector the listing
//! carries, and which operation was handed the ARN — because the rule is a property of
//! the resolution and not of any one request.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{encode_label, error_code, string_at};

/// A SigV4 `Authorization` header for this service's signing name (`bedrock`, per
/// `OPERATIONS.md`), which is what `can_handle` resolves the route key from.
fn authorization() -> String {
    "AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20240101/us-east-1/bedrock/aws4_request, \
     SignedHeaders=host, Signature=0123456789abcdef"
        .to_string()
}

/// The emulator under test: one shared engine, one mounted service, request
/// authentication off so the suite signs nothing for real.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// Dispatch one request and return its status and decoded JSON body (`Value::Null` for
/// an empty body).
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "bedrock-data-automation.amazonaws.com")
        .header("content-type", "application/json")
        .header("authorization", authorization())
        .body(Bytes::from(
            serde_json::to_vec(body).expect("serializable body"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let decoded = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, decoded)
}

/// `CreateBlueprint` (`@http {method: PUT, uri: /blueprints/}`) -> the ARN it minted.
async fn create_blueprint(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    stage: Option<&str>,
) -> String {
    let mut body = json!({
        "blueprintName": name,
        "type": "DOCUMENT",
        "schema": r#"{"class":"invoice"}"#,
    });
    if let Some(stage) = stage {
        body["blueprintStage"] = json!(stage);
    }
    let (status, payload) = call(router, "PUT", "/blueprints/", &body).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected CreateBlueprint 201, got {status} with {payload:?}"
    );
    let blueprint = payload.get("blueprint").cloned().unwrap_or_else(|| {
        panic!("case {case:?}: CreateBlueprint returned no blueprint: {payload:?}")
    });
    string_at(&blueprint, "blueprintArn", case)
}

/// `ListBlueprints` (`@http {method: POST, uri: /blueprints/}`).
async fn list_blueprints(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/blueprints/", body).await
}

/// `GetBlueprint` (`@http {method: POST, uri: /blueprints/{blueprintArn}/}`): the other
/// door the same ARN resolves at, so a row can check the two agree.
async fn get_blueprint(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    let uri = format!("/blueprints/{}/", encode_label(arn));
    call(router, "POST", &uri, &json!({})).await
}

/// `DeleteBlueprint` (`@http {method: DELETE, uri: /blueprints/{blueprintArn}/}`).
async fn delete_blueprint(router: &MultiServiceRouter, case: &str, arn: &str) {
    let uri = format!("/blueprints/{}/", encode_label(arn));
    let (status, payload) = call(router, "DELETE", &uri, &json!({})).await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: expected DeleteBlueprint to succeed, got {status} with {payload:?}"
    );
}

/// The one sentence this service answers for a blueprint ARN that resolves to nothing
/// (`crate::state::BLUEPRINT_ARN_NOT_FOUND_MESSAGE`, the same value every
/// blueprint-resolving path of this service answers with).
const BLUEPRINT_ARN_NOT_FOUND: &str = "Blueprint Arn not found.";

/// The values `BlueprintStageFilter` admits, plus the absent case (source:
/// `smithy_query(query="operation", operation="ListBlueprints")`, member
/// `blueprintStageFilter`: `ALL | DEVELOPMENT | LIVE`).
const STAGE_FILTERS: [Option<&str>; 4] = [None, Some("ALL"), Some("DEVELOPMENT"), Some("LIVE")];

/// ARNs inside the modelled `BlueprintArn` pattern
/// `^arn:aws(|-cn|-us-gov):bedrock:[a-zA-Z0-9-]*:(aws|[0-9]{12}):blueprint/(bedrock-data-automation-public-[a-zA-Z0-9-_]{1,30}|[a-zA-Z0-9-]{12,36})$`
/// (source: `smithy_query(shape="BlueprintArn")`), each naming an ACCOUNT-owned
/// blueprint no `CreateBlueprint` of this store ever minted.
///
/// The rows span the pattern: every partition it admits, a long region, an empty one
/// (its Region field is `[a-zA-Z0-9-]*`), two accounts, and the resource id at both
/// published bounds of `{12,36}` as well as inside them.
fn unknown_account_blueprint_arns() -> Vec<(&'static str, String)> {
    vec![
        (
            "aws partition, resource id at the 12-character lower bound",
            "arn:aws:bedrock:us-east-1:123456789012:blueprint/aaaabbbbcccc".to_string(),
        ),
        (
            "aws-cn partition, hyphenated resource id",
            "arn:aws-cn:bedrock:cn-north-1:210987654321:blueprint/0123-4567-89ab-cdef".to_string(),
        ),
        (
            "aws-us-gov partition, resource id at the 36-character upper bound",
            format!(
                "arn:aws-us-gov:bedrock:us-gov-west-1:000000000000:blueprint/{}",
                "abcdefghijklmnopqrstuvwxyz0123456789"
            ),
        ),
        (
            "empty Region field, which the pattern's [a-zA-Z0-9-]* admits",
            "arn:aws:bedrock::123456789012:blueprint/eeeeffff00001111".to_string(),
        ),
        (
            "an id in the public catalog's FORM but an account that owns it",
            "arn:aws:bedrock:eu-west-2:123456789012:blueprint/bedrock-data-automation-public-x"
                .to_string(),
        ),
    ]
}

/// ARNs whose account field is AWS's own (`aws`, which the pattern admits beside a
/// 12-digit account), so this store's silence about them is no evidence that they name
/// nothing: they are NOT refused.
fn service_owned_blueprint_arns() -> Vec<(&'static str, String)> {
    vec![
        (
            "the AWS-managed catalog, aws partition",
            "arn:aws:bedrock:us-east-1:aws:blueprint/bedrock-data-automation-public-insurance"
                .to_string(),
        ),
        (
            "the AWS-managed catalog, aws-cn partition",
            "arn:aws-cn:bedrock:cn-north-1:aws:blueprint/bedrock-data-automation-public-w2"
                .to_string(),
        ),
    ]
}

/// RULE: a `blueprintArn` naming an account-owned blueprint this store holds none of is
/// a reference to a resource that is not there, so the listing is refused `404
/// ResourceNotFoundException` with the service's fixed sentence — whatever stage
/// selector the listing carries, and whether the blueprint was never minted or was
/// minted and then released — never a `200` page that answers as if the reference had
/// matched nothing.
#[tokio::test]
async fn listing_by_a_blueprint_arn_that_names_no_blueprint_is_refused() {
    let router = emulator();

    // A store that is NOT empty, with a blueprint at each modelled stage, so every row
    // below is answered about the ARN it named rather than about an empty store.
    for (index, stage) in ["DEVELOPMENT", "LIVE"].into_iter().enumerate() {
        create_blueprint(&router, stage, &format!("resolution-seed-{index}"), Some(stage)).await;
    }
    let (status, payload) = list_blueprints(&router, &json!({})).await;
    assert_eq!(
        status, 200,
        "an unfiltered listing must still answer 200, got {status} with {payload:?}"
    );
    assert_eq!(
        payload["blueprints"].as_array().map(Vec::len),
        Some(2),
        "the seeded store must hold two blueprints: {payload:?}"
    );

    // A blueprint that WAS minted and has since been released resolves to nothing too:
    // the refusal is about what the store holds now, not about what it never held.
    let released = create_blueprint(&router, "released", "resolution-released", None).await;
    delete_blueprint(&router, "released", &released).await;

    let mut rows = unknown_account_blueprint_arns();
    rows.push((
        "an ARN DeleteBlueprint has already released",
        released.clone(),
    ));

    for (case, arn) in rows {
        for stage_filter in STAGE_FILTERS {
            let case = format!("{case} (blueprintStageFilter={stage_filter:?})");
            let mut body = json!({ "blueprintArn": arn });
            if let Some(stage_filter) = stage_filter {
                body["blueprintStageFilter"] = json!(stage_filter);
            }
            let (status, payload) = list_blueprints(&router, &body).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected the modelled ResourceNotFoundException status 404, \
                 got {status} with {payload:?}"
            );
            assert_eq!(
                error_code(&payload),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {payload:?}"
            );
            let message = string_at(&payload, "message", &case);
            assert_eq!(
                message, BLUEPRINT_ARN_NOT_FOUND,
                "case {case:?}: expected {BLUEPRINT_ARN_NOT_FOUND:?}, got {message:?}"
            );
        }

        // The same ARN at the other door this service resolves a blueprint at: one
        // answer per ARN, not one per operation.
        let (status, payload) = get_blueprint(&router, &arn).await;
        assert_eq!(
            status, 404,
            "case {case:?}: GetBlueprint must refuse the same ARN 404, got {status} with \
             {payload:?}"
        );
        let message = string_at(&payload, "message", case);
        assert_eq!(
            message, BLUEPRINT_ARN_NOT_FOUND,
            "case {case:?}: GetBlueprint must answer {BLUEPRINT_ARN_NOT_FOUND:?}, got \
             {message:?}"
        );
    }
}

/// RULE, the other half: an ARN that DOES resolve, and one whose account field names
/// AWS's own resources, are served `200` — the first as the one blueprint it names, the
/// second as a page this store can say nothing about — and a stage selector narrows the
/// page of a blueprint the store holds instead of unmaking it.
#[tokio::test]
async fn listing_by_a_blueprint_arn_the_store_can_resolve_is_served() {
    let router = emulator();

    // One blueprint per modelled `BlueprintStage`, so a stage selector can neither pass
    // everything nor pass nothing by accident.
    let mut held: Vec<(&str, String)> = Vec::new();
    for (index, stage) in ["DEVELOPMENT", "LIVE"].into_iter().enumerate() {
        let arn =
            create_blueprint(&router, stage, &format!("resolved-seed-{index}"), Some(stage)).await;
        held.push((stage, arn));
    }

    for (stage, arn) in &held {
        for stage_filter in STAGE_FILTERS {
            let case = format!("a {stage} blueprint, blueprintStageFilter={stage_filter:?}");
            let mut body = json!({ "blueprintArn": arn });
            if let Some(stage_filter) = stage_filter {
                body["blueprintStageFilter"] = json!(stage_filter);
            }
            let (status, payload) = list_blueprints(&router, &body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: an ARN this store resolves must be served 200, got {status} \
                 with {payload:?}"
            );
            let page = payload["blueprints"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: blueprints is not a list: {payload:?}"));
            // The blueprint exists at the stage it was written at and at no other, so a
            // selector naming another stage simply selects nothing — it does not turn a
            // blueprint the store holds into a missing resource.
            let selects = stage_filter.is_none_or(|filter| filter == "ALL" || filter == *stage);
            let expected = usize::from(selects);
            assert_eq!(
                page.len(),
                expected,
                "case {case:?}: expected {expected} summaries, got {page:?}"
            );
            if selects {
                assert_eq!(
                    string_at(&page[0], "blueprintArn", &case),
                    *arn,
                    "case {case:?}: the listing selected another blueprint: {page:?}"
                );
            }
        }
    }

    // An AWS-owned catalog ARN: absence from this store is no evidence about it, so it
    // is served rather than refused — and this store holds no catalog, so the page is
    // empty.
    for (case, arn) in service_owned_blueprint_arns() {
        let (status, payload) = list_blueprints(&router, &json!({ "blueprintArn": arn })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a service-owned ARN must not be refused, got {status} with \
             {payload:?}"
        );
        assert_eq!(
            payload["blueprints"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: this store holds no AWS-managed catalog: {payload:?}"
        );
    }
}
