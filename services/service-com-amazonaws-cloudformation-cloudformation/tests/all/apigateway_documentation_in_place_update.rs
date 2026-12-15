// SPDX-License-Identifier: CC0-1.0

//! A stack update that changes only what Amazon API Gateway's own PATCH call writes on an api's
//! DOCUMENTATION — the content a part documents an entity with, the description a snapshot
//! carries — end to end: the CloudFormation calls over its awsQuery wire, the records over API
//! Gateway's own `restJson1` wire.
//!
//! RULE under test: **a revision that restates only properties the owning service's own update
//! call writes is carried out ON THE RESOURCE THAT EXISTS — the stack reaches `UPDATE_COMPLETE`,
//! the resource keeps the identifier it was published under, and that service's own read answers
//! the values the revision declared — rather than failing the resource and rolling the update
//! back.**
//!
//! Which properties those are is read off the patch surface of the call API Gateway publishes for
//! each record: `UpdateDocumentationPart`
//! (`PATCH /restapis/{restApiId}/documentation/parts/{documentationPartId}`) writes a part's
//! `properties`, and `UpdateDocumentationVersion` writes a snapshot's `description`
//! (`smithy_query(query="operation",operation="UpdateDocumentationPart,\
//! UpdateDocumentationVersion")`). The entity a part documents and the api each record belongs to
//! are no pointer of either call, which is why a revision restating one of THOSE is a replacement
//! instead (`apigateway_documentation_create_only_properties.rs` is that other half).
//!
//! Why it matters: a client edits the documentation its stack publishes by editing the part's
//! content in the template. A deployment that reports such an edit as a failed resource rolls the
//! whole update back, so the new documentation is never published AND every unrelated change
//! deployed with it is reverted.
//!
//! The rows differ along what the rule generalises over: WHICH record the revision restates (the
//! part, the snapshot, both at once), WHICH patched property it restates, and the FORM of the new
//! value (a one-member content map, a richer one, a plain description).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::apigateway_vpc_link_resources::apigateway;
use crate::harness::{settled_stack, settled_stack_status, stack_event_reasons, REGION};
use crate::stack_lifecycle::{call, create_stack, member, output_value, router};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The logical ids the template below declares: the api, the part that documents it and the
/// snapshot of that documentation.
const API: &str = "Api";
const PART: &str = "Part";
const SNAPSHOT: &str = "Snapshot";

/// The resource types those three declare.
const REST_API: &str = "AWS::ApiGateway::RestApi";
const DOCUMENTATION_PART: &str = "AWS::ApiGateway::DocumentationPart";
const DOCUMENTATION_VERSION: &str = "AWS::ApiGateway::DocumentationVersion";

/// The label the snapshot is keyed by, which every revision below leaves exactly as it is: it is
/// the identifier every call on a snapshot takes, so restating it would ask for another snapshot.
const VERSION_LABEL: &str = "v1";

/// The content the part documents the api with, and the description the snapshot carries, as the
/// stack CREATES them — the values each row restates.
const CREATED_CONTENT: &str = r#"{"summary":"the api as first documented"}"#;
const CREATED_DESCRIPTION: &str = "the first snapshot";

/// One revision of that stack: the part's content and the snapshot's description it declares.
#[derive(Clone, Copy, Debug)]
struct Shape {
    content: &'static str,
    description: &'static str,
}

/// The revision every row is deployed from.
const CREATED: Shape = Shape {
    content: CREATED_CONTENT,
    description: CREATED_DESCRIPTION,
};

/// The template one revision deploys, with the identifier each record is published under as the
/// stack's outputs.
fn template(stack: &str, shape: &Shape) -> String {
    json!({
        "Resources": {
            API: {
                "Type": REST_API,
                "Properties": {
                    "Name": format!("{stack}-api"),
                    "EndpointConfiguration": { "Types": ["REGIONAL"] }
                }
            },
            PART: {
                "Type": DOCUMENTATION_PART,
                "Properties": {
                    "RestApiId": { "Ref": API },
                    "Location": { "Type": "API" },
                    "Properties": shape.content
                }
            },
            SNAPSHOT: {
                "Type": DOCUMENTATION_VERSION,
                "Properties": {
                    "RestApiId": { "Ref": API },
                    "DocumentationVersion": VERSION_LABEL,
                    "Description": shape.description
                }
            }
        },
        "Outputs": {
            "ApiId": { "Value": { "Ref": API } },
            "PartId": { "Value": { "Ref": PART } },
            "SnapshotId": { "Value": { "Ref": SNAPSHOT } }
        }
    })
    .to_string()
}

/// The identifiers the settled stack publishes, as `(api, part, snapshot)`.
fn published(case: &str, described: &str) -> (String, String, String) {
    let read = |key: &str| {
        let value = output_value(described, key).unwrap_or_default();
        assert!(
            !value.is_empty(),
            "case {case:?}: expected the stack to publish {key}, got {described}"
        );
        value
    };
    (read("ApiId"), read("PartId"), read("SnapshotId"))
}

