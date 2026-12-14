// SPDX-License-Identifier: CC0-1.0

//! The FORMS the `cluster` identifier of the GATEWAY surface may be spelled in, driven end to
//! end over the shared wire harness in [`crate::ecs_wire`].
//!
//! The rule under test: every `cluster` member of this surface, documented as "The name or
//! Amazon Resource Name (ARN) of a cluster", takes exactly those two forms — a cluster name, or
//! a COMPLETE cluster ARN whose resource part carries the cluster's name
//! (`arn:<partition>:ecs:<region>:<account>:cluster/<name>`) — and a value that is neither
//! identifies no cluster in any account, so it is refused before the store is read, with HTTP
//! 400 `InvalidParameterException` and the one fixed sentence this surface publishes for an
//! identifier it cannot read as a cluster. It is the same judgement this surface makes about
//! the other half of an association, the `gateway` identifier
//! (`crate::gateway_identifier_forms` spans that rule), so neither half of a pair can be
//! malformed for one operation and merely absent for another: a value that IS one of the two
//! forms is resolved exactly as before — a cluster this endpoint holds is served, and a
//! well-formed reference it holds nothing for is still reported as a cluster that is not there.
//!
//! The table spans the ways an identifier is neither form rather than the one value a client
//! happened to send — an ARN that stops at the resource type, one that carries no resource type
//! at all, one carrying a segment after the name, an ARN of another resource type of this
//! service, an ARN of another service's namespace, a name carrying a character outside the set a
//! cluster name is spelled in, a value that spells nothing, and a name past the 255 characters a
//! name of this service may carry — and each row is driven through EVERY operation of this
//! surface whose input carries that member
//! (`smithy_query(query="operation",operation="AssociateGatewayWithCluster,\
//! DisassociateGatewayFromCluster,ListGatewayClusterAssociations")`), since the rule is about
//! the member and not about one call.
//!
//! The docs the rows are read off:
//!
//! * `ListGatewayClusterAssociations$cluster`: "The name or Amazon Resource Name (ARN) of a
//!   cluster to filter the results by."
//! * `AssociateGatewayWithCluster$cluster` / `DisassociateGatewayFromCluster$cluster`: "The name
//!   or Amazon Resource Name (ARN) of the cluster."
//! * `InvalidParameterException`: "The specified parameter isn't valid."
//!
//! Every case goes through the same front door a client uses, so nothing reaches into the state
//! struct, and the suite closes by reading the association back: a refused request performs
//! nothing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, gateway_arn_of, list, ok, refusal, service, string, ACCOUNT, SIGNED_REGION,
};
use crate::express_gateway_services::infrastructure_role;

/// The gateway and the cluster the account holds, so the `cluster` member under test is the
/// only part of a request left to judge.
const HELD_GATEWAY: &str = "edge";
const HELD_CLUSTER: &str = "payments";

/// The modelled error a request whose parameters Amazon ECS will not read earns, and the whole
/// sentence it carries for a `cluster` identifier that is in neither form the member takes:
/// fixed text, naming neither the member nor the value the request spelled.
const INVALID_PARAMETER: &str = "InvalidParameterException";
const CLUSTER_IDENTIFIER_INVALID: &str = "The cluster identifier is invalid";

/// The status a stored association is in — `AssociateGatewayWithClusterResponse$status`: "A new
/// association is ACTIVE."
const ACTIVE: &str = "ACTIVE";

/// Every operation of this surface whose input carries a `cluster` member, with the rest of the
/// request it needs: the two that act on an ASSOCIATION and require it, and the listing that
/// takes it as a filter a request may leave out.
fn operations() -> Vec<(&'static str, Value)> {
    vec![
        (
            "AssociateGatewayWithCluster",
            json!({ "gateway": HELD_GATEWAY }),
        ),
        (
            "DisassociateGatewayFromCluster",
            json!({ "gateway": HELD_GATEWAY }),
        ),
        ("ListGatewayClusterAssociations", json!({})),
    ]
}

/// The identifiers that are NEITHER form, each with the case it stands for.
fn malformed() -> Vec<(String, String)> {
    let held = cluster_arn(HELD_CLUSTER);
    vec![
        (
            "an ARN that stops at the resource type".to_string(),
            format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:cluster/"),
        ),
        (
            "an ARN carrying no resource type at all".to_string(),
            format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:cluster"),
        ),
        (
            "an ARN carrying a segment after the name".to_string(),
            format!("{held}/ingress"),
        ),
        (
            "an ARN of another resource type of this service".to_string(),
            format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:service/{HELD_CLUSTER}/web"),
        ),
        (
            "an ARN of another service's namespace".to_string(),
            held.replace(":ecs:", ":eks:"),
        ),
        (
            "a name carrying a character outside the set a name is spelled in".to_string(),
            format!("{HELD_CLUSTER}/ingress"),
        ),
        ("a value that spells nothing".to_string(), String::new()),
        (
            // `RESOURCE_NAME_PATTERN`: up to 255 letters, numbers, underscores and hyphens.
            "a name past the 255 characters a name may carry".to_string(),
            "c".repeat(256),
        ),
    ]
}

