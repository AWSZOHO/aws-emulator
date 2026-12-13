// SPDX-License-Identifier: CC0-1.0

//! What a CloudFormation stack's `AWS::ApiGatewayV2::Api` PUBLISHES as its endpoint, and what an
//! `AWS::ApiGatewayV2::ApiGatewayManagedOverrides` beside it does to the resources API Gateway
//! manages for a quick-created api.
//!
//! Two rules, both needing CloudFormation and API Gateway v2 to agree, so the suite lives here
//! rather than in either crate.
//!
//! > **RULE 1 (the published endpoint).** The value an api publishes as its `ApiEndpoint` — "The
//! > URI of the API, of the form `{api-id}.execute-api.{region}.amazonaws.com`. The stage name is
//! > typically appended to this URI to form a complete path to a deployed API stage"
//! > (`Api$ApiEndpoint`) — names ONE api in its AUTHORITY and carries NO path: appending
//! > `/{stage}/{route}` to it is the whole invoke path, and the value is therefore usable wherever
//! > an ORIGIN is wanted. A stack's `Fn::GetAtt … ApiEndpoint` output is that same value, so a
//! > template that feeds one api's published endpoint to another api's `CorsConfiguration`
//! > deploys, and the api really answers a browser request from that origin with it.
//!
//! > **RULE 2 (the managed overrides).** The members an override declares for the stage, route and
//! > integration API Gateway manages for a quick-created api are written onto those resources, so
//! > the api SERVES what the template configured: the `AuthorizationType` the override states for
//! > the managed route decides whether an unsigned call to that route is admitted at all, at the
//! > address the api published.
//!
//! The rows differ along what each rule generalises over: for the first, which api publishes the
//! origin and which consumes it, and whether the origin is read from the stack's output or from
//! `GetApi`; for the second, which kind of managed resource the declaration overrides and which
//! member of it, and whether the call that reaches the overridden route carries a credential.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use crate::cloudformation_apigatewayv2_resources::{apigatewayv2, cloudformation, create_stack};
use crate::cloudformation_firehose_stream_stabilisation::wait_for_stack_status;
use crate::cloudformation_provisions_stack_resources::{outputs_of, xml_texts};

/// The statuses a stack that deployed everything it declared reports.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// The base URL this emulator is SERVED at, which is what makes it publish a dialable address for
/// an api's data plane at all. The address is never dialled here: the suite drives the data plane
/// in process, naming the published authority as a client of it does.
const SERVED_AT: &str = "https://127.0.0.1:9297";

/// The route path every invoke below asks for, under the `$default` stage — the stage that serves
/// an api's root, so the path carries no stage segment.
const ROUTE_PATH: &str = "/items";

/// The upstream every `HTTP_PROXY` integration below fronts, and the status that integration
/// answers: reaching it is what proves a request resolved all the way to the route.
const UPSTREAM: &str = "https://upstream.example.com/items";
const SERVED: u16 = 307;

/// What an api's endpoint answers a caller its route does not admit.
const FORBIDDEN: u16 = 403;

/// The emulator with the two services this suite exercises, SERVED at [`SERVED_AT`].
fn emulator() -> MultiServiceRouter {
    let mut router = crate::cloudformation_apigatewayv2_resources::build_router();
    router.set_url_base(
        EndpointUrl::parse(SERVED_AT).expect("the endpoint base is a URL this emulator serves"),
    );
    router
}

/// One request a CLIENT of a published api makes, dialled in process at the authority the api
/// published and carrying `headers` and no credential at all.
async fn invoked(
    router: &MultiServiceRouter,
    authority: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> (u16, Vec<(String, String)>, String) {
    let mut builder = http::Request::builder()
        .method("GET")
        .uri(format!("https://{authority}{path}"))
        .header("host", authority);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response = router
        .dispatch(builder.body(Bytes::new()).expect("a well-formed request"))
        .await;
    let (parts, body) = response.into_parts();
    let fields = parts
        .headers
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_ascii_lowercase(),
                String::from_utf8_lossy(value.as_bytes()).to_string(),
            )
        })
        .collect();
    (
        parts.status.as_u16(),
        fields,
        String::from_utf8_lossy(&body).to_string(),
    )
}

/// The value of one response field, or `None` where the answer carries none.
fn field(fields: &[(String, String)], name: &str) -> Option<String> {
    fields
        .iter()
        .find(|(held, _value)| held == name)
        .map(|(_held, value)| value.clone())
}

