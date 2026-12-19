// SPDX-License-Identifier: CC0-1.0

//! The teardown half of [`crate::eks_cluster_workload_provisioning`]'s rule: a stack that
//! declares a cluster AND the workloads that live on it is taken down completely.
//!
//! RULE: CloudFormation reports a resource `DELETE_COMPLETE` only once the service that owns
//! it no longer holds it — and "CloudFormation deletes the resources in reverse order", so a
//! resource is deleted only once the resources that DEPEND on it are gone. A delete the owning
//! service carries out ASYNCHRONOUSLY has not removed the resource when it answers: Amazon EKS
//! answers the delete of a cluster's child with that child in its own `DELETING` status and
//! goes on reporting it until the removal is through. So the teardown is held open on that
//! service's own read of the child, and the CLUSTER the child lives on is not asked about
//! while the child is still there — a cluster whose children are still attached is one that
//! service refuses to delete ("If you have managed node groups or Fargate profiles attached to
//! the cluster, you must delete them first", `DeleteCluster`), which would leave the stack
//! `DELETE_FAILED` with the cluster, the node role and the subnets its instances ran in all
//! still held.
//!
//! The rows differ along what the rule generalises over: WHICH children of the cluster the
//! stack declares beside it — the node group whose delete leaves it `DELETING` while its
//! instances go, the add-on whose delete leaves it `DELETING` while its Kubernetes resources
//! are removed, and both of them at once on one cluster.
//!
//! Everything goes over the wire each service speaks through the one router `harness.rs`
//! builds: the CloudFormation calls over its awsQuery wire and the Amazon EKS reads over that
//! service's own `restJson1` wire, so what is asserted is what a client that deployed the
//! template and then deleted the stack observes.

use serde_json::{json, Value};

use crate::eks_cluster_workload_provisioning::{
    describe_addon, describe_nodegroup, deployed, eks, network_resources, role_arn, subnet_refs,
    ADDON, ADDON_ID, CLUSTER_ID, NODEGROUP, NODEGROUP_ID, NOT_FOUND_STATUS,
};
use crate::harness::{
    call, member, router, settled_stack, stack_event_reasons, xml_text, REGION,
};
use crate::stack_lifecycle::output_value;

/// The stack status a teardown that released every declared resource settles in.
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The add-on a row installs, which is one the catalog `DescribeAddonVersions` publishes
/// offers — the suite this one is the other half of installs the same one.
const CATALOG_ADDON: &str = "vpc-cni";

/// How many subnets each row's cluster and node group are placed across: a cluster's control
/// plane is placed across the zones of the subnets it names, and two is the fewest it takes.
const SUBNET_COUNT: usize = 2;

/// One row: the children a stack declares on the cluster it declares.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// Whether the stack declares an `AWS::EKS::Nodegroup` on the cluster.
    nodegroup: bool,
    /// Whether the stack declares an `AWS::EKS::Addon` on the cluster.
    addon: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a cluster with a managed node group on it",
        stack: "eks-teardown-nodegroup",
        nodegroup: true,
        addon: false,
    },
    Row {
        case: "a cluster with an add-on on it",
        stack: "eks-teardown-addon",
        nodegroup: false,
        addon: true,
    },
    Row {
        case: "a cluster with both a node group and an add-on on it",
        stack: "eks-teardown-nodegroup-and-addon",
        nodegroup: true,
        addon: true,
    },
];

/// The node group name a row's declaration states, so the read below addresses the group the
/// stack created.
const NODEGROUP_NAME: &str = "workers";

/// The template one row deploys: the network, the cluster in it, and the children the row
/// declares on that cluster — each naming the cluster through `Ref`, which is what makes it a
/// resource the cluster is deleted after.
fn template(row: &Row) -> String {
    let mut resources = network_resources(SUBNET_COUNT);
    resources.insert(
        CLUSTER_ID.to_string(),
        json!({
            "Type": "AWS::EKS::Cluster",
            "Properties": {
                "RoleArn": role_arn("eksClusterRole"),
                "ResourcesVpcConfig": { "SubnetIds": subnet_refs(SUBNET_COUNT) }
            }
        }),
    );
    if row.nodegroup {
        resources.insert(
            NODEGROUP_ID.to_string(),
            json!({
                "Type": NODEGROUP,
                "Properties": {
                    "ClusterName": { "Ref": CLUSTER_ID },
                    "NodegroupName": NODEGROUP_NAME,
                    "NodeRole": role_arn("eksNodeRole"),
                    "Subnets": subnet_refs(SUBNET_COUNT),
                    "ScalingConfig": { "MinSize": 1, "MaxSize": 1, "DesiredSize": 1 }
                }
            }),
        );
    }
    if row.addon {
        resources.insert(
            ADDON_ID.to_string(),
            json!({
                "Type": ADDON,
                "Properties": {
                    "ClusterName": { "Ref": CLUSTER_ID },
                    "AddonName": CATALOG_ADDON
                }
            }),
        );
    }
    json!({
        "Resources": Value::Object(resources),
        "Outputs": { "ClusterName": { "Value": { "Ref": CLUSTER_ID } } }
    })
    .to_string()
}

/// That service's own read of one cluster.
async fn describe_cluster(
    router: &smithy_server_runtime::MultiServiceRouter,
    cluster: &str,
) -> (u16, Value) {
    eks(router, "GET", &format!("/clusters/{cluster}"), None).await
}

#[tokio::test]
async fn a_cluster_and_the_workloads_on_it_are_torn_down_completely() {
    let router = router();
    for row in ROWS {
        let case = row.case;
        let body = deployed(&router, case, row.stack, &template(row)).await;
        let cluster_name = output_value(&body, "ClusterName")
            .unwrap_or_else(|| panic!("case {case:?}: no ClusterName output in {body}"));

        let (status, answered) =
            call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {answered}"
        );
        let deleted = settled_stack(case, &router, REGION, row.stack).await;
        let reported = xml_text(&deleted, "StackStatus").unwrap_or_default();
        assert!(
            deleted.is_empty() || reported == DELETE_COMPLETE,
            "case {case:?}: expected the stack to delete, got {reported:?}; the events said {:?}",
            stack_event_reasons(&router, REGION, row.stack).await
        );

        // AND THE OWNING SERVICE HOLDS NONE OF IT: neither the children the stack declared on
        // the cluster nor the cluster itself.
        if row.nodegroup {
            let (status, read) = describe_nodegroup(&router, &cluster_name, NODEGROUP_NAME).await;
            assert_eq!(
                status, NOT_FOUND_STATUS,
                "case {case:?}: expected Amazon EKS to hold no node group once the stack was \
                 deleted, got {status} with {read}"
            );
        }
        if row.addon {
            let (status, read) = describe_addon(&router, &cluster_name, CATALOG_ADDON).await;
            assert_eq!(
                status, NOT_FOUND_STATUS,
                "case {case:?}: expected Amazon EKS to hold no add-on once the stack was \
                 deleted, got {status} with {read}"
            );
        }
        let (status, read) = describe_cluster(&router, &cluster_name).await;
        assert_eq!(
            status, NOT_FOUND_STATUS,
            "case {case:?}: expected Amazon EKS to hold no cluster once the stack was deleted, \
             got {status} with {read}"
        );
    }
}
