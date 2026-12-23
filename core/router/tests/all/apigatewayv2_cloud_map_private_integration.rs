// SPDX-License-Identifier: CC0-1.0

//! An HTTP api's PRIVATE integration whose `IntegrationUri` names an AWS CLOUD MAP SERVICE
//! really DELIVERS: the route is answered by an instance registered in that service, and only by
//! one Cloud Map reports HEALTHY.
//!
//! The rule under test: **an HTTP api route whose integration is `IntegrationType=HTTP_PROXY`
//! with `ConnectionType=VPC_LINK`, a `ConnectionId` naming a VPC link of the account and an
//! `IntegrationUri` naming a Cloud Map service, fronted by a deployed stage, carries a request
//! that arrives at the api's invoke endpoint through the link to one of the instances
//! `DiscoverInstances` reports for that service — reached at the `AWS_INSTANCE_IPV4` and
//! `AWS_INSTANCE_PORT` the registration states — and answers the caller with that instance's
//! own status and body; an instance the service's health checking reports unhealthy receives
//! nothing; and where no instance can be reached at all the api ANSWERS with the status it
//! answers for an integration that produced no response rather than leaving the call
//! unanswered.** Three crates have to agree for that to hold (API Gateway v2 serves the invoke,
//! Cloud Map owns the registrations it is resolved through, and Amazon EC2 owns the instance
//! whose own server answers), so the suite lives here rather than in any of them.
//!
//! Every value asserted is one of the owning services' own: the VPC and subnets come from EC2's
//! `CreateVpc`/`CreateSubnet`, the backend is an instance EC2 launched whose web servers are the
//! ones its own user data started, the namespace, service and instances come from Cloud Map's
//! `CreateHttpNamespace`/`CreateService`/`RegisterInstance`, the link's id from `CreateVpcLink`
//! and the api from `CreateApi` — nothing is written into a store by hand and no body is
//! invented here: the marker the caller must read is the document the INSTANCE's own program
//! wrote.
//!
//! The rows differ along what the rule generalises over: the form of the route key (an exact
//! path and a greedy proxy path), the path the client addresses (two documents the backend
//! holds), how many instances are registered (one, then two), and which of them the service's
//! own health checking admits.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{authorization, element, query};

/// The Region every request below is signed for, and the one every resource is created in.
const REGION: &str = "us-west-2";

/// The EC2 API version a client sends in an ec2Query body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The `X-Amz-Target` prefix of Cloud Map's `awsJson1_1` operations.
const CLOUD_MAP_TARGET_PREFIX: &str = "Route53AutoNaming_v20170314";

/// The `VpcLinkStatus` a link that has finished coming up reports, which is the status it
/// carries traffic in.
const AVAILABLE: &str = "AVAILABLE";

/// The payload format version every integration here names: "for all other integrations, 1.0 is
/// the only supported value" (`CreateIntegration$PayloadFormatVersion`).
const PAYLOAD_FORMAT_VERSION: &str = "1.0";

/// The stage every api deploys: the one that serves the api's own root, so the invoke carries no
/// stage segment of its own.
const STAGE: &str = "$default";

/// An AMI id a launch names; nothing here asserts anything about the image.
const AMI: &str = "ami-0123456789abcdef0";

/// The account's own network: the VPC the link is placed in and the subnets of it.
const VPC_CIDR: &str = "10.88.0.0/16";
/// See [`VPC_CIDR`].
const SUBNETS: [(&str, &str); 2] = [("10.88.1.0/24", "us-west-2a"), ("10.88.2.0/24", "us-west-2b")];

/// The private address the backend instance holds, which is the address its registrations
/// publish.
const INSTANCE_ADDRESS: &str = "10.88.1.10";

/// The two ports the backend's own user data serves, each out of a directory of its own.
const FIRST_PORT: i32 = 8080;
/// See [`FIRST_PORT`].
const SECOND_PORT: i32 = 8081;

/// The document each of those servers holds at `/whoami`, written by the instance's own program —
/// which is how a caller tells WHICH registration answered it.
const FIRST_MARKER: &str = "served-by-8080";
/// See [`FIRST_MARKER`].
const SECOND_MARKER: &str = "served-by-8081";

