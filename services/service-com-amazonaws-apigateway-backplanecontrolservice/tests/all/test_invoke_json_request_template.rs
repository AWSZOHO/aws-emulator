// SPDX-License-Identifier: CC0-1.0

//! Which integration REQUEST TEMPLATE a simulated invocation selects.
//!
//! The rule these cases assert, over a set of inputs rather than one recorded call:
//!
//! > `TestInvokeMethod` maps the integration request with the integration's
//! > `application/json` `requestTemplates` entry whatever `Content-Type` the simulated
//! > request declares, so one method's simulated call reports the same mapping — and so the
//! > same status and body — for every content type a caller tests it with; a request that
//! > arrives at a DEPLOYED stage still selects the entry keying its own content type.
//!
//! The rows differ along what the rule generalises over: the content type the simulated
//! request declares (the JSON one, another type the integration keys a template for, one it
//! keys none for, a JSON one carrying a parameter, none at all) and whether the integration
//! keys a JSON template at all — and the status and body each template produces differ, so
//! which one was applied is readable off the answer alone.
//!
//! Every case drives the real wire path — a `restJson1` request through the multi-service
//! router into the mounted service — through the crate's one wire-test harness ([`Gateway`]).

use bytes::Bytes;
use serde_json::json;

use crate::execute_api_data_plane::{
    deploy, integration_response, method_response, put_integration, put_method,
};
use crate::rest_api_lifecycle::{create_api, resource_under, Gateway};
use crate::stage_edge_admission::invoke_bytes;
use crate::test_invoke_method::test_invoke;

/// The stage the deployed half of each rule is invoked at.
const STAGE: &str = "pinned";

/// The media type the integration's selected-for-a-simulation template is keyed by.
const JSON: &str = "application/json";

/// The bodies the three integration responses render, one per status the request templates
/// name: which template was applied decides the status, and the status decides the body.
const VIA_JSON: &str = r#"{"via":"json"}"#;
const VIA_PLAIN: &str = r#"{"via":"plain"}"#;
const VIA_XML: &str = r#"{"via":"xml"}"#;

/// A `POST` method on a fresh resource whose `MOCK` integration carries `templates`, with one
/// integration response per status those templates name.
async fn mapped_route(
    gateway: &Gateway,
    api: &str,
    root: &str,
    path_part: &str,
    templates: serde_json::Value,
) -> String {
    let resource = resource_under(gateway, api, root, path_part).await;
    put_method(
        gateway,
        api,
        &resource,
        "POST",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    put_integration(
        gateway,
        api,
        &resource,
        "POST",
        json!({ "type": "MOCK", "requestTemplates": templates }),
    )
    .await;
    for (status, body) in [("200", VIA_JSON), ("202", VIA_PLAIN), ("203", VIA_XML)] {
        method_response(gateway, api, &resource, "POST", status, json!({})).await;
        integration_response(
            gateway,
            api,
            &resource,
            "POST",
            status,
            json!({ "responseTemplates": { JSON: body } }),
        )
        .await;
    }
    resource
}

/// The three templates a method below carries: one per content type, each naming a different
/// status, so the answer names the template that was applied.
fn every_template() -> serde_json::Value {
    json!({
        JSON: r#"{"statusCode": 200}"#,
        "text/plain": r#"{"statusCode": 202}"#,
        "application/xml": r#"{"statusCode": 203}"#,
    })
}

#[tokio::test]
async fn a_simulated_invocation_applies_the_json_request_template_whatever_it_declares() {
    // `(case, the Content-Type the simulated request declares)`: every row must answer the
    // JSON template's own status and body.
    let rows: &[(&str, Option<&str>)] = &[
        ("the JSON content type itself", Some(JSON)),
        ("a content type the integration keys another template for", Some("text/plain")),
        ("another content type the integration keys a template for", Some("application/xml")),
        ("a content type the integration keys no template for", Some("text/csv")),
        ("the JSON content type carrying a parameter", Some("application/json; charset=utf-8")),
        ("no content type at all", None),
    ];

    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "simulated-template-selection").await;
    let resource = mapped_route(&gateway, &api, &root, "orders", every_template()).await;

    for (case, content_type) in rows {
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
                "pathWithQueryString": "/orders",
                "headers": headers,
                "body": r#"{"id":"a1"}"#,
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
            200,
            "case {case:?}: expected the application/json template's status 200, got {} with \
             {:?}",
            simulated.status(),
            simulated.simulated_body()
        );
        assert_eq!(
            simulated.simulated_body(),
            VIA_JSON,
            "case {case:?}: expected the application/json template's body {VIA_JSON:?}, got {:?}",
            simulated.simulated_body()
        );
    }
}

#[tokio::test]
async fn a_simulated_invocation_of_a_method_keying_no_json_template_maps_nothing() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "simulated-no-json-template").await;
    let resource = mapped_route(
        &gateway,
        &api,
        &root,
        "plain-only",
        json!({ "text/plain": r#"{"statusCode": 202}"# }),
    )
    .await;

    // The integration keys a template for the very content type the request declares, and a
    // SIMULATED call still selects by the JSON one: no template maps the call, so the body
    // passes through unmapped and the answer is the integration's default response rather
    // than the text/plain template's 202.
    let simulated = test_invoke(
        &gateway,
        &api,
        &resource,
        "POST",
        json!({
            "pathWithQueryString": "/plain-only",
            "headers": { "Content-Type": "text/plain" },
            "body": "plain words",
        }),
    )
    .await;
    assert_eq!(
        simulated.status(),
        200,
        "case a method keying no application/json template: expected the default integration \
         response's 200, got {} with {:?}",
        simulated.status(),
        simulated.simulated_body()
    );
    assert_eq!(
        simulated.simulated_body(),
        VIA_JSON,
        "case a method keying no application/json template: expected {VIA_JSON:?}, got {:?}",
        simulated.simulated_body()
    );
}

#[tokio::test]
async fn a_deployed_stage_applies_the_template_keying_the_requests_own_content_type() {
    // The same records off the wire: a request that ARRIVED selects the entry keying its own
    // content type, which is what makes the simulated selection its own rule rather than a
    // change to template selection everywhere.
    let rows: &[(&str, Option<&str>, u16, &str)] = &[
        ("the JSON content type", Some(JSON), 200, VIA_JSON),
        ("a text/plain request", Some("text/plain"), 202, VIA_PLAIN),
        ("an application/xml request", Some("application/xml"), 203, VIA_XML),
        ("a request declaring no content type", None, 200, VIA_JSON),
    ];

    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "deployed-template-selection").await;
    mapped_route(&gateway, &api, &root, "orders", every_template()).await;
    deploy(&gateway, &api, STAGE).await;

    for (case, content_type, status, body) in rows {
        let headers: Vec<(&str, &str)> = content_type
            .map(|content_type| vec![("content-type", content_type)])
            .unwrap_or_default();
        let answered = invoke_bytes(
            &gateway,
            &api,
            "POST",
            &format!("/{STAGE}/orders"),
            &headers,
            Bytes::from_static(b"{\"id\":\"a1\"}"),
        )
        .await;
        assert_eq!(
            answered.status, *status,
            "case {case:?}: expected the deployed stage to answer {status}, got {} with {:?}",
            answered.status,
            answered.text()
        );
        assert_eq!(
            answered.text(),
            *body,
            "case {case:?}: expected the deployed stage's body {body:?}, got {:?}",
            answered.text()
        );
    }
}
