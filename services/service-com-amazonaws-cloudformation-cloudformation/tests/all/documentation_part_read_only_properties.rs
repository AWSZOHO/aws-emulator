// SPDX-License-Identifier: CC0-1.0

//! What a deployment does with a READ-ONLY property an `AWS::ApiGateway::*` declaration
//! carries, end to end over CloudFormation's awsQuery wire and read back in Amazon API Gateway
//! over its own `restJson1` wire.
//!
//! RULE: a property a resource type's schema marks read-only is a value the OWNING service
//! computes, so it is no input to any call of the type and a deployment never sends it there.
//! Whether the type's own HANDLER then REFUSES the declaration for carrying one is that
//! handler's: a handler that does refuses the REQUEST it was handed — the resource fails with
//! that handler's own sentence `<Property> is a read-only property.`, quoted in the envelope
//! every handler refusal is reported in and classified `InvalidRequest`, the stack rolls back
//! with nothing created and the rolled-back stack publishes no outputs — while a handler that
//! does not deploys the declaration as though it had not carried the member.
//!
//! `AWS::ApiGateway::DocumentationPart` publishes ONE read-only property, the
//! `DocumentationPartId` `CreateDocumentationPart` answers with, and its handler refuses a
//! declaration that states it; the `RestApiId` the REST API beside it publishes is read-only
//! too and ITS handler ignores one
//! (`state::template::REFUSED_READ_ONLY_PROPERTIES` records which handler does which). The rows
//! differ along what the rule generalises over: WHICH type the declaration carries the property
//! on and so whether its handler refuses or ignores it, the FORM of the value stated for it (an
//! identifier of the shape that service mints, one that is no identifier at all) and — as the
//! control — a declaration carrying neither, whose part is read back in API Gateway under the
//! id that service minted for it.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::apigateway_vpc_link_resources::apigateway;
use crate::harness::{
    call, create_stack, member, quoted_and_class, router, settled_stack, xml_blocks, xml_text,
    REGION,
};
use crate::stack_outputs::wire_outputs;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The logical ids every template below declares: the api, and the part that documents it.
const API: &str = "Api";
const PART: &str = "Doc";

/// The `HandlerErrorCode` class a provider reports a refused REQUEST under. Source: the
/// model's `HandlerErrorCode` enum, through
/// `state::provisioning::HANDLER_ERROR_INVALID_REQUEST`.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The read-only property of `AWS::ApiGateway::DocumentationPart`, which its handler refuses a
/// declaration for, and the read-only property of the `AWS::ApiGateway::RestApi` beside it,
/// which that type's handler ignores.
const PART_ID: &str = "DocumentationPartId";
const API_ID: &str = "RestApiId";

/// The documentation content every declared part carries, which is beside the point of every
/// row: what the rows are about is the identifier, not the document.
const CONTENT: &str = r#"{"description":"the api as documented"}"#;

/// One row: which logical resource carries a read-only property, the value it states for it,
/// and the property the handler must refuse the declaration for — `None` for one it deploys.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The read-only member the part declares, as `(property, value)`.
    part_read_only: Option<(&'static str, &'static str)>,
    /// The read-only member the api declares, the same way.
    api_read_only: Option<(&'static str, &'static str)>,
    /// The property the handler must name, for a declaration it refuses.
    refused: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a part carrying the id API Gateway mints, as another part's id",
        stack: "part-read-only-id-refused",
        part_read_only: Some((PART_ID, "ab12cd")),
        api_read_only: None,
        refused: Some(PART_ID),
    },
    Row {
        case: "a part carrying a DocumentationPartId that is no id at all",
        stack: "part-read-only-id-nonsense",
        part_read_only: Some((PART_ID, "not-a-documentation-part-id")),
        api_read_only: None,
        refused: Some(PART_ID),
    },
    Row {
        case: "the api beside it carrying the id API Gateway mints for an api",
        stack: "part-read-only-api-ignored",
        part_read_only: None,
        api_read_only: Some((API_ID, "0123456789")),
        refused: None,
    },
    Row {
        case: "a declaration carrying neither of them",
        stack: "part-read-only-neither",
        part_read_only: None,
        api_read_only: None,
        refused: None,
    },
];

/// The template one row deploys: one REST API and one documentation part of it, each carrying
/// the read-only member its row states, plus the outputs that publish what the stack resolved.
fn template(row: &Row) -> String {
    let mut api = json!({
        "Name": row.stack,
        "EndpointConfiguration": {"Types": ["REGIONAL"]},
    });
    if let Some((property, value)) = row.api_read_only {
        api[property] = Value::String(value.to_string());
    }
    let mut part = json!({
        "RestApiId": {"Ref": API},
        "Location": {"Type": "API"},
        "Properties": CONTENT,
    });
    if let Some((property, value)) = row.part_read_only {
        part[property] = Value::String(value.to_string());
    }
    json!({
        "Resources": {
            API: {"Type": "AWS::ApiGateway::RestApi", "Properties": api},
            PART: {"Type": "AWS::ApiGateway::DocumentationPart", "Properties": part},
        },
        "Outputs": {
            "ApiRef": {"Value": {"Ref": API}},
            "PartRef": {"Value": {"Ref": PART}},
            "PartId": {"Value": {"Fn::GetAtt": [PART, PART_ID]}},
        },
    })
    .to_string()
}