/// A second document the first server holds, so a row can ask the backend for a path other than
/// the one the others do.
const HEALTH_PATH: &str = "/health";
/// See [`HEALTH_PATH`].
const HEALTH_MARKER: &str = "ready-8080";

/// The Cloud Map namespace every service below is created in.
const NAMESPACE: &str = "privateintegration.internal";

/// How long a poll waits for a condition, and how long it pauses between looks. Generous: what
/// it waits for is a span the services' own clocks owe, never anything this suite measures.
const POLL_DEADLINE: Duration = Duration::from_secs(60);
/// See [`POLL_DEADLINE`].
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How many answers in a row one registration has to serve before a drained one is taken to be
/// out of the rotation: with the other instance unhealthy, every request goes to the one left.
const RUN_OF_ANSWERS: usize = 5;

/// The status and the sentence an HTTP api answers for an integration that produced no response
/// at all, which is what a delivery that cannot be made earns.
const NO_RESPONSE_STATUS: u16 = 500;
/// See [`NO_RESPONSE_STATUS`].
const NO_RESPONSE_MESSAGE: &str = "Internal Server Error";

/// One emulator carrying the three services this suite exercises over ONE shared engine, as the
/// production router mounts them: API Gateway v2, Cloud Map and Amazon EC2.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: a control-plane call carries a credential
    // scope so the router can name the target service, and the invoke of the published address
    // carries none, as a client of a published HTTP api endpoint does.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_apigatewayv2_apigatewayv2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_servicediscovery_route53autonaming_v20170314::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// One ec2Query action that must succeed, answered with its XML body.
async fn ec2(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> String {
    let (status, body) = query(router, "ec2", REGION, EC2_API_VERSION, action, params).await;
    assert_eq!(
        status, 200,
        "setup: EC2 {action} must succeed, got {status} with {body}"
    );
    body
}

/// One Cloud Map call that must be served, answered with its body.
async fn cloud_map(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: Value,
) -> Value {
    let host = format!("servicediscovery.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", &host)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("{CLOUD_MAP_TARGET_PREFIX}.{operation}"),
        )
        .header("authorization", authorization("servicediscovery", REGION))
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("serialize the request body"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: expected Cloud Map {operation} to answer 200, got {status} with {answered}"
    );
    answered
}

