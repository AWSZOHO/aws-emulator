// SPDX-License-Identifier: CC0-1.0

//! What a deployment does with an `AWS::ApiGateway::DocumentationPart` declaration that STATES
//! the part's own id, end to end over the awsQuery wire and read back in Amazon API Gateway
//! itself.
//!
//! RULE under test: **a read-only property whose type's own handler VALIDATES the model it is
//! handed for it fails that resource before the owning service is called at all — the resource
//! records `CREATE_FAILED` carrying the handler's own sentence `<Property> is a read-only
//! property.`, quoted in the envelope every handler refusal is reported in and classified
//! `InvalidRequest`, and the stack takes its normal rollback path: the siblings it had already
//! created are taken to `DELETE_COMPLETE` and really deleted in the services that own them, and
//! the rolled-back stack publishes NO outputs.** Which types' handlers do that is per type
//! (`state::template::REFUSED_READ_ONLY_PROPERTIES` records it): the `DocumentationPartId` API
//! Gateway assigns a documentation part is one of them, where the identifier every OTHER
//! `AWS::ApiGateway::*` type publishes is ignored — a declaration stating an authorizer's
//! `AuthorizerId` deploys and the authorizer carries the id that service minted, which
//! `state::template::read_only_properties` holds the other answer for.
//!
//! Why it matters: a template CloudFormation refuses must not be reported as deployed. A client
//! told `CREATE_COMPLETE` for a declaration whose `DocumentationPartId` was silently dropped
//! believes the id it wrote is in force, while the part really carries the id API Gateway chose —
//! and drift detection, change sets and every piece of automation keyed off that status proceed
//! on a template AWS would have failed.
//!
//! The rows differ along what the rule generalises over: whether the declaration states the id on
//! the CREATE or adds it by an UPDATE, the FORM of the stated value (a well-formed six-character
//! id API Gateway never assigned, a value that is no part id at all, and the id API Gateway
//! really did assign), and — as the control — the same declaration with the id left out, which
//! deploys and publishes the part API Gateway made.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::apigateway_vpc_link_resources::apigateway;
use crate::harness::{
    call, create_stack, member, quoted_and_class, router, settled_stack, settled_stack_status,
    stack_event_reasons, xml_blocks, xml_text, xml_texts, REGION,
};
use crate::stack_lifecycle::output_value;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The logical ids every template below declares its two resources under.
const API: &str = "Api";
const DOC: &str = "Doc";

/// The property this type's handler refuses a declaration for, which is also the `Fn::GetAtt`
/// attribute the stack publishes the assigned id through.
const PART_ID: &str = "DocumentationPartId";

/// The `HandlerErrorCode` class a provider reports a refused REQUEST under. Source: the model's
/// `HandlerErrorCode` enum, through `state::provisioning::HANDLER_ERROR_INVALID_REQUEST`.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The ids a template SPELLS for the part: a well-formed value in the shape API Gateway assigns a
/// documentation part id in (six lower-case alphanumerics) and a value that is no part id at all.
/// Neither may reach a resource.
const FORGED_PART_ID: &str = "p9k2m1";
const MALFORMED_PART_ID: &str = "not-a-part-id";

/// The documentation contents the create and the update declare, so an applied update is visible
/// in the part API Gateway holds and a refused one is visible by its absence.
const FIRST: &str = r#"{"description":"the first account of the api"}"#;
const SECOND: &str = r#"{"description":"the second account of the api"}"#;

/// One template: a REGIONAL REST API and one documentation part documenting the api itself,
/// carrying whichever id the row states beside the location and the content.
fn template(content: &str, stated_part_id: Option<&str>) -> String {
    let mut properties = json!({
        "RestApiId": { "Ref": API },
        "Location": { "Type": "API" },
        "Properties": content,
    });
    if let Some(part_id) = stated_part_id {
        properties[PART_ID] = Value::String(part_id.to_string());
    }
    let mut resources = Map::new();
    resources.insert(
        API.to_string(),
        json!({
            "Type": "AWS::ApiGateway::RestApi",
            "Properties": {
                "Name": "documentation-part-read-only-id",
                "EndpointConfiguration": { "Types": ["REGIONAL"] }
            }
        }),
    );
    resources.insert(
        DOC.to_string(),
        json!({ "Type": "AWS::ApiGateway::DocumentationPart", "Properties": properties }),
    );
    json!({
        "Resources": Value::Object(resources),
        "Outputs": {
            "ApiId": { "Value": { "Ref": API } },
            "PartAttr": { "Value": { "Fn::GetAtt": [DOC, PART_ID] } }
        }
    })
    .to_string()
}

