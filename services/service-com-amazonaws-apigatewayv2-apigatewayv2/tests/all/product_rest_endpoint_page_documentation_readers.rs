// SPDX-License-Identifier: CC0-1.0

//! The DOCUMENTATION a product REST endpoint page is generated from reaches every reader of
//! the page.
//!
//! The rule these cases assert:
//!
//! > The display content a `ProductRestEndpointPage` reports is generated, at every write,
//! > out of the REST endpoint its `RestEndpointIdentifier` names: beside the stage's invoke
//! > `Endpoint`, the page carries that endpoint's `OperationName` — the method's HTTP verb and
//! > the resource path it is put on — and a `Body` rendered from the documentation the REST
//! > API holds for that method and the responses the method models, and only a member the
//! > write OVERRODE carries the caller's own value instead. Every reader of the page reports
//! > that one content.
//!
//! `product_rest_endpoint_page_documentation` pins WHICH documentation one create generates
//! out of which REST API; these cases pin the two readers it does not reach:
//!
//! * the PATCH, which re-resolves the page's content as a whole, so every member it does not
//!   override returns to the documentation generated out of the endpoint the page documents —
//!   and a patch that carries no content at all leaves the stored content exactly where it
//!   was;
//! * the PUBLISHED PORTAL PAGE, the document a consumer of the product actually reads, which
//!   carries the endpoint's operation name and that documentation beside the invoke URL.
//!
//! The REST API, its resource, method, responses and documentation parts are all created
//! through the service that OWNS them (`apigateway:CreateRestApi`, `CreateResource`,
//! `PutMethod`, `PutIntegration`, `PutMethodResponse`, `CreateDocumentationPart`,
//! `CreateDeployment`), mounted beside this one on the same shared engine exactly as the
//! router mounts them, so what a page reports is read out of documentation that service
//! really holds.
//!
//! The rows differ along which member the patch overrides and which it leaves to the
//! generation, whether the create had overridden that member before it, and whether the patch
//! rewrites the page's content at all.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, carries_nothing, emulator_with_rest_apis, read_until};
use crate::portal_data_plane::{fetch_path_until_served, served};
use crate::portal_lifecycle::portal_content;
use crate::product_rest_endpoint_page_lifecycle::{
    content_member, invoke_url, pages_of, PRODUCTS, REGION,
};

/// The status a page reports while its content is being generated.
const IN_PROGRESS: &str = "IN_PROGRESS";

/// The status a page whose content WAS generated settles on.
const AVAILABLE: &str = "AVAILABLE";

/// The resource the documented endpoint is on, and the method put on it: together they ARE
/// the endpoint every case below documents.
const RESOURCE_PART: &str = "shipments";
const RESOURCE_PATH: &str = "/shipments";
const METHOD: &str = "GET";

/// The status codes that method responds with. They are rendered in the order the REST API
/// holds them, which is why the two are written here in that order.
const RESPONSES: &[&str] = &["200", "404"];

/// The prose the REST API documents the method itself with (a `METHOD` documentation part),
/// and the prose it documents one of its responses with (a `RESPONSE` part).
const METHOD_DOCUMENTATION: &str = "List the shipments of the account";
const RESPONSE_DOCUMENTATION: &str = "No shipment matched";

/// The heading the documented responses are rendered under.
const RESPONSES_HEADING: &str = "### Responses";

/// The `OperationName` the generation reads out of that endpoint: the method's verb and the
/// resource path it is put on.
const GENERATED_OPERATION_NAME: &str = "GET - /shipments";

/// The `Body` the generation renders out of that documentation: the method's own prose, then
/// one heading per response the method models, each followed by the prose documenting it.
const GENERATED_BODY: &str = "List the shipments of the account\n\n\
     ### Responses\n\n\
     #### 200\n\n\
     #### 404\n\n\
     No shipment matched\n\n";

/// One row: the content the create carried, the patch applied over it, and the content the
/// patched page must then report.
struct Row {
    case: &'static str,
    /// The `DisplayContent` the create carried, absent for a create that named none.
    created_content: Option<Value>,
    /// The whole `UpdateProductRestEndpointPage` request body.
    patch: Value,
    /// What `displayContent.operationName` must then be.
    expected_operation_name: &'static str,
    /// What `displayContent.body` must then be.
    expected_body: &'static str,
}

