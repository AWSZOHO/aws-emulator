// SPDX-License-Identifier: CC0-1.0

//! The wire form of this service's `@timestampFormat("date-time")` members.
//!
//! RULE: a structure member whose target carries `@timestampFormat("date-time")` travels
//! on the restJson1 wire as an RFC 3339 / ISO-8601 date-time STRING — never as the epoch
//! NUMBER the protocol's default timestamp encoding would produce — and the string names the
//! instant the service holds for it to the MILLISECOND: a fractional-second component of
//! exactly three digits, on every instant, closed by the `Z` offset.
//!
//! RFC 3339 makes that component optional and leaves its width to the writer, so the format
//! alone does not settle a member's text; this service states every one of them at one width,
//! which is what makes two reads of one record, and a value captured from the real service,
//! comparable as text.
//!
//! Every timestamp member of this service targets `__timestampIso8601`
//! (`smithy_query(query="shape", shape="__timestampIso8601")` reports
//! `"timestampFormat": "date-time"`), so the rule reaches every shape that reports one.
//! This suite covers the portal, portal-product, product-page, product-REST-endpoint-page
//! and VPC-link shapes — `lastModified`, `lastPublished`, `logoLastUploaded` and
//! `createdDate` — and the api, stage and deployment shapes, whose `createdDate` and
//! `lastUpdatedDate` the control plane reports on every create, read, update and list
//! path. `DomainNameConfiguration$CertificateUploadDate` is the one `date-time` member no
//! response of this emulator carries: nothing is uploaded here, so the service leaves it
//! unset (`state::DomainNameEndpoint::to_wire`), and the shape a request also carries
//! keeps the generated schema that enforces its members' constraints.
//!
//! The rule is checked twice over, at both ends of the mechanism that carries it:
//!
//! * on the WIRE, over a table spanning the resource families and every path that
//!   reports an instant for them — create, read, update, list and (for an api) import and
//!   reimport — including the round trip back to the instant the create reported (so a
//!   well-formed string naming the wrong moment fails too), and the width of every one of
//!   them, which a separate table pins digit for digit by rendering chosen instants through
//!   the codec the protocol serializes a response with;
//! * on the SCHEMA, because the member schema's `timestamp_format()` is the single thing
//!   the JSON codec consults (`vendor/smithy-schema-server/src/json.rs::write_timestamp`),
//!   read against the shipped Smithy model itself rather than against a copied list — so
//!   every member of every hand-written schema is a row, the non-timestamp members acting
//!   as the control rows that must report NO format.
//!
//! The harness (router, request signing, response parsing) is the one `api_lifecycle.rs`
//! already builds; this suite drives it rather than copying it.

use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aws_smithy_schema::codec::Codec;
use aws_smithy_schema::serde::{SerializableStruct, ShapeSerializer};
use aws_smithy_schema::traits::TimestampFormat;
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::json::JsonCodec;
use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_apigatewayv2_apigatewayv2::ops::types::{
    Api, CreateApiOutput, CreateDeploymentOutput, CreatePortalOutput, CreatePortalProductOutput,
    CreateProductPageOutput, CreateProductRestEndpointPageOutput, CreateStageOutput,
    CreateVpcLinkOutput, Deployment, GetApiOutput, GetApisOutput, GetDeploymentOutput,
    GetDeploymentsOutput, GetPortalOutput, GetPortalProductOutput, GetProductPageOutput,
    GetProductRestEndpointPageOutput, GetStageOutput, GetStagesOutput, GetVpcLinkOutput,
    ImportApiOutput, PortalContent, PortalProductSummary, PortalSummary, PortalTheme,
    ProductPageSummaryNoBody,
    ProductRestEndpointPageSummaryNoBody, ReimportApiOutput, Stage, UpdateApiOutput,
    UpdateDeploymentOutput, UpdatePortalOutput, UpdatePortalProductOutput, UpdateProductPageOutput,
    UpdateProductRestEndpointPageOutput, UpdateStageOutput, UpdateVpcLinkOutput, VpcLink,
};
use service_com_amazonaws_apigatewayv2_apigatewayv2::state::{to_timestamp, PORTAL_BUILD};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator_with_rest_apis, rest_endpoint};
use crate::portal_lifecycle::portal_content;

/// This service's Smithy namespace, the prefix of every shape id below.
pub(crate) const NAMESPACE: &str = "com.amazonaws.apigatewayv2";

/// How far a reported instant may sit from this test's clock reading, in seconds. The
/// point of the assertion is that the member reads the write instant rather than zero or a
/// fixed literal, so the slack is generous.
const INSTANT_SLACK_SECONDS: f64 = 60.0;

/// One document a path answered, and the member paths of it that must carry a date-time.
struct Reported {
    case: String,
    document: Value,
    /// Dotted member paths — `lastModified`, or `portalContent.theme.logoLastUploaded` for
    /// a member of a nested structure.
    members: Vec<&'static str>,
}

/// The value at a dotted member path, or `None` when any step of it is absent.
fn at_path<'doc>(document: &'doc Value, path: &str) -> Option<&'doc Value> {
    let mut cursor = document;
    for step in path.split('.') {
        cursor = cursor.get(step)?;
    }
    Some(cursor)
}

/// One instant as this service states it: the date-time of RFC 3339 carrying exactly three
/// fractional-second digits — the tree's one millisecond-wide rendering, which is what the
/// member writer under test renders through.
fn millisecond_text(value: &DateTime) -> Option<String> {
    ::service_common::date_time_json::date_time_text_with(
        value,
        ::service_common::date_time_json::FractionalSeconds::Milliseconds,
    )
}

