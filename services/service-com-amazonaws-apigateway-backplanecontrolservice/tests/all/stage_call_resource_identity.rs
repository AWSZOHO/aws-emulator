// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH RESOURCE a deployed stage says answered a call: the
//! `$context.resourceId` and `$context.resourcePath` a mapping template of the call renders.
//!
//! RULE: a request a deployed stage routes is served by one `Resource` of the api, and the
//! call names it — `$context.resourceId` is "the identifier that API Gateway assigns to your
//! resource", the very id the control plane reported when the resource was created, and
//! `$context.resourcePath` is the path that resource is deployed under. Both are values of the
//! call, so a template that names either renders it rather than leaving the method unservable.
//!
//! Every case drives the real wire path — an HTTP request through the multi-service router
//! into the mounted service, on the api's own invoke host — with the control plane driven
//! through the same emulator ([`Gateway`]), so what is asserted is what a client of the
//! published invoke URL reads.
//!
//! The rows span what the rule generalises over: the SHAPE of the resource the request
//! matched — the ROOT resource every api is created with, a literal child, a nested path
//! carrying a path parameter, and a greedy `{proxy+}` — and the id is read back through
//! `GetResource`, so what the template rendered is compared against the record the control
//! plane reports rather than against a value written here. The same records are then
//! SIMULATED through `TestInvokeMethod`, which names the resource the caller addressed by the
//! same member.

use serde_json::{json, Value};

use crate::execute_api_data_plane::{
    deploy, integration_response, invoke, json_template, method_response, put_integration,
    put_method,
};
use crate::rest_api_lifecycle::{create_resource, create_api, string_member, Gateway};

/// The stage every case deploys to.
const STAGE: &str = "live";

/// The response template every method of this suite carries: the two `$context` values that
/// say WHICH resource of the api answered the call.
const IDENTITY_TEMPLATE: &str =
    r#"{"resourceId":"$context.resourceId","resourcePath":"$context.resourcePath"}"#;

/// One row: the resource chain created under the root, and the path a client then addresses.
struct Row {
    case: &'static str,
    /// The `pathPart` of each resource created under the root, outermost first; EMPTY for the
    /// row that serves the api's own root resource.
    parts: &'static [&'static str],
    /// The path WITHIN the stage the request addresses, which the deployed resource must
    /// match.
    request: &'static str,
}

/// `GetResource` for `resource`, which is what the id and the path rendered by the template
/// are compared against.
async fn get_resource(gateway: &Gateway, api: &str, resource: &str, case: &str) -> Value {
    let answer = gateway
        .call(
            "GET",
            &format!("/restapis/{api}/resources/{resource}"),
            None,
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200 from GetResource, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body
}

/// The JSON document `body` is, which every case's answer is.
fn document(body: &str, case: &str) -> Value {
    serde_json::from_str(body)
        .unwrap_or_else(|error| panic!("case {case}: expected a JSON body, got {body:?}: {error}"))
}

#[tokio::test]
async fn a_served_call_names_the_resource_of_the_api_that_answered_it() {
    let rows = [
        Row {
            case: "the api's own root resource",
            parts: &[],
            request: "",
        },
        Row {
            case: "a literal child of the root",
            parts: &["pets"],
            request: "/pets",
        },
        Row {
            case: "a nested path carrying a path parameter",
            parts: &["orders", "{orderId}", "lines"],
            request: "/orders/ord-417/lines",
        },
        Row {
            case: "a greedy parameter",
            parts: &["files", "{proxy+}"],
            request: "/files/a/b/c",
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let gateway = Gateway::new();
        let (api, root) = create_api(&gateway, &format!("resource-identity-{index}")).await;
        // The resource the method goes on: the last of the chain the row creates, or the
        // api's own root resource for the row that creates none.
        let mut resource = root.clone();
        for part in row.parts {
            let created = create_resource(&gateway, &api, &resource, part).await;
            resource = string_member(&created, "id", row.case);
        }
        put_method(
            &gateway,
            &api,
            &resource,
            "GET",
            json!({ "authorizationType": "NONE" }),
        )
        .await;
        put_integration(
            &gateway,
            &api,
            &resource,
            "GET",
            json!({
                "type": "MOCK",
                "requestTemplates": { "application/json": r#"{"statusCode": 200}"# },
            }),
        )
        .await;
        method_response(&gateway, &api, &resource, "GET", "200", json!({})).await;
        integration_response(
            &gateway,
            &api,
            &resource,
            "GET",
            "200",
            json!({ "responseTemplates": json_template(IDENTITY_TEMPLATE) }),
        )
        .await;
        deploy(&gateway, &api, STAGE).await;

        // What the CONTROL PLANE reports about that resource, which is what the call has to
        // name: its own id and the path it is deployed under.
        let reported = get_resource(&gateway, &api, &resource, row.case).await;
        let reported_id = string_member(&reported, "id", row.case);
        let reported_path = string_member(&reported, "path", row.case);

        let answered = invoke(
            &gateway,
            &api,
            "GET",
            &format!("/{STAGE}{}", row.request),
            &[],
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {:?}: expected the integration's own 200, got {} with {:?}",
            row.case, answered.status, answered.body
        );
        let served = document(&answered.body, row.case);
        assert_eq!(
            served["resourceId"],
            json!(reported_id),
            "case {:?}: expected the call to name the resource {reported_id:?} the control \
             plane reported, got {:?}",
            row.case,
            answered.body
        );
        assert_eq!(
            served["resourcePath"],
            json!(reported_path),
            "case {:?}: expected the call to name the path {reported_path:?} the control plane \
             reported, got {:?}",
            row.case,
            answered.body
        );

        // The SAME records, simulated through `TestInvokeMethod`: a simulated call addresses
        // the resource the caller named, so it names that resource by the same member.
        let simulated = gateway
            .call(
                "POST",
                &format!("/restapis/{api}/resources/{resource}/methods/GET"),
                Some(json!({ "pathWithQueryString": row.request })),
            )
            .await;
        assert_eq!(
            simulated.status, 200,
            "case {:?}: expected 200 from TestInvokeMethod, got {} with {:?}",
            row.case, simulated.status, simulated.body
        );
        let reported_body = simulated.body["body"].as_str().unwrap_or_default();
        let simulated_body = document(reported_body, row.case);
        assert_eq!(
            simulated_body["resourceId"],
            json!(reported_id),
            "case {:?}: expected the simulated call to name the resource {reported_id:?}, got \
             {reported_body:?}",
            row.case
        );
    }
}