/// The `OperationName` and `Body` a row overrides with, where it overrides them: a caller's
/// own values, which no generation would produce.
const OVERRIDDEN_OPERATION_NAME: &str = "ListShipments";
const OVERRIDDEN_BODY: &str = "# Shipments\n\nThe shipments of the account.";

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a patch that overrides nothing returns both members to the generated \
                   documentation",
            created_content: Some(json!({
                "overrides": {
                    "body": "Hand-written while the page was created",
                    "operationName": OVERRIDDEN_OPERATION_NAME
                }
            })),
            patch: json!({ "displayContent": { "none": {} } }),
            expected_operation_name: GENERATED_OPERATION_NAME,
            expected_body: GENERATED_BODY,
        },
        Row {
            case: "a patch overriding only the operation name leaves the body to the \
                   generation",
            created_content: None,
            patch: json!({
                "displayContent": { "overrides": { "operationName": OVERRIDDEN_OPERATION_NAME } }
            }),
            expected_operation_name: OVERRIDDEN_OPERATION_NAME,
            expected_body: GENERATED_BODY,
        },
        Row {
            case: "a patch overriding only the body leaves the operation name to the \
                   generation",
            created_content: Some(json!({
                "overrides": {
                    "body": "Hand-written while the page was created",
                    "operationName": OVERRIDDEN_OPERATION_NAME
                }
            })),
            patch: json!({ "displayContent": { "overrides": { "body": OVERRIDDEN_BODY } } }),
            expected_operation_name: GENERATED_OPERATION_NAME,
            expected_body: OVERRIDDEN_BODY,
        },
        Row {
            case: "a patch that carries no display content leaves the content the create \
                   resolved",
            created_content: Some(json!({
                "overrides": { "operationName": OVERRIDDEN_OPERATION_NAME }
            })),
            patch: json!({ "tryItState": "ENABLED" }),
            // The create overrode the operation name and left the body to the generation, so
            // that is the content a patch which rewrites no content leaves in place.
            expected_operation_name: OVERRIDDEN_OPERATION_NAME,
            expected_body: GENERATED_BODY,
        },
    ]
}

