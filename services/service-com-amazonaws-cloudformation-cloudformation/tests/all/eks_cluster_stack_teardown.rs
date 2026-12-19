// SPDX-License-Identifier: CC0-1.0

//! What a stack's completed DELETION says about the `AWS::EKS::Cluster` it declared, read
//! back through AMAZON EKS's own wire.
//!
//! RULE: a resource CloudFormation reports deleted is one the service that OWNS it no longer
//! holds — the deletion of a resource whose owning service removes it asynchronously is held
//! open until that service's own read stops finding it — so at the instant a stack reports
//! `DELETE_COMPLETE`, a read of the cluster it owned, by the name the stack published, is
//! already that service's modelled not-found refusal (`DescribeCluster`'s
//! `ResourceNotFoundException`, HTTP 404) and the cluster is gone from `ListClusters`. No
//! second look is taken: the point is that the stack's own completion is truthful, so a
//! client whose teardown waiter follows the stack can go on to create a cluster under the
//! same name.
//!
//! The rows differ along what the rule generalises over: how many subnets (and so how many
//! Availability Zones) the control plane is placed across, whether the declaration states the
//! cluster's `Name` or leaves CloudFormation to compute one, whether the control-plane role
//! is a role the SAME stack declares (and so one the teardown deletes after the cluster) or
//! one that lives outside it, which endpoint access the declaration asks for, and whether the
//! cluster carries tags.
//!
//! Everything goes over the wire each service speaks through the one router `harness.rs`
//! builds — the CloudFormation calls over its awsQuery wire, the Amazon EKS reads over that
//! service's own `restJson1` wire, through the shared caller in
//! `eks_cluster_workload_provisioning.rs` — so what is asserted is what a client that deploys
//! the template, deletes the stack and then calls Amazon EKS observes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::eks_cluster_workload_provisioning::{eks, network_resources, role_arn, subnet_refs};
use crate::harness::{
    call, create_stack, member, physical_resource_id, router, settled_stack_status,
    stack_event_reasons, xml_text, REGION,
};
use crate::stack_lifecycle::acknowledging_iam;

/// The logical ids the template below declares its cluster and its control-plane role under.
/// (The network's own logical ids are the shared `network_resources`'.)
const CLUSTER_ID: &str = "Cluster";
const ROLE_ID: &str = "ClusterRole";

/// The `StackStatus` a completed create and a completed deletion report.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The `Cluster$status` a usable cluster is in.
const ACTIVE: &str = "ACTIVE";

/// The modelled refusal Amazon EKS answers a read of a cluster it does not hold with, and the
/// HTTP status its `@error` carries: `DescribeCluster` models `ResourceNotFoundException` with
/// `httpError` 404.
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The sentence that refusal is worded with, the cluster's own name being its variable part:
/// `No cluster found for name: <name>.`
fn no_cluster_found(name: &str) -> String {
    format!("No cluster found for name: {name}.")
}

/// The service principal an Amazon EKS control-plane role is assumed by.
fn eks_trust_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "eks.amazonaws.com" },
            "Action": "sts:AssumeRole"
        }]
    })
}

/// One row: the cluster the stack declares, and how.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// How many subnets the template creates and the cluster is placed across — one per
    /// Availability Zone.
    subnets: usize,
    /// The `Name` the declaration states, or `None` for a name CloudFormation computes.
    name: Option<&'static str>,
    /// Whether the control-plane role is declared in the SAME stack (so the teardown deletes
    /// it once the cluster is gone) rather than living outside it.
    role_in_stack: bool,
    /// The endpoint access the declaration asks for.
    endpoint_public: bool,
    endpoint_private: bool,
    /// The tags the declaration carries.
    tags: &'static [(&'static str, &'static str)],
}

const ROWS: &[Row] = &[
    Row {
        case: "a private-endpoint cluster across two zones, on a role the stack declares",
        stack: "eks-teardown-private",
        subnets: 2,
        name: None,
        role_in_stack: true,
        endpoint_public: false,
        endpoint_private: true,
        tags: &[],
    },
    Row {
        case: "a named, tagged cluster across three zones, on a role outside the stack",
        stack: "eks-teardown-named",
        subnets: 3,
        name: Some("eks-teardown-declared-name"),
        role_in_stack: false,
        endpoint_public: true,
        endpoint_private: false,
        tags: &[("team", "platform"), ("env", "test")],
    },
];