/// One API Gateway v2 control-plane call over its restJson1 wire that must answer `expected`.
async fn control(
    router: &MultiServiceRouter,
    case: &str,
    expected: u16,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Value {
    let payload = body
        .map(|value| serde_json::to_vec(&value).expect("serialize the request body"))
        .unwrap_or_default();
    let host = format!("apigateway.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .header("authorization", authorization("apigateway", REGION))
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, expected,
        "case {case:?}: expected {expected} from {method} {uri}, got {status} with {answered}"
    );
    answered
}

/// A string member of an answered document.
fn member(case: &str, body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {name:?}, got {body}"))
        .to_string()
}

/// The user data of the backend instance: it writes the documents each of its servers serves and
/// starts one server per port with the interpreter's own HTTP server module — the shape of an
/// "install an application and serve it" program, and the one this emulator performs.
fn serving_user_data() -> String {
    format!(
        "#!/bin/bash\n\
         mkdir -p /srv/{FIRST_PORT}\n\
         mkdir -p /srv/{SECOND_PORT}\n\
         echo {FIRST_MARKER} > /srv/{FIRST_PORT}/whoami\n\
         echo {HEALTH_MARKER} > /srv/{FIRST_PORT}{HEALTH_PATH}\n\
         echo {SECOND_MARKER} > /srv/{SECOND_PORT}/whoami\n\
         nohup python3 -m http.server {FIRST_PORT} --directory /srv/{FIRST_PORT} \
         > /var/log/{FIRST_PORT}.log 2>&1 &\n\
         nohup python3 -m http.server {SECOND_PORT} --directory /srv/{SECOND_PORT} \
         > /var/log/{SECOND_PORT}.log 2>&1 &\n"
    )
}

/// The account's own network with the backend instance in it: the VPC, its subnets and the
/// instance whose own program serves the two ports. Answers the subnet ids the link is placed in.
async fn network_and_backend(router: &MultiServiceRouter) -> Vec<String> {
    let vpc = element(&ec2(router, "CreateVpc", &[("CidrBlock", VPC_CIDR)]).await, "vpcId");
    let mut placed = Vec::new();
    for (cidr, zone) in SUBNETS {
        placed.push(element(
            &ec2(
                router,
                "CreateSubnet",
                &[
                    ("VpcId", vpc.as_str()),
                    ("CidrBlock", cidr),
                    ("AvailabilityZone", zone),
                ],
            )
            .await,
            "subnetId",
        ));
    }
    // "User data must be base64-encoded" (`RunInstancesRequest$UserData`), which is what an SDK
    // does to the program a client hands it.
    let encoded = aws_smithy_types::base64::encode(serving_user_data());
    ec2(
        router,
        "RunInstances",
        &[
            ("ImageId", AMI),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("SubnetId", placed[0].as_str()),
            ("PrivateIpAddress", INSTANCE_ADDRESS),
            ("UserData", encoded.as_str()),
        ],
    )
    .await;
    placed
}

/// A VPC link of the account over `placed`, polled until it reports [`AVAILABLE`] — the status a
/// link carries traffic in. Answers its id.
async fn vpc_link(router: &MultiServiceRouter, case: &str, name: &str, placed: &[String]) -> String {
    let created = control(
        router,
        case,
        201,
        "POST",
        "/v2/vpclinks",
        Some(json!({ "name": name, "subnetIds": placed })),
    )
    .await;
    let id = member(case, &created, "vpcLinkId");
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let read = control(router, case, 200, "GET", &format!("/v2/vpclinks/{id}"), None).await;
        if read.get("vpcLinkStatus").and_then(Value::as_str) == Some(AVAILABLE) {
            return id;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the VPC link {id} to reach {AVAILABLE}, last read {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The Cloud Map namespace this suite's services live in, created through Cloud Map's own
/// operations. Answers its id.
async fn namespace(router: &MultiServiceRouter, case: &str) -> String {
    let created = cloud_map(router, case, "CreateHttpNamespace", json!({ "Name": NAMESPACE })).await;
    let operation_id = member(case, &created, "OperationId");
    settled_operation(router, case, &operation_id).await["Targets"]["NAMESPACE"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a NAMESPACE target for {operation_id}"))
        .to_string()
}

/// The Cloud Map operation `operation_id` names, polled until it reaches a TERMINAL status — the
/// loop looks again for the CONDITION rather than waiting a span, the way a client does.
async fn settled_operation(router: &MultiServiceRouter, case: &str, operation_id: &str) -> Value {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let read = cloud_map(
            router,
            case,
            "GetOperation",
            json!({ "OperationId": operation_id }),
        )
        .await;
        let operation = read["Operation"].clone();
        let status = operation["Status"].as_str().unwrap_or_default().to_string();
        if status == "SUCCESS" || status == "FAIL" {
            assert_eq!(
                status, "SUCCESS",
                "case {case:?}: expected the operation to succeed, got {operation}"
            );
            return operation;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the operation to settle, last status {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A Cloud Map service in that namespace whose health checking is the CUSTOM kind — the one whose
/// status a registrar reports — answering `(its id, its ARN)`.
async fn cloud_map_service(
    router: &MultiServiceRouter,
    case: &str,
    namespace_id: &str,
    name: &str,
) -> (String, String) {
    let created = cloud_map(
        router,
        case,
        "CreateService",
        json!({
            "Name": name,
            "NamespaceId": namespace_id,
            "HealthCheckCustomConfig": { "FailureThreshold": 1 },
        }),
    )
    .await;
    let service = created["Service"].clone();
    (
        member(case, &service, "Id"),
        member(case, &service, "Arn"),
    )
}

/// Register one instance of `service_id` at [`INSTANCE_ADDRESS`] on `port`, waiting for the
/// registration's own operation to settle.
async fn register(
    router: &MultiServiceRouter,
    case: &str,
    service_id: &str,
    instance_id: &str,
    port: i32,
) {
    let registered = cloud_map(
        router,
        case,
        "RegisterInstance",
        json!({
            "ServiceId": service_id,
            "InstanceId": instance_id,
            "Attributes": {
                "AWS_INSTANCE_IPV4": INSTANCE_ADDRESS,
                "AWS_INSTANCE_PORT": port.to_string(),
            },
        }),
    )
    .await;
    let operation_id = member(case, &registered, "OperationId");
    settled_operation(router, case, &operation_id).await;
}

/// An HTTP api with one route fronted by a private integration naming `service_arn`, deployed to
/// an auto-deploying stage. Answers the api's id.
async fn private_api(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    route_key: &str,
    connection_id: &str,
    service_arn: &str,
) -> String {
    let api = control(
        router,
        case,
        201,
        "POST",
        "/v2/apis",
        Some(json!({ "name": name, "protocolType": "HTTP" })),
    )
    .await;
    let api_id = member(case, &api, "apiId");
    let integration = control(
        router,
        case,
        201,
        "POST",
        &format!("/v2/apis/{api_id}/integrations"),
        Some(json!({
            "integrationType": "HTTP_PROXY",
            "integrationMethod": "GET",
            "connectionType": "VPC_LINK",
            "connectionId": connection_id,
            "integrationUri": service_arn,
            "payloadFormatVersion": PAYLOAD_FORMAT_VERSION,
        })),
    )
    .await;
    let integration_id = member(case, &integration, "integrationId");
    control(
        router,
        case,
        201,
        "POST",
        &format!("/v2/apis/{api_id}/routes"),
        Some(json!({ "routeKey": route_key,
                     "target": format!("integrations/{integration_id}") })),
    )
    .await;
    control(
        router,
        case,
        201,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({ "stageName": STAGE, "autoDeploy": true })),
    )
    .await;
    api_id
}

/// One client request to the api's invoke endpoint, carrying no credential — as a client of a
/// published HTTP api endpoint does — handed straight to the router IN PROCESS.
async fn invoke(router: &MultiServiceRouter, api_id: &str, path: &str) -> (u16, String) {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://localhost/_aws/execute-api/{api_id}{path}"))
        .header("host", "localhost")
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// WHICH of the backend's servers answered one request for `path`: the marker its own document
/// carries, and `None` for a request that was not answered 200 by either of them.
async fn served_by(router: &MultiServiceRouter, api_id: &str, path: &str) -> Option<String> {
    let (status, body) = invoke(router, api_id, path).await;
    if status != 200 {
        return None;
    }
    [FIRST_MARKER, SECOND_MARKER, HEALTH_MARKER]
        .into_iter()
        .find(|marker| body.contains(marker))
        .map(str::to_string)
}

/// Poll the api's invoke endpoint until `path` is answered by the document `expected` marks,
/// which is what a stage that has released its deployment and a delivery that reached the
/// instance produce together.
async fn delivered(
    router: &MultiServiceRouter,
    case: &str,
    api_id: &str,
    path: &str,
    expected: &str,
) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let answered = served_by(router, api_id, path).await;
        if answered.as_deref() == Some(expected) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected GET {path} to be answered by {expected:?}, last saw \
             {answered:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: the route the api carries, the path the client addresses and the document of the
/// backend that must answer it.
struct Row {
    case: &'static str,
    route_key: &'static str,
    path: &'static str,
    marker: &'static str,
}

/// RULE: a request to a route whose integration connects through a VPC link to a Cloud Map
/// SERVICE is delivered to an instance registered in that service, at the address and port the
/// registration states, and the caller reads that instance's own status and body.
#[tokio::test]
async fn a_cloud_map_private_integration_answers_with_a_registered_instance() {
    let rows = [
        Row {
            case: "an exact route key, on the path the backend holds a document at",
            route_key: "GET /whoami",
            path: "/whoami",
            marker: FIRST_MARKER,
        },
        Row {
            case: "a greedy route key, on the same path",
            route_key: "GET /{proxy+}",
            path: "/whoami",
            marker: FIRST_MARKER,
        },
        Row {
            case: "a greedy route key, on another path of the same backend",
            route_key: "GET /{proxy+}",
            path: HEALTH_PATH,
            marker: HEALTH_MARKER,
        },
    ];

    let router = build_router();
    let placed = network_and_backend(&router).await;
    let link = vpc_link(&router, "the shared link", "cloud-map-delivery-link", &placed).await;
    let namespace_id = namespace(&router, "the shared namespace").await;
    let (service_id, service_arn) =
        cloud_map_service(&router, "the shared service", &namespace_id, "whoami").await;
    register(&router, "the registered instance", &service_id, "i-8080", FIRST_PORT).await;

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let api_id = private_api(
            &router,
            case,
            &format!("cloud-map-delivery-{index}"),
            row.route_key,
            &link,
            &service_arn,
        )
        .await;
        delivered(&router, case, &api_id, row.path, row.marker).await;
    }
}

/// RULE: every instance Cloud Map reports as healthy receives the route's requests, and one its
/// own health checking reports UNHEALTHY receives none.
#[tokio::test]
async fn a_cloud_map_private_integration_serves_only_the_healthy_instances() {
    let case = "two registered instances, one of them drained";
    let router = build_router();
    let placed = network_and_backend(&router).await;
    let link = vpc_link(&router, case, "cloud-map-health-link", &placed).await;
    let namespace_id = namespace(&router, case).await;
    let (service_id, service_arn) =
        cloud_map_service(&router, case, &namespace_id, "healthy-only").await;
    register(&router, case, &service_id, "i-8080", FIRST_PORT).await;
    let api_id = private_api(
        &router,
        case,
        "cloud-map-health",
        "GET /whoami",
        &link,
        &service_arn,
    )
    .await;
    // With ONE instance registered every request is answered by it.
    delivered(&router, case, &api_id, "/whoami", FIRST_MARKER).await;

    // With a SECOND healthy instance registered, both of them receive requests: "DiscoverInstances
    // returns a randomized list of instances allowing customers to distribute traffic evenly
    // across instances", so the route's requests spread across the two.
    register(&router, case, &service_id, "i-8081", SECOND_PORT).await;
    let both: BTreeSet<String> = [FIRST_MARKER.to_string(), SECOND_MARKER.to_string()].into();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let deadline = Instant::now() + POLL_DEADLINE;
    while seen != both {
        if let Some(marker) = served_by(&router, &api_id, "/whoami").await {
            seen.insert(marker);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected both registered instances to answer, saw {seen:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // One of them is DRAINED — reported unhealthy through the service's own custom health check —
    // and from then on every answer is the other one's.
    cloud_map(
        &router,
        case,
        "UpdateInstanceCustomHealthStatus",
        json!({ "ServiceId": service_id, "InstanceId": "i-8080", "Status": "UNHEALTHY" }),
    )
    .await;
    let deadline = Instant::now() + POLL_DEADLINE;
    let mut run = 0usize;
    loop {
        let answered = served_by(&router, &api_id, "/whoami").await;
        run = match answered.as_deref() == Some(SECOND_MARKER) {
            true => run + 1,
            false => 0,
        };
        if run >= RUN_OF_ANSWERS {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {RUN_OF_ANSWERS} answers in a row from the healthy \
             instance once the other was drained, last saw {answered:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a private integration whose Cloud Map service reports no instance the delivery can be
/// made to ANSWERS the caller — with the status an integration that produced no response earns —
/// rather than leaving the call unanswered.
#[tokio::test]
async fn a_cloud_map_private_integration_with_nothing_registered_answers_rather_than_hanging() {
    let case = "a Cloud Map service holding no registration";
    let router = build_router();
    let placed = network_and_backend(&router).await;
    let link = vpc_link(&router, case, "cloud-map-empty-link", &placed).await;
    let namespace_id = namespace(&router, case).await;
    let (_, service_arn) = cloud_map_service(&router, case, &namespace_id, "nothing").await;
    let api_id = private_api(
        &router,
        case,
        "cloud-map-empty",
        "GET /whoami",
        &link,
        &service_arn,
    )
    .await;
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) = invoke(&router, &api_id, "/whoami").await;
        if status == NO_RESPONSE_STATUS && body.contains(NO_RESPONSE_MESSAGE) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {NO_RESPONSE_STATUS} carrying {NO_RESPONSE_MESSAGE:?}, last \
             saw {status} with {body:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