/// Every event the stack recorded, as `(logical id, status, reason, physical id)` — the one scan
/// of a `DescribeStackEvents` body this suite makes.
async fn stack_events(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String, String, String)> {
    let (code, body) = call(
        router,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "ResourceStatus").unwrap_or_default(),
                xml_text(event, "ResourceStatusReason").unwrap_or_default(),
                xml_text(event, "PhysicalResourceId").unwrap_or_default(),
            )
        })
        .collect()
}

/// The `ResourceStatusReason` of every event about one logical resource whose status is
/// `reported`.
fn reasons_for(
    events: &[(String, String, String, String)],
    logical_id: &str,
    reported: &str,
) -> Vec<String> {
    events
        .iter()
        .filter(|(logical, status, _, _)| logical == logical_id && status == reported)
        .map(|(_, _, reason, _)| reason.clone())
        .collect()
}

/// The physical ids one logical resource reached `reported` under.
fn physical_ids_for(
    events: &[(String, String, String, String)],
    logical_id: &str,
    reported: &str,
) -> Vec<String> {
    events
        .iter()
        .filter(|(logical, status, _, _)| logical == logical_id && status == reported)
        .map(|(_, _, _, physical)| physical.clone())
        .collect()
}

/// The one refusal every row that states the part's own id must be reported with.
fn expected_refusal() -> Vec<(String, String)> {
    vec![(
        format!("{PART_ID} is a read-only property."),
        INVALID_REQUEST.to_string(),
    )]
}

/// A CREATE whose `AWS::ApiGateway::DocumentationPart` states the part's own id fails that
/// resource, rolls the whole stack back — taking the REST API that had already been created to
/// `DELETE_COMPLETE` and deleting it in API Gateway — and publishes no outputs; the same
/// declaration without it deploys and the stack publishes the part id API Gateway assigned.
#[tokio::test]
async fn a_create_stating_the_parts_own_id_fails_the_resource() {
    // (case, the id the template spells, the stack's settled status).
    let rows: &[(&str, Option<&str>, &str)] = &[
        (
            "a create stating a well-formed id API Gateway never assigned",
            Some(FORGED_PART_ID),
            status::ROLLBACK_COMPLETE,
        ),
        (
            "a create stating a value that is no part id at all",
            Some(MALFORMED_PART_ID),
            status::ROLLBACK_COMPLETE,
        ),
        (
            "a create stating no id of its own",
            None,
            status::CREATE_COMPLETE,
        ),
    ];
    for (case, stated, expected) in rows {
        let router = router();
        let stack = "apigateway-documentation-part-read-only-id-create";
        let (code, body) = create_stack(&router, stack, &template(FIRST, *stated), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the request itself is valid — got \
             {code} {body}"
        );
        let settled = settled_stack_status(case, &router, REGION, stack).await;
        assert_eq!(
            settled, *expected,
            "case {case:?}: expected the stack to settle {expected}, got {settled:?} with the \
             stack's own account {:?}",
            stack_event_reasons(&router, REGION, stack).await
        );
        let described = settled_stack(case, &router, REGION, stack).await;
        let events = stack_events(&router, case, stack).await;

        if *expected == status::ROLLBACK_COMPLETE {
            let failures = reasons_for(&events, DOC, resource_status::CREATE_FAILED);
            let reported: Vec<(String, String)> = failures
                .iter()
                .map(|reason| quoted_and_class(case, reason))
                .collect();
            assert_eq!(
                reported,
                expected_refusal(),
                "case {case:?}: expected one CREATE_FAILED carrying the handler's read-only \
                 sentence, got {failures:?}"
            );
            // The sibling that had already been created is taken back, and the api really is
            // gone from the service that held it.
            let deleted = physical_ids_for(&events, API, resource_status::DELETE_COMPLETE);
            assert_eq!(
                deleted.len(),
                1,
                "case {case:?}: expected the api to be taken to DELETE_COMPLETE, got the events \
                 {events:?}"
            );
            let (code, answered) =
                apigateway(&router, "GET", &format!("/restapis/{}", deleted[0])).await;
            assert_eq!(
                code, 404,
                "case {case:?}: the rolled-back api must be gone from API Gateway, got {code} \
                 with body {answered}"
            );
            // A rolled-back stack publishes nothing: every output was resolved off resources
            // it no longer has.
            let published = xml_texts(&described, "OutputKey");
            assert!(
                published.is_empty(),
                "case {case:?}: expected a rolled-back stack to publish no outputs, got \
                 {published:?}"
            );
            continue;
        }

        // The control row deployed, and what the stack publishes for the part's id is the one
        // API Gateway assigned — which is the part that service holds, under the declared
        // location and content.
        assert!(
            reasons_for(&events, DOC, resource_status::CREATE_FAILED).is_empty(),
            "case {case:?}: expected no resource failure, got the events {events:?}"
        );
        let api_id = output_value(&described, "ApiId").unwrap_or_default();
        let published = output_value(&described, "PartAttr").unwrap_or_default();
        assert_eq!(
            held_part(&router, case, &api_id, &published).await,
            (json!({"type": "API"}), FIRST.to_string()),
            "case {case:?}: expected the part API Gateway assigned {published:?} to carry the \
             declared location and content"
        );
    }
}

