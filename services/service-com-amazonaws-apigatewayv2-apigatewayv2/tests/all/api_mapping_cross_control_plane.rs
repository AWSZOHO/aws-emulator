// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHICH custom domain name — and WHICH api — an `ApiMapping`
//! operation resolves: the account's, whichever of API Gateway's two control planes created it.
//!
//! Every test drives the real `restJson1` request path — `MultiServiceRouter::dispatch` over a
//! signed `http::Request`, against an emulator holding BOTH control planes — so what is
//! asserted is the wire behaviour a client sees, not a handler called directly.
//!
//! The rules asserted here, each over a TABLE rather than over one request:
//!
//! * **A custom domain name is ONE resource of the account**, so every api-mapping operation
//!   resolves the `{DomainName}` its path names against the domain names the account holds in
//!   EITHER plane: the records this service creates (`CreateDomainName`, `POST /v2/domainnames`)
//!   and the records the older control plane that owns REST APIs creates
//!   (`apigateway:CreateDomainName`, `POST /domainnames`). The whole collection follows the same
//!   resolution — what a create reports is what `GetApiMapping` and `GetApiMappings` report,
//!   `UpdateApiMapping` rewrites it in place and `DeleteApiMapping` removes it, wherever the
//!   domain name lives.
//! * **An `ApiId` is addressed within the ACCOUNT**, whose apis both planes hold, so a mapping
//!   may name a REST API of the older plane exactly as it may name an api of this one; an id
//!   NEITHER plane holds is the missing resource `NotFoundException` reports.
//! * **The mapping of one base path of one domain name is ONE resource too**: a mapping written
//!   through this plane on a domain name the other plane holds is the mapping that plane
//!   addresses by its base path (`basepathmappings/{basePath}`) and the record the front door in
//!   front of that domain name routes a request by — so one base path carries one mapping,
//!   whichever plane wrote it, a request under it is SERVED by the stage the mapping names, and a
//!   removal through either plane is a removal.
//! * **Only a name NEITHER plane holds** is refused `NotFoundException` (404) with the fixed
//!   sentence `Invalid domain name identifier specified`.
//!
//! The rows vary what the rules generalise over: which plane holds the domain name, which plane
//! holds the api, the form of the mapping key (one segment, several segments, and none at all —
//! the root of the domain), and which operation of the collection is driven.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_apigatewayv2_apigatewayv2::state::{
    api_mapping_not_found_message, invalid_api_identifier_message, API_MAPPING_KEY_CONFLICT,
    INVALID_DOMAIN_NAME_IDENTIFIER, INVALID_STAGE_IDENTIFIER,
};

use crate::api_lifecycle::{
    as_str, assert_minted_id, call, emulator_with_rest_apis_and_engine, error_code, rest_endpoint,
    REGION,
};
use crate::published_invoke_socket_front_door::request;
use crate::rest_custom_domain_routing_rule_invoke::{given_domain_name, given_rest_api};

/// The stage every api of this suite is created with, and the stage every mapping routes to.
const STAGE: &str = "live";

/// Which control plane a resource was created through — the two stores an api-mapping path's
/// `{DomainName}`, and the `ApiId` in its body, are resolved against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plane {
    /// This service: `POST /v2/domainnames`, `POST /v2/apis`.
    HttpApis,
    /// The older control plane that owns REST APIs: `POST /domainnames`, `POST /restapis`.
    RestApis,
}

/// A well-formed ARN of a Certificate Manager certificate for `domain`.
///
/// No certificate manager is mounted in this suite, so nothing resolves it — what it is here
/// for is that a custom domain name of either plane PRESENTS a certificate, and the member that
/// names one takes an ARN.
fn certificate_arn(domain: &str) -> String {
    engine::emulator_arn("acm", REGION, &format!("certificate/{domain}"))
}

