// SPDX-License-Identifier: CC0-1.0

//! The `Model` a method's `requestModels` map declares for a request's PAYLOAD, and the
//! `$default` entry that covers the content types no entry of their own keys.
//!
//! The rules these cases assert, over sets of inputs rather than one recorded call:
//!
//! * a method whose request validator declares `validateRequestBody` validates the payload
//!   against the `Model` its `requestModels` map declares for the request's content type,
//!   and against the model keyed `$default` for every content type that map does not key —
//!   refusing a payload the resolved schema does not admit with `400`
//!   `{"message": "Invalid request body"}` and passing one it admits to the integration.
//!   An entry keying a content type takes precedence over `$default` for that content type,
//!   and a request whose content type neither keys is validated against nothing;
//! * a simulated invocation the validator REFUSES never reaches the integration: the
//!   execution log it reports states the validator's finding and no step of an integration
//!   call.
//!
//! The rows differ along what the rules generalise over: which keys the map carries
//! (`$default` alone, an exact content type alone, both, neither), the content type the
//! request declares (the JSON one, another type, none at all), the way the payload fails or
//! satisfies the resolved schema (an absent property, a value at the schema's bound, one past
//! it, a document that is no JSON at all), and whether the validator declares the body half
//! at all.
//!
//! Every row is asserted on BOTH halves of one stored configuration — the deployed stage off
//! the wire and `TestInvokeMethod` out of the members a caller simulates — because a request
//! validator is a property of the METHOD rather than of the stage a request arrived at.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::execute_api_data_plane::{
    deploy, integration_response, method_response, put_integration, put_method,
};
use crate::rest_api_lifecycle::{create_api, resource_under, Gateway};
use crate::stage_edge_admission::invoke_bytes;
use crate::stage_request_validation::{create_model, create_validator};
use crate::test_invoke_method::test_invoke;

/// The stage every row deploys to and invokes.
const STAGE: &str = "models";

/// The media type an exact `requestModels` entry keys below, and the one the integration's
/// request template is keyed by.
const JSON: &str = "application/json";

/// The body the `MOCK` integration answers when the validator admits the request, so a served
/// answer is distinguishable from a refused one by its body alone.
const SERVED: &str = r#"{"integration":"ran"}"#;

/// The body an API Gateway request validator refuses a payload the model does not admit with.
const INVALID_BODY: &str = r#"{"message": "Invalid request body"}"#;

/// The model the `$default` entry names: a bounded number under one required property.
fn priced_schema() -> Value {
    json!({
        "$schema": "http://json-schema.org/draft-04/schema#",
        "title": "Priced",
        "type": "object",
        "required": ["price"],
        "properties": { "price": { "type": "number", "maximum": 100 } },
        "additionalProperties": false,
    })
}

/// The model an EXACT content-type entry names, which admits a different document than
/// [`priced_schema`] does — so which model was resolved is readable off the answer alone.
fn unit_schema() -> Value {
    json!({
        "$schema": "http://json-schema.org/draft-04/schema#",
        "title": "Unit",
        "type": "object",
        "required": ["unit"],
        "properties": { "unit": { "type": "string" } },
        "additionalProperties": false,
    })
}

/// One row: the configuration it stands up and the answer both halves must give it.
struct Row {
    /// What makes this row its own case.
    case: &'static str,
    /// The path part of the resource this row stands its method up on.
    path_part: &'static str,
    /// Whether the method's validator declares `validateRequestBody`.
    validates_body: bool,
    /// The method's `requestModels` map.
    models: Value,
    /// The `Content-Type` the request declares, or `None` for a request that declares none.
    content_type: Option<&'static str>,
    /// The payload the request carries.
    payload: &'static str,
    /// The status both halves must answer.
    status: u16,
    /// The body both halves must answer, byte for byte.
    body: &'static str,
}