/// Create the documented REST endpoint every case below documents — a REST API with
/// [`RESOURCE_PART`] under its root, [`METHOD`] on that resource responding with
/// [`RESPONSES`], a `METHOD` documentation part and a `RESPONSE` part for the last of those
/// responses, deployed to `stage` — through the service that OWNS REST APIs, and answer the
/// `RestApiId` that service minted.
async fn documented_endpoint(emulator: &MultiServiceRouter, name: &str, stage: &str) -> String {
    let (status, created) =
        call(emulator, "POST", "/restapis", Some(json!({ "name": name }))).await;
    assert_eq!(
        status, 201,
        "case {name:?}: expected 201 from CreateRestApi, got {status} {created}"
    );
    let rest_api_id = as_str(&created, "id");
    let root = as_str(&created, "rootResourceId");

    let (status, resource) = call(
        emulator,
        "POST",
        &format!("/restapis/{rest_api_id}/resources/{root}"),
        Some(json!({ "pathPart": RESOURCE_PART })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {name:?}: expected 201 from CreateResource, got {status} {resource}"
    );
    let resource_id = as_str(&resource, "id");

    let method_uri = format!("/restapis/{rest_api_id}/resources/{resource_id}/methods/{METHOD}");
    let (status, method) = call(
        emulator,
        "PUT",
        &method_uri,
        Some(json!({ "authorizationType": "NONE" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {name:?}: expected 201 from PutMethod, got {status} {method}"
    );
    // A method with no integration cannot be deployed at all, and `MOCK` is the integration
    // type that needs no backend.
    let (status, integration) = call(
        emulator,
        "PUT",
        &format!("{method_uri}/integration"),
        Some(json!({ "type": "MOCK" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {name:?}: expected 201 from PutIntegration, got {status} {integration}"
    );
    for status_code in RESPONSES {
        let (status, response) = call(
            emulator,
            "PUT",
            &format!("{method_uri}/responses/{status_code}"),
            Some(json!({})),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {name:?}: expected 201 from PutMethodResponse for {status_code}, got {status} \
             {response}"
        );
    }

    // "The map must be encoded as a JSON string" (`DocumentationPart$properties`): the prose a
    // part describes its entity with travels in that map.
    let documented = [
        (
            json!({ "type": "METHOD", "path": RESOURCE_PATH, "method": METHOD }),
            METHOD_DOCUMENTATION,
        ),
        (
            json!({
                "type": "RESPONSE",
                "path": RESOURCE_PATH,
                "method": METHOD,
                "statusCode": RESPONSES[RESPONSES.len() - 1]
            }),
            RESPONSE_DOCUMENTATION,
        ),
    ];
    for (location, described) in documented {
        let (status, part) = call(
            emulator,
            "POST",
            &format!("/restapis/{rest_api_id}/documentation/parts"),
            Some(json!({
                "location": location,
                "properties": json!({ "description": described }).to_string()
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {name:?}: expected 201 from CreateDocumentationPart, got {status} {part}"
        );
    }

    let (status, deployment) = call(
        emulator,
        "POST",
        &format!("/restapis/{rest_api_id}/deployments"),
        Some(json!({ "stageName": stage })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {name:?}: expected 201 from CreateDeployment, got {status} {deployment}"
    );
    rest_api_id
}

/// Create one portal product and answer its id and the ARN a portal includes it by.
async fn portal_product(emulator: &MultiServiceRouter, name: &str) -> (String, String) {
    let (status, created) = call(
        emulator,
        "POST",
        PRODUCTS,
        Some(json!({ "displayName": name })),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected 201 from CreatePortalProduct for {name:?}, got {status} {created}"
    );
    (
        as_str(&created, "portalProductId"),
        as_str(&created, "portalProductArn"),
    )
}

/// The `RestEndpointIdentifier` of the documented endpoint, as a page's create writes it.
fn identifier(rest_api_id: &str, stage: &str) -> Value {
    json!({
        "identifierParts": {
            "restApiId": rest_api_id,
            "stage": stage,
            "method": METHOD,
            "path": RESOURCE_PATH
        }
    })
}

/// Create one page over that endpoint, with `content` as its `DisplayContent`, and answer the
/// `ProductRestEndpointPageId` the service minted.
async fn page(
    emulator: &MultiServiceRouter,
    case: &str,
    collection: &str,
    rest_api_id: &str,
    stage: &str,
    content: Option<&Value>,
) -> String {
    let mut request = json!({ "restEndpointIdentifier": identifier(rest_api_id, stage) });
    if let Some(content) = content {
        request["displayContent"] = content.clone();
    }
    let (status, created) = call(emulator, "POST", collection, Some(request)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateProductRestEndpointPage, got {status} {created}"
    );
    as_str(&created, "productRestEndpointPageId")
}

/// Assert one answer reports the content `row` describes, beside the invoke URL of the stage
/// the documented endpoint is deployed to. `reader` names what produced the answer.
fn assert_reports(row: &Row, reader: &str, document: &Value, expected_endpoint: &str) {
    let case = row.case;
    assert_eq!(
        content_member(document, "operationName").as_deref(),
        Some(row.expected_operation_name),
        "case {case:?}: expected {reader} to report the operation name {:?}, got {document}",
        row.expected_operation_name
    );
    assert_eq!(
        content_member(document, "body").as_deref(),
        Some(row.expected_body),
        "case {case:?}: expected {reader} to report the body {:?}, got {document}",
        row.expected_body
    );
    assert_eq!(
        content_member(document, "endpoint").as_deref(),
        Some(expected_endpoint),
        "case {case:?}: expected {reader} to report the stage's invoke URL \
         {expected_endpoint:?}, got {document}"
    );
}

#[tokio::test]
async fn a_patch_returns_every_member_it_does_not_override_to_the_generated_documentation() {
    let emulator = emulator_with_rest_apis();
    let (product_id, _) = portal_product(&emulator, "Shipments API").await;
    let collection = pages_of(&product_id);
    let stage = "live";
    let rest_api_id = documented_endpoint(&emulator, "patched-shipments", stage).await;
    let expected_endpoint = invoke_url(&rest_api_id, stage, REGION);

    for row in rows() {
        let case = row.case;
        let page_id = page(
            &emulator,
            case,
            &collection,
            &rest_api_id,
            stage,
            row.created_content.as_ref(),
        )
        .await;
        let uri = format!("{collection}/{page_id}");

        let (status, patched) = call(&emulator, "PATCH", &uri, Some(row.patch.clone())).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from UpdateProductRestEndpointPage, got {status} \
             {patched}"
        );
        assert_reports(&row, "the patch", &patched, &expected_endpoint);

        // The patch starts the page's generation over, so the page is read back once that
        // generation has SETTLED — the wait is for the condition, never for a time — and
        // reports the same content the patch answered with.
        let settled = read_until(&emulator, case, &uri, |page| {
            page.get("status").and_then(Value::as_str) != Some(IN_PROGRESS)
        })
        .await;
        assert_eq!(
            as_str(&settled, "status"),
            AVAILABLE,
            "case {case:?}: a page over an endpoint that resolved settles {AVAILABLE}, got \
             {settled}"
        );
        assert!(
            carries_nothing(&settled, "statusException"),
            "case {case:?}: a page generated from an endpoint that resolved has nothing to \
             explain, got {settled}"
        );
        assert_reports(&row, "a later read", &settled, &expected_endpoint);
    }
}

#[tokio::test]
async fn the_published_portal_page_carries_the_documentation_of_the_endpoint_it_publishes() {
    let case = "a published portal over a product documenting one REST endpoint";
    let emulator = emulator_with_rest_apis();
    let (product_id, product_arn) = portal_product(&emulator, "Shipments API").await;
    let stage = "live";
    let rest_api_id = documented_endpoint(&emulator, "published-shipments", stage).await;
    page(
        &emulator,
        case,
        &pages_of(&product_id),
        &rest_api_id,
        stage,
        None,
    )
    .await;

    let (status, created) = call(
        &emulator,
        "POST",
        "/v2/portals",
        Some(json!({
            "authorization": { "none": {} },
            "endpointConfiguration": { "none": {} },
            "portalContent": portal_content("Shipments Portal"),
            "includedPortalProductArns": [product_arn]
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreatePortal, got {status} {created}"
    );
    let portal_id = as_str(&created, "portalId");
    let endpoint_configuration = created
        .get("endpointConfiguration")
        .cloned()
        .unwrap_or(Value::Null);
    let domain = as_str(&endpoint_configuration, "portalDefaultDomainName");

    let (status, published) = call(
        &emulator,
        "POST",
        &format!("/v2/portals/{portal_id}/publish"),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected 202 from PublishPortal, got {status} {published}"
    );

    // The wait is for the page to be SERVED — the condition the publish settles on — never
    // for a fixed time.
    let document = fetch_path_until_served(&emulator, case, &domain, "/").await;
    served(case, &document, &portal_id);

    // What a consumer reads of the published endpoint: which operation it is, the
    // documentation of that operation and of its responses, and the address to call it at.
    let carried: &[(&str, &str)] = &[
        ("the operation name of the documented endpoint", GENERATED_OPERATION_NAME),
        ("the prose the method is documented with", METHOD_DOCUMENTATION),
        ("the heading its responses are rendered under", RESPONSES_HEADING),
        ("the prose one of its responses is documented with", RESPONSE_DOCUMENTATION),
    ];
    for (what, fragment) in carried {
        assert!(
            document.text.contains(fragment),
            "case {case:?}: the published page must carry {what} ({fragment:?}), got {}",
            document.summary()
        );
    }
    let endpoint = invoke_url(&rest_api_id, stage, REGION);
    assert!(
        document.text.contains(endpoint.as_str()),
        "case {case:?}: the published page must carry the stage's invoke URL ({endpoint:?}), \
         got {}",
        document.summary()
    );
}
