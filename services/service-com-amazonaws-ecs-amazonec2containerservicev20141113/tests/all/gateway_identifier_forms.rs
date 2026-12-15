// SPDX-License-Identifier: CC0-1.0

//! The FORMS a `gateway` identifier may be spelled in, driven end to end over the shared wire
//! harness in [`crate::ecs_wire`].
//!
//! The rule under test: every member documented as "The name or Amazon Resource Name (ARN) of
//! a gateway" takes exactly those two forms — a gateway name, or a COMPLETE gateway ARN, whose
//! resource part carries both the gateway's name and the id minted with it
//! (`arn:<partition>:ecs:<region>:<account>:gateway/<name>/<id>`) — and a value that is neither
//! identifies no gateway in any account, so it is refused before the gateway is resolved, with
//! HTTP 400 `InvalidParameterException` and the one fixed sentence this surface publishes for
//! an identifier it cannot read as a gateway. A value that IS one of the two forms is resolved
//! exactly as before: a gateway this account holds is served, a NAME this account holds no
//! gateway under is still reported as a gateway that is not there rather than as a malformed
//! identifier, and an ARN — which identifies one gateway of one account and Region by itself —
//! is read as the filter it is by the two listings that take one.
//!
//! The table spans the ways an identifier is neither form rather than the one value a client
//! happened to send — an ARN that stops at the resource type, one that stops at the name, one
//! whose id segment is empty, one carrying a segment after the id, an ARN of another resource
//! type of this service, an ARN of another service's namespace, a name carrying a character
//! outside the set a gateway name is spelled in, a value that spells nothing at all, and a name
//! past the 255 characters a name of this service may carry — and each row is driven through
//! EVERY operation of this service whose input carries that member
//! (`smithy_query(query="operation",operation="UpdateGateway,DescribeGateway,DeleteGateway,\
//! DescribeGatewayResources,AssociateGatewayWithCluster,DisassociateGatewayFromCluster,\
//! ListGatewayRoutes,ListGatewayClusterAssociations")`), since the rule is about the member and
//! not about one call.
//!
//! Every case goes through the same front door a client uses, so nothing reaches into the state
//! struct, and the suite closes by reading the gateway and its listings back: a refused request
//! performs nothing.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    answered, create_cluster, gateway_arn_of, list, ok, refusal, service, string, ACCOUNT,
    SIGNED_REGION,
};
use crate::express_gateway_services::infrastructure_role;

/// The gateway the account holds, and the cluster the association operations name beside it —
/// so the member under test is the only one of a pair those operations could be refused for.
const HELD: &str = "edge";
const CLUSTER: &str = "payments";

/// The modelled error a request whose parameters Amazon ECS will not read earns, and the whole
/// sentence it carries for a `gateway` identifier that is in neither form the member takes:
/// fixed text, naming neither the member nor the value the request spelled.
const INVALID_PARAMETER: &str = "InvalidParameterException";
const GATEWAY_IDENTIFIER_INVALID: &str = "The gateway identifier is invalid";

/// Every operation of this service whose input carries a `gateway` member, each with the rest of
/// the request it needs for the identifier to be the only thing left to judge: the six that act
/// on ONE gateway and require it (the two that act on an ASSOCIATION naming the cluster as
/// well), and the two LISTINGS that take it as a filter.
fn operations() -> Vec<(&'static str, serde_json::Value)> {
    vec![
        ("DescribeGateway", json!({})),
        ("DescribeGatewayResources", json!({})),
        ("UpdateGateway", json!({})),
        ("DeleteGateway", json!({})),
        (
            "AssociateGatewayWithCluster",
            json!({ "cluster": CLUSTER }),
        ),
        (
            "DisassociateGatewayFromCluster",
            json!({ "cluster": CLUSTER }),
        ),
        ("ListGatewayRoutes", json!({})),
        ("ListGatewayClusterAssociations", json!({})),
    ]
}

/// The identifiers that are NEITHER form, each with the case it stands for, read off the ARN
/// `held` of the gateway this account really holds so every row differs from a value that
/// WOULD resolve only in the way the row is about.
fn malformed(held: &str) -> Vec<(String, String)> {
    let (without_id, _id) = held
        .rsplit_once('/')
        .expect("a gateway ARN carries its id after the name");
    let resource_type_only = format!(
        "{}:gateway/",
        held.rsplit_once(":gateway/")
            .expect("a gateway ARN carries the gateway resource type")
            .0
    );
    vec![
        (
            "an ARN that stops at the resource type".to_string(),
            resource_type_only,
        ),
        (
            "an ARN that stops at the gateway's name".to_string(),
            without_id.to_string(),
        ),
        (
            "an ARN whose id segment is empty".to_string(),
            format!("{without_id}/"),
        ),
        (
            "an ARN carrying a segment after the id".to_string(),
            format!("{held}/ingress"),
        ),
        (
            "an ARN of another resource type of this service".to_string(),
            format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:cluster/{CLUSTER}"),
        ),
        (
            "an ARN of another service's namespace".to_string(),
            held.replace(":ecs:", ":appmesh:"),
        ),
        (
            "a name carrying a character outside the set a name is spelled in".to_string(),
            format!("{HELD}/ingress"),
        ),
        ("a value that spells nothing".to_string(), String::new()),
        (
            // `RESOURCE_NAME_PATTERN`: up to 255 letters, numbers, underscores and hyphens.
            "a name past the 255 characters a name may carry".to_string(),
            "g".repeat(256),
        ),
    ]
}

