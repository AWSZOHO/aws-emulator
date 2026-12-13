// SPDX-License-Identifier: CC0-1.0

//! That the gateway-response rendering a deployed stage serves comes from the customization
//! the API HOLDS, read back through `GetGatewayResponse` before the call is made.
//!
//! THE RULE UNDER TEST: a `PutGatewayResponse` customization is persisted, reported member for
//! member by the read, and is what the stage renders the refusal from — so the bytes a client
//! sees are the stored template's rendering and not an echo of the request that stored it, and
//! they are that rendering and nothing after it, with the `Content-Length` the answer announces
//! equal to its byte length.
//!
//! The FRAMING of every other refusal class and template form — the two serializations of a
//! default body, the class the gateway sets no error message for, and a template whose own text
//! ends with a line terminator — is the table in the sibling
//! [`crate::gateway_response_wire_rendering`] suite, which owns what the edge SENDS for a
//! refused request; this case is the state half: the customization is round-tripped before it
//! is served.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::gateway_response::{get_gateway_response, put_gateway_response};
use crate::gateway_response_wire_rendering::{gated_route, STAGE};
use crate::rest_api_lifecycle::{create_api, Gateway};
use crate::stage_edge_admission::invoke_bytes;
use crate::stage_internal_error_class::{IDENTITY_HEADER, IDENTITY_VALUE};

/// The media type the customization is stored under and the stage renders from.
const JSON: &str = "application/json";

/// The response type a call its authorizer produced no decision for is answered through.
const AUTHORIZER_CONFIGURATION_ERROR: &str = "AUTHORIZER_CONFIGURATION_ERROR";

#[tokio::test]
async fn the_customization_a_served_refusal_renders_is_the_one_the_api_holds() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "served-refusal-from-stored-state").await;
    gated_route(&gateway, &api, &root, "token-gate", "TOKEN").await;

    let template = "{\"m\":$context.error.messageString}";
    let stored = put_gateway_response(
        &gateway,
        &api,
        AUTHORIZER_CONFIGURATION_ERROR,
        json!({ "responseTemplates": { JSON: template } }),
    )
    .await;
    assert_eq!(
        stored.status, 201,
        "case PutGatewayResponse: expected 201, got {} with {:?}",
        stored.status, stored.body
    );
    let read = get_gateway_response(&gateway, &api, AUTHORIZER_CONFIGURATION_ERROR).await;
    assert_eq!(
        read.status, 200,
        "case GetGatewayResponse: expected 200, got {} with {:?}",
        read.status, read.body
    );
    assert_eq!(
        read.body
            .get("responseTemplates")
            .and_then(|templates| templates.get(JSON))
            .and_then(Value::as_str),
        Some(template),
        "case GetGatewayResponse: expected the stored template {template:?}, got {:?}",
        read.body
    );

    crate::execute_api_data_plane::deploy(&gateway, &api, STAGE).await;
    let answered = invoke_bytes(
        &gateway,
        &api,
        "GET",
        &format!("/{STAGE}/token-gate"),
        &[(IDENTITY_HEADER, IDENTITY_VALUE)],
        Bytes::new(),
    )
    .await;
    let expected = "{\"m\":null}";
    assert_eq!(
        answered.status, 500,
        "case \"the stored template, rendered on the wire\": expected 500, got {} with {:?}",
        answered.status,
        answered.text()
    );
    assert_eq!(
        answered.body,
        expected.as_bytes(),
        "case \"the stored template, rendered on the wire\": expected the body {expected:?} byte \
         for byte, got {:?}",
        answered.text()
    );
    assert_eq!(
        answered.header("content-length"),
        Some(expected.len().to_string().as_str()),
        "case \"the stored template, rendered on the wire\": expected the announced length {}, \
         got {:?}",
        expected.len(),
        answered.header("content-length")
    );
}