/// Wait for `stack` to report `wanted`, naming the resource failures it recorded when it settles
/// anywhere else.
async fn settled(router: &MultiServiceRouter, case: &str, stack: &str, wanted: &str) -> String {
    let (status, body) = wait_for_stack_status(router, stack, wanted).await;
    let (_, events) = cloudformation(router, "DescribeStackEvents", &[("StackName", stack)]).await;
    assert_eq!(
        status,
        wanted,
        "case {case:?}: expected the stack to reach {wanted}, got {status:?} with resource \
         failures {:?}",
        xml_texts(&events, "ResourceStatusReason")
    );
    body
}

/// One output of the settled stack.
fn output(body: &str, case: &str, name: &str) -> String {
    outputs_of(body)
        .get(name)
        .unwrap_or_else(|| panic!("case {case:?}: no {name} output in {body}"))
        .clone()
}

/// The authority a client dials and the path ahead of the stage in a published endpoint.
fn published_parts(published: &str) -> (String, String) {
    let rest = published
        .split_once("://")
        .map_or(published, |(_scheme, rest)| rest);
    match rest.find('/') {
        Some(at) => (rest[..at].to_string(), rest[at..].to_string()),
        None => (rest.to_string(), String::new()),
    }
}

/// The `apiEndpoint` the owning service reports for `api_id`.
async fn reported_endpoint(router: &MultiServiceRouter, case: &str, api_id: &str) -> String {
    let (status, fetched) = apigatewayv2(router, "GET", &format!("/v2/apis/{api_id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetApi must answer 200 for {api_id}, got {status} {fetched}"
    );
    fetched
        .get("apiEndpoint")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no apiEndpoint in {fetched}"))
        .to_string()
}

/// The template of RULE 1: two HTTP apis, each with a route over an `HTTP_PROXY` integration, and
/// the second declaring the FIRST's published endpoint as the one origin its `CorsConfiguration`
/// allows.
///
/// Every `Fn::GetAtt … ApiEndpoint` is read from the api the owning service really created, so a
/// template that composes one api's published endpoint into another api's configuration can only
/// deploy if that value is one `Cors$AllowOrigins` admits.
fn cors_origin_template() -> String {
    let integration = |api: &str| {
        json!({
            "Type": "AWS::ApiGatewayV2::Integration",
            "Properties": {
                "ApiId": { "Ref": api },
                "IntegrationType": "HTTP_PROXY",
                "IntegrationMethod": "GET",
                "IntegrationUri": UPSTREAM,
                "PayloadFormatVersion": "1.0"
            }
        })
    };
    let route = |api: &str, integration: &str| {
        json!({
            "Type": "AWS::ApiGatewayV2::Route",
            "Properties": {
                "ApiId": { "Ref": api },
                "RouteKey": format!("GET {ROUTE_PATH}"),
                "Target": { "Fn::Join": ["/", ["integrations", { "Ref": integration }]] }
            }
        })
    };
    let stage = |api: &str| {
        json!({
            "Type": "AWS::ApiGatewayV2::Stage",
            "Properties": { "ApiId": { "Ref": api }, "StageName": "$default", "AutoDeploy": true }
        })
    };
    json!({
        "Resources": {
            "SiteApi": {
                "Type": "AWS::ApiGatewayV2::Api",
                "Properties": { "Name": "cors-origin-site", "ProtocolType": "HTTP" }
            },
            "BackendApi": {
                "Type": "AWS::ApiGatewayV2::Api",
                "Properties": {
                    "Name": "cors-origin-backend",
                    "ProtocolType": "HTTP",
                    "CorsConfiguration": {
                        "AllowOrigins": [{ "Fn::GetAtt": ["SiteApi", "ApiEndpoint"] }],
                        "AllowMethods": ["GET"]
                    }
                }
            },
            "SiteIntegration": integration("SiteApi"),
            "BackendIntegration": integration("BackendApi"),
            "SiteRoute": route("SiteApi", "SiteIntegration"),
            "BackendRoute": route("BackendApi", "BackendIntegration"),
            "SiteStage": stage("SiteApi"),
            "BackendStage": stage("BackendApi")
        },
        "Outputs": {
            "SiteApiId": { "Value": { "Ref": "SiteApi" } },
            "BackendApiId": { "Value": { "Ref": "BackendApi" } },
            "SiteEndpoint": { "Value": { "Fn::GetAtt": ["SiteApi", "ApiEndpoint"] } },
            "BackendEndpoint": { "Value": { "Fn::GetAtt": ["BackendApi", "ApiEndpoint"] } }
        }
    })
    .to_string()
}

/// RULE 1: a stack's published `ApiEndpoint` is one api's own address with no path, the value
/// `GetApi` reports, and a value another api's `CorsConfiguration` admits as an origin — which
/// the api then answers a cross-origin request with.
#[tokio::test(flavor = "multi_thread")]
async fn a_published_api_endpoint_has_no_path_and_serves_as_a_cors_origin() {
    let case = "two apis in one stack, one allowing the other's published endpoint as an origin";
    let router = emulator();
    let stack = "cfn-apigwv2-published-endpoint-origin";
    create_stack(&router, case, stack, &cors_origin_template()).await;
    let described = settled(&router, case, stack, CREATE_COMPLETE).await;

    let site_id = output(&described, case, "SiteApiId");
    let backend_id = output(&described, case, "BackendApiId");
    let site_endpoint = output(&described, case, "SiteEndpoint");
    let backend_endpoint = output(&described, case, "BackendEndpoint");

    // Each published value names ONE api in its authority and carries no path of the emulator's
    // own, so appending the stage and route path to it is the whole invoke path; and it is the
    // value the owning service reports, so the stack's output and a client's own `GetApi` agree.
    for (which, api_id, published) in [
        ("the site api", &site_id, &site_endpoint),
        ("the backend api", &backend_id, &backend_endpoint),
    ] {
        let (authority, path) = published_parts(published);
        assert!(
            published.starts_with("https://") && !authority.is_empty(),
            "case {case:?}: expected {which} to publish an https address, got {published:?}"
        );
        assert_eq!(
            path, "",
            "case {case:?}: expected {which} published with no path of the emulator's own, got \
             {published:?}"
        );
        assert_eq!(
            &reported_endpoint(&router, case, api_id).await,
            published,
            "case {case:?}: expected GetApi to report the published endpoint of {which}"
        );
    }
    // Two apis are never published under one value.
    assert_ne!(
        site_endpoint, backend_endpoint,
        "case {case:?}: expected each api published at an address of its own, got \
         {site_endpoint:?} for both"
    );

    // The origin the backend api allows is the site api's published endpoint, as the template
    // declared it — which is only storable because that value IS an origin.
    let (_, fetched) = apigatewayv2(&router, "GET", &format!("/v2/apis/{backend_id}"), None).await;
    assert_eq!(
        fetched
            .pointer("/corsConfiguration/allowOrigins")
            .and_then(Value::as_array)
            .map(|origins| origins
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<&str>>()),
        Some(vec![site_endpoint.as_str()]),
        "case {case:?}: expected the backend api to allow the site api's published endpoint as \
         its origin, got {fetched}"
    );

    // And the api ANSWERS a request from that origin with it: a browser that read the site api's
    // published endpoint as its own origin is allowed to read the backend api's answer.
    let (backend_authority, _path) = published_parts(&backend_endpoint);
    let (status, fields, body) = invoked(
        &router,
        &backend_authority,
        ROUTE_PATH,
        &[("origin", site_endpoint.as_str())],
    )
    .await;
    assert_eq!(
        field(&fields, "access-control-allow-origin"),
        Some(site_endpoint.clone()),
        "case {case:?}: expected the backend api to admit the site api's published endpoint as \
         an origin, got {status} {body}"
    );
    assert_eq!(
        (status, field(&fields, "location")),
        (SERVED, Some(UPSTREAM.to_string())),
        "case {case:?}: expected the request sent to the upstream the route names, got {status} \
         {body}"
    );
    // An origin the configuration does not allow — the BACKEND's own published endpoint — earns
    // no such decoration, which is what shows the admitted one was read from the configuration.
    let (_, fields, _) = invoked(
        &router,
        &backend_authority,
        ROUTE_PATH,
        &[("origin", backend_endpoint.as_str())],
    )
    .await;
    assert_eq!(
        field(&fields, "access-control-allow-origin"),
        None,
        "case {case:?}: expected no allow-origin for an origin the configuration does not name"
    );
}

/// The template of RULE 2: a quick-created HTTP api — which is what makes API Gateway manage a
/// stage, a route and an integration for it — and the override resource that configures those
/// three, with the authorization the managed route is to require.
fn overrides_template(authorization_type: Option<&str>) -> String {
    let mut route = json!({ "OperationName": "catchAll" });
    if let Some(authorization_type) = authorization_type {
        route["AuthorizationType"] = json!(authorization_type);
    }
    json!({
        "Resources": {
            "Api": {
                "Type": "AWS::ApiGatewayV2::Api",
                "Properties": {
                    "Name": "managed-overrides-published-endpoint",
                    "ProtocolType": "HTTP",
                    "Target": UPSTREAM
                }
            },
            "Overrides": {
                "Type": "AWS::ApiGatewayV2::ApiGatewayManagedOverrides",
                "Properties": {
                    "ApiId": { "Ref": "Api" },
                    "Integration": { "TimeoutInMillis": 20000 },
                    "Route": route,
                    "Stage": { "Description": "the managed stage, configured by the template" }
                }
            }
        },
        "Outputs": {
            "ApiId": { "Value": { "Ref": "Api" } },
            "ApiEndpoint": { "Value": { "Fn::GetAtt": ["Api", "ApiEndpoint"] } }
        }
    })
    .to_string()
}

/// The one record of `collection` API Gateway v2 reports as its own MANAGED resource of that kind
/// for `api_id` — the stage, route or integration quick create made.
async fn managed(router: &MultiServiceRouter, case: &str, api_id: &str, collection: &str) -> Value {
    let (status, listed) =
        apigatewayv2(router, "GET", &format!("/v2/apis/{api_id}/{collection}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 listing the {collection} of {api_id:?}, got {status} {listed}"
    );
    listed
        .get("items")
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("apiGatewayManaged").and_then(Value::as_bool) == Some(true))
                .cloned()
        })
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected an API Gateway-managed {collection} entry in {listed}")
        })
}