/// The template one row deploys: the network the cluster sits in, the cluster itself, and —
/// where the row asks for it — the control-plane role it runs as.
fn template(row: &Row) -> String {
    let mut resources = network_resources(row.subnets);
    let mut properties = serde_json::Map::new();
    properties.insert(
        "ResourcesVpcConfig".to_string(),
        json!({
            "SubnetIds": subnet_refs(row.subnets),
            "EndpointPublicAccess": row.endpoint_public,
            "EndpointPrivateAccess": row.endpoint_private
        }),
    );
    if row.role_in_stack {
        resources.insert(
            ROLE_ID.to_string(),
            json!({
                "Type": "AWS::IAM::Role",
                "Properties": { "AssumeRolePolicyDocument": eks_trust_policy() }
            }),
        );
        properties.insert(
            "RoleArn".to_string(),
            json!({ "Fn::GetAtt": [ROLE_ID, "Arn"] }),
        );
    } else {
        properties.insert(
            "RoleArn".to_string(),
            Value::String(role_arn("eksTeardownClusterRole")),
        );
    }
    if let Some(name) = row.name {
        properties.insert("Name".to_string(), Value::String(name.to_string()));
    }
    if !row.tags.is_empty() {
        properties.insert(
            "Tags".to_string(),
            Value::Array(
                row.tags
                    .iter()
                    .map(|(key, value)| json!({ "Key": key, "Value": value }))
                    .collect(),
            ),
        );
    }
    resources.insert(
        CLUSTER_ID.to_string(),
        json!({ "Type": "AWS::EKS::Cluster", "Properties": Value::Object(properties) }),
    );
    json!({ "Resources": Value::Object(resources) }).to_string()
}

/// Amazon EKS's own read of one cluster by name.
async fn describe_cluster(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    eks(router, "GET", &format!("/clusters/{name}"), None).await
}

/// The cluster names Amazon EKS lists for the Region the stack's resources live in.
async fn listed_clusters(router: &MultiServiceRouter) -> Vec<String> {
    let (_, body) = eks(router, "GET", "/clusters", None).await;
    body["clusters"]
        .as_array()
        .map(|names| {
            names
                .iter()
                .filter_map(|name| name.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The error code a `restJson1` refusal carries in its envelope, with the `shape#` prefix a
/// namespaced one may be spelled with stripped.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

// ---------------------------------------------------------------------------
// RULE: a stack that reports its deletion complete owns nothing any more — the cluster it
// declared is gone from the service that held it, so that service's read of the name is the
// modelled not-found refusal and its listing no longer names it.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_completed_stack_deletion_leaves_amazon_eks_holding_no_cluster() {
    for row in ROWS {
        let case = row.case;
        // ONE router per row, so the listing assertion names exactly this stack's cluster.
        let router = router();

        let (status, body) = create_stack(
            &router,
            row.stack,
            &template(row),
            &acknowledging_iam(&[]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );
        let stack_id = xml_text(&body, "StackId")
            .unwrap_or_else(|| panic!("case {case:?}: the create published no StackId in {body}"));
        let created = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            created, CREATE_COMPLETE,
            "case {case:?}: expected the create to complete, got {created} with failure reasons \
             {:?}",
            stack_event_reasons(&router, REGION, row.stack).await
        );

        // The cluster the stack published, read back through Amazon EKS: the positive control
        // for the teardown below, and the name a declaration that states one asked for.
        let cluster_name = physical_resource_id(&router, case, row.stack, CLUSTER_ID).await;
        if let Some(declared) = row.name {
            assert_eq!(
                cluster_name, declared,
                "case {case:?}: expected the declared name to be the cluster's, got \
                 {cluster_name:?}"
            );
        }
        let (status, described) = describe_cluster(&router, &cluster_name).await;
        assert_eq!(
            (status, described["cluster"]["status"].as_str()),
            (200, Some(ACTIVE)),
            "case {case:?}: expected Amazon EKS to hold {cluster_name} as {ACTIVE} once the \
             stack completed, got {status} with {described}"
        );
        assert!(
            listed_clusters(&router).await.contains(&cluster_name),
            "case {case:?}: expected {cluster_name} to be listed while the stack holds it"
        );

        // THE TEARDOWN. The stack's own completion is what is waited for — read by the stack
        // id, which outlives the name a completed deletion releases.
        let (status, body) = call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
        );
        let deleted = settled_stack_status(case, &router, REGION, &stack_id).await;
        assert_eq!(
            deleted, DELETE_COMPLETE,
            "case {case:?}: expected the teardown to complete, got {deleted} with failure \
             reasons {:?}",
            stack_event_reasons(&router, REGION, &stack_id).await
        );

        // ...and as of that instant Amazon EKS holds no such cluster. NO second look: the
        // stack says the deletion is finished, so the read below is the one a client's
        // teardown waiter makes next.
        let (status, refused) = describe_cluster(&router, &cluster_name).await;
        assert_eq!(
            status, NOT_FOUND_STATUS,
            "case {case:?}: expected HTTP {NOT_FOUND_STATUS} for {cluster_name} once the stack \
             reports {DELETE_COMPLETE}, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            NOT_FOUND_CODE,
            "case {case:?}: expected {NOT_FOUND_CODE} for {cluster_name}, got {refused}"
        );
        assert_eq!(
            refused["message"].as_str(),
            Some(no_cluster_found(&cluster_name).as_str()),
            "case {case:?}: expected the missing-cluster sentence for {cluster_name}, got \
             {refused}"
        );
        let listed = listed_clusters(&router).await;
        assert!(
            !listed.contains(&cluster_name),
            "case {case:?}: expected {cluster_name} to be gone from the listing once the stack \
             reports {DELETE_COMPLETE}, got {listed:?}"
        );
    }
}