/// A `POST` method with a `MOCK` integration answering 200 with [`SERVED`], carrying the
/// row's validator and `requestModels`.
async fn validated_route(
    gateway: &Gateway,
    api: &str,
    root: &str,
    row: &Row,
    validator: &str,
) -> String {
    let resource = resource_under(gateway, api, root, row.path_part).await;
    put_method(
        gateway,
        api,
        &resource,
        "POST",
        json!({
            "authorizationType": "NONE",
            "requestValidatorId": validator,
            "requestModels": row.models.clone(),
        }),
    )
    .await;
    put_integration(
        gateway,
        api,
        &resource,
        "POST",
        json!({
            "type": "MOCK",
            "requestTemplates": { JSON: r#"{"statusCode": 200}"# },
        }),
    )
    .await;
    method_response(gateway, api, &resource, "POST", "200", json!({})).await;
    integration_response(
        gateway,
        api,
        &resource,
        "POST",
        "200",
        json!({ "responseTemplates": { JSON: SERVED } }),
    )
    .await;
    resource
}

#[tokio::test]
async fn the_request_model_of_a_content_type_falls_back_to_the_default_entry() {
    let rows: &[Row] = &[
        Row {
            case: "a $default model validates a JSON body that breaks it",
            path_part: "default-json",
            validates_body: true,
            models: json!({ "$default": "Priced" }),
            content_type: Some(JSON),
            payload: r#"{"price":999}"#,
            status: 400,
            body: INVALID_BODY,
        },
        Row {
            case: "a $default model validates a text/plain body that breaks it",
            path_part: "default-plain",
            validates_body: true,
            models: json!({ "$default": "Priced" }),
            content_type: Some("text/plain"),
            payload: r#"{"price":999}"#,
            status: 400,
            body: INVALID_BODY,
        },
        Row {
            case: "a $default model validates a request that declares no content type",
            path_part: "default-none",
            validates_body: true,
            models: json!({ "$default": "Priced" }),
            content_type: None,
            payload: "plain words",
            status: 400,
            body: INVALID_BODY,
        },
        Row {
            case: "a $default model admits a body at the schema's bound",
            path_part: "default-bound",
            validates_body: true,
            models: json!({ "$default": "Priced" }),
            content_type: Some("application/xml"),
            payload: r#"{"price":100}"#,
            status: 200,
            body: SERVED,
        },
        Row {
            case: "a $default model refuses a body one past the schema's bound",
            path_part: "default-past-bound",
            validates_body: true,
            models: json!({ "$default": "Priced" }),
            content_type: Some("application/xml"),
            payload: r#"{"price":101}"#,
            status: 400,
            body: INVALID_BODY,
        },
        Row {
            case: "an exact entry takes precedence over $default for its own content type",
            path_part: "exact-wins",
            validates_body: true,
            models: json!({ JSON: "Unit", "$default": "Priced" }),
            content_type: Some(JSON),
            payload: r#"{"unit":"kg"}"#,
            status: 200,
            body: SERVED,
        },
        Row {
            case: "the $default model validates a content type the exact entry does not key",
            path_part: "exact-and-default",
            validates_body: true,
            models: json!({ JSON: "Unit", "$default": "Priced" }),
            content_type: Some("text/plain"),
            payload: r#"{"unit":"kg"}"#,
            status: 400,
            body: INVALID_BODY,
        },
        Row {
            case: "the exact entry refuses a payload the $default model would admit",
            path_part: "exact-refuses",
            validates_body: true,
            models: json!({ JSON: "Unit", "$default": "Priced" }),
            content_type: Some(JSON),
            payload: r#"{"price":10}"#,
            status: 400,
            body: INVALID_BODY,
        },
        Row {
            case: "a content type neither an entry nor $default keys is validated against \
                   nothing",
            path_part: "unkeyed",
            validates_body: true,
            models: json!({ JSON: "Unit" }),
            content_type: Some("text/plain"),
            payload: "plain words",
            status: 200,
            body: SERVED,
        },
        Row {
            case: "a method declaring no model at all validates nothing",
            path_part: "no-models",
            validates_body: true,
            models: json!({}),
            content_type: Some(JSON),
            payload: "plain words",
            status: 200,
            body: SERVED,
        },
        Row {
            case: "a validator that does not declare the body half ignores the $default model",
            path_part: "no-body-half",
            validates_body: false,
            models: json!({ "$default": "Priced" }),
            content_type: Some("text/plain"),
            payload: r#"{"price":999}"#,
            status: 200,
            body: SERVED,
        },
    ];

    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "request-model-default").await;
    create_model(&gateway, &api, "Priced", priced_schema()).await;
    create_model(&gateway, &api, "Unit", unit_schema()).await;
    let validates_body = create_validator(&gateway, &api, "body", true, false).await;
    let ignores_body = create_validator(&gateway, &api, "neither", false, false).await;

    // Every row's method is stood up BEFORE the one deployment, so the stage serves them all
    // and the two halves of each row read one set of records.
    let mut resources: Vec<String> = Vec::with_capacity(rows.len());
    for row in rows {
        let validator = if row.validates_body {
            &validates_body
        } else {
            &ignores_body
        };
        resources.push(validated_route(&gateway, &api, &root, row, validator).await);
    }
    deploy(&gateway, &api, STAGE).await;

    for (row, resource) in rows.iter().zip(&resources) {
        let case = row.case;
        let mut headers = json!({});
        if let Some(content_type) = row.content_type {
            headers["Content-Type"] = json!(content_type);
        }
        let simulated = test_invoke(
            &gateway,
            &api,
            resource,
            "POST",
            json!({
                "pathWithQueryString": format!("/{}", row.path_part),
                "headers": headers,
                "body": row.payload,
            }),
        )
        .await;
        assert_eq!(
            simulated.http_status, 200,
            "case {case:?}: expected TestInvokeMethod itself to answer 200, got {} with {:?}",
            simulated.http_status, simulated.body
        );
        assert_eq!(
            simulated.status(),
            i64::from(row.status),
            "case {case:?}: expected the simulated status {}, got {} with {:?}",
            row.status,
            simulated.status(),
            simulated.simulated_body()
        );
        assert_eq!(
            simulated.simulated_body(),
            row.body,
            "case {case:?}: expected the simulated body {:?}, got {:?}",
            row.body,
            simulated.simulated_body()
        );

        // The same records off the wire: one validator, so the deployed stage answers what the
        // simulation reported.
        let wire: Vec<(&str, &str)> = row
            .content_type
            .map(|content_type| vec![("content-type", content_type)])
            .unwrap_or_default();
        let answered = invoke_bytes(
            &gateway,
            &api,
            "POST",
            &format!("/{STAGE}/{}", row.path_part),
            &wire,
            Bytes::from(row.payload.to_owned()),
        )
        .await;
        assert_eq!(
            answered.status, row.status,
            "case {case:?}: expected the deployed stage to answer {}, got {} with {:?}",
            row.status,
            answered.status,
            answered.text()
        );
        assert_eq!(
            answered.text(),
            row.body,
            "case {case:?}: expected the deployed stage's body {:?}, got {:?}",
            row.body,
            answered.text()
        );
    }
}

