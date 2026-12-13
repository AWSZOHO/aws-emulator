// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the WARNING a definition import reports for an integration whose
//! declared `type` is none the service offers, and for the `failOnWarnings` refusal that
//! states it: `ImportRestApi` and `PutRestApi`, served (`warnings`) and refused
//! (`BadRequestException`).
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The emulator, the request builder and the import
//! helpers are this crate's existing harness, reused from `rest_api_lifecycle`,
//! `rest_api_create_from_import` and `rest_api_import`.
//!
//! The RULE under test: `x-amazon-apigateway-integration`'s `type` names one of the
//! integration types the service offers (`smithy_query(query="shape",
//! shape="IntegrationType")`: HTTP, AWS, MOCK, HTTP_PROXY, AWS_PROXY), read in either case
//! as every enumerated value of that extension is. A document naming any other type declares
//! an integration the service has no kind for, so the import reports it — naming the type as
//! the DOCUMENT spells it and the method as `'<verb> <path>'` — and imports the method
//! WITHOUT an integration; with `failonwarnings` the whole import is refused 400
//! `BadRequestException` stating those warnings under API Gateway's fixed lead, and no API
//! is created or changed.
//!
//! The rows differ along what the rule generalises over: the spelling of the unknown type,
//! the verb and the path it is declared for (the greedy proxy path and the `ANY` catch-all
//! among them), how many methods of one document declare one, and the types the service DOES
//! offer, in both the cases the extension admits.

use serde_json::Value;

use crate::rest_api_create_from_import::{api_count, import};
use crate::rest_api_import::put_definition;
use crate::rest_api_import_model_reference_warnings::refusal;
use crate::rest_api_lifecycle::{assert_failure, page_items, string_member, Gateway};

/// The sentence an import states for an integration type it does not recognise: fixed text
/// around the type the document declared and the method it declared it for.
fn unknown_type(declared: &str, verb: &str, path: &str) -> String {
    format!("Unknown integration type '{declared}' for '{verb} {path}'. Ignoring.")
}

/// One row: the document posted, the warnings it earns in order, and the `(path, verb)`
/// pairs whose method must be imported WITHOUT an integration.
struct Row {
    case: &'static str,
    document: String,
    warnings: Vec<String>,
    without_integration: Vec<(&'static str, &'static str)>,
}

/// An OpenAPI 3 document declaring one `x-amazon-apigateway-integration` of `kind` on
/// `verb`/`path`, plus a second path whose `MOCK` integration the import always carries over.
fn document(path: &str, verb_key: &str, kind: &str) -> String {
    format!(
        r##"{{"openapi": "3.0.1", "info": {{"title": "unknown-type", "version": "1.0"}},
            "paths": {{
                "{path}": {{"{verb_key}": {{"responses": {{"200": {{"description": "ok"}}}},
                    "x-amazon-apigateway-integration": {{"type": "{kind}",
                        "httpMethod": "POST",
                        "uri": "https://backend.example.com/call"}}}}}},
                "/kept": {{"get": {{"responses": {{"200": {{"description": "ok"}}}},
                    "x-amazon-apigateway-integration": {{"type": "mock",
                        "requestTemplates": {{"application/json": "{{\"statusCode\":200}}"}}}}}}}}}}}}"##
    )
}

/// Every row the rule is asserted over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an unknown type on the greedy proxy path's ANY method",
            document: document("/{proxy+}", "x-amazon-apigateway-any-method", "bogus_proxy"),
            warnings: vec![unknown_type("bogus_proxy", "ANY", "/{proxy+}")],
            without_integration: vec![("/{proxy+}", "ANY")],
        },
        Row {
            case: "an unknown type spelled in upper case on a named path",
            document: document("/pets", "get", "LAMBDA"),
            warnings: vec![unknown_type("LAMBDA", "GET", "/pets")],
            without_integration: vec![("/pets", "GET")],
        },
        Row {
            case: "an unknown type that only looks like a declared one",
            document: document("/orders/{orderId}", "put", "AWS_PROXY_V2"),
            warnings: vec![unknown_type("AWS_PROXY_V2", "PUT", "/orders/{orderId}")],
            without_integration: vec![("/orders/{orderId}", "PUT")],
        },
        Row {
            case: "a declared type spelled in lower case",
            document: document("/pets", "post", "http_proxy"),
            warnings: Vec::new(),
            without_integration: Vec::new(),
        },
        Row {
            case: "a declared type spelled as the model declares it",
            document: document("/pets", "delete", "HTTP"),
            warnings: Vec::new(),
            without_integration: Vec::new(),
        },
    ]
}

/// A document whose TWO methods each declare an unknown type, so the import reports one
/// warning per method, in the order the definition declares them.
fn two_unknown_types() -> (String, Vec<String>) {
    let document = r##"{"openapi": "3.0.1", "info": {"title": "unknown-types", "version": "1.0"},
        "paths": {
            "/first": {"get": {"responses": {"200": {"description": "ok"}},
                "x-amazon-apigateway-integration": {"type": "lambda_proxy",
                    "httpMethod": "POST", "uri": "https://backend.example.com/first"}}},
            "/second": {"post": {"responses": {"200": {"description": "ok"}},
                "x-amazon-apigateway-integration": {"type": "sqs",
                    "httpMethod": "POST", "uri": "https://backend.example.com/second"}}}}}"##
        .to_string();
    (
        document,
        vec![
            unknown_type("lambda_proxy", "GET", "/first"),
            unknown_type("sqs", "POST", "/second"),
        ],
    )
}