/// Assert one date-time string's fractional-second component is exactly three digits, read
/// off the text itself rather than through the renderer, so a renderer that stated another
/// width fails here.
fn assert_millisecond_wide(case: &str, path: &str, text: &str) {
    let time_of_day = text.split_once('T').map(|(_, after)| after).unwrap_or(text);
    let fraction = time_of_day.split_once('.').map(|(_, fraction)| fraction);
    let digits = fraction
        .and_then(|fraction| fraction.strip_suffix('Z'))
        .unwrap_or_default();
    assert!(
        digits.len() == 3 && digits.bytes().all(|digit| digit.is_ascii_digit()),
        "case {case:?}: {path} must state the instant to the millisecond — exactly three \
         fractional-second digits before the Z offset — got {text:?}"
    );
}

/// Assert `path` of `document` is the RFC 3339 date-time string the rule requires, and
/// answer the instant it names in epoch milliseconds.
///
/// The failure messages name the two ways the rule is broken: a non-string (which is what
/// the protocol default's epoch NUMBER is) and a string no date-time parser accepts.
fn date_time_millis(case: &str, document: &Value, path: &str) -> i64 {
    let value = at_path(document, path)
        .unwrap_or_else(|| panic!("case {case:?}: the response must report {path}, got {document}"));
    let text = value.as_str().unwrap_or_else(|| {
        panic!(
            "case {case:?}: {path} targets a shape marked @timestampFormat(\"date-time\"), so it \
             must be an RFC 3339 string and never the protocol-default epoch number, got {value}"
        )
    });
    let parsed = DateTime::from_str(text, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {path} = {text:?} must parse as an RFC 3339 date-time: {error}")
    });
    // Smithy's `date-time` is RFC 3339 with a `Z` offset, so the two designators are part
    // of the form a generated SDK's parser is handed.
    assert!(
        text.contains('T') && text.ends_with('Z'),
        "case {case:?}: {path} must carry the T separator and the Z offset, got {text:?}"
    );
    // The width: the fractional-second component is exactly three digits on every instant,
    // so a client reading this member gets one form whatever the host clock's resolution is.
    assert_millisecond_wide(case, path, text);
    // And the string is that rendering OF THE INSTANT IT NAMES: re-rendering the parsed value
    // at the same width reproduces it, so no digit of the instant was dropped or invented on
    // the way out.
    let rerendered = millisecond_text(&parsed);
    assert_eq!(
        rerendered.as_deref(),
        Some(text),
        "case {case:?}: {path} must be the millisecond-wide RFC 3339 rendering of the instant \
         it names"
    );
    parsed
        .to_millis()
        .unwrap_or_else(|error| panic!("case {case:?}: {path} = {text:?} is unrepresentable: {error}"))
}

/// This test's own clock reading, in epoch seconds.
fn now_seconds() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs_f64())
        .unwrap_or_default()
}

/// The `items` collection of a list response.
fn items(case: &str, body: &Value) -> Vec<Value> {
    body.get("items")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: the list must report items, got {body}"))
        .clone()
}

/// The element of `items` whose `id_member` is `id`.
fn listed(case: &str, body: &Value, id_member: &str, id: &str) -> Value {
    items(case, body)
        .into_iter()
        .find(|item| item.get(id_member).and_then(Value::as_str) == Some(id))
        .unwrap_or_else(|| panic!("case {case:?}: the list must report {id}, got {body}"))
}

/// Long enough for a portal build the service owes the clock to have come due.
fn past_the_build() -> Duration {
    PORTAL_BUILD + Duration::from_millis(400)
}