/// RULE 2: the members an override declares reach the api's managed resources, and the
/// `AuthorizationType` it declares for the managed route decides what the api SERVES at the
/// address it published.
#[tokio::test(flavor = "multi_thread")]
async fn a_declared_route_override_decides_the_published_endpoints_admission() {
    let case = "an override of the managed route, stage and integration of a quick-create api";
    let router = emulator();
    let stack = "cfn-apigwv2-managed-overrides-published-endpoint";
    create_stack(&router, case, stack, &overrides_template(None)).await;
    let described = settled(&router, case, stack, CREATE_COMPLETE).await;
    let api_id = output(&described, case, "ApiId");
    let (authority, path) = published_parts(&output(&described, case, "ApiEndpoint"));
    assert_eq!(
        path, "",
        "case {case:?}: expected the api published at its own address, got {path:?}"
    );

    // Every kind of managed resource carries what the declaration overrode it with.
    let stage = managed(&router, case, &api_id, "stages").await;
    assert_eq!(
        stage.get("description").and_then(Value::as_str),
        Some("the managed stage, configured by the template"),
        "case {case:?}: expected the managed stage to carry the declared Description, got {stage}"
    );
    let integration = managed(&router, case, &api_id, "integrations").await;
    assert_eq!(
        integration.get("timeoutInMillis").and_then(Value::as_u64),
        Some(20_000),
        "case {case:?}: expected the managed integration to carry the declared TimeoutInMillis, \
         got {integration}"
    );
    let route = managed(&router, case, &api_id, "routes").await;
    assert_eq!(
        (
            route.get("operationName").and_then(Value::as_str),
            route.get("authorizationType").and_then(Value::as_str)
        ),
        (Some("catchAll"), Some("NONE")),
        "case {case:?}: expected the managed route to carry the declared OperationName and the \
         open access it still has, got {route}"
    );

    // While the route is open, an unsigned call at the published address is SERVED by the route's
    // own integration.
    let (status, fields, body) = invoked(&router, &authority, ROUTE_PATH, &[]).await;
    assert_eq!(
        (status, field(&fields, "location")),
        (SERVED, Some(UPSTREAM.to_string())),
        "case {case:?}: expected the quick-create route served at the published address, got \
         {status} {body}"
    );

    // The revision declares the managed route `AWS_IAM`: the override reaches it, and the SAME
    // call is refused at the SAME address, without reaching the integration.
    let (status, revised) = cloudformation(
        &router,
        "UpdateStack",
        &[
            ("StackName", stack),
            ("TemplateBody", &overrides_template(Some("AWS_IAM"))),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} {revised}"
    );
    settled(&router, case, stack, UPDATE_COMPLETE).await;
    let route = managed(&router, case, &api_id, "routes").await;
    assert_eq!(
        route.get("authorizationType").and_then(Value::as_str),
        Some("AWS_IAM"),
        "case {case:?}: expected the managed route to carry the declared AuthorizationType, got \
         {route}"
    );
    let (status, fields, body) = invoked(&router, &authority, ROUTE_PATH, &[]).await;
    assert_eq!(
        (
            status,
            serde_json::from_str::<Value>(&body)
                .unwrap_or(Value::Null)
                .get("message")
                .cloned(),
            field(&fields, "location")
        ),
        (FORBIDDEN, Some(json!("Forbidden")), None),
        "case {case:?}: expected an unsigned call to the overridden route refused at the \
         published address, got {status} {body}"
    );
}