/// Create one gateway with deletion protection off — so a row that reaches a DELETE would have
/// nothing in its way, and the delete being refused is the identifier's doing and not the
/// gateway's own setting — and answer its ARN.
async fn create_gateway(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let created = ok(
        router,
        "CreateGateway",
        json!({
            "name": name,
            "infrastructureRoleArn": infrastructure_role(),
            "deletionProtection": false,
            "configuration": { "hostSharedAlb": {} },
        }),
        case,
    )
    .await;
    gateway_arn_of(&created, name, case)
}

#[tokio::test]
async fn an_identifier_in_neither_documented_form_is_refused_by_every_gateway_operation() {
    let case = "gateway identifier forms";
    let router = service();
    create_cluster(&router, CLUSTER, case).await;
    let held = create_gateway(&router, HELD, case).await;

    for (row, reference) in malformed(&held) {
        for (operation, named) in operations() {
            let mut request = named;
            request["gateway"] = json!(reference);
            let row = format!("{row} on {operation}");
            let (code, message) = refusal(&router, operation, request, &row).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, GATEWAY_IDENTIFIER_INVALID),
                "case {row:?}: expected {reference:?} to be refused as an identifier that names \
                 no gateway, got {code} with {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_identifier_in_either_documented_form_is_resolved_exactly_as_before() {
    let case = "either documented form";
    let router = service();
    create_cluster(&router, CLUSTER, case).await;
    let held = create_gateway(&router, HELD, case).await;

    // Both forms of the gateway the account HOLDS are served, by the operation that reads one
    // gateway and by the two listings the filter belongs to.
    for (row, reference) in [
        ("the gateway's name", HELD.to_string()),
        ("the gateway's ARN", held.clone()),
    ] {
        let read = ok(&router, "DescribeGateway", json!({ "gateway": reference }), row).await;
        assert_eq!(
            string(&read["gateway"], "gatewayArn", row),
            held,
            "case {row:?}: expected the gateway the account holds, got {read}"
        );
        for listing in ["ListGatewayRoutes", "ListGatewayClusterAssociations"] {
            let row = format!("{row} on {listing}");
            let (status, body) =
                answered(&router, listing, json!({ "gateway": reference })).await;
            assert_eq!(
                status, 200,
                "case {row:?}: expected the listing to be served, got {status} with {body}"
            );
        }
    }

    // A well-formed ARN names one gateway whatever this account holds under it, so a listing
    // FILTERED by one is served and reports the resources it selects: none, for a gateway the
    // account does not hold. The rule above is about the FORM of the identifier; a NAME, which
    // names a gateway only once this account has resolved it, is still answered as the gateway
    // that is not there, in each listing's own modelled class.
    let row = "a well-formed ARN whose gateway nothing holds";
    let absent = held.replace(&format!("gateway/{HELD}/"), "gateway/absent/");
    let (status, body) = answered(
        &router,
        "ListGatewayRoutes",
        json!({ "gateway": absent.clone() }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {row:?}: expected the ARN filter to be served, got {status} with {body}"
    );
    assert!(
        list(&body, "gatewayRoutes", row).is_empty(),
        "case {row:?}: expected {absent:?} to select no route, got {body}"
    );
    let row = "a gateway name nothing holds";
    let (code, _message) = refusal(
        &router,
        "ListGatewayRoutes",
        json!({ "gateway": "never-made" }),
        row,
    )
    .await;
    assert_eq!(
        code, "GatewayNotFoundException",
        "case {row:?}: expected the listing's own not-found refusal, got {code}"
    );
    let (code, _message) = refusal(
        &router,
        "ListGatewayClusterAssociations",
        json!({ "gateway": "never-made" }),
        row,
    )
    .await;
    assert_eq!(
        code, "AccessDeniedException",
        "case {row:?}: expected the sibling listing's own refusal, got {code}"
    );
}

#[tokio::test]
async fn a_refused_identifier_leaves_the_gateway_and_its_listings_exactly_as_they_were() {
    let case = "nothing performed";
    let router = service();
    create_cluster(&router, CLUSTER, case).await;
    let held = create_gateway(&router, HELD, case).await;
    ok(
        &router,
        "AssociateGatewayWithCluster",
        json!({ "gateway": HELD, "cluster": CLUSTER }),
        case,
    )
    .await;

    // Every malformed identifier, through the operations that WRITE: the update, the delete and
    // the disassociation of the association the gateway holds.
    for (row, reference) in malformed(&held) {
        for operation in [
            "UpdateGateway",
            "DeleteGateway",
            "DisassociateGatewayFromCluster",
        ] {
            let row = format!("{row} on {operation}");
            refusal(
                &router,
                operation,
                json!({ "gateway": reference, "cluster": CLUSTER }),
                &row,
            )
            .await;
        }
    }

    // The gateway is still there, still carrying the association it held: a refused request
    // performed nothing.
    let read = ok(&router, "DescribeGateway", json!({ "gateway": HELD }), case).await;
    assert_eq!(
        string(&read["gateway"], "gatewayArn", case),
        held,
        "case {case:?}: expected the gateway to be untouched, got {read}"
    );
    let body = ok(
        &router,
        "ListGatewayClusterAssociations",
        json!({ "gateway": HELD }),
        case,
    )
    .await;
    assert_eq!(
        list(&body, "gatewayClusterAssociations", case).len(),
        1,
        "case {case:?}: expected the one association the gateway holds, got {body}"
    );
}