/// Drive every path of the five resource families that reports an instant, and answer what
/// each one reported.
async fn reported_documents(emulator: &MultiServiceRouter) -> Vec<Reported> {
    let mut rows: Vec<Reported> = Vec::new();

    // ---- The portal product: `lastModified` on create, read, update and list.
    let (status, product) = call(
        emulator,
        "POST",
        "/v2/portalproducts",
        Some(json!({ "displayName": "Timestamped product" })),
    )
    .await;
    assert_eq!(status, 201, "CreatePortalProduct must answer 201, got {status} {product}");
    let product_id = as_str(&product, "portalProductId");
    let product_uri = format!("/v2/portalproducts/{product_id}");

    let (_, fetched_product) = call(emulator, "GET", &product_uri, None).await;
    let (_, updated_product) = call(
        emulator,
        "PATCH",
        &product_uri,
        Some(json!({ "description": "an update moves the instant" })),
    )
    .await;
    let (_, listed_products) = call(emulator, "GET", "/v2/portalproducts", None).await;

    for (case, document) in [
        ("CreatePortalProduct", product.clone()),
        ("GetPortalProduct", fetched_product.clone()),
        ("UpdatePortalProduct", updated_product),
        (
            "ListPortalProducts item",
            listed(
                "ListPortalProducts item",
                &listed_products,
                "portalProductId",
                &product_id,
            ),
        ),
    ] {
        rows.push(Reported {
            case: case.to_string(),
            document,
            members: vec!["lastModified"],
        });
    }

    // ---- The product page: `lastModified` on create, read, update and list.
    let pages_uri = format!("{product_uri}/productpages");
    let (status, page) = call(
        emulator,
        "POST",
        &pages_uri,
        Some(json!({ "displayContent": { "title": "Getting started", "body": "Call it" } })),
    )
    .await;
    assert_eq!(status, 201, "CreateProductPage must answer 201, got {status} {page}");
    let page_id = as_str(&page, "productPageId");
    let page_uri = format!("{pages_uri}/{page_id}");

    let (_, fetched_page) = call(emulator, "GET", &page_uri, None).await;
    let (_, updated_page) = call(
        emulator,
        "PATCH",
        &page_uri,
        Some(json!({ "displayContent": { "title": "Getting started", "body": "Call it twice" } })),
    )
    .await;
    // `ListProductPages` is still a stub (501), so its element shape
    // (`ProductPageSummaryNoBody`) is covered by the schema test alone until that
    // operation's own issue implements it.
    for (case, document) in [
        ("CreateProductPage", page.clone()),
        ("GetProductPage", fetched_page.clone()),
        ("UpdateProductPage", updated_page),
    ] {
        rows.push(Reported {
            case: case.to_string(),
            document,
            members: vec!["lastModified"],
        });
    }

    // ---- The product REST endpoint page: the same member on its own four paths. The REST
    // endpoint it documents is created through the service that OWNS REST APIs, since a
    // write naming an endpoint the account does not have is refused.
    let endpoint_pages_uri = format!("{product_uri}/productrestendpointpages");
    let rest_api = rest_endpoint(emulator, "timestamps-rest", "prod").await;
    let (status, endpoint_page) = call(
        emulator,
        "POST",
        &endpoint_pages_uri,
        Some(json!({
            "restEndpointIdentifier": {
                "identifierParts": {
                    "restApiId": rest_api,
                    "stage": "prod",
                    "method": "GET",
                    "path": "/orders"
                }
            }
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "CreateProductRestEndpointPage must answer 201, got {status} {endpoint_page}"
    );
    let endpoint_page_id = as_str(&endpoint_page, "productRestEndpointPageId");
    let endpoint_page_uri = format!("{endpoint_pages_uri}/{endpoint_page_id}");

    let (_, fetched_endpoint_page) = call(emulator, "GET", &endpoint_page_uri, None).await;
    let (_, updated_endpoint_page) = call(
        emulator,
        "PATCH",
        &endpoint_page_uri,
        Some(json!({ "tryItState": "ENABLED" })),
    )
    .await;
    let (_, listed_endpoint_pages) = call(emulator, "GET", &endpoint_pages_uri, None).await;
    for (case, document) in [
        ("CreateProductRestEndpointPage", endpoint_page.clone()),
        ("GetProductRestEndpointPage", fetched_endpoint_page.clone()),
        ("UpdateProductRestEndpointPage", updated_endpoint_page),
        (
            "ListProductRestEndpointPages item",
            listed(
                "ListProductRestEndpointPages item",
                &listed_endpoint_pages,
                "productRestEndpointPageId",
                &endpoint_page_id,
            ),
        ),
    ] {
        rows.push(Reported {
            case: case.to_string(),
            document,
            members: vec!["lastModified"],
        });
    }

    // ---- The portal: `lastModified` and the nested `logoLastUploaded` on create, read,
    // update and list, plus `lastPublished` once a publish has settled.
    let (status, portal) = call(
        emulator,
        "POST",
        "/v2/portals",
        Some(json!({
            "authorization": { "none": {} },
            "endpointConfiguration": { "none": {} },
            "portalContent": portal_content("Timestamped portal"),
            "logoUri": "s3://example-portal-assets/logo.png"
        })),
    )
    .await;
    assert_eq!(status, 201, "CreatePortal must answer 201, got {status} {portal}");
    let portal_id = as_str(&portal, "portalId");
    let portal_uri = format!("/v2/portals/{portal_id}");

    let (_, fetched_portal) = call(emulator, "GET", &portal_uri, None).await;
    let (_, updated_portal) = call(
        emulator,
        "PATCH",
        &portal_uri,
        Some(json!({ "rumAppMonitorName": "timestamped-monitor" })),
    )
    .await;
    let (_, listed_portals) = call(emulator, "GET", "/v2/portals", None).await;

    let portal_members = vec!["lastModified", "portalContent.theme.logoLastUploaded"];
    for (case, document) in [
        ("CreatePortal", portal.clone()),
        ("GetPortal", fetched_portal.clone()),
        ("UpdatePortal", updated_portal),
        (
            "ListPortals item",
            listed("ListPortals item", &listed_portals, "portalId", &portal_id),
        ),
    ] {
        rows.push(Reported {
            case: case.to_string(),
            document,
            members: portal_members.clone(),
        });
    }

    // A publish is server-managed: the portal reports the publication once the build's
    // span has passed, so the instant is read after it comes due.
    let (status, accepted) = call(
        emulator,
        "POST",
        &format!("{portal_uri}/publish"),
        Some(json!({ "description": "the first publication" })),
    )
    .await;
    assert_eq!(status, 202, "PublishPortal must answer 202, got {status} {accepted}");
    sleep(past_the_build());
    let (_, published) = call(emulator, "GET", &portal_uri, None).await;
    rows.push(Reported {
        case: "GetPortal once the publish has settled".to_string(),
        document: published,
        members: vec![
            "lastModified",
            "lastPublished",
            "portalContent.theme.logoLastUploaded",
        ],
    });

    // ---- The VPC link: `createdDate` on create, read, update and list.
    let (status, link) = call(
        emulator,
        "POST",
        "/v2/vpclinks",
        Some(json!({ "name": "timestamped", "subnetIds": ["subnet-0a1b2c3d"] })),
    )
    .await;
    assert_eq!(status, 201, "CreateVpcLink must answer 201, got {status} {link}");
    let link_id = as_str(&link, "vpcLinkId");
    let link_uri = format!("/v2/vpclinks/{link_id}");

    let (_, fetched_link) = call(emulator, "GET", &link_uri, None).await;
    let (_, updated_link) = call(
        emulator,
        "PATCH",
        &link_uri,
        Some(json!({ "name": "timestamped-renamed" })),
    )
    .await;
    // `GetVpcLinks` is still a stub (501), so the `VpcLink` element shape is covered by
    // the schema test alone until that operation's own issue implements it.
    for (case, document) in [
        ("CreateVpcLink", link.clone()),
        ("GetVpcLink", fetched_link.clone()),
        ("UpdateVpcLink", updated_link),
    ] {
        rows.push(Reported {
            case: case.to_string(),
            document,
            members: vec!["createdDate"],
        });
    }

    // The created instant a resource reports is the SAME on the create and on the read
    // that follows it: a date-time string naming another moment fails here.
    for (case, created, fetched, member) in [
        ("portal product", &product, &fetched_product, "lastModified"),
        ("product page", &page, &fetched_page, "lastModified"),
        (
            "product REST endpoint page",
            &endpoint_page,
            &fetched_endpoint_page,
            "lastModified",
        ),
        ("portal", &portal, &fetched_portal, "lastModified"),
        ("VPC link", &link, &fetched_link, "createdDate"),
    ] {
        let on_create = date_time_millis(case, created, member);
        let on_read = date_time_millis(case, fetched, member);
        assert_eq!(
            on_create, on_read,
            "case {case:?}: the read must report the instant the create did for {member}, \
             got {on_create} ms then {on_read} ms"
        );
    }

    rows
}

/// The OpenAPI definition the import and reimport rows carry: one path served by one
/// HTTP-proxy integration.
fn imported_definition(title: &str) -> String {
    json!({
        "openapi": "3.0.1",
        "info": { "title": title, "version": "1" },
        "paths": {
            "/items": {
                "get": {
                    "x-amazon-apigateway-integration": {
                        "type": "http_proxy",
                        "httpMethod": "GET",
                        "uri": "https://items.example.com/items"
                    }
                }
            }
        }
    })
    .to_string()
}

/// Drive every path of the api, stage and deployment families that reports an instant, and
/// answer what each one reported.
///
/// The rows vary what the rule generalises over: the resource family, the member
/// (`createdDate`, `lastUpdatedDate`), the path that reports it (create, read, update,
/// list, import, reimport), the api's protocol type, and whether the stage carries the
/// map-of-structure `routeSettings` member that sits beside the timestamps in the same
/// shape.
async fn reported_control_plane_documents(emulator: &MultiServiceRouter) -> Vec<Reported> {
    let mut rows: Vec<Reported> = Vec::new();

    // ---- The api: `createdDate` on create, read, update and list, on both protocols,
    // and on the two paths that mint an api from a definition document.
    let (status, api) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": "timestamped-api", "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(status, 201, "CreateApi must answer 201, got {status} {api}");
    let api_id = as_str(&api, "apiId");
    let api_uri = format!("/v2/apis/{api_id}");

    let (_, fetched_api) = call(emulator, "GET", &api_uri, None).await;
    let (status, updated_api) = call(
        emulator,
        "PATCH",
        &api_uri,
        Some(json!({ "description": "an update keeps the creation instant" })),
    )
    .await;
    assert_eq!(status, 201, "UpdateApi must answer 201, got {status} {updated_api}");
    let (_, listed_apis) = call(emulator, "GET", "/v2/apis", None).await;

    let (status, socket_api) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({
            "name": "timestamped-socket-api",
            "protocolType": "WEBSOCKET",
            "routeSelectionExpression": "$request.body.action"
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "CreateApi must answer 201 for a WebSocket api, got {status} {socket_api}"
    );

    let (status, imported) = call(
        emulator,
        "PUT",
        "/v2/apis",
        Some(json!({ "body": imported_definition("timestamped-imported-api") })),
    )
    .await;
    assert_eq!(status, 200, "ImportApi must answer 200, got {status} {imported}");
    let imported_id = as_str(&imported, "apiId");
    let (status, reimported) = call(
        emulator,
        "PUT",
        &format!("/v2/apis/{imported_id}"),
        Some(json!({ "body": imported_definition("timestamped-reimported-api") })),
    )
    .await;
    assert_eq!(status, 200, "ReimportApi must answer 200, got {status} {reimported}");

    for (case, document) in [
        ("CreateApi", api.clone()),
        ("CreateApi on a WebSocket api", socket_api),
        ("GetApi", fetched_api.clone()),
        ("UpdateApi", updated_api),
        (
            "GetApis item",
            listed("GetApis item", &listed_apis, "apiId", &api_id),
        ),
        ("ImportApi", imported),
        ("ReimportApi", reimported),
    ] {
        rows.push(Reported {
            case: case.to_string(),
            document,
            members: vec!["createdDate"],
        });
    }

    // ---- The stage: `createdDate` and `lastUpdatedDate` on create, read, update and
    // list. The create carries `routeSettings`, the one map-of-structure member of the
    // shape, so the entries beside the timestamps are exercised too.
    //
    // The api is given the route those settings name first: a deployment freezes the api's
    // routes, so an api holding none cannot be deployed at all and the release below would
    // have no deployment to report an instant for.
    let (status, route) = call(
        emulator,
        "POST",
        &format!("{api_uri}/routes"),
        Some(json!({ "routeKey": "GET /widgets" })),
    )
    .await;
    assert_eq!(status, 201, "CreateRoute must answer 201, got {status} {route}");
    let stages_uri = format!("{api_uri}/stages");
    let (status, stage) = call(
        emulator,
        "POST",
        &stages_uri,
        Some(json!({
            "stageName": "timestamped",
            "autoDeploy": false,
            "description": "the stage the instants are read from",
            "routeSettings": {
                "GET /widgets": { "throttlingBurstLimit": 100, "detailedMetricsEnabled": true }
            },
            "stageVariables": { "tier": "gold" }
        })),
    )
    .await;
    assert_eq!(status, 201, "CreateStage must answer 201, got {status} {stage}");
    let stage_uri = format!("{stages_uri}/timestamped");

    let (_, fetched_stage) = call(emulator, "GET", &stage_uri, None).await;
    let (status, updated_stage) = call(
        emulator,
        "PATCH",
        &stage_uri,
        Some(json!({ "description": "an update moves only the update instant" })),
    )
    .await;
    assert_eq!(status, 200, "UpdateStage must answer 200, got {status} {updated_stage}");
    let (_, listed_stages) = call(emulator, "GET", &stages_uri, None).await;

    let stage_members = vec!["createdDate", "lastUpdatedDate"];
    for (case, document) in [
        ("CreateStage", stage.clone()),
        ("GetStage", fetched_stage.clone()),
        ("UpdateStage", updated_stage),
        (
            "GetStages item",
            listed("GetStages item", &listed_stages, "stageName", "timestamped"),
        ),
    ] {
        rows.push(Reported {
            case: case.to_string(),
            document,
            members: stage_members.clone(),
        });
    }

    // The members that travel beside the timestamps in the hand-written stage schema are
    // the control: a boolean stays a JSON boolean and the route settings keep their
    // entries, so the schema that carries the date-time format carries the rest unchanged.
    for (case, document) in [("CreateStage", &stage), ("GetStage", &fetched_stage)] {
        assert_eq!(
            document.get("autoDeploy"),
            Some(&json!(false)),
            "case {case:?}: AutoDeploy must stay a JSON boolean, got {document}"
        );
        let settings = at_path(document, "routeSettings.GET /widgets")
            .unwrap_or_else(|| panic!("case {case:?}: the stage must report its route settings, got {document}"));
        assert_eq!(
            settings.get("throttlingBurstLimit"),
            Some(&json!(100)),
            "case {case:?}: the route settings entry must report its burst limit, got {settings}"
        );
        assert_eq!(
            settings.get("detailedMetricsEnabled"),
            Some(&json!(true)),
            "case {case:?}: the route settings entry must report its metrics flag, got {settings}"
        );
    }

    // ---- The deployment: `createdDate` on create, read, update and list.
    let deployments_uri = format!("{api_uri}/deployments");
    let (status, deployment) = call(
        emulator,
        "POST",
        &deployments_uri,
        Some(json!({ "description": "the first release" })),
    )
    .await;
    assert_eq!(status, 201, "CreateDeployment must answer 201, got {status} {deployment}");
    let deployment_id = as_str(&deployment, "deploymentId");
    let deployment_uri = format!("{deployments_uri}/{deployment_id}");

    let (_, fetched_deployment) = call(emulator, "GET", &deployment_uri, None).await;
    let (_, listed_deployments) = call(emulator, "GET", &deployments_uri, None).await;
    let (_, patched_deployment) = call(
        emulator,
        "PATCH",
        &deployment_uri,
        Some(json!({ "description": "the first release, annotated" })),
    )
    .await;

    for (case, document) in [
        ("CreateDeployment", deployment.clone()),
        ("GetDeployment", fetched_deployment.clone()),
        ("UpdateDeployment", patched_deployment.clone()),
        (
            "GetDeployments item",
            listed(
                "GetDeployments item",
                &listed_deployments,
                "deploymentId",
                &deployment_id,
            ),
        ),
    ] {
        rows.push(Reported {
            case: case.to_string(),
            document,
            members: vec!["createdDate"],
        });
    }

    // The created instant each resource reports is the SAME on the create and on the read
    // that follows it, for every member the create reported.
    for (case, created, fetched, members) in [
        ("api", &api, &fetched_api, &["createdDate"][..]),
        (
            "stage",
            &stage,
            &fetched_stage,
            &["createdDate", "lastUpdatedDate"][..],
        ),
        (
            "deployment",
            &deployment,
            &fetched_deployment,
            &["createdDate"][..],
        ),
    ] {
        for member in members {
            let on_create = date_time_millis(case, created, member);
            let on_read = date_time_millis(case, fetched, member);
            assert_eq!(
                on_create, on_read,
                "case {case:?}: the read must report the instant the create did for {member}, \
                 got {on_create} ms then {on_read} ms"
            );
        }
    }

    rows
}

/// RULE on the wire: every reported instant of every resource family is an RFC 3339
/// date-time string naming the moment the service wrote.
#[tokio::test]
async fn every_date_time_member_is_an_rfc_3339_string_naming_the_stored_instant() {
    let emulator = emulator_with_rest_apis();
    let mut rows = reported_documents(&emulator).await;
    rows.extend(reported_control_plane_documents(&emulator).await);

    assert!(
        rows.len() >= 32,
        "the table must span every path that reports an instant, got {} rows",
        rows.len()
    );

    for row in &rows {
        for member in &row.members {
            let reported = date_time_millis(&row.case, &row.document, member) as f64 / 1_000.0;
            let now = now_seconds();
            assert!(
                (now - reported).abs() <= INSTANT_SLACK_SECONDS,
                "case {:?}: {member} must name the instant the service wrote; got {reported} \
                 against a clock reading {now}",
                row.case
            );
        }
    }
}

/// One shape as the restJson1 codec renders it — the codec the protocol hands every modelled
/// response (`vendor/smithy-schema-server/src/json.rs`), so what this returns is what goes
/// on the wire for that shape.
fn rendered(case: &str, schema: &Schema, value: &dyn SerializableStruct) -> Value {
    let mut serializer = JsonCodec::rest_json().create_serializer();
    serializer
        .write_struct(schema, value)
        .unwrap_or_else(|error| panic!("case {case:?}: the shape must serialize: {error}"));
    serde_json::from_str(&serializer.into_string())
        .unwrap_or_else(|error| panic!("case {case:?}: the rendering must be JSON: {error}"))
}

/// The first element of a paginated response's `items`, as the codec renders it: a list
/// element is written against the ELEMENT's own schema, so this is the text a client reading
/// one page's entry gets.
fn first_item(case: &str, schema: &Schema, value: &dyn SerializableStruct) -> Value {
    let page = rendered(case, schema, value);
    page.get("items")
        .and_then(|items| items.get(0))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the page must report its items, got {page}"))
}

/// RULE on the width the wire form states: a `date-time` member names its instant to the
/// MILLISECOND — exactly three fractional-second digits, whatever sub-second part the
/// instant holds — so an instant on the second closes `.000Z` and a finer one is truncated
/// to its milliseconds.
///
/// Rendered through the codec a response is serialized by, so this is the text a client
/// reads. The columns span the shapes the rule reaches: the create and the read answer of
/// each control-plane family that reports an instant (api, stage, deployment), the summary
/// each of their pages reports (a list element, written against the element's own schema), a
/// stage's two instants (two members of one shape) and a portal's `logoLastUploaded` (a
/// member of a NESTED structure). The rows span what the rendering generalises over: no
/// fraction at all, one whose trailing digits are zero, a millisecond fraction, a
/// sub-millisecond remainder that is dropped, the largest fraction a clock can hold, the
/// smallest, the epoch itself and an instant before it.
#[test]
fn every_date_time_member_states_the_instant_to_the_millisecond() {
    // One fixed second, so what a row varies is the fraction and not the clock. 2026-01-01
    // UTC: the expectations below state it in full.
    const SECONDS: u64 = 1_767_225_600;

    let rows: [(&str, DateTime, &str); 8] = [
        (
            "no fraction at all",
            at(SECONDS, 0),
            "2026-01-01T00:00:00.000Z",
        ),
        (
            "a fraction whose trailing digits are zero",
            at(SECONDS, 500_000_000),
            "2026-01-01T00:00:00.500Z",
        ),
        (
            "a millisecond fraction",
            at(SECONDS, 684_000_000),
            "2026-01-01T00:00:00.684Z",
        ),
        (
            "a sub-millisecond remainder the wire does not state",
            at(SECONDS, 684_937_125),
            "2026-01-01T00:00:00.684Z",
        ),
        (
            "the largest fraction an instant can hold",
            at(SECONDS, 999_999_999),
            "2026-01-01T00:00:00.999Z",
        ),
        (
            "the smallest fraction an instant can hold",
            at(SECONDS, 1),
            "2026-01-01T00:00:00.000Z",
        ),
        ("the epoch itself", at(0, 0), "1970-01-01T00:00:00.000Z"),
        (
            "an instant before the epoch",
            DateTime::from_secs(-1),
            "1969-12-31T23:59:59.000Z",
        ),
    ];

    // The member sets the columns below assert, named once: an api and a deployment report
    // the creation instant, a stage reports that one and the instant of its last update.
    let created = &["createdDate"][..];
    let created_and_updated = &["createdDate", "lastUpdatedDate"][..];

    for (case, instant, expected) in rows {
        // The api: the create and the read answer, and the summary a `GetApis` page reports.
        let created_api = CreateApiOutput {
            api_id: Some("a1b2c3".to_string()),
            created_date: Some(instant),
            ..CreateApiOutput::default()
        };
        let fetched_api = GetApiOutput {
            api_id: Some("a1b2c3".to_string()),
            created_date: Some(instant),
            ..GetApiOutput::default()
        };
        let page = GetApisOutput {
            items: Some(vec![Api {
                api_id: Some("a1b2c3".to_string()),
                created_date: Some(instant),
                name: "the-listed-api".to_string(),
                protocol_type: "HTTP".to_string(),
                route_selection_expression: "$request.method $request.path".to_string(),
                ..Api::default()
            }]),
            next_token: None,
        };

        // The stage: two date-time members of one shape, on the create, the read and the
        // summary a `GetStages` page reports.
        let created_stage = CreateStageOutput {
            created_date: Some(instant),
            last_updated_date: Some(instant),
            stage_name: Some("live".to_string()),
            ..CreateStageOutput::default()
        };
        let stage = GetStageOutput {
            created_date: Some(instant),
            last_updated_date: Some(instant),
            stage_name: Some("live".to_string()),
            ..GetStageOutput::default()
        };
        let stages = GetStagesOutput {
            items: Some(vec![Stage {
                created_date: Some(instant),
                last_updated_date: Some(instant),
                stage_name: "live".to_string(),
                ..Stage::default()
            }]),
            next_token: None,
        };

        // The deployment: the create answer and the summary a `GetDeployments` page reports.
        let created_deployment = CreateDeploymentOutput {
            created_date: Some(instant),
            deployment_id: Some("d1e2f3".to_string()),
            ..CreateDeploymentOutput::default()
        };
        let deployments = GetDeploymentsOutput {
            items: Some(vec![Deployment {
                created_date: Some(instant),
                deployment_id: Some("d1e2f3".to_string()),
                ..Deployment::default()
            }]),
            next_token: None,
        };

        // A portal's content: the instant sits on a NESTED structure.
        let content = PortalContent {
            display_name: "The portal".to_string(),
            theme: PortalTheme {
                logo_last_uploaded: Some(instant),
                ..PortalTheme::default()
            },
            ..PortalContent::default()
        };

        for (shape, document, members) in [
            (
                "CreateApi",
                rendered(case, &CreateApiOutput::SCHEMA, &created_api),
                created,
            ),
            (
                "GetApi",
                rendered(case, &GetApiOutput::SCHEMA, &fetched_api),
                created,
            ),
            (
                "GetApis items[]",
                first_item(case, &GetApisOutput::SCHEMA, &page),
                created,
            ),
            (
                "CreateStage",
                rendered(case, &CreateStageOutput::SCHEMA, &created_stage),
                created_and_updated,
            ),
            (
                "GetStage",
                rendered(case, &GetStageOutput::SCHEMA, &stage),
                created_and_updated,
            ),
            (
                "GetStages items[]",
                first_item(case, &GetStagesOutput::SCHEMA, &stages),
                created_and_updated,
            ),
            (
                "CreateDeployment",
                rendered(case, &CreateDeploymentOutput::SCHEMA, &created_deployment),
                created,
            ),
            (
                "GetDeployments items[]",
                first_item(case, &GetDeploymentsOutput::SCHEMA, &deployments),
                created,
            ),
            (
                "PortalContent",
                rendered(case, &PortalContent::SCHEMA, &content),
                &["theme.logoLastUploaded"][..],
            ),
        ] {
            for member in members {
                let reported = at_path(&document, member)
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: {shape} must report {member} as a date-time string, \
                             got {document}"
                        )
                    });
                assert_eq!(
                    reported, expected,
                    "case {case:?}: {shape} {member} must state the instant to the \
                     millisecond, expected {expected:?}, got {reported:?}"
                );
            }
        }
    }
}

/// The instant `seconds` after the epoch plus `nanos`, read the way the service reads a
/// stored one ([`to_timestamp`]), so the rows above exercise that projection too.
fn at(seconds: u64, nanos: u32) -> DateTime {
    to_timestamp(UNIX_EPOCH + Duration::new(seconds, nanos))
}

/// The member schemas of one shape, keyed by the shape's local name in the model.
///
/// Written by hand, so `date_time_schema_coverage.rs` checks it against the model: a shape
/// the model marks `@timestampFormat("date-time")` and this list omits keeps the derived
/// schema, which reports no format.
pub(crate) fn shapes_under_test() -> Vec<(&'static str, &'static Schema)> {
    vec![
        ("CreatePortalProductResponse", &CreatePortalProductOutput::SCHEMA),
        ("GetPortalProductResponse", &GetPortalProductOutput::SCHEMA),
        ("UpdatePortalProductResponse", &UpdatePortalProductOutput::SCHEMA),
        ("PortalProductSummary", &PortalProductSummary::SCHEMA),
        ("CreateProductPageResponse", &CreateProductPageOutput::SCHEMA),
        ("GetProductPageResponse", &GetProductPageOutput::SCHEMA),
        ("UpdateProductPageResponse", &UpdateProductPageOutput::SCHEMA),
        ("ProductPageSummaryNoBody", &ProductPageSummaryNoBody::SCHEMA),
        (
            "CreateProductRestEndpointPageResponse",
            &CreateProductRestEndpointPageOutput::SCHEMA,
        ),
        (
            "GetProductRestEndpointPageResponse",
            &GetProductRestEndpointPageOutput::SCHEMA,
        ),
        (
            "UpdateProductRestEndpointPageResponse",
            &UpdateProductRestEndpointPageOutput::SCHEMA,
        ),
        (
            "ProductRestEndpointPageSummaryNoBody",
            &ProductRestEndpointPageSummaryNoBody::SCHEMA,
        ),
        ("CreatePortalResponse", &CreatePortalOutput::SCHEMA),
        ("GetPortalResponse", &GetPortalOutput::SCHEMA),
        ("UpdatePortalResponse", &UpdatePortalOutput::SCHEMA),
        ("PortalSummary", &PortalSummary::SCHEMA),
        ("PortalTheme", &PortalTheme::SCHEMA),
        ("CreateVpcLinkResponse", &CreateVpcLinkOutput::SCHEMA),
        ("GetVpcLinkResponse", &GetVpcLinkOutput::SCHEMA),
        ("UpdateVpcLinkResponse", &UpdateVpcLinkOutput::SCHEMA),
        ("VpcLink", &VpcLink::SCHEMA),
        ("CreateApiResponse", &CreateApiOutput::SCHEMA),
        ("GetApiResponse", &GetApiOutput::SCHEMA),
        ("UpdateApiResponse", &UpdateApiOutput::SCHEMA),
        ("ImportApiResponse", &ImportApiOutput::SCHEMA),
        ("ReimportApiResponse", &ReimportApiOutput::SCHEMA),
        ("Api", &Api::SCHEMA),
        ("CreateStageResponse", &CreateStageOutput::SCHEMA),
        ("GetStageResponse", &GetStageOutput::SCHEMA),
        ("UpdateStageResponse", &UpdateStageOutput::SCHEMA),
        ("Stage", &Stage::SCHEMA),
        ("CreateDeploymentResponse", &CreateDeploymentOutput::SCHEMA),
        ("GetDeploymentResponse", &GetDeploymentOutput::SCHEMA),
        ("UpdateDeploymentResponse", &UpdateDeploymentOutput::SCHEMA),
        ("Deployment", &Deployment::SCHEMA),
    ]
}

/// The service's own Smithy model, as shipped in this crate.
pub(crate) fn model() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json"
    );
    let bytes = std::fs::read(path).unwrap_or_else(|error| panic!("read {path}: {error}"));
    serde_json::from_slice(&bytes).unwrap_or_else(|error| panic!("parse {path}: {error}"))
}

