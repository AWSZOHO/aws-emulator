// SPDX-License-Identifier: CC0-1.0

//! A product REST endpoint page REPORTS THE DOCUMENTATION OF THE ENDPOINT IT DOCUMENTS.
//!
//! The rule these cases assert:
//!
//! > The display content a `ProductRestEndpointPage` reports is GENERATED from the REST
//! > endpoint its `RestEndpointIdentifier` names: beside the stage's invoke `Endpoint`, the
//! > page carries that endpoint's `OperationName` — the method and the resource path it is —
//! > and a `Body`, "the API documentation", rendered from the `DocumentationPart` records the
//! > REST API holds for that method and the responses the method models. A member the
//! > identified endpoint has nothing behind is reported by nobody, and a member the request
//! > overrode carries the override instead.
//!
//! And the SOURCE of that page, reported to a reader that asks for it:
//!
//! > `RawDisplayContent` is the page's machine-readable source rather than its rendering: one
//! > JSON document, naming the method the identifier RESOLVED to — its resource path and HTTP
//! > verb as the REST API holds them — and, under `methodDocPartConfig`, the `properties`
//! > content map of the `DocumentationPart` describing that method, carried as the JSON text
//! > the publisher wrote it in. An identifier that resolves to no method of the API has no
//! > source document to report.
//!
//! Every REST API, resource, method, response and documentation part a row names was created
//! through the service that OWNS them (`apigateway:CreateRestApi`, `CreateResource`,
//! `PutMethod`, `PutMethodResponse`, `CreateDocumentationPart`, `CreateDeployment`), mounted
//! beside this one on the same shared engine exactly as the router mounts them — so what a
//! page reports is read out of documentation that service really holds, not out of anything
//! planted here.
//!
//! The rows differ along what the rule generalises over: whether the identified method is
//! documented at all, whether the documentation is written for that one method or for any
//! method of the path, which property of the content map describes it, how many responses the
//! method models and whether those responses are themselves documented, the resource the
//! endpoint is (the root one included), the case the identifier spells the method in, and
//! whether the request overrode the generated members.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, carries_nothing, emulator_with_rest_apis, read_until};
use crate::product_rest_endpoint_page_lifecycle::{content_member, pages_of, product, REGION};

/// The status a page reports while its content is being generated.
const IN_PROGRESS: &str = "IN_PROGRESS";

/// The status a page whose content WAS generated settles on.
const AVAILABLE: &str = "AVAILABLE";

/// One `DocumentationPart` to create on the row's REST API: the entity it documents, and the
/// content map describing it.
struct Documented {
    /// `DocumentationPartLocation$type` — `METHOD` for a part describing the method itself,
    /// `RESPONSE` for one describing one of its responses.
    entity_type: &'static str,
    /// `DocumentationPartLocation$path`: the resource path the documented entity is on.
    path: &'static str,
    /// `DocumentationPartLocation$method`, `*` for a part written for any method of the path.
    method: &'static str,
    /// `DocumentationPartLocation$statusCode`, for the entity types that have one.
    status_code: Option<&'static str>,
    /// The content map's key and value: "The map must be encoded as a JSON string"
    /// (`DocumentationPart$properties`).
    property: &'static str,
    described: &'static str,
}

/// One row: the REST API the page's endpoint lives on, the endpoint the page documents, and
/// the display content the page must then report.
struct Row {
    case: &'static str,
    /// The resource to create under the root, or `None` for a row whose endpoint IS the root
    /// resource.
    resource: Option<&'static str>,
    /// The methods to put on that resource, each with the status codes it responds with.
    methods: &'static [(&'static str, &'static [&'static str])],
    /// The documentation the REST API holds.
    documented: &'static [Documented],
    /// `IdentifierParts$Method` and `$Path`, as the page's identifier spells them.
    identified_method: &'static str,
    identified_path: &'static str,
    /// The `DisplayContentOverrides` the create carries, if any.
    overrides: Option<&'static str>,
    /// What `displayContent.operationName` must then be.
    expected_operation_name: Option<&'static str>,
    /// What `displayContent.body` must then be.
    expected_body: Option<&'static str>,
}