/// The location and the content API Gateway itself reports for one documentation part.
async fn held_part(
    router: &MultiServiceRouter,
    case: &str,
    api_id: &str,
    part_id: &str,
) -> (Value, String) {
    let (code, body) = apigateway(
        router,
        "GET",
        &format!("/restapis/{api_id}/documentation/parts/{part_id}"),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetDocumentationPart({api_id}, {part_id}) must answer 200, got {code} \
         with body {body}"
    );
    (
        body.get("location").cloned().unwrap_or(Value::Null),
        body.get("properties")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    )
}

/// An UPDATE that states the part's own id fails that resource and rolls the stack back, leaving
/// the part API Gateway assigned and its content exactly as they were; the same update without
/// the id is applied in place, keeping the same part id and carrying the new content.
#[tokio::test]
async fn an_update_stating_the_parts_own_id_rolls_the_stack_back() {
    /// What the row's update states for the part's own id.
    #[derive(Debug, Clone, Copy)]
    enum Stated {
        /// Nothing: the id is left out.
        Nothing,
        /// A value API Gateway never assigned.
        Forged(&'static str),
        /// The id API Gateway really did assign this stack's part.
        TheAssignedId,
    }
    // (case, what the update states for the id, the stack's settled status).
    let rows: &[(&str, Stated, &str)] = &[
        (
            "an update adding a well-formed id API Gateway never assigned",
            Stated::Forged(FORGED_PART_ID),
            status::UPDATE_ROLLBACK_COMPLETE,
        ),
        (
            "an update adding a value that is no part id at all",
            Stated::Forged(MALFORMED_PART_ID),
            status::UPDATE_ROLLBACK_COMPLETE,
        ),
        (
            "an update restating the id API Gateway really assigned",
            Stated::TheAssignedId,
            status::UPDATE_ROLLBACK_COMPLETE,
        ),
        (
            "the same update with the part's own id left out",
            Stated::Nothing,
            status::UPDATE_COMPLETE,
        ),
    ];
    for (case, stated, expected) in rows {
        let router = router();
        let stack = "apigateway-documentation-part-read-only-id-update";
        let (code, body) = create_stack(&router, stack, &template(FIRST, None), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {body}"
        );
        let settled = settled_stack_status(case, &router, REGION, stack).await;
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the stack to deploy, got {settled:?} with the stack's own \
             account {:?}",
            stack_event_reasons(&router, REGION, stack).await
        );
        let created = settled_stack(case, &router, REGION, stack).await;
        let api_id = output_value(&created, "ApiId").unwrap_or_default();
        let assigned = output_value(&created, "PartAttr").unwrap_or_default();

        let states = match stated {
            Stated::Nothing => None,
            Stated::Forged(spelled) => Some((*spelled).to_string()),
            Stated::TheAssignedId => Some(assigned.clone()),
        };
        let (code, body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", stack),
                member("TemplateBody", &template(SECOND, states.as_deref())),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack must answer 200 — the request itself is valid — got \
             {code} {body}"
        );
        let settled = settled_stack_status(case, &router, REGION, stack).await;
        assert_eq!(
            settled, *expected,
            "case {case:?}: expected the stack to settle {expected}, got {settled:?} with the \
             stack's own account {:?}",
            stack_event_reasons(&router, REGION, stack).await
        );

        let refused = *expected == status::UPDATE_ROLLBACK_COMPLETE;
        let events = stack_events(&router, case, stack).await;
        let failures = reasons_for(&events, DOC, resource_status::UPDATE_FAILED);
        let reported: Vec<(String, String)> = failures
            .iter()
            .map(|reason| quoted_and_class(case, reason))
            .collect();
        assert_eq!(
            reported,
            if refused {
                expected_refusal()
            } else {
                Vec::new()
            },
            "case {case:?}: expected the resource failures of a {expected} update, got \
             {failures:?}"
        );

        // Either way the part is the one API Gateway assigned for the create — a refused update
        // changes nothing, an applied one changes only the content `UpdateDocumentationPart`
        // writes.
        let updated = settled_stack(case, &router, REGION, stack).await;
        let content = if refused { FIRST } else { SECOND };
        assert_eq!(
            (
                output_value(&updated, "PartAttr").unwrap_or_default(),
                held_part(&router, case, &api_id, &assigned).await
            ),
            (
                assigned.clone(),
                (json!({"type": "API"}), content.to_string())
            ),
            "case {case:?}: expected the part API Gateway assigned ({assigned:?}) to be in \
             force, documenting the api with {content:?}"
        );
    }
}