/// Whether the model marks `member` of a structure as a `date-time` timestamp: the trait
/// on the member itself, or — the form this model uses — on the shape the member targets.
pub(crate) fn is_date_time(model: &Value, member: &Value) -> bool {
    let on_member = member
        .get("traits")
        .and_then(|traits| traits.get("smithy.api#timestampFormat"))
        .and_then(Value::as_str);
    let target = member.get("target").and_then(Value::as_str).unwrap_or_default();
    let on_target = model
        .get("shapes")
        .and_then(|shapes| shapes.get(target))
        .and_then(|shape| shape.get("traits"))
        .and_then(|traits| traits.get("smithy.api#timestampFormat"))
        .and_then(Value::as_str);
    on_member.or(on_target) == Some("date-time")
}

/// RULE on the schema, read against the model rather than against a copied list: for every
/// shape whose schema this crate writes by hand, each member the model declares is present
/// exactly once, under the model's own wire name, and carries the `date-time` format when —
/// and only when — the model marks it so.
///
/// This is what the JSON codec consults, so it is the mechanism the wire test above
/// observes; the non-timestamp members are the control rows.
#[test]
fn every_hand_written_schema_matches_the_model_member_for_member() {
    let model = model();
    let shapes = model
        .get("shapes")
        .and_then(Value::as_object)
        .expect("the model must declare shapes");

    let mut date_time_members = 0_usize;
    let mut other_members = 0_usize;

    for (local, schema) in shapes_under_test() {
        let shape_id = format!("{NAMESPACE}#{local}");
        let modelled = shapes
            .get(&shape_id)
            .and_then(|shape| shape.get("members"))
            .and_then(Value::as_object)
            .unwrap_or_else(|| panic!("shape {shape_id} must declare members"));

        let on_schema = schema.members();
        assert_eq!(
            on_schema.len(),
            modelled.len(),
            "shape {local:?}: the schema must name every modelled member, got {:?} against \
             {:?}",
            on_schema
                .iter()
                .map(|member| member.member_name())
                .collect::<Vec<_>>(),
            modelled.keys().collect::<Vec<_>>()
        );

        for (index, member_schema) in on_schema.iter().enumerate() {
            let name = member_schema
                .member_name()
                .unwrap_or_else(|| panic!("shape {local:?}: every member schema must be named"));
            let modelled_member = modelled.get(name).unwrap_or_else(|| {
                panic!("shape {local:?}: {name:?} is no member of {shape_id} in the model")
            });

            assert_eq!(
                member_schema.member_index(),
                Some(index),
                "shape {local:?}: member {name:?} must report the index it sits at, got {:?}",
                member_schema.member_index()
            );

            // The wire key: `@jsonName` where the model gives one, else the member name.
            let expected_wire_name = modelled_member
                .get("traits")
                .and_then(|traits| traits.get("smithy.api#jsonName"))
                .and_then(Value::as_str)
                .unwrap_or(name);
            let wire_name = member_schema
                .json_name()
                .map_or(name, |json_name| json_name.value());
            assert_eq!(
                wire_name, expected_wire_name,
                "shape {local:?}: member {name:?} must travel under the model's wire name"
            );

            let format = member_schema.timestamp_format().map(|carried| carried.format());
            if is_date_time(&model, modelled_member) {
                date_time_members += 1;
                assert!(
                    matches!(format, Some(TimestampFormat::DateTime)),
                    "shape {local:?}: the model marks member {name:?} \
                     @timestampFormat(\"date-time\"), so its schema must carry that format, \
                     got {format:?}"
                );
            } else {
                other_members += 1;
                assert!(
                    format.is_none(),
                    "shape {local:?}: the model gives member {name:?} no @timestampFormat, \
                     got {format:?}"
                );
            }
        }
    }

    // Both kinds were actually exercised, so neither branch of the rule passed by being
    // unreachable.
    assert!(
        date_time_members >= 42 && other_members >= 260,
        "the table must span both kinds of member, got {date_time_members} date-time and \
         {other_members} other members"
    );
}