/// The content-map key AWS renders an entity's prose out of, and the one-line form a part
/// that carries no description is described by (`DocumentationPart$properties`).
const DESCRIPTION: &str = "description";
const SUMMARY: &str = "summary";

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a documented method with one documented response",
            resource: Some("orders"),
            methods: &[("GET", &["200"])],
            documented: &[
                Documented {
                    entity_type: "METHOD",
                    path: "/orders",
                    method: "GET",
                    status_code: None,
                    property: DESCRIPTION,
                    described: "List the orders of the account",
                },
                Documented {
                    entity_type: "RESPONSE",
                    path: "/orders",
                    method: "GET",
                    status_code: Some("200"),
                    property: DESCRIPTION,
                    described: "The orders found",
                },
            ],
            identified_method: "GET",
            identified_path: "/orders",
            overrides: None,
            expected_operation_name: Some("GET - /orders"),
            expected_body: Some(
                "List the orders of the account\n\n### Responses\n\n#### 200\n\nThe orders \
                 found\n\n",
            ),
        },
        Row {
            case: "a documented method whose two responses are not documented",
            resource: Some("orders"),
            methods: &[("POST", &["201", "409"])],
            documented: &[Documented {
                entity_type: "METHOD",
                path: "/orders",
                method: "POST",
                status_code: None,
                property: DESCRIPTION,
                described: "Place an order",
            }],
            identified_method: "POST",
            identified_path: "/orders",
            overrides: None,
            expected_operation_name: Some("POST - /orders"),
            expected_body: Some("Place an order\n\n### Responses\n\n#### 201\n\n#### 409\n\n"),
        },
        Row {
            case: "documentation written for ANY method of the path",
            resource: Some("orders"),
            methods: &[("DELETE", &[])],
            documented: &[Documented {
                entity_type: "METHOD",
                path: "/orders",
                method: "*",
                status_code: None,
                property: DESCRIPTION,
                described: "Anything on the orders collection",
            }],
            identified_method: "DELETE",
            identified_path: "/orders",
            overrides: None,
            expected_operation_name: Some("DELETE - /orders"),
            expected_body: Some("Anything on the orders collection\n\n"),
        },
        Row {
            case: "a part carrying only a summary describes the method with it",
            resource: Some("items"),
            methods: &[("GET", &["200"])],
            documented: &[Documented {
                entity_type: "METHOD",
                path: "/items",
                method: "GET",
                status_code: None,
                property: SUMMARY,
                described: "The items",
            }],
            identified_method: "GET",
            identified_path: "/items",
            overrides: None,
            expected_operation_name: Some("GET - /items"),
            expected_body: Some("The items\n\n### Responses\n\n#### 200\n\n"),
        },
        Row {
            case: "a method the identifier spells in lower case is the same endpoint",
            resource: Some("items"),
            methods: &[("GET", &[])],
            documented: &[Documented {
                entity_type: "METHOD",
                path: "/items",
                method: "GET",
                status_code: None,
                property: DESCRIPTION,
                described: "The items",
            }],
            identified_method: "get",
            identified_path: "/items",
            overrides: None,
            expected_operation_name: Some("GET - /items"),
            expected_body: Some("The items\n\n"),
        },
        Row {
            case: "the ROOT resource's own method, undocumented and answering nothing",
            resource: None,
            methods: &[("GET", &[])],
            documented: &[],
            identified_method: "GET",
            identified_path: "/",
            overrides: None,
            // The endpoint IS one of the API's methods, so the page names it; there is no
            // documentation and no response behind it, so there is no body to report.
            expected_operation_name: Some("GET - /"),
            expected_body: None,
        },
        Row {
            case: "an undocumented method that answers one status",
            resource: Some("orders"),
            methods: &[("GET", &["200"])],
            documented: &[],
            identified_method: "GET",
            identified_path: "/orders",
            overrides: None,
            expected_operation_name: Some("GET - /orders"),
            expected_body: Some("### Responses\n\n#### 200\n\n"),
        },
        Row {
            case: "a method the API's resource does not hold",
            resource: Some("orders"),
            methods: &[("GET", &["200"])],
            documented: &[Documented {
                entity_type: "METHOD",
                path: "/orders",
                method: "GET",
                status_code: None,
                property: DESCRIPTION,
                described: "List the orders of the account",
            }],
            identified_method: "DELETE",
            identified_path: "/orders",
            overrides: None,
            // Another method of the same path documents a different endpoint, so neither
            // member is reported for this one.
            expected_operation_name: None,
            expected_body: None,
        },
        Row {
            case: "a path the API's resource tree does not hold",
            resource: Some("orders"),
            methods: &[("GET", &["200"])],
            documented: &[],
            identified_method: "GET",
            identified_path: "/invoices",
            overrides: None,
            expected_operation_name: None,
            expected_body: None,
        },
        Row {
            case: "a request that overrode the generated members carries its own",
            resource: Some("orders"),
            methods: &[("GET", &["200"])],
            documented: &[Documented {
                entity_type: "METHOD",
                path: "/orders",
                method: "GET",
                status_code: None,
                property: DESCRIPTION,
                described: "List the orders of the account",
            }],
            identified_method: "GET",
            identified_path: "/orders",
            overrides: Some("# Orders\n\nThe orders of the account."),
            expected_operation_name: Some("ListOrders"),
            expected_body: Some("# Orders\n\nThe orders of the account."),
        },
    ]
}