/// Create the custom domain name `domain` through `plane`, with the routing mode `routing_mode`
/// where the row names one, and assert the 201 both planes bind to their create.
async fn seed_domain_name(
    emulator: &MultiServiceRouter,
    plane: Plane,
    domain: &str,
    routing_mode: Option<&str>,
) {
    let (path, mut request) = match plane {
        Plane::HttpApis => (
            "/v2/domainnames",
            json!({
                "domainName": domain,
                "domainNameConfigurations": [{
                    "certificateArn": certificate_arn(domain),
                    "endpointType": "REGIONAL",
                }],
            }),
        ),
        Plane::RestApis => (
            "/domainnames",
            json!({
                "domainName": domain,
                "endpointConfiguration": { "types": ["REGIONAL"] },
                "regionalCertificateArn": certificate_arn(domain),
            }),
        ),
    };
    if let Some(routing_mode) = routing_mode {
        request["routingMode"] = json!(routing_mode);
    }
    let (status, body) = call(emulator, "POST", path, Some(request)).await;
    assert_eq!(
        status, 201,
        "seeding {domain:?} through {plane:?}: expected 201 from CreateDomainName, got \
         {status} {body}"
    );
}

/// Create one api with the stage [`STAGE`] through `plane` and answer its identifier — the
/// reference a mapping's `ApiId` names.
async fn seed_api(emulator: &MultiServiceRouter, plane: Plane, name: &str) -> String {
    match plane {
        Plane::RestApis => rest_endpoint(emulator, name, STAGE).await,
        Plane::HttpApis => {
            let (status, body) = call(
                emulator,
                "POST",
                "/v2/apis",
                Some(json!({ "name": name, "protocolType": "HTTP" })),
            )
            .await;
            assert_eq!(
                status, 201,
                "seeding api {name:?}: expected 201 from CreateApi, got {status} {body}"
            );
            let api_id = as_str(&body, "apiId");
            let (status, stage) = call(
                emulator,
                "POST",
                &format!("/v2/apis/{api_id}/stages"),
                Some(json!({ "stageName": STAGE })),
            )
            .await;
            assert_eq!(
                status, 201,
                "seeding stage {STAGE:?} of api {name:?}: expected 201 from CreateStage, got \
                 {status} {stage}"
            );
            api_id
        }
    }
}

async fn create_api_mapping(
    emulator: &MultiServiceRouter,
    domain: &str,
    request: &Value,
) -> (u16, Value) {
    call(
        emulator,
        "POST",
        &format!("/v2/domainnames/{domain}/apimappings"),
        Some(request.clone()),
    )
    .await
}

async fn get_api_mapping(
    emulator: &MultiServiceRouter,
    domain: &str,
    api_mapping_id: &str,
) -> (u16, Value) {
    call(
        emulator,
        "GET",
        &format!("/v2/domainnames/{domain}/apimappings/{api_mapping_id}"),
        None,
    )
    .await
}

async fn get_api_mappings(emulator: &MultiServiceRouter, domain: &str) -> (u16, Value) {
    call(
        emulator,
        "GET",
        &format!("/v2/domainnames/{domain}/apimappings"),
        None,
    )
    .await
}

async fn update_api_mapping(
    emulator: &MultiServiceRouter,
    domain: &str,
    api_mapping_id: &str,
    request: &Value,
) -> (u16, Value) {
    call(
        emulator,
        "PATCH",
        &format!("/v2/domainnames/{domain}/apimappings/{api_mapping_id}"),
        Some(request.clone()),
    )
    .await
}

async fn delete_api_mapping(
    emulator: &MultiServiceRouter,
    domain: &str,
    api_mapping_id: &str,
) -> (u16, Value) {
    call(
        emulator,
        "DELETE",
        &format!("/v2/domainnames/{domain}/apimappings/{api_mapping_id}"),
        None,
    )
    .await
}