/// The stack's outputs as `(OutputKey, OutputValue)`, in key order — through the ONE reader of
/// a `DescribeStacks` `Outputs` block this target has ([`crate::stack_outputs::wire_outputs`]).
fn published_outputs(described: &str) -> Vec<(String, String)> {
    let mut published: Vec<(String, String)> = wire_outputs(described)
        .into_iter()
        .map(|output| {
            (
                output.key.unwrap_or_default(),
                output.value.unwrap_or_default(),
            )
        })
        .collect();
    published.sort();
    published
}

/// The `ResourceStatusReason` of every `CREATE_FAILED` event about the declared part.
async fn part_failures(router: &MultiServiceRouter, case: &str, stack: &str) -> Vec<String> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| {
            xml_text(event, "LogicalResourceId").as_deref() == Some(PART)
                && xml_text(event, "ResourceStatus").as_deref()
                    == Some(resource_status::CREATE_FAILED)
        })
        .map(|event| xml_text(event, "ResourceStatusReason").unwrap_or_default())
        .collect()
}

/// The ids of the REST APIs this account holds, read through API Gateway's own wire.
async fn api_ids(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (code, listed) = apigateway(router, "GET", "/restapis").await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetRestApis must answer 200, got {code} {listed}"
    );
    listed
        .get("item")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_read_only_api_gateway_property_is_refused_or_ignored_as_its_handler_decides() {
    for row in ROWS {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration.
        let router = router();

        let (code, created) = create_stack(&router, row.stack, &template(row), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the request is valid and the stack \
             exists — got {code} {created}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        let expected_status = match row.refused {
            Some(_) => status::ROLLBACK_COMPLETE,
            None => status::CREATE_COMPLETE,
        };
        assert_eq!(
            settled, expected_status,
            "case {case:?}: expected the stack to settle {expected_status}, got {settled:?} \
             ({described})"
        );

        let failures = part_failures(&router, case, row.stack).await;
        if let Some(property) = row.refused {
            let reported: Vec<(String, String)> = failures
                .iter()
                .map(|reason| quoted_and_class(case, reason))
                .collect();
            assert_eq!(
                reported,
                vec![(
                    format!("{property} is a read-only property."),
                    INVALID_REQUEST.to_string()
                )],
                "case {case:?}: expected exactly one CREATE_FAILED carrying the handler's \
                 read-only sentence, got {failures:?}"
            );
            // The rolled-back stack publishes nothing, and the api its sibling resource had
            // created is gone: the rollback took every resource of it back.
            assert_eq!(
                published_outputs(&described),
                Vec::new(),
                "case {case:?}: expected a rolled-back stack to publish no outputs, got \
                 {described}"
            );
            let held = api_ids(&router, case).await;
            assert_eq!(
                held,
                Vec::<String>::new(),
                "case {case:?}: expected the rollback to leave no REST API behind, got {held:?}"
            );
            continue;
        }

        assert!(
            failures.is_empty(),
            "case {case:?}: expected no resource failure, got {failures:?}"
        );
        // The part exists in the service that owns it, and what IT reports is what the stack
        // publishes: the id API Gateway minted, never a value the template stated.
        let published = published_outputs(&described);
        let part_id = published
            .iter()
            .find(|(key, _)| key == "PartId")
            .map(|(_, value)| value.clone())
            .unwrap_or_default();
        let api_id = published
            .iter()
            .find(|(key, _)| key == "ApiRef")
            .map(|(_, value)| value.clone())
            .unwrap_or_default();
        assert_eq!(
            api_ids(&router, case).await,
            vec![api_id.clone()],
            "case {case:?}: expected the deployed api to be the one the stack published"
        );
        let (code, read) = apigateway(
            &router,
            "GET",
            &format!("/restapis/{api_id}/documentation/parts/{part_id}"),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the deployed part must be readable under the id the stack \
             published, got {code} {read}"
        );
        assert_eq!(
            (
                read.get("id").and_then(Value::as_str),
                read.pointer("/location/type").and_then(Value::as_str),
                read.get("properties").and_then(Value::as_str),
            ),
            (Some(part_id.as_str()), Some("API"), Some(CONTENT)),
            "case {case:?}: expected the part the declaration asked for, got {read}"
        );
        assert_eq!(
            published
                .iter()
                .find(|(key, _)| key == "PartRef")
                .map(|(_, value)| value.as_str()),
            Some(part_id.as_str()),
            "case {case:?}: expected Ref to resolve to the id API Gateway minted, got \
             {published:?}"
        );
        // ...and the declared value reached nobody: neither identifier is the one the
        // template stated for a read-only member.
        for (property, value) in row.part_read_only.into_iter().chain(row.api_read_only) {
            assert!(
                part_id != value && api_id != value,
                "case {case:?}: expected the {property} of the deployed resources to be API \
                 Gateway's own, got the declared {value:?}"
            );
        }
    }
}