/// Create the REST API one row's endpoint lives on — its resource, methods, responses and
/// documentation parts — through the service that OWNS REST APIs, deploy `stage` on it, and
/// answer the `RestApiId` that service minted.
async fn documented_rest_api(emulator: &MultiServiceRouter, row: &Row, stage: &str) -> String {
    let case = row.case;
    let (status, created) = call(
        emulator,
        "POST",
        "/restapis",
        Some(json!({ "name": format!("documented-{stage}") })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateRestApi, got {status} {created}"
    );
    let rest_api_id = as_str(&created, "id");
    let root = as_str(&created, "rootResourceId");

    let target = match row.resource {
        None => root,
        Some(path_part) => {
            let (status, resource) = call(
                emulator,
                "POST",
                &format!("/restapis/{rest_api_id}/resources/{root}"),
                Some(json!({ "pathPart": path_part })),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from CreateResource, got {status} {resource}"
            );
            as_str(&resource, "id")
        }
    };

    for (verb, status_codes) in row.methods {
        let method_uri = format!("/restapis/{rest_api_id}/resources/{target}/methods/{verb}");
        let (status, method) = call(
            emulator,
            "PUT",
            &method_uri,
            Some(json!({ "authorizationType": "NONE" })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from PutMethod for {verb}, got {status} {method}"
        );
        // A method with no integration cannot be deployed at all, and `MOCK` is the
        // integration type that needs no backend.
        let (status, integration) = call(
            emulator,
            "PUT",
            &format!("{method_uri}/integration"),
            Some(json!({ "type": "MOCK" })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from PutIntegration for {verb}, got {status} \
             {integration}"
        );
        for status_code in *status_codes {
            let (status, response) = call(
                emulator,
                "PUT",
                &format!("{method_uri}/responses/{status_code}"),
                Some(json!({})),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from PutMethodResponse for {verb} {status_code}, \
                 got {status} {response}"
            );
        }
    }

    for part in row.documented {
        let mut location = json!({
            "type": part.entity_type,
            "path": part.path,
            "method": part.method,
        });
        if let Some(status_code) = part.status_code {
            location["statusCode"] = json!(status_code);
        }
        let properties = published_properties(part);
        let (status, documented) = call(
            emulator,
            "POST",
            &format!("/restapis/{rest_api_id}/documentation/parts"),
            Some(json!({ "location": location, "properties": properties })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateDocumentationPart, got {status} \
             {documented}"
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
        "case {case:?}: expected 201 from CreateDeployment, got {status} {deployment}"
    );
    rest_api_id
}

/// The `CreateProductRestEndpointPage` request one row writes: the endpoint it documents and,
/// where the row overrides them, the display-content members the generation would have
/// filled.
fn page_request(row: &Row, rest_api_id: &str, stage: &str) -> Value {
    let mut request = json!({
        "restEndpointIdentifier": {
            "identifierParts": {
                "restApiId": rest_api_id,
                "stage": stage,
                "method": row.identified_method,
                "path": row.identified_path,
            }
        }
    });
    if let Some(body) = row.overrides {
        request["displayContent"] = json!({
            "overrides": { "body": body, "operationName": "ListOrders" }
        });
    }
    request
}

#[tokio::test]
async fn a_page_reports_the_documentation_of_the_endpoint_it_documents() {
    let emulator = emulator_with_rest_apis();
    let product_id = product(&emulator, "Documentation").await;
    let collection = pages_of(&product_id);

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let stage = format!("stage{index}");
        let rest_api_id = documented_rest_api(&emulator, row, &stage).await;

        let (status, created) = call(
            &emulator,
            "POST",
            &collection,
            Some(page_request(row, &rest_api_id, &stage)),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateProductRestEndpointPage, got {status} \
             {created}"
        );
        assert_eq!(
            as_str(&created, "status"),
            IN_PROGRESS,
            "case {case:?}: a page whose content is still being generated reports \
             {IN_PROGRESS}, got {created}"
        );

        let page_id = as_str(&created, "productRestEndpointPageId");
        let uri = format!("{collection}/{page_id}");
        let settled = read_until(&emulator, case, &uri, |page| {
            page.get("status").and_then(Value::as_str) != Some(IN_PROGRESS)
        })
        .await;

        // The endpoint resolved, so the generation had the documentation to read: the page is
        // serviceable and carries nothing to explain.
        assert_eq!(
            as_str(&settled, "status"),
            AVAILABLE,
            "case {case:?}: expected the page to settle {AVAILABLE}, got {settled}"
        );
        assert!(
            carries_nothing(&settled, "statusException"),
            "case {case:?}: a page generated from an endpoint that resolved has nothing to \
             explain, got {settled}"
        );

        // And the two members the generation fills, on the create's own answer and on the
        // settled read alike: a page reports one content, whoever reads it.
        for (reader, document) in [("the create", &created), ("the read", &settled)] {
            assert_eq!(
                content_member(document, "operationName").as_deref(),
                row.expected_operation_name,
                "case {case:?}: expected {reader} to report the operation name {:?}, got \
                 {document}",
                row.expected_operation_name
            );
            assert_eq!(
                content_member(document, "body").as_deref(),
                row.expected_body,
                "case {case:?}: expected {reader} to report the body {:?}, got {document}",
                row.expected_body
            );
        }

        // The endpoint a page reports is the invoke URL of the stage, whatever its content.
        assert_eq!(
            content_member(&settled, "endpoint"),
            Some(format!(
                "https://{rest_api_id}.execute-api.{REGION}.amazonaws.com/{stage}"
            )),
            "case {case:?}: expected the stage invoke URL, got {settled}"
        );
    }
}

/// The `properties` text one `Documented` part is published with: "The map must be encoded as
/// a JSON string" (`DocumentationPart$properties`), so the publisher's content map travels as
/// this exact text — which is the text a page's raw content has to carry back.
fn published_properties(part: &Documented) -> String {
    let mut content = ::serde_json::Map::new();
    content.insert(part.property.to_string(), json!(part.described));
    Value::Object(content).to_string()
}

/// One raw-content case: the REST API and endpoint a page documents, and the document its
/// `RawDisplayContent` must parse to.
struct RawRow {
    /// The endpoint the page documents and the documentation the REST API holds for it, as
    /// [`rows`]' own table describes one.
    endpoint: Row,
    /// The JSON document `rawDisplayContent` must parse to, or `None` for an identifier that
    /// resolves to no method of the API — there is then no resolved source to report.
    expected: Option<Value>,
}

/// The document a page's raw display content must parse to for an endpoint that resolved: the
/// resolved method, named by `path` and `httpMethod`, and — for a method some
/// `DocumentationPart` describes — the `methodDocPartConfig` carrying that part's own
/// `properties` text.
///
/// Written out here rather than taken from the service, so the table asserts the rule rather
/// than the implementation.
fn source_document(path: &str, http_method: &str, documented_by: Option<&Documented>) -> Value {
    let mut document = json!({ "path": path, "httpMethod": http_method });
    if let Some(part) = documented_by {
        document["methodDocPartConfig"] = json!({ "properties": published_properties(part) });
    }
    document
}

/// The cases below vary what the rule generalises over: the resource path and the verb of the
/// resolved method (the root resource's own method included), the case the identifier spells
/// that verb in, which property of the content map documents it, whether the method is
/// documented for itself, for any method of its path, only through one of its responses or not
/// at all, whether the request overrode the page's rendered content, and an identifier that
/// resolves to no method at all.
fn raw_rows() -> Vec<RawRow> {
    let mut rows: Vec<RawRow> = Vec::new();

    // The recorded class: a documented method of a child resource, read as its source.
    let endpoint = Row {
        case: "a method documented by a summary",
        resource: Some("pets"),
        methods: &[("GET", &["200"])],
        documented: &[Documented {
            entity_type: "METHOD",
            path: "/pets",
            method: "GET",
            status_code: None,
            property: SUMMARY,
            described: "List the pets of the account",
        }],
        identified_method: "GET",
        identified_path: "/pets",
        overrides: None,
        expected_operation_name: Some("GET - /pets"),
        expected_body: Some("List the pets of the account\n\n### Responses\n\n#### 200\n\n"),
    };
    rows.push(RawRow {
        expected: Some(source_document(
            "/pets",
            "GET",
            Some(&endpoint.documented[0]),
        )),
        endpoint,
    });

    // Another verb and path, documented by the other content-map property.
    let endpoint = Row {
        case: "a method documented by a description, on another verb and path",
        resource: Some("orders"),
        methods: &[("POST", &["201"])],
        documented: &[Documented {
            entity_type: "METHOD",
            path: "/orders",
            method: "POST",
            status_code: None,
            property: DESCRIPTION,
            described: "Place an order",
        }],
        identified_method: "POST",
        identified_path: "/orders",
        overrides: None,
        expected_operation_name: Some("POST - /orders"),
        expected_body: Some("Place an order\n\n### Responses\n\n#### 201\n\n"),
    };
    rows.push(RawRow {
        expected: Some(source_document(
            "/orders",
            "POST",
            Some(&endpoint.documented[0]),
        )),
        endpoint,
    });

    // A part written for ANY method of the path documents this one, so it is the part the
    // source names.
    let endpoint = Row {
        case: "documentation written for any method of the path",
        resource: Some("orders"),
        methods: &[("DELETE", &[])],
        documented: &[Documented {
            entity_type: "METHOD",
            path: "/orders",
            method: "*",
            status_code: None,
            property: DESCRIPTION,
            described: "Anything on the orders collection",
        }],
        identified_method: "DELETE",
        identified_path: "/orders",
        overrides: None,
        expected_operation_name: Some("DELETE - /orders"),
        expected_body: Some("Anything on the orders collection\n\n"),
    };
    rows.push(RawRow {
        expected: Some(source_document(
            "/orders",
            "DELETE",
            Some(&endpoint.documented[0]),
        )),
        endpoint,
    });

    // The ROOT resource's own method, whose path is the separator itself.
    let endpoint = Row {
        case: "the root resource's own documented method",
        resource: None,
        methods: &[("GET", &[])],
        documented: &[Documented {
            entity_type: "METHOD",
            path: "/",
            method: "GET",
            status_code: None,
            property: DESCRIPTION,
            described: "The API root",
        }],
        identified_method: "GET",
        identified_path: "/",
        overrides: None,
        expected_operation_name: Some("GET - /"),
        expected_body: Some("The API root\n\n"),
    };
    rows.push(RawRow {
        expected: Some(source_document("/", "GET", Some(&endpoint.documented[0]))),
        endpoint,
    });

    // The path and the verb are the RESOLVED method's own, read out of the REST API, so an
    // identifier spelling the verb in lower case names the same endpoint and the source
    // carries the stored spelling.
    rows.push(RawRow {
        endpoint: Row {
            case: "a method the identifier spells in lower case",
            resource: Some("items"),
            methods: &[("GET", &[])],
            documented: &[],
            identified_method: "get",
            identified_path: "/items",
            overrides: None,
            expected_operation_name: Some("GET - /items"),
            expected_body: None,
        },
        expected: Some(source_document("/items", "GET", None)),
    });

    // A method nothing documents resolves all the same, and carries no part configuration.
    rows.push(RawRow {
        endpoint: Row {
            case: "an undocumented method",
            resource: Some("orders"),
            methods: &[("GET", &["200"])],
            documented: &[],
            identified_method: "GET",
            identified_path: "/orders",
            overrides: None,
            expected_operation_name: Some("GET - /orders"),
            expected_body: Some("### Responses\n\n#### 200\n\n"),
        },
        expected: Some(source_document("/orders", "GET", None)),
    });

    // The configuration names the part documenting the METHOD, so a method documented only
    // through one of its RESPONSES carries none.
    rows.push(RawRow {
        endpoint: Row {
            case: "a method documented only through one of its responses",
            resource: Some("orders"),
            methods: &[("GET", &["200"])],
            documented: &[Documented {
                entity_type: "RESPONSE",
                path: "/orders",
                method: "GET",
                status_code: Some("200"),
                property: DESCRIPTION,
                described: "The orders found",
            }],
            identified_method: "GET",
            identified_path: "/orders",
            overrides: None,
            expected_operation_name: Some("GET - /orders"),
            expected_body: Some("### Responses\n\n#### 200\n\nThe orders found\n\n"),
        },
        expected: Some(source_document("/orders", "GET", None)),
    });

    // The raw content is the page's SOURCE, not its rendering, so a request that overrode the
    // rendered body is reported the resolved source all the same.
    let endpoint = Row {
        case: "a request that overrode the rendered body",
        resource: Some("orders"),
        methods: &[("GET", &["200"])],
        documented: &[Documented {
            entity_type: "METHOD",
            path: "/orders",
            method: "GET",
            status_code: None,
            property: DESCRIPTION,
            described: "List the orders of the account",
        }],
        identified_method: "GET",
        identified_path: "/orders",
        overrides: Some("# Orders\n\nThe orders of the account."),
        expected_operation_name: Some("ListOrders"),
        expected_body: Some("# Orders\n\nThe orders of the account."),
    };
    rows.push(RawRow {
        expected: Some(source_document(
            "/orders",
            "GET",
            Some(&endpoint.documented[0]),
        )),
        endpoint,
    });

    // An identifier naming a path the API's tree does not hold resolves no method, so there is
    // no source document to report.
    rows.push(RawRow {
        endpoint: Row {
            case: "a path the API's resource tree does not hold",
            resource: Some("orders"),
            methods: &[("GET", &["200"])],
            documented: &[],
            identified_method: "GET",
            identified_path: "/invoices",
            overrides: None,
            expected_operation_name: None,
            expected_body: None,
        },
        expected: None,
    });

    rows
}

#[tokio::test]
async fn the_raw_display_content_a_reader_asks_for_is_the_resolved_source_document() {
    let emulator = emulator_with_rest_apis();
    let product_id = product(&emulator, "RawDocumentation").await;
    let collection = pages_of(&product_id);

    for (index, raw_row) in raw_rows().iter().enumerate() {
        let row = &raw_row.endpoint;
        let case = row.case;
        let stage = format!("raw{index}");
        let rest_api_id = documented_rest_api(&emulator, row, &stage).await;

        let (status, created) = call(
            &emulator,
            "POST",
            &collection,
            Some(page_request(row, &rest_api_id, &stage)),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateProductRestEndpointPage, got {status} \
             {created}"
        );
        let page_id = as_str(&created, "productRestEndpointPageId");
        let uri = format!("{collection}/{page_id}");

        let (status, asked) = call(
            &emulator,
            "GET",
            &format!("{uri}?includeRawDisplayContent=TRUE"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetProductRestEndpointPage, got {status} {asked}"
        );

        match raw_row.expected.as_ref() {
            None => assert!(
                carries_nothing(&asked, "rawDisplayContent"),
                "case {case:?}: an identifier resolving to no method of the API has no source \
                 document to report, got {asked}"
            ),
            Some(expected) => {
                // "The raw display content of the product REST endpoint page" is the page's
                // SOURCE: one document, which a strict reader parses.
                let reported = asked
                    .get("rawDisplayContent")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected a raw display content, got {asked}")
                    });
                let parsed: Value = ::serde_json::from_str(reported).unwrap_or_else(|error| {
                    panic!(
                        "case {case:?}: expected the raw display content to parse as one JSON \
                         document, got {reported:?} ({error})"
                    )
                });
                assert_eq!(
                    &parsed, expected,
                    "case {case:?}: expected the source document {expected}, got {parsed}"
                );
            }
        }

        // The member is the page's own content, so it is reported the same whoever asks and
        // whenever: a reader that did not ask for it is reported nothing, and the page that
        // has settled reports the same document the generation produced.
        let (status, unasked) = call(&emulator, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetProductRestEndpointPage, got {status} {unasked}"
        );
        assert!(
            carries_nothing(&unasked, "rawDisplayContent"),
            "case {case:?}: a reader that did not ask for the raw display content is reported \
             none, got {unasked}"
        );
    }
}

#[tokio::test]
async fn a_settled_page_reports_the_source_document_its_generation_produced() {
    let emulator = emulator_with_rest_apis();
    let product_id = product(&emulator, "SettledRawDocumentation").await;
    let collection = pages_of(&product_id);
    let case = "a settled page read with IncludeRawDisplayContent";

    let row = Row {
        case,
        resource: Some("pets"),
        methods: &[("GET", &["200"])],
        documented: &[Documented {
            entity_type: "METHOD",
            path: "/pets",
            method: "GET",
            status_code: None,
            property: SUMMARY,
            described: "List the pets of the account",
        }],
        identified_method: "GET",
        identified_path: "/pets",
        overrides: None,
        expected_operation_name: Some("GET - /pets"),
        expected_body: Some("List the pets of the account\n\n### Responses\n\n#### 200\n\n"),
    };
    let stage = "live";
    let rest_api_id = documented_rest_api(&emulator, &row, stage).await;

    let (status, created) = call(
        &emulator,
        "POST",
        &collection,
        Some(page_request(&row, &rest_api_id, stage)),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateProductRestEndpointPage, got {status} {created}"
    );
    let page_id = as_str(&created, "productRestEndpointPageId");
    let uri = format!("{collection}/{page_id}?includeRawDisplayContent=TRUE");

    // The page the recorded client reads: polled until its generation came due, then parsed.
    let settled = read_until(&emulator, case, &uri, |page| {
        page.get("status").and_then(Value::as_str) != Some(IN_PROGRESS)
    })
    .await;
    assert_eq!(
        as_str(&settled, "status"),
        AVAILABLE,
        "case {case:?}: expected the page to settle {AVAILABLE}, got {settled}"
    );
    assert!(
        carries_nothing(&settled, "statusException"),
        "case {case:?}: a page generated from an endpoint that resolved has nothing to \
         explain, got {settled}"
    );

    let reported = settled
        .get("rawDisplayContent")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a raw display content, got {settled}"));
    let parsed: Value = ::serde_json::from_str(reported).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: expected the raw display content to parse as one JSON document, got \
             {reported:?} ({error})"
        )
    });
    let expected = source_document("/pets", "GET", Some(&row.documented[0]));
    assert_eq!(
        parsed, expected,
        "case {case:?}: expected the source document {expected}, got {parsed}"
    );

    // And the properties the configuration carries are the publisher's own content map, which
    // is itself a JSON string a client parses.
    let properties = parsed["methodDocPartConfig"]["properties"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a properties string, got {parsed}"));
    let content: Value = ::serde_json::from_str(properties).unwrap_or_else(|error| {
        panic!("case {case:?}: expected the properties to parse, got {properties:?} ({error})")
    });
    assert_eq!(
        content,
        json!({ SUMMARY: "List the pets of the account" }),
        "case {case:?}: expected the published content map, got {content}"
    );
}