/// `apigateway:GetBasePathMapping` — the OTHER plane's reader of the same mapping, which
/// addresses it by the base path it answers to.
async fn get_base_path_mapping(
    emulator: &MultiServiceRouter,
    domain: &str,
    base_path: &str,
) -> (u16, Value) {
    call(
        emulator,
        "GET",
        &format!("/domainnames/{domain}/basepathmappings/{base_path}"),
        None,
    )
    .await
}

/// The mappings a listing reports, in the order it reported them.
fn listed(body: &Value) -> Vec<Value> {
    body["items"].as_array().cloned().unwrap_or_default()
}

/// Assert that `body` reports the mapping `request` describes.
fn assert_reports_mapping(case: &str, what: &str, body: &Value, request: &Value) {
    for member in ["apiId", "stage", "apiMappingKey"] {
        assert_eq!(
            body[member], request[member],
            "case {case:?}: expected {what} to report {member} {:?}, got {body}",
            request[member]
        );
    }
}

/// One row of the table: a domain name created through one plane, an api created through one
/// plane, and the mapping key written on it.
struct Row {
    label: &'static str,
    domain_plane: Plane,
    domain: &'static str,
    api_plane: Plane,
    /// The `apiMappingKey` the create carries, or `None` for the ROOT mapping of the domain.
    key: Option<&'static str>,
    /// The key the mapping is MOVED to by the update.
    moved_to: &'static str,
}

/// The rows span both planes for the domain name AND for the api, and the forms a base path
/// takes: one segment, several segments, and none at all.
fn rows() -> Vec<Row> {
    vec![
        Row {
            label: "a REST-plane domain name mapping a REST api",
            domain_plane: Plane::RestApis,
            domain: "rest-domain-rest-api.example.com",
            api_plane: Plane::RestApis,
            key: Some("r"),
            moved_to: "moved",
        },
        Row {
            label: "a REST-plane domain name mapping a REST api on several segments",
            domain_plane: Plane::RestApis,
            domain: "rest-domain-deep-path.example.com",
            api_plane: Plane::RestApis,
            key: Some("orders/v2"),
            moved_to: "orders/v3",
        },
        Row {
            label: "a REST-plane domain name mapping a REST api at its root",
            domain_plane: Plane::RestApis,
            domain: "rest-domain-root.example.com",
            api_plane: Plane::RestApis,
            key: None,
            moved_to: "root-moved",
        },
        Row {
            label: "a REST-plane domain name mapping an api of this plane",
            domain_plane: Plane::RestApis,
            domain: "rest-domain-http-api.example.com",
            api_plane: Plane::HttpApis,
            key: Some("h"),
            moved_to: "h2",
        },
        Row {
            label: "a domain name of this plane mapping a REST api",
            domain_plane: Plane::HttpApis,
            domain: "http-domain-rest-api.example.com",
            api_plane: Plane::RestApis,
            key: Some("r"),
            moved_to: "moved",
        },
        Row {
            label: "a domain name of this plane mapping an api of this plane",
            domain_plane: Plane::HttpApis,
            domain: "http-domain-http-api.example.com",
            api_plane: Plane::HttpApis,
            key: Some("h"),
            moved_to: "h2",
        },
    ]
}

