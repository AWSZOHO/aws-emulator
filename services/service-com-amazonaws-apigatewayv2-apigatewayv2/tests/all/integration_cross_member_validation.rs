// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the CROSS-MEMBER rules an integration's configuration has to
//! satisfy: the rules that are about how two members of one `CreateIntegration` stand to each
//! other rather than about either member's own shape.
//!
//! Five rules, each asserted over a table of requests rather than over one:
//!
//! * **A `ConnectionId` belongs to a PRIVATE connection and to no other.** "The ID of the VPC
//!   link for a private integration" (`CreateIntegration$ConnectionId`) is what a `VPC_LINK`
//!   connection connects through, so a connection of any other type has no link to name: an id
//!   declared beside one is refused, and a private connection declaring none is refused too.
//! * **An integration that CALLS an HTTP endpoint states the method it calls it with.** Both
//!   types that name "an HTTP endpoint" (`CreateIntegration$IntegrationType`, for `HTTP` and
//!   `HTTP_PROXY`) reach it by a method and a URL together, while every other type's method is
//!   the service's (Lambda's own Invoke action) or belongs to the action its subtype or URI
//!   names.
//! * **A parameter mapping's KEY names an operation of its own leg's language.** "The key
//!   should follow the pattern &lt;action&gt;:&lt;header|querystring|path&gt;.&lt;location&gt;
//!   where action can be append, overwrite or remove" (`CreateIntegration$RequestParameters`)
//!   against "the key must match pattern &lt;action&gt;:&lt;header&gt;.&lt;location&gt; or
//!   overwrite.statuscode" (`CreateIntegration$ResponseParameters`), and a mapping that
//!   replaces a response's status names a status to replace it with.
//! * **A subtype integration names an action API Gateway performs, and the ROLE it performs it
//!   as.** An `IntegrationSubtype` "Specifies the AWS service action to invoke" and
//!   `CredentialsArn` names "an IAM Role for API Gateway to assume".
//! * **A `TlsConfig` belongs to a PRIVATE integration.** "The TLS configuration for a private
//!   integration" (`CreateIntegration$TlsConfig`) states the server name verified at the
//!   endpoint behind a VPC link, so an integration over the public internet keeps none and no
//!   later read reports one.
//!
//! Every refused row is also checked to have stored NOTHING: the api holds exactly the
//! integrations its accepted rows created, which is what makes a refusal a refusal.

use serde_json::{json, Value};
use service_com_amazonaws_apigatewayv2_apigatewayv2::ops::types::INTEGRATION_TYPE_VALUES;
use service_com_amazonaws_apigatewayv2_apigatewayv2::state::integration_subtype::FIRST_CLASS_SUBTYPES;
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// The VPC-links collection (`CreateVpcLink`'s modelled `POST /v2/vpclinks`).
const VPC_LINKS: &str = "/v2/vpclinks";

/// The role a subtype integration's action is invoked as. Any well-formed role ARN does: what
/// the rule turns on is that the member names one at all.
const ROLE: &str = "arn:aws:iam::000000000000:role/apigw";