/// One API Gateway read, held to 200 and answered with its document.
async fn read(router: &MultiServiceRouter, case: &str, uri: &str) -> Value {
    let (code, document) = apigateway(router, "GET", uri).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected {uri} to answer 200, got {code} {document}"
    );
    document
}

/// One row of the table: the revision, and the stack it is deployed over.
struct Row {
    case: &'static str,
    stack: &'static str,
    revised: Shape,
}

/// Deploy the first revision, then `row.revised`, and hold the result to the rule: the update
/// completes, every record keeps the identifier it was published under, and API Gateway's own
/// reads answer what the revision declared.
async fn applied_in_place(row: &Row) {
    let case = row.case;
    let router = router();

    let (code, body) = create_stack(&router, row.stack, &template(row.stack, &CREATED), &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {body}"
    );
    let described = settled_stack(case, &router, REGION, row.stack).await;
    assert!(
        described.contains(status::CREATE_COMPLETE),
        "case {case:?}: expected the first revision to deploy, got {described}"
    );
    let before = published(case, &described);

    let (code, body) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", row.stack),
            member("TemplateBody", &template(row.stack, &row.revised)),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: UpdateStack must answer 200, got {code} {body}"
    );
    let settled = settled_stack_status(case, &router, REGION, row.stack).await;
    if settled != status::UPDATE_COMPLETE {
        // What the stack recorded is the diagnosis a client would read, so a case that did not
        // complete says WHY rather than only what status it settled on.
        let recorded = stack_event_reasons(&router, REGION, row.stack).await;
        panic!(
            "case {case:?}: expected the update to complete, got {settled:?}; the stack recorded \
             {recorded:?}"
        );
    }

    let described = settled_stack(case, &router, REGION, row.stack).await;
    let after = published(case, &described);
    assert_eq!(
        after, before,
        "case {case:?}: expected every record to keep its identifier, got {described}"
    );

    let (api_id, part_id, _) = after;
    let part = read(
        &router,
        case,
        &format!("/restapis/{api_id}/documentation/parts/{part_id}"),
    )
    .await;
    assert_eq!(
        (&part["id"], &part["properties"], &part["location"]["type"]),
        (&json!(part_id), &json!(row.revised.content), &json!("API")),
        "case {case:?}: expected the declared content in force on the same part, got {part}"
    );

    let snapshot = read(
        &router,
        case,
        &format!("/restapis/{api_id}/documentation/versions/{VERSION_LABEL}"),
    )
    .await;
    assert_eq!(
        (&snapshot["version"], &snapshot["description"]),
        (&json!(VERSION_LABEL), &json!(row.revised.description)),
        "case {case:?}: expected the declared description in force on the same snapshot, got \
         {snapshot}"
    );

    // The api still holds exactly the ONE part the stack wrote: an update applied in place
    // leaves no second part behind. (The collection also reports a location-only row for every
    // documentable entity nothing documents yet; such a row carries no `id`, because
    // `DocumentationPart$id` is "generated by API Gateway when the DocumentationPart is
    // created" and none was.)
    let page = read(
        &router,
        case,
        &format!("/restapis/{api_id}/documentation/parts"),
    )
    .await;
    let written: Vec<&Value> = page
        .get("item")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter(|item| item.get("id").and_then(Value::as_str).is_some())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        written.len(),
        1,
        "case {case:?}: expected the api to hold the one part the stack wrote, got {written:?}"
    );
}

#[tokio::test]
async fn a_content_only_update_of_a_documentation_part_is_applied_to_the_part_that_exists() {
    let rows = [
        Row {
            case: "the part's content, restated as another summary",
            stack: "apigw-doc-patch-part-summary",
            revised: Shape {
                content: r#"{"summary":"the api as documented now"}"#,
                ..CREATED
            },
        },
        Row {
            case: "the part's content, restated as a richer document",
            stack: "apigw-doc-patch-part-document",
            revised: Shape {
                content: r#"{"description":"what the api does","summary":"the api"}"#,
                ..CREATED
            },
        },
    ];
    for row in &rows {
        applied_in_place(row).await;
    }
}

#[tokio::test]
async fn a_description_only_update_of_a_documentation_snapshot_is_applied_to_the_snapshot() {
    let rows = [
        Row {
            case: "the snapshot's description",
            stack: "apigw-doc-patch-version-description",
            revised: Shape {
                description: "the snapshot as revised",
                ..CREATED
            },
        },
        Row {
            case: "the part's content and the snapshot's description at once",
            stack: "apigw-doc-patch-both",
            revised: Shape {
                content: r#"{"summary":"documented and snapshotted anew"}"#,
                description: "the snapshot as revised with it",
            },
        },
    ];
    for row in &rows {
        applied_in_place(row).await;
    }
}