#[tokio::test]
async fn an_api_mapping_lives_on_a_custom_domain_name_either_control_plane_holds() {
    let (emulator, _engine) = emulator_with_rest_apis_and_engine();
    let rest_api = seed_api(&emulator, Plane::RestApis, "cross-plane-rest-api").await;
    let http_api = seed_api(&emulator, Plane::HttpApis, "cross-plane-http-api").await;

    for row in rows() {
        let Row {
            label,
            domain_plane,
            domain,
            api_plane,
            key,
            moved_to,
        } = row;
        seed_domain_name(&emulator, domain_plane, domain, None).await;
        let api_id = match api_plane {
            Plane::RestApis => rest_api.clone(),
            Plane::HttpApis => http_api.clone(),
        };
        let mut request = json!({ "apiId": api_id, "stage": STAGE });
        if let Some(key) = key {
            request["apiMappingKey"] = json!(key);
        }

        // The create answers the mapping it stored, under an identifier it minted.
        let (status, created) = create_api_mapping(&emulator, domain, &request).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected 200 from CreateApiMapping, got {status} {created}"
        );
        let api_mapping_id = as_str(&created, "apiMappingId");
        assert_minted_id(label, "apiMappingId", &api_mapping_id);
        assert_reports_mapping(label, "CreateApiMapping", &created, &request);

        // And it PERSISTED it: the single-resource reader and the listing report the same
        // mapping.
        let (status, read) = get_api_mapping(&emulator, domain, &api_mapping_id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected 200 from GetApiMapping, got {status} {read}"
        );
        assert_eq!(
            read, created,
            "case {label:?}: expected GetApiMapping to report {created}, got {read}"
        );
        let (status, page) = get_api_mappings(&emulator, domain).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected 200 from GetApiMappings, got {status} {page}"
        );
        assert_eq!(
            listed(&page),
            vec![created.clone()],
            "case {label:?}: expected GetApiMappings to report exactly the created mapping, \
             got {page}"
        );

        // A patch moves the base path the mapping answers to, in place: the identifier is the
        // mapping's identity and the reader reports the patched mapping under it.
        let patch = json!({ "apiId": api_id, "apiMappingKey": moved_to });
        let (status, patched) = update_api_mapping(&emulator, domain, &api_mapping_id, &patch).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected 200 from UpdateApiMapping, got {status} {patched}"
        );
        assert_eq!(
            (
                as_str(&patched, "apiMappingId"),
                as_str(&patched, "apiMappingKey"),
                as_str(&patched, "stage")
            ),
            (
                api_mapping_id.clone(),
                moved_to.to_string(),
                STAGE.to_string()
            ),
            "case {label:?}: expected the patch to keep the identifier and the stage and move \
             the key to {moved_to:?}, got {patched}"
        );
        let (_, read) = get_api_mapping(&emulator, domain, &api_mapping_id).await;
        assert_eq!(
            read, patched,
            "case {label:?}: expected GetApiMapping to report the patched mapping {patched}, \
             got {read}"
        );

        // And a delete removes it, wherever the domain name lives.
        let (status, deleted) = delete_api_mapping(&emulator, domain, &api_mapping_id).await;
        assert_eq!(
            status, 204,
            "case {label:?}: expected 204 from DeleteApiMapping, got {status} {deleted}"
        );
        let (status, gone) = get_api_mapping(&emulator, domain, &api_mapping_id).await;
        assert_eq!(
            (status, error_code(&gone), as_str(&gone, "message")),
            (
                404,
                "NotFoundException".to_string(),
                api_mapping_not_found_message(&api_mapping_id)
            ),
            "case {label:?}: expected the deleted mapping to be gone, got {status} {gone}"
        );
        let (_, page) = get_api_mappings(&emulator, domain).await;
        assert!(
            listed(&page).is_empty(),
            "case {label:?}: expected no mapping to be left, got {page}"
        );
    }
}