/// Create one api of `protocol_type` and answer its `ApiId`.
async fn api_of(emulator: &MultiServiceRouter, case: &str, name: &str, protocol_type: &str) -> String {
    let mut request = json!({ "name": name, "protocolType": protocol_type });
    if protocol_type == "WEBSOCKET" {
        // "This property is required for WebSocket APIs"
        // (`CreateApi$RouteSelectionExpression`).
        request["routeSelectionExpression"] = json!("$request.body.action");
    }
    let (status, created) = call(emulator, "POST", "/v2/apis", Some(request)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// Create one VPC link and answer the `VpcLinkId` the service minted, which is what a private
/// integration's `ConnectionId` has to name.
async fn vpc_link(emulator: &MultiServiceRouter, case: &str) -> String {
    let (status, created) = call(
        emulator,
        "POST",
        VPC_LINKS,
        Some(json!({ "name": "cross-member-links", "subnetIds": ["subnet-0a1b2c3d"] })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateVpcLink, got {status} {created}"
    );
    as_str(&created, "vpcLinkId")
}

/// An endpoint a VPC link can deliver to: an Application Load Balancer listener of this
/// emulator's own account, which is what a private integration's `IntegrationUri` names
/// (`Integration$IntegrationUri`).
fn private_endpoint() -> String {
    ::engine::emulator_arn(
        "elasticloadbalancing",
        "us-west-2",
        "listener/app/web/0123456789abcdef/0123456789abcdef",
    )
}

/// Send one `CreateIntegration` and answer `(status, body)`.
async fn create_integration(
    emulator: &MultiServiceRouter,
    api_id: &str,
    request: Value,
) -> (u16, Value) {
    call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/integrations"),
        Some(request),
    )
    .await
}

/// How many integrations `api_id` holds.
async fn held(emulator: &MultiServiceRouter, case: &str, api_id: &str) -> usize {
    let (status, listed) = call(
        emulator,
        "GET",
        &format!("/v2/apis/{api_id}/integrations"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetIntegrations, got {status} {listed}"
    );
    listed["items"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_else(|| panic!("case {case:?}: expected GetIntegrations to report items"))
}

/// Assert one refusal: 400, the modelled error, and the exact sentence.
fn assert_refused(case: &str, expected: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from CreateIntegration, got {status} {body}"
    );
    assert_eq!(
        error_code(body),
        "BadRequestException",
        "case {case:?}: expected BadRequestException, got {body}"
    );
    assert_eq!(
        as_str(body, "message"),
        expected,
        "case {case:?}: expected {expected:?}, got {body}"
    );
}

/// RULE: a `ConnectionId` configures the VPC link a PRIVATE connection connects through, so a
/// connection of any other type is refused one, and a private connection naming none is refused
/// too — and neither refusal stores anything.
#[tokio::test]
async fn a_connection_id_is_held_by_a_private_connection_and_by_no_other() {
    let emulator = emulator();
    let api_id = api_of(&emulator, "the api", "connection-pairs", "HTTP").await;
    let link = vpc_link(&emulator, "the link a private connection names").await;
    let listener = private_endpoint();

    /// One row: the connection the request declares, the endpoint it names, and the refusal
    /// that pair earns — `None` for a pair the service stores.
    struct Row {
        case: &'static str,
        connection_type: Option<&'static str>,
        names_link: bool,
        uri: String,
        refused_with: Option<String>,
    }
    let rows = vec![
        Row {
            case: "the public internet naming a link, the recorded case",
            connection_type: Some("INTERNET"),
            names_link: true,
            uri: "https://example.com/upstream".to_string(),
            refused_with: Some(
                "INTERNET ConnectionType does not support connection ids.".to_string(),
            ),
        },
        Row {
            case: "a request naming a link and no connection type at all, which defaults to \
                   the public internet",
            connection_type: None,
            names_link: true,
            uri: "https://example.com/upstream".to_string(),
            refused_with: Some(
                "INTERNET ConnectionType does not support connection ids.".to_string(),
            ),
        },
        Row {
            case: "a private connection naming no link",
            connection_type: Some("VPC_LINK"),
            names_link: false,
            uri: listener.clone(),
            refused_with: Some(
                "ConnectionId must be set to vpcLinkId for ConnectionType VPC_LINK".to_string(),
            ),
        },
        Row {
            case: "a private connection over the link the account holds",
            connection_type: Some("VPC_LINK"),
            names_link: true,
            uri: listener.clone(),
            refused_with: None,
        },
        Row {
            case: "the public internet naming no link",
            connection_type: Some("INTERNET"),
            names_link: false,
            uri: "https://example.com/upstream".to_string(),
            refused_with: None,
        },
        Row {
            case: "a request naming neither member",
            connection_type: None,
            names_link: false,
            uri: "https://example.com/upstream".to_string(),
            refused_with: None,
        },
    ];

    let mut stored = 0usize;
    for row in &rows {
        let mut request = json!({
            "integrationType": "HTTP_PROXY",
            "integrationUri": row.uri,
            "integrationMethod": "ANY",
            "payloadFormatVersion": "1.0"
        });
        if let Some(connection_type) = row.connection_type {
            request["connectionType"] = json!(connection_type);
        }
        if row.names_link {
            request["connectionId"] = json!(link);
        }
        let (status, body) = create_integration(&emulator, &api_id, request).await;
        match &row.refused_with {
            Some(expected) => assert_refused(row.case, expected, status, &body),
            None => {
                assert_eq!(
                    status, 201,
                    "case {:?}: expected 201 from CreateIntegration, got {status} {body}",
                    row.case
                );
                stored += 1;
            }
        }
        assert_eq!(
            held(&emulator, row.case, &api_id).await,
            stored,
            "case {:?}: the api must hold exactly the integrations its accepted creates made",
            row.case
        );
    }
}

/// RULE: an integration that CALLS an HTTP endpoint states the method it calls it with, and
/// every other integration type's method is the service's or its action's — so the same request
/// without a method is created for one type and refused for another, naming the type it
/// refused.
#[tokio::test]
async fn an_integration_that_calls_an_http_endpoint_states_the_method() {
    let emulator = emulator();
    // A WebSocket api supports every value of the modelled enum, so one api carries the whole
    // table and the rows differ only along the integration TYPE.
    let api_id = api_of(&emulator, "the api", "integration-methods", "WEBSOCKET").await;

    let mut held_count = 0usize;
    for integration_type in INTEGRATION_TYPE_VALUES {
        let calls_an_endpoint = matches!(*integration_type, "HTTP" | "HTTP_PROXY");
        let mut request = json!({ "integrationType": integration_type });
        match *integration_type {
            // "MOCK: for integrating the route or method request with API Gateway as a
            // 'loopback' endpoint without invoking any backend", so it names no endpoint.
            "MOCK" => {}
            // The two that integrate "with an AWS service action" name the resource that
            // action runs on, so their URI is an ARN (`Integration$IntegrationUri`).
            "AWS" | "AWS_PROXY" => {
                request["integrationUri"] =
                    json!("arn:aws:lambda:eu-west-1:000000000000:function:handler");
            }
            _ => request["integrationUri"] = json!("https://example.com/upstream"),
        }

        // Without a method: refused for exactly the two types that call an endpoint, in the
        // sentence that names the type as the service spells it there.
        let (status, body) = create_integration(&emulator, &api_id, request.clone()).await;
        if calls_an_endpoint {
            let expected = format!(
                "HttpMethod parameter method must be specified for integrationType {}",
                integration_type.replace('_', "")
            );
            assert_refused(integration_type, &expected, status, &body);
            // A method that is only whitespace states none either.
            let mut blank = request.clone();
            blank["integrationMethod"] = json!("  ");
            let (status, body) = create_integration(&emulator, &api_id, blank).await;
            assert_refused(
                &format!("{integration_type} with a blank method"),
                &expected,
                status,
                &body,
            );
        } else {
            assert_eq!(
                status, 201,
                "case {integration_type:?}: a type whose method is not the request's must be \
                 created without one, got {status} {body}"
            );
            held_count += 1;
        }
        assert_eq!(
            held(&emulator, integration_type, &api_id).await,
            held_count,
            "case {integration_type:?}: a refused create must store nothing"
        );

        // And WITH a method every type is created, so the refusal is about the missing member
        // and not about the type.
        let mut with_method = request;
        with_method["integrationMethod"] = json!("GET");
        let (status, body) = create_integration(&emulator, &api_id, with_method).await;
        assert_eq!(
            status, 201,
            "case {integration_type:?}: expected 201 once the method is named, got {status} \
             {body}"
        );
        assert_eq!(
            as_str(&body, "integrationMethod"),
            "GET",
            "case {integration_type:?}: expected the method as sent, got {body}"
        );
        held_count += 1;
    }
}

/// RULE: a parameter mapping's key names an action out of the language's three on a part of the
/// message that leg carries — the call's headers, query string and path, and the answer's
/// headers and status — and a key naming anything else is refused as the destination it is,
/// naming the leg it was written for.
#[tokio::test]
async fn a_parameter_mapping_key_names_an_operation_of_its_own_legs_language() {
    let emulator = emulator();
    let api_id = api_of(&emulator, "the api", "mapping-keys", "HTTP").await;

    // The REQUEST leg: each published action on each operand the call carries, beside keys the
    // language does not define — an action outside the three, the response leg's own operand,
    // a part of the message no mapping reaches, and a key stating no action at all.
    let request_rows: &[(&str, bool)] = &[
        ("append:header.x-trace", true),
        ("overwrite:header.x-trace", true),
        ("remove:header.x-trace", true),
        ("append:querystring.page", true),
        ("overwrite:querystring.page", true),
        ("remove:querystring.page", true),
        ("overwrite:path", true),
        // The casing of the action and the operand is the key's own spelling.
        ("OVERWRITE:HEADER.x-trace", true),
        ("badaction:header.x", false),
        ("rename:header.x-order-source", false),
        ("overwrite:body", false),
        ("overwrite:statuscode", false),
        ("append:path", false),
        ("overwrite:cookie.session", false),
        ("header.x-trace", false),
        ("overwrite:header.", false),
    ];
    for (key, accepted) in request_rows {
        let request = json!({
            "integrationType": "HTTP_PROXY",
            "integrationUri": "https://example.com/upstream",
            "integrationMethod": "ANY",
            "payloadFormatVersion": "1.0",
            "requestParameters": { *key: "'a-value'" }
        });
        let (status, body) = create_integration(&emulator, &api_id, request).await;
        if *accepted {
            assert_eq!(
                status, 201,
                "case {key:?}: expected 201 from CreateIntegration, got {status} {body}"
            );
        } else {
            let expected =
                format!("Invalid mapping expression specified: Validation Result: warnings : [], errors : [Invalid Request Actioned Parameter destination specified: {key}]");
            assert_refused(key, &expected, status, &body);
        }
    }

    // The RESPONSE leg: the headers it carries and the status it is, beside the call's own
    // operands and the actions the status does not take.
    let response_rows: &[(&str, &str, bool)] = &[
        ("append:header.x", "'y'", true),
        ("overwrite:header.x", "'y'", true),
        ("remove:header.x", "''", true),
        ("overwrite:statuscode", "201", true),
        ("overwrite:body", "'degraded'", false),
        ("badaction:header.x", "'y'", false),
        ("overwrite:querystring.page", "'2'", false),
        ("overwrite:path", "'/elsewhere'", false),
        ("append:statuscode", "201", false),
    ];
    for (key, value, accepted) in response_rows {
        let request = json!({
            "integrationType": "HTTP_PROXY",
            "integrationUri": "https://example.com/upstream",
            "integrationMethod": "ANY",
            "payloadFormatVersion": "1.0",
            "responseParameters": { "500": { *key: *value } }
        });
        let (status, body) = create_integration(&emulator, &api_id, request).await;
        if *accepted {
            assert_eq!(
                status, 201,
                "case {key:?}: expected 201 from CreateIntegration, got {status} {body}"
            );
        } else {
            let expected =
                format!("Invalid mapping expression specified: Validation Result: warnings : [], errors : [Invalid Response Actioned Parameter destination specified: {key}]");
            assert_refused(key, &expected, status, &body);
        }
    }
}

/// RULE: a mapping that replaces a response's status names a status to replace it with — a
/// value of the range a response carries, or an expression resolved at invoke time — and a
/// value that is no status is refused, echoed as the request wrote it.
#[tokio::test]
async fn a_mapping_that_overwrites_the_status_names_a_status() {
    let emulator = emulator();
    let api_id = api_of(&emulator, "the api", "mapped-status", "HTTP").await;

    // The rows span what the rule generalises over: each published bound of the window
    // (`Integration$ResponseParameters`: "a valid HTTP status code within the range of
    // 200-599") and one past it on either side, the static form this language spells a value
    // in, a value resolved at runtime, and the forms that are no three-digit status at all.
    let rows: &[(&str, bool)] = &[
        ("200", true),
        ("599", true),
        ("404", true),
        ("'202'", true),
        ("$response.header.x-status", true),
        ("199", false),
        ("600", false),
        ("abc", false),
        ("20", false),
        ("2000", false),
        ("-200", false),
    ];
    for (value, accepted) in rows {
        let request = json!({
            "integrationType": "HTTP_PROXY",
            "integrationUri": "https://example.com/upstream",
            "integrationMethod": "ANY",
            "payloadFormatVersion": "1.0",
            "responseParameters": { "500": { "overwrite:statuscode": *value } }
        });
        let (status, body) = create_integration(&emulator, &api_id, request).await;
        if *accepted {
            assert_eq!(
                status, 201,
                "case {value:?}: expected 201 from CreateIntegration, got {status} {body}"
            );
        } else {
            let expected = format!(
                "Invalid mapping expression specified: Validation Result: warnings : [], \
                 errors : [Invalid StatusCode Provided: {value}]"
            );
            assert_refused(value, &expected, status, &body);
        }
    }
}

/// RULE: an `IntegrationSubtype` names one action API Gateway performs and the integration
/// states the ROLE it performs it as, so every catalogued action is created with a role and
/// refused without one — and a value naming another operation is refused as that operation.
#[tokio::test]
async fn a_subtype_integration_names_a_performed_action_and_the_role_it_runs_as() {
    let emulator = emulator();
    let api_id = api_of(&emulator, "the api", "subtype-roles", "HTTP").await;

    let mut stored = 0usize;
    for subtype in FIRST_CLASS_SUBTYPES {
        // The arguments the action requires, which the write holds a subtype integration to
        // whatever else the request names.
        let parameters: serde_json::Map<String, Value> = subtype
            .required_parameters
            .iter()
            .map(|parameter| ((*parameter).to_string(), json!("$request.body.value")))
            .collect();
        let integration = json!({
            "integrationType": "AWS_PROXY",
            "integrationSubtype": subtype.name,
            "payloadFormatVersion": "1.0",
            "requestParameters": Value::Object(parameters.clone())
        });

        let (status, body) = create_integration(&emulator, &api_id, integration.clone()).await;
        assert_refused(
            subtype.name,
            &format!(
                "Role ARN must be specified for AWS integration configuration with Subtype: {}",
                subtype.name
            ),
            status,
            &body,
        );
        assert_eq!(
            held(&emulator, subtype.name, &api_id).await,
            stored,
            "case {:?}: a subtype integration naming no role must store nothing",
            subtype.name
        );

        let mut with_role = integration;
        with_role["credentialsArn"] = json!(ROLE);
        let (status, body) = create_integration(&emulator, &api_id, with_role).await;
        assert_eq!(
            status, 201,
            "case {:?}: expected 201 once the role is named, got {status} {body}",
            subtype.name
        );
        assert_eq!(
            as_str(&body, "credentialsArn"),
            ROLE,
            "case {:?}: expected the role as sent, got {body}",
            subtype.name
        );
        stored += 1;
    }

    // A value naming an action outside the set API Gateway performs is refused as the
    // operation it named, whatever else the request carries.
    for subtype in ["S3-PutObject", "SQS-SendMessages", "not-an-action"] {
        let (status, body) = create_integration(
            &emulator,
            &api_id,
            json!({
                "integrationType": "AWS_PROXY",
                "integrationSubtype": subtype,
                "payloadFormatVersion": "1.0",
                "credentialsArn": ROLE
            }),
        )
        .await;
        assert_refused(
            subtype,
            &format!("Operation: {subtype} is not supported."),
            status,
            &body,
        );
        assert_eq!(
            held(&emulator, subtype, &api_id).await,
            stored,
            "case {subtype:?}: a refused create must store nothing"
        );
    }
}

/// RULE: a `TlsConfig` states the server name verified at the endpoint behind a VPC link, so a
/// PRIVATE integration keeps one and an integration over the public internet keeps none —
/// whether the configuration arrived on the create or on a later patch, and whichever reader
/// reports the integration afterwards.
#[tokio::test]
async fn a_tls_configuration_is_kept_by_a_private_integration_and_by_no_other() {
    let emulator = emulator();
    let api_id = api_of(&emulator, "the api", "tls-config", "HTTP").await;
    let link = vpc_link(&emulator, "the link the private integration connects through").await;
    let config = json!({ "serverNameToVerify": "upstream.example.com" });

    for (case, private) in [("a private integration", true), ("the public internet", false)] {
        let mut request = json!({
            "integrationType": "HTTP_PROXY",
            "integrationMethod": "ANY",
            "payloadFormatVersion": "1.0",
            "tlsConfig": config.clone()
        });
        if private {
            request["connectionType"] = json!("VPC_LINK");
            request["connectionId"] = json!(link);
            request["integrationUri"] = json!(private_endpoint());
        } else {
            request["integrationUri"] = json!("https://example.com/upstream");
        }
        let (status, created) = create_integration(&emulator, &api_id, request).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateIntegration, got {status} {created}"
        );
        let expected = private.then(|| config.clone());
        assert_eq!(
            created.get("tlsConfig").cloned(),
            expected,
            "case {case:?}: expected the create to report tlsConfig {expected:?}, got {created}"
        );

        // And what a later read reports is what the record holds.
        let uri = format!(
            "/v2/apis/{api_id}/integrations/{}",
            as_str(&created, "integrationId")
        );
        let (status, read) = call(&emulator, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetIntegration, got {status} {read}"
        );
        assert_eq!(
            read.get("tlsConfig").cloned(),
            expected,
            "case {case:?}: expected GetIntegration to report tlsConfig {expected:?}, got {read}"
        );

        // A PATCH carrying the configuration is held to the same rule: the private
        // integration reports the patched server name and the public one still reports none.
        let patched_name = json!({ "serverNameToVerify": "patched.example.com" });
        let (status, patched) = call(
            &emulator,
            "PATCH",
            &uri,
            Some(json!({ "tlsConfig": patched_name.clone() })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from UpdateIntegration, got {status} {patched}"
        );
        let expected = private.then(|| patched_name.clone());
        assert_eq!(
            patched.get("tlsConfig").cloned(),
            expected,
            "case {case:?}: expected the patch to report tlsConfig {expected:?}, got {patched}"
        );
        let (_, read) = call(&emulator, "GET", &uri, None).await;
        assert_eq!(
            read.get("tlsConfig").cloned(),
            expected,
            "case {case:?}: expected the patched record to report tlsConfig {expected:?}, got \
             {read}"
        );
    }
}