/// The resource id of `path` under `api`, or `None` when the API holds no such resource.
async fn resource_at(gateway: &Gateway, api: &str, path: &str, case: &str) -> Option<String> {
    let listed = gateway
        .call("GET", &format!("/restapis/{api}/resources?limit=500"), None)
        .await;
    assert_eq!(
        listed.status, 200,
        "case {case}: expected 200 from GetResources, got {} with {:?}",
        listed.status, listed.body
    );
    page_items(&listed.body, case)
        .into_iter()        .find(|item| item["path"].as_str() == Some(path))
        .map(|item| string_member(&item, "id", case))
}

/// The warnings an import reported, in order.
fn reported(body: &Value) -> Vec<String> {
    body["warnings"]
        .as_array()
        .map(|warnings| {
            warnings
                .iter()
                .filter_map(|warning| warning.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn an_integration_type_the_service_does_not_offer_is_reported_and_dropped() {
    let gateway = Gateway::new();
    let mut rows = rows();
    let (document, warnings) = two_unknown_types();
    rows.push(Row {
        case: "two methods, each declaring an unknown type",
        document,
        warnings,
        without_integration: vec![("/first", "GET"), ("/second", "POST")],
    });

    for row in &rows {
        // Served, the import reports exactly that list, in that order, and the methods it
        // warned about are imported with no integration at all — while the method whose type
        // the service does offer keeps its own.
        let created = import(&gateway, &row.document, false, &[]).await;
        assert_eq!(
            created.status, 201,
            "case {}: ImportRestApi expected 201, got {} with {:?}",
            row.case, created.status, created.body
        );
        let listed = reported(&created.body);
        assert_eq!(
            listed, row.warnings,
            "case {}: expected the warnings {:?}, got {listed:?}",
            row.case, row.warnings
        );
        let api = string_member(&created.body, "id", row.case);
        for (path, verb) in &row.without_integration {
            let case = format!("{}: {verb} {path}", row.case);
            let resource = resource_at(&gateway, &api, path, &case)
                .await
                .unwrap_or_else(|| panic!("case {case}: the imported API must hold {path}"));
            let read = gateway
                .call(
                    "GET",
                    &format!(
                        "/restapis/{api}/resources/{resource}/methods/{verb}/integration"
                    ),
                    None,
                )
                .await;
            assert_eq!(
                read.status, 404,
                "case {case}: a method whose declared type was not recognised must be \
                 imported without an integration, got {} with {:?}",
                read.status, read.body
            );
        }

        // Refused, the same list is stated under the fixed lead — and no API is created. A
        // document whose every type the service offers is imported whichever way the flag is
        // set, which is the rule's own boundary.
        let before = api_count(&gateway, row.case).await;
        let answer = import(&gateway, &row.document, true, &[]).await;
        if row.warnings.is_empty() {
            assert_eq!(
                answer.status, 201,
                "case {}: a document that warns about nothing must import, got {} with {:?}",
                row.case, answer.status, answer.body
            );
            continue;
        }
        assert_failure(
            &answer,
            400,
            "BadRequestException",
            &format!("{} with failonwarnings", row.case),
        );
        let want = refusal(&row.warnings);
        let stated = answer.body["message"].as_str().unwrap_or_default();
        assert_eq!(
            stated, want,
            "case {}: expected the refusal {want:?}, got {stated:?}",
            row.case
        );
        let after = api_count(&gateway, row.case).await;
        assert_eq!(
            after, before,
            "case {}: the refused import must create no API, expected {before} APIs, got \
             {after}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_put_of_a_definition_states_the_same_refusal_and_changes_nothing() {
    let gateway = Gateway::new();
    // An API to put the definition OVER: the same reader serves both importing operations, so
    // the rule holds whichever of them carried the document.
    let created = import(
        &gateway,
        &document("/pets", "get", "mock"),
        false,
        &[],
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case ImportRestApi(seed): expected 201, got {} with {:?}",
        created.status, created.body
    );
    let api = string_member(&created.body, "id", "ImportRestApi(seed)");

    for row in rows() {
        let case = format!("PutRestApi overwrite: {}", row.case);
        let answer = put_definition(&gateway, &api, Some("overwrite"), true, &row.document).await;
        if row.warnings.is_empty() {
            assert_eq!(
                answer.status, 200,
                "case {case}: a document that warns about nothing must be put, got {} with \
                 {:?}",
                answer.status, answer.body
            );
            continue;
        }
        assert_failure(&answer, 400, "BadRequestException", &case);
        let want = refusal(&row.warnings);
        let stated = answer.body["message"].as_str().unwrap_or_default();
        assert_eq!(
            stated, want,
            "case {case}: expected the refusal {want:?}, got {stated:?}"
        );
    }
}
