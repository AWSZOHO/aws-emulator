// SPDX-License-Identifier: CC0-1.0

//! The reserved stage name is NOT a path prefix on an HTTP api's `execute-api` endpoint.
//!
//! RULE: **the stage that serves an api's root (`$default`) is reached with no stage segment in
//! the path at all, so that name is never read as a stage segment: a request whose first segment
//! is it is one the root stage is asked for at THAT PATH — matched against the deployment's route
//! keys like any other path — and `404` `{"message":"Not Found"}` when none of them matches. A
//! stage with a name of its own keeps its own prefix, and `403` `{"message":"Forbidden"}` stays
//! the answer for a request that reached no api and stage of the account at all, so the two
//! classes remain distinguishable.**
//!
//! "The stage name is typically appended to this URI to form a complete path to a deployed API
//! stage" (`Api$ApiEndpoint`) — typically, because the stage API Gateway reserves that name for
//! is the one that serves the api's root, which is how every writer of a stage path in this
//! service composes one (the path an api mapping of a custom domain name selects, and the path a
//! proxy event reports for a request to the api's own endpoint). This is the READER of that same
//! composition.
//!
//! The rows span what the rule generalises over: what follows the reserved name in the path
//! (nothing, a path the root stage DOES serve, a deeper path, a path no route serves), the case
//! the name is written in (the name is reserved without regard to case), whether the deployment
//! carries a catch-all route that matches that path as route-path text, whether the api holds a
//! root stage at all, and the control beside them — a named stage reached behind its own name.
//! Every row is driven at each of the three addressings a client of an HTTP api's own endpoint
//! uses, so no row's answer depends on how the request named the api.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, REGION};
use crate::websocket_handshake_data_plane::{message, send, Answer};

/// What this endpoint answers for a path it has nothing at.
const NOT_FOUND: u16 = 404;
const NOT_FOUND_MESSAGE: &str = "Not Found";

/// What a request that reached no api and stage at all is answered with — asserted to stay a
/// DIFFERENT class from the one above.
const FORBIDDEN: u16 = 403;
const FORBIDDEN_MESSAGE: &str = "Forbidden";

/// What a SERVED route answers here: its `HTTP_PROXY` integration names "an endpoint over the
/// network" (`Integration$IntegrationUri`) this emulator opens no connection to, so the caller is
/// sent there with the redirect that preserves its method and body — and the address it carries
/// names the route that served the request.
const TEMPORARY_REDIRECT: u16 = 307;

/// The reserved stage name, and a stage with a name of its own.
const ROOT_STAGE: &str = "$default";
const NAMED_STAGE: &str = "prod";

/// This emulator's own endpoint, which is where a client that resolves no AWS host points.
const EMULATOR_ENDPOINT: &str = "127.0.0.1:9297";

/// The upstream the route `route_key` is fronted by: one address per route key, so which route
/// served a request is read off the `Location` the redirect carries.
fn upstream(route_key: &str) -> String {
    let slug: String = route_key
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    format!("https://upstream.example.com/{slug}")
}

/// One api stood up by a row: its id, and the host of its own default endpoint.
struct Served {
    api_id: String,
    endpoint_host: String,
}