/// The steps an execution log states only for a call whose INTEGRATION was performed: what
/// crossed the integration's two transformation points, and the execution it completed.
const INTEGRATION_STEPS: &[&str] = &[
    "Endpoint request body after transformations",
    "Endpoint response body before transformations",
    "Successfully completed execution",
];

#[tokio::test]
async fn a_simulated_invocation_the_default_model_refuses_never_reaches_the_integration() {
    // The rows differ along the content type the simulated request declares and the way its
    // payload fails the model the `$default` entry resolves to.
    let rows: &[(&str, &str, Option<&str>, &str)] = &[
        (
            "a JSON body past the model's bound",
            "over-bound",
            Some(JSON),
            r#"{"price":999}"#,
        ),
        (
            "a text/plain body past the model's bound",
            "plain-over-bound",
            Some("text/plain"),
            r#"{"price":999}"#,
        ),
        (
            "a body missing the property the model requires",
            "absent-property",
            Some(JSON),
            r#"{"unit":"kg"}"#,
        ),
        (
            "a body that is no JSON document at all",
            "not-json",
            None,
            "plain words",
        ),
    ];

    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "default-model-short-circuit").await;
    create_model(&gateway, &api, "Priced", priced_schema()).await;
    let validator = create_validator(&gateway, &api, "body", true, false).await;

    for (case, path_part, content_type, payload) in rows {
        let row = Row {
            case,
            path_part,
            validates_body: true,
            models: json!({ "$default": "Priced" }),
            content_type: *content_type,
            payload,
            status: 400,
            body: INVALID_BODY,
        };
        let resource = validated_route(&gateway, &api, &root, &row, &validator).await;
        let mut headers = json!({});
        if let Some(content_type) = content_type {
            headers["Content-Type"] = json!(content_type);
        }
        let simulated = test_invoke(
            &gateway,
            &api,
            &resource,
            "POST",
            json!({
                "pathWithQueryString": format!("/{path_part}"),
                "headers": headers,
                "body": payload,
            }),
        )
        .await;
        assert_eq!(
            simulated.status(),
            400,
            "case {case:?}: expected the refusal's status 400, got {} with {:?}",
            simulated.status(),
            simulated.simulated_body()
        );
        assert_eq!(
            simulated.simulated_body(),
            INVALID_BODY,
            "case {case:?}: expected the refusal's body {INVALID_BODY:?}, got {:?}",
            simulated.simulated_body()
        );
        let log = simulated
            .body
            .get("log")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        // The validator's own finding IS stated, so the log says what refused the call…
        assert!(
            log.contains("Request body does not match model schema for content type"),
            "case {case:?}: expected the validator's finding in the log, got {log:?}"
        );
        // …and no step of an integration call is, because none was made.
        for step in INTEGRATION_STEPS {
            assert!(
                !log.contains(step),
                "case {case:?}: expected no {step:?} step in the log of a refused call, got \
                 {log:?}"
            );
        }
        assert!(
            !log.contains(SERVED),
            "case {case:?}: expected nothing the integration answers in the log of a refused \
             call, got {log:?}"
        );
        assert!(
            log.contains("Method completed with status: 400"),
            "case {case:?}: expected the refused status in the log, got {log:?}"
        );
    }
}
