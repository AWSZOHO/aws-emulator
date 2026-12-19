// SPDX-License-Identifier: CC0-1.0

//! Where this service's own MODELLED control-plane path space is withheld from the
//! `execute-api` data plane, and where it is not.
//!
//! The rule these tables assert, one level above the recorded cases (an HTTP api whose route
//! keys are `GET /v1/ok` and `GET /v2/ok`, invoked at the endpoint `CreateApi` published):
//!
//! > A request whose ADDRESS names exactly ONE api — the api's own published endpoint, the host
//! > `Api$ApiEndpoint` documents, or this emulator's reserved rewriting of that host — carries a
//! > path that is wholly that api's invoke path, so every path a `RouteKey` can name is matched
//! > there, including one whose first segment spells a segment of this service's own
//! > control-plane path space (`/v2/…`); a path that names no route key of the serving stage is
//! > the endpoint's own `404` `{"message":"Not Found"}` there like any other. The space is
//! > withheld only from the addressings that read the api, or the stage it deployed, OUT OF the
//! > path's first segment: such a request is a control-plane call on whatever host it arrives at,
//! > so the data plane claims none of it.
//!
//! `Api$ApiEndpoint` is "the URI of the API, of the form
//! `{api-id}.execute-api.{region}.amazonaws.com`. The stage name is typically appended to this
//! URI to form a complete path to a deployed API stage", and `CreateRoute$RouteKey` is "the
//! route key for the route" — the method and path a request is matched against, which the model
//! constrains in length alone and so may name any path, `/v2/…` included. The statuses the data
//! plane answers are recorded behaviour: the `execute-api` data plane is not modelled in Smithy.
//!
//! Which answer a row asserts says which of the three things happened, with no emulator internal
//! read: `500` means the matched route's integration was reached (its function is one nothing
//! holds, so it produced no response), `404` means the api was resolved and nothing of it matched
//! the path, and the front door's own `UnknownService` means no service claimed the request at
//! all.
//!
//! The rows span what the rule generalises over: the addressing the request uses (the api's own
//! `execute-api` host, the reserved rewriting of that host, and the api id as the path's first
//! segment), the path (a route key in the control-plane space, its twin outside it, and a path
//! the api has no route for), and — for the withheld half — a stage NAMED like a control-plane
//! segment, reached both where the address names the api and where only the path does.
//!
//! What the sibling suites pin and this one does not restate: the fault classes themselves
//! (`http_api_integration_fault_status.rs`), and the addressings' own resolution over stages and
//! protocols (`http_api_servable_stage.rs`, `http_api_published_invoke_address.rs`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, emulator_with_engine, REGION};
use crate::custom_domain_mapping_invoke::{given_domain_name, given_mapping};
use crate::websocket_handshake_data_plane::{message, send, Answer};

/// The reserved stage "that serves an api's root", reached with no stage segment at all.
const ROOT_STAGE: &str = "$default";

/// The status and sentence an HTTP api answers for a matched route whose integration produced no
/// response — which is what every route below meets, its function being one nothing holds.
const INTEGRATION_FAULT: u16 = 500;
const INTEGRATION_FAULT_MESSAGE: &str = "Internal Server Error";

/// The status and sentence for a path the resolved api serves nothing at.
const NOT_FOUND: u16 = 404;
const NOT_FOUND_MESSAGE: &str = "Not Found";

/// The front door's error code for a request NO service claimed.
const UNKNOWN_SERVICE: &str = "UnknownService";

/// An address of this emulator itself, which names no service: what a client on the machine it
/// runs on is configured with.
const EMULATOR_ENDPOINT: &str = "127.0.0.1:9297";

/// The reserved path a client that cannot resolve an api's own host names that endpoint behind.
const LOCAL_ENDPOINT_PREFIX: &str = "/_aws/execute-api";

/// The custom domain name one case creates: a host of the CALLER's own choosing, where no
/// control-plane call of this service can arrive at all.
const DOMAIN: &str = "space.api.example.com";