/// Create the api of a row: one `HTTP_PROXY` route per key in `routes`, each over its own
/// upstream, and one auto-deploying stage per name in `stages`.
async fn given_api(
    emulator: &MultiServiceRouter,
    case: &str,
    routes: &[&str],
    stages: &[&str],
) -> Served {
    let (status, created) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": "stage-prefix", "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateApi must answer 201, got {status} {created}"
    );
    let api_id = as_str(&created, "apiId");

    for route_key in routes {
        let (status, integration) = call(
            emulator,
            "POST",
            &format!("/v2/apis/{api_id}/integrations"),
            Some(json!({
                "integrationType": "HTTP_PROXY",
                "integrationUri": upstream(route_key),
                "integrationMethod": "ANY",
                "payloadFormatVersion": "1.0"
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateIntegration must answer 201, got {status} {integration}"
        );
        let integration_id = as_str(&integration, "integrationId");
        let (status, route) = call(
            emulator,
            "POST",
            &format!("/v2/apis/{api_id}/routes"),
            Some(json!({
                "routeKey": route_key,
                "target": format!("integrations/{integration_id}")
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateRoute({route_key:?}) must answer 201, got {status} {route}"
        );
    }
    for stage in stages {
        let (status, created) = call(
            emulator,
            "POST",
            &format!("/v2/apis/{api_id}/stages"),
            Some(json!({ "stageName": stage, "autoDeploy": true })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateStage({stage:?}) must answer 201, got {status} {created}"
        );
        assert!(
            !as_str(&created, "deploymentId").is_empty(),
            "case {case:?}: an auto-deploying stage must carry a deployment, got {created}"
        );
    }
    Served {
        endpoint_host: format!("{api_id}.execute-api.{REGION}.amazonaws.com"),
        api_id,
    }
}

/// How a client addresses the api: the host it names, and what the path carries ahead of the
/// invoke path.
struct Addressing {
    case: &'static str,
    host: fn(&Served) -> String,
    prefix: fn(&Served) -> String,
}

/// The three addressings a client of an HTTP api's own endpoint uses: the host AWS documents, the
/// emulator's own endpoint with the api id behind the reserved data-plane marker, and the api id
/// as the first path segment.
const ADDRESSINGS: &[Addressing] = &[
    Addressing {
        case: "the api's own execute-api host",
        host: |served| served.endpoint_host.clone(),
        prefix: |_| String::new(),
    },
    Addressing {
        case: "the emulator's own endpoint with the api id behind the endpoint marker",
        host: |_| EMULATOR_ENDPOINT.to_string(),
        prefix: |served| format!("/_aws/execute-api/{}", served.api_id),
    },
    Addressing {
        case: "the emulator's own endpoint with the api id as the first path segment",
        host: |_| EMULATOR_ENDPOINT.to_string(),
        prefix: |served| format!("/{}", served.api_id),
    },
];

/// What a row's request must be answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The route of that key served it, which its upstream names.
    ServedBy(&'static str),
    /// This endpoint has nothing at that path.
    NotFound,
}

/// One row: the api it stands up, the invoke path a client asks for, and what it is owed.
struct Row {
    case: &'static str,
    routes: &'static [&'static str],
    stages: &'static [&'static str],
    /// The path WITHIN the api — what follows the addressing's own prefix.
    path: &'static str,
    expected: Expected,
}

const ROWS: &[Row] = &[
    Row {
        case: "the root stage's own route at the api's root",
        routes: &["GET /probe"],
        stages: &[ROOT_STAGE],
        path: "/probe",
        expected: Expected::ServedBy("GET /probe"),
    },
    Row {
        case: "the recorded case: the reserved stage name written as a path prefix",
        routes: &["GET /probe"],
        stages: &[ROOT_STAGE],
        path: "/$default/probe",
        expected: Expected::NotFound,
    },
    Row {
        case: "the reserved stage name alone",
        routes: &["GET /probe"],
        stages: &[ROOT_STAGE],
        path: "/$default",
        expected: Expected::NotFound,
    },
    Row {
        case: "the reserved stage name in another case form",
        routes: &["GET /probe"],
        stages: &[ROOT_STAGE],
        path: "/$DEFAULT/probe",
        expected: Expected::NotFound,
    },
    Row {
        case: "a deeper path under the reserved stage name",
        routes: &["GET /probe"],
        stages: &[ROOT_STAGE],
        path: "/$default/probe/deeper",
        expected: Expected::NotFound,
    },
    Row {
        case: "the reserved stage name on an api that holds no root stage",
        routes: &["GET /probe"],
        stages: &[NAMED_STAGE],
        path: "/$default/probe",
        expected: Expected::NotFound,
    },
    Row {
        case: "a stage with a name of its own, reached behind that name",
        routes: &["GET /probe"],
        stages: &[ROOT_STAGE, NAMED_STAGE],
        path: "/prod/probe",
        expected: Expected::ServedBy("GET /probe"),
    },
    Row {
        case: "the catch-all route of the root stage, asked for at the reserved name",
        routes: &["$default"],
        stages: &[ROOT_STAGE],
        path: "/$default/probe",
        expected: Expected::ServedBy("$default"),
    },
];

/// Assert `answer` is the endpoint's own `404`, and tell it from the refusal class beside it.
fn not_found(case: &str, answer: &Answer) {
    assert_ne!(
        (answer.status, message(answer).as_str()),
        (FORBIDDEN, FORBIDDEN_MESSAGE),
        "case {case:?}: a path of an api this service holds must not be refused as an address \
         that reached no api, got {}",
        answer.summary()
    );
    assert_eq!(
        (answer.status, message(answer).as_str()),
        (NOT_FOUND, NOT_FOUND_MESSAGE),
        "case {case:?}: expected the endpoint's own 404 body, got {}",
        answer.summary()
    );
}

#[tokio::test]
async fn the_reserved_stage_name_is_never_read_as_a_stage_segment() {
    for row in ROWS {
        for addressing in ADDRESSINGS {
            let case = format!("{} [{}]", row.case, addressing.case);
            let emulator = emulator();
            let served = given_api(&emulator, &case, row.routes, row.stages).await;
            let host = (addressing.host)(&served);
            let path = format!("{}{}", (addressing.prefix)(&served), row.path);
            let answer = send(&emulator, &host, "GET", &path, &[]).await;
            match row.expected {
                Expected::NotFound => not_found(&case, &answer),
                Expected::ServedBy(route_key) => {
                    assert_eq!(
                        answer.status,
                        TEMPORARY_REDIRECT,
                        "case {case:?}: expected the route's upstream redirect, got {}",
                        answer.summary()
                    );
                    assert_eq!(
                        answer.location.as_deref(),
                        Some(upstream(route_key).as_str()),
                        "case {case:?}: expected the upstream of {route_key:?}, got {:?}",
                        answer.location
                    );
                }
            }
        }
    }
}