#[tokio::test]
async fn one_base_path_of_one_domain_name_carries_one_mapping_in_either_plane() {
    let (emulator, _engine) = emulator_with_rest_apis_and_engine();
    let domain = "one-resource.example.com";
    // A routing-rule domain name of the other plane: the arrangement a REST API is put behind a
    // custom domain name with, where the mapping is what a request no rule matches falls to.
    seed_domain_name(
        &emulator,
        Plane::RestApis,
        domain,
        Some("ROUTING_RULE_THEN_BASE_PATH_MAPPING"),
    )
    .await;
    let rest_api = seed_api(&emulator, Plane::RestApis, "one-resource-api").await;

    // Written through THIS plane, on a domain name the other plane holds.
    let request = json!({ "apiId": rest_api, "stage": STAGE, "apiMappingKey": "r" });
    let (status, created) = create_api_mapping(&emulator, domain, &request).await;
    assert_eq!(
        status, 200,
        "expected 200 from CreateApiMapping on a domain name the other plane holds, got \
         {status} {created}"
    );
    let api_mapping_id = as_str(&created, "apiMappingId");

    // The OTHER plane addresses that same mapping by the base path it answers to — the record
    // its own front door routes a request by.
    let (status, held) = get_base_path_mapping(&emulator, domain, "r").await;
    assert_eq!(
        (
            status,
            as_str(&held, "basePath"),
            as_str(&held, "restApiId"),
            as_str(&held, "stage")
        ),
        (200, "r".to_string(), rest_api.clone(), STAGE.to_string()),
        "expected the other plane to report the mapping this plane wrote, got {status} {held}"
    );

    // And a mapping written through the OTHER plane is a mapping of the same collection: this
    // plane reports it, under an identifier of its own.
    let (status, written) = call(
        &emulator,
        "POST",
        &format!("/domainnames/{domain}/basepathmappings"),
        Some(json!({ "basePath": "b", "restApiId": rest_api, "stage": STAGE })),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected 201 from CreateBasePathMapping, got {status} {written}"
    );
    let (_, page) = get_api_mappings(&emulator, domain).await;
    // The listing pages over `ApiMappingId` order, which is not base-path order, so what is
    // asserted is WHICH mappings it reports.
    let mut keys: Vec<String> = listed(&page)
        .iter()
        .map(|mapping| as_str(mapping, "apiMappingKey"))
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        vec!["b".to_string(), "r".to_string()],
        "expected both planes' mappings to be reported by GetApiMappings, got {page}"
    );
    for mapping in listed(&page) {
        assert_minted_id(
            "a mapping of either plane",
            "apiMappingId",
            &as_str(&mapping, "apiMappingId"),
        );
    }

    // One base path carries ONE mapping, whichever plane wrote the one already there.
    for (case, key) in [
        ("the base path this plane wrote", "r"),
        ("the base path the other plane wrote", "b"),
    ] {
        let (status, refused) = create_api_mapping(
            &emulator,
            domain,
            &json!({ "apiId": rest_api, "stage": STAGE, "apiMappingKey": key }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), as_str(&refused, "message")),
            (
                409,
                "ConflictException".to_string(),
                API_MAPPING_KEY_CONFLICT.to_string()
            ),
            "case {case:?}: expected the second claim on {key:?} to be refused, got \
             {status} {refused}"
        );
    }

    // And a removal through this plane is a removal: the other plane holds the mapping no more.
    let (status, deleted) = delete_api_mapping(&emulator, domain, &api_mapping_id).await;
    assert_eq!(
        status, 204,
        "expected 204 from DeleteApiMapping, got {status} {deleted}"
    );
    let (status, gone) = get_base_path_mapping(&emulator, domain, "r").await;
    assert_eq!(
        status, 404,
        "expected the other plane to hold the removed mapping no more, got {status} {gone}"
    );
}

/// The status and sentence the front door of a custom domain name turns away a request no
/// statement of the record answers with — the refusal API Gateway answers a request that reaches
/// no api of the account with.
const NO_STATEMENT: u16 = 403;