/// A Lambda proxy integration over a function nothing in this emulator holds: every route below
/// therefore meets the "integration produced no response" class, which is what tells a MATCHED
/// route from a path nothing matched.
fn unreachable_integration() -> Value {
    json!({
        "integrationType": "AWS_PROXY",
        "integrationUri": format!("arn:aws:lambda:{REGION}:000000000000:function:nothing-holds-me"),
        "payloadFormatVersion": "2.0",
    })
}

/// What a client needs to address one deployed api.
struct Deployed {
    api_id: String,
    /// The host the api's own `ApiEndpoint` names.
    endpoint_host: String,
}

/// Create an api, one integration, a route per key and the stage `stage_name` with auto-deploy
/// on.
async fn deploy(
    emulator: &MultiServiceRouter,
    case: &str,
    name: &str,
    route_keys: &[&str],
    stage_name: &str,
) -> Deployed {
    let (status, api) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": name, "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateApi must answer 201, got {status} {api}"
    );
    let api_id = as_str(&api, "apiId");
    let endpoint = as_str(&api, "apiEndpoint");
    let endpoint_host = endpoint
        .split_once("://")
        .map_or(endpoint.as_str(), |(_scheme, host)| host)
        .to_string();

    let (status, integration) = call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/integrations"),
        Some(unreachable_integration()),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateIntegration must answer 201, got {status} {integration}"
    );
    let integration_id = as_str(&integration, "integrationId");

    for route_key in route_keys {
        let (status, route) = call(
            emulator,
            "POST",
            &format!("/v2/apis/{api_id}/routes"),
            Some(json!({
                "routeKey": route_key,
                "target": format!("integrations/{integration_id}"),
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateRoute for {route_key:?} must answer 201, got {status} {route}"
        );
    }

    let (status, stage) = call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({ "stageName": stage_name, "autoDeploy": true })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateStage must answer 201, got {status} {stage}"
    );

    Deployed {
        api_id,
        endpoint_host,
    }
}

/// Every addressing that NAMES the api, as `(what a failing assertion calls it, host, the path
/// `invoke_path` is carried under)`.
fn addressings_naming_the_api(deployed: &Deployed) -> Vec<(&'static str, String, String)> {
    vec![
        (
            "the api's own execute-api host",
            deployed.endpoint_host.clone(),
            String::new(),
        ),
        (
            "the reserved rewriting of that host at this emulator's endpoint",
            EMULATOR_ENDPOINT.to_string(),
            format!("{LOCAL_ENDPOINT_PREFIX}/{}", deployed.api_id),
        ),
        (
            "the api id as the path's first segment at this emulator's endpoint",
            EMULATOR_ENDPOINT.to_string(),
            format!("/{}", deployed.api_id),
        ),
    ]
}

/// Assert one answer carries `status` and the `{"message": …}` sentence `sentence`, and that a
/// service answered it at all.
fn answered(case: &str, answer: &Answer, status: u16, sentence: &str) {
    assert_ne!(
        answer.error_type.as_deref(),
        Some(UNKNOWN_SERVICE),
        "case {case:?}: the address must be served by this service, got {}",
        answer.summary()
    );
    assert_eq!(
        answer.status, status,
        "case {case:?}: expected {status}, got {}",
        answer.summary()
    );
    assert_eq!(
        message(answer),
        sentence,
        "case {case:?}: expected the {sentence:?} body, got {}",
        answer.summary()
    );
}

/// A route key whose path begins with a segment of this service's control-plane path space is
/// matched at every addressing that names the api, exactly like its twin outside that space —
/// and a path the api has no route for is the endpoint's own `404` there.
#[tokio::test]
async fn a_route_path_in_the_control_plane_space_is_served_wherever_the_address_names_the_api() {
    let emulator = emulator();
    let deployed = deploy(
        &emulator,
        "an api whose route keys span the control-plane path space",
        "control-plane-space-api",
        &["GET /v2/ok", "GET /v1/ok"],
        ROOT_STAGE,
    )
    .await;

    // Rows differ along the path: the route key inside the control-plane space, its twin
    // outside it, and a path under that space the api has no route for.
    let paths: [(&str, &str, u16, &str); 3] = [
        (
            "a route key whose path is in the control-plane space",
            "/v2/ok",
            INTEGRATION_FAULT,
            INTEGRATION_FAULT_MESSAGE,
        ),
        (
            "its twin outside that space",
            "/v1/ok",
            INTEGRATION_FAULT,
            INTEGRATION_FAULT_MESSAGE,
        ),
        (
            "a path in that space the api has no route for",
            "/v2/apis",
            NOT_FOUND,
            NOT_FOUND_MESSAGE,
        ),
    ];

    for (addressing, host, base) in addressings_naming_the_api(&deployed) {
        for (path_case, invoke_path, status, sentence) in paths {
            let case = format!("{path_case} at {addressing}");
            let answer = send(
                &emulator,
                &host,
                "GET",
                &format!("{base}{invoke_path}"),
                &[],
            )
            .await;
            answered(&case, &answer, status, sentence);
        }
    }
}

/// The STAGE-ONLY addressing — a host that names no service and a path that names no api — is
/// where the control-plane path space is withheld: a stage NAMED like one of its segments is not
/// read out of the path there, while the same stage is reached through every addressing that
/// names the api.
#[tokio::test]
async fn the_control_plane_space_is_withheld_where_only_the_path_names_the_api() {
    let emulator = emulator();
    let case = "a stage named like a segment of the control-plane path space";
    let deployed = deploy(
        &emulator,
        case,
        "control-plane-space-stage-api",
        &["GET /apis"],
        "v2",
    )
    .await;

    // The stage-only addressing: nothing in the request names the api, and the first segment
    // spells this service's own control-plane space, so no service claims it.
    let unclaimed = send(&emulator, EMULATOR_ENDPOINT, "GET", "/v2/apis", &[]).await;
    assert_eq!(
        unclaimed.error_type.as_deref(),
        Some(UNKNOWN_SERVICE),
        "case {case:?}: a path that names no api must stay a control-plane call, got {}",
        unclaimed.summary()
    );

    // The same stage, at every addressing that names the api: resolved, matched and answered
    // its integration's own class.
    for (addressing, host, base) in addressings_naming_the_api(&deployed) {
        let case = format!("{case} at {addressing}");
        let answer = send(&emulator, &host, "GET", &format!("{base}/v2/apis"), &[]).await;
        answered(
            &case,
            &answer,
            INTEGRATION_FAULT,
            INTEGRATION_FAULT_MESSAGE,
        );
    }
}

/// A CUSTOM DOMAIN NAME is a host of the caller's own choosing, admitted as a record of the
/// account only once it is neither an address of this emulator nor a name in a zone AWS
/// publishes its own endpoints in — so no control-plane call arrives there either, and a route
/// key whose path is in the control-plane space is matched under the mapping's base path like
/// any other.
#[tokio::test]
async fn a_route_path_in_the_control_plane_space_is_served_through_a_custom_domain_name() {
    let (emulator, engine) = emulator_with_engine();
    let case = "a custom domain name mapped onto the stage that serves the api's root";
    let deployed = deploy(
        &emulator,
        case,
        "control-plane-space-domain-api",
        &["GET /v2/ok"],
        ROOT_STAGE,
    )
    .await;
    given_domain_name(&emulator, &engine, case, DOMAIN).await;
    given_mapping(&emulator, case, DOMAIN, &deployed.api_id, ROOT_STAGE, None).await;

    answered(
        case,
        &send(&emulator, DOMAIN, "GET", "/v2/ok", &[]).await,
        INTEGRATION_FAULT,
        INTEGRATION_FAULT_MESSAGE,
    );
    answered(
        "a path in that space the mapped stage has no route for",
        &send(&emulator, DOMAIN, "GET", "/v2/apis", &[]).await,
        NOT_FOUND,
        NOT_FOUND_MESSAGE,
    );
}