/// The ARN a cluster of `name` carries.
fn cluster_arn(name: &str) -> String {
    format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:cluster/{name}")
}

/// Create one gateway with deletion protection off and answer its ARN.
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

/// An account holding one gateway associated with one cluster, and the gateway's ARN.
async fn associated_account(router: &MultiServiceRouter, case: &str) -> String {
    create_cluster(router, HELD_CLUSTER, case).await;
    let gateway = create_gateway(router, HELD_GATEWAY, case).await;
    ok(
        router,
        "AssociateGatewayWithCluster",
        json!({ "gateway": HELD_GATEWAY, "cluster": HELD_CLUSTER }),
        case,
    )
    .await;
    gateway
}

#[tokio::test]
async fn a_cluster_identifier_in_neither_documented_form_is_refused_by_every_operation() {
    let case = "cluster identifier forms";
    let router = service();
    associated_account(&router, case).await;

    for (row, reference) in malformed() {
        for (operation, named) in operations() {
            let mut request = named;
            request["cluster"] = json!(reference);
            let row = format!("{row} on {operation}");
            let (code, message) = refusal(&router, operation, request, &row).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, CLUSTER_IDENTIFIER_INVALID),
                "case {row:?}: expected {reference:?} to be refused as an identifier that names \
                 no cluster, got {code} with {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_cluster_identifier_in_either_documented_form_is_resolved_exactly_as_before() {
    let case = "either documented form";
    let router = service();
    let gateway = associated_account(&router, case).await;

    // Both forms of the cluster the account HOLDS are served by the listing the filter belongs
    // to, and both report the one association the account holds.
    for (row, reference) in [
        ("the cluster's name", HELD_CLUSTER.to_string()),
        ("the cluster's ARN", cluster_arn(HELD_CLUSTER)),
    ] {
        let body = ok(
            &router,
            "ListGatewayClusterAssociations",
            json!({ "cluster": reference }),
            row,
        )
        .await;
        let associations = list(&body, "gatewayClusterAssociations", row);
        assert_eq!(
            associations.len(),
            1,
            "case {row:?}: expected the one association the cluster holds, got {body}"
        );
        assert_eq!(
            (
                string(&associations[0], "gatewayArn", row),
                string(&associations[0], "clusterArn", row),
                string(&associations[0], "status", row),
            ),
            (
                gateway.clone(),
                cluster_arn(HELD_CLUSTER),
                ACTIVE.to_string()
            ),
            "case {row:?}: expected the stored association back, got {body}"
        );
    }

    // A WELL-FORMED reference this endpoint holds no cluster for is still answered as the
    // cluster that is not there, in the modelled class the operation declares for it: the rule
    // above is about the FORM of the identifier, not about what the account holds.
    for (row, reference) in [
        ("a name no cluster was created under", "never-made".to_string()),
        ("the ARN of a cluster nothing holds", cluster_arn("never-made")),
    ] {
        let (code, message) = refusal(
            &router,
            "AssociateGatewayWithCluster",
            json!({ "gateway": HELD_GATEWAY, "cluster": reference }),
            row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            ("ClusterNotFoundException", "Cluster not found."),
            "case {row:?}: expected the missing-cluster refusal for {reference:?}, got {code} \
             with {message:?}"
        );
    }

    // And a listing that names no cluster at all holds its results to none: the association is
    // reported whichever way the account is read.
    let row = "no cluster filter at all";
    let body = ok(&router, "ListGatewayClusterAssociations", json!({}), row).await;
    assert_eq!(
        list(&body, "gatewayClusterAssociations", row).len(),
        1,
        "case {row:?}: expected the account's one association, got {body}"
    );
}

#[tokio::test]
async fn a_refused_cluster_identifier_leaves_the_association_exactly_as_it_was() {
    let case = "nothing performed";
    let router = service();
    let gateway = associated_account(&router, case).await;

    // Every malformed identifier, through the operations that WRITE: the association and the
    // disassociation of the association the gateway holds.
    for (row, reference) in malformed() {
        for operation in [
            "AssociateGatewayWithCluster",
            "DisassociateGatewayFromCluster",
        ] {
            let row = format!("{row} on {operation}");
            refusal(
                &router,
                operation,
                json!({ "gateway": HELD_GATEWAY, "cluster": reference }),
                &row,
            )
            .await;
        }
    }

    // The association is still there, still ACTIVE: a refused request performed nothing.
    let body = ok(&router, "ListGatewayClusterAssociations", json!({}), case).await;
    let associations = list(&body, "gatewayClusterAssociations", case);
    assert_eq!(
        associations.len(),
        1,
        "case {case:?}: expected the one association to be held still, got {body}"
    );
    assert_eq!(
        (
            string(&associations[0], "gatewayArn", case),
            string(&associations[0], "status", case),
        ),
        (gateway, ACTIVE.to_string()),
        "case {case:?}: expected the association to be untouched, got {body}"
    );
}