#[tokio::test(flavor = "multi_thread")]
async fn a_mapping_written_through_this_plane_is_what_the_domain_names_front_door_serves() {
    let case = "a mapping written through this plane on a REST custom domain name";
    let (emulator, _engine) = emulator_with_rest_apis_and_engine();
    // The api whose own integration response names it, so a served answer proves WHICH stage
    // served it rather than merely that something answered.
    let api = given_rest_api(&emulator, case, "mapped").await;
    let domain = "served-mapping.rest.example.com";
    // The arrangement a REST API is put behind a custom domain name with: the record evaluates
    // its routing rules and falls through to its mappings.
    let published = given_domain_name(
        &emulator,
        case,
        domain,
        "ROUTING_RULE_THEN_BASE_PATH_MAPPING",
    )
    .await;

    let (status, created) = create_api_mapping(
        &emulator,
        domain,
        &json!({ "apiId": api, "stage": STAGE, "apiMappingKey": "r" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from CreateApiMapping, got {status} {created}"
    );

    // The mapping is the record the front door in front of that domain name ROUTES a request
    // by: a caller that pointed its own DNS record at the published address and asks under the
    // base path the mapping claims is answered by the stage it names.
    let answer = request(case, &published, "GET", "/r/x", domain, &[]).await;
    assert_eq!(
        (answer.status, answer.json()),
        (200, json!({ "api": "mapped" })),
        "case {case:?}: expected the mapped stage to answer, got {answer:?}"
    );

    // And a path no mapping of the record claims reaches no api at all.
    let unmapped = request(case, &published, "GET", "/nope/x", domain, &[]).await;
    assert_eq!(
        unmapped.status, NO_STATEMENT,
        "case {case:?}: expected a path no mapping claims to reach no api, got {unmapped:?}"
    );
}

#[tokio::test]
async fn only_a_name_neither_plane_holds_and_an_api_neither_plane_holds_are_refused() {
    let (emulator, _engine) = emulator_with_rest_apis_and_engine();
    let rest_domain = "refusals-rest.example.com";
    let own_domain = "refusals-http.example.com";
    seed_domain_name(&emulator, Plane::RestApis, rest_domain, None).await;
    seed_domain_name(&emulator, Plane::HttpApis, own_domain, None).await;
    let rest_api = seed_api(&emulator, Plane::RestApis, "refusals-api").await;
    let absent = "nobody.example.com";

    // Every operation of the collection, against a name NEITHER plane holds.
    let (status, created) = create_api_mapping(
        &emulator,
        absent,
        &json!({ "apiId": rest_api, "stage": STAGE }),
    )
    .await;
    let mut refusals = vec![("CreateApiMapping", status, created)];
    for (operation, answer) in [
        ("GetApiMapping", get_api_mapping(&emulator, absent, "aaaaaa").await),
        ("GetApiMappings", get_api_mappings(&emulator, absent).await),
        (
            "UpdateApiMapping",
            update_api_mapping(&emulator, absent, "aaaaaa", &json!({ "apiId": rest_api })).await,
        ),
        (
            "DeleteApiMapping",
            delete_api_mapping(&emulator, absent, "aaaaaa").await,
        ),
    ] {
        refusals.push((operation, answer.0, answer.1));
    }
    for (operation, status, body) in refusals {
        assert_eq!(
            (status, error_code(&body), as_str(&body, "message")),
            (
                404,
                "NotFoundException".to_string(),
                INVALID_DOMAIN_NAME_IDENTIFIER.to_string()
            ),
            "case {operation:?}: expected the missing domain name to be reported, got \
             {status} {body}"
        );
    }

    // And on a domain name EITHER plane holds, the api the body names is resolved against both
    // planes too: an id neither holds is the missing resource, and a stage the resolved api
    // does not hold is incomplete-or-incorrect input.
    for (case, domain) in [
        ("a domain name the other plane holds", rest_domain),
        ("a domain name of this plane", own_domain),
    ] {
        let (status, refused) = create_api_mapping(
            &emulator,
            domain,
            &json!({ "apiId": "nosuchapi01", "stage": STAGE }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), as_str(&refused, "message")),
            (
                404,
                "NotFoundException".to_string(),
                invalid_api_identifier_message("nosuchapi01")
            ),
            "case {case:?}: expected the missing api to be reported, got {status} {refused}"
        );

        let (status, refused) = create_api_mapping(
            &emulator,
            domain,
            &json!({ "apiId": rest_api, "stage": "nosuchstage" }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), as_str(&refused, "message")),
            (
                400,
                "BadRequestException".to_string(),
                INVALID_STAGE_IDENTIFIER.to_string()
            ),
            "case {case:?}: expected the unusable stage reference to be refused, got \
             {status} {refused}"
        );
    }
}
