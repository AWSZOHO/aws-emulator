// SPDX-License-Identifier: CC0-1.0

//! WHICH role a managed node group was created with, against WHETHER it ever comes to
//! rest.
//!
//! The RULE under test: **a managed node group's move out of the transient status its
//! create reports is owed by the CLOCK from that create alone and is decided by nothing
//! about the IAM role the create passed — so whichever in-account role ARN a create names
//! and whatever identity documents IAM holds in force on that role, `DescribeNodegroup`
//! reports the group in a status it has come to REST in once that move is due, reports it
//! as `ACTIVE` with no health issue beside it, keeps reporting that status on every later
//! read, and reports the role the group runs under unchanged.**
//!
//! That is the chain every cluster bring-up script blocks on: it attaches the node role's
//! policies, creates the group once, and then waits on `DescribeNodegroup` (or on the
//! node-group-active waiter) for a status it can act on. A group that never leaves its
//! transient status leaves such a script waiting forever, unable to tell a slow create
//! from a broken one, because no failure is reported either.
//!
//! The rows differ along what the rule generalises over — WHAT is in force on the role
//! the create passes: the two AWS-managed policies AWS documents for a node role together,
//! the registry read-only one alone, an inline document and nothing else, no document at
//! all, and a role sitting under an IAM path (so the ARN itself has another form). Every
//! role here is one IAM really holds, and every managed policy named is one IAM's own
//! published catalog serves (`AttachRolePolicy` below is asserted to accept each), so what
//! tells the rows apart is the documents alone: every row is otherwise identical — same
//! cluster, same subnets, same scaling triple. WHETHER a create is accepted for a role IAM
//! holds no record of is a different question, the pass-role one `pass_role_authorization.rs`
//! owns, and is deliberately not asserted here.
//!
//! The clock-owed move itself — that a node group leaves `CREATING` because a stored due
//! instant passed, in the window every owed move of this service falls due in — is
//! `owed_move_settlement.rs`; this suite adds the one axis that one does not vary, the
//! role the create passed, so there is no third node-group settlement suite to write.
//!
//! IAM is mounted beside this service on the one shared engine through the crate's own
//! `wire::emulator_with_identity`, because the documents in force on a node role are that
//! service's. Every call under test is a real request over that harness, and every wait is
//! for a CONDITION, re-read until it holds or a generous deadline passes; nothing here
//! measures elapsed time or sleeps a span out.

use serde_json::{json, Value};
use service_com_amazonaws_eks_awswesleyfrontend::ops::NODEGROUP_STATUS_VALUES;
use service_com_amazonaws_eks_awswesleyfrontend::state::{STATUS_ACTIVE, STATUS_CREATING};
use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_lifecycle::REGION;
use crate::nodegroup_lifecycle::{
    create_cluster, create_nodegroup_in, describe_nodegroup, minimal_request,
};
use crate::pod_identity_resolves_the_cluster_first::{role_arn, service_trust_policy};
use crate::wire::{emulator_with_identity, query, read_until};

/// The one cluster every row's node group belongs to, so what tells the rows apart is the
/// role alone.
const CLUSTER: &str = "node-role-settlement-host";

/// The statuses a node group is still MOVING in: it is coming up, taking a change, or
/// going away. Every other member of the published `NodegroupStatus` enum
/// (`NODEGROUP_STATUS_VALUES`, `smithy_query(query="shape",shape="NodegroupStatus")`) is
/// one it has come to rest in, so the terminal set is derived from the enum rather than
/// written out again.
const TRANSIENT_STATUSES: &[&str] = &["CREATING", "UPDATING", "DELETING"];

/// The AWS-managed policies AWS documents for an Amazon EKS node role, as IAM's own
/// published catalog names them (`AmazonEKSWorkerNodePolicy`,
/// `AmazonEC2ContainerRegistryReadOnly`,
/// `service-com-amazonaws-iam-awsidentitymanagementv20100508`'s published policies).
const WORKER_NODE_POLICY: &str = "arn:aws:iam::aws:policy/AmazonEKSWorkerNodePolicy";
/// See [`WORKER_NODE_POLICY`].
const ECR_READ_ONLY_POLICY: &str = "arn:aws:iam::aws:policy/AmazonEC2ContainerRegistryReadOnly";

/// One row: the node role a create passes, and what IAM holds in force on it.
struct Row {
    case: &'static str,
    nodegroup: &'static str,
    /// The role's own name, and the IAM path it sits under — `None` for a role at the
    /// root path, which is where `CreateRole` puts one by default.
    role: &'static str,
    path: Option<&'static str>,
    /// The AWS-managed policies attached to the role.
    attached: &'static [&'static str],
    /// The actions an inline policy on the role allows, and empty for a role carrying no
    /// inline policy at all.
    inline: &'static [&'static str],
}

/// The rows (see the module docs).
const ROWS: &[Row] = &[
    Row {
        case: "the two AWS-managed policies AWS documents for a node role",
        nodegroup: "role-managed-pair",
        role: "eksNodeRoleManagedPair",
        path: None,
        attached: &[WORKER_NODE_POLICY, ECR_READ_ONLY_POLICY],
        inline: &[],
    },
    Row {
        case: "the registry read-only policy alone",
        nodegroup: "role-registry-only",
        role: "eksNodeRoleRegistryOnly",
        path: None,
        attached: &[ECR_READ_ONLY_POLICY],
        inline: &[],
    },
    Row {
        case: "an inline document and no attached policy",
        nodegroup: "role-inline-only",
        role: "eksNodeRoleInlineOnly",
        path: None,
        attached: &[],
        inline: &["ecr:GetAuthorizationToken", "ecr:BatchGetImage"],
    },
    Row {
        case: "a node role IAM holds carrying no document at all",
        nodegroup: "role-no-document",
        role: "eksNodeRoleNoDocument",
        path: None,
        attached: &[],
        inline: &[],
    },
    Row {
        case: "a node role sitting under an IAM path",
        nodegroup: "role-under-a-path",
        role: "eksNodeRoleUnderAPath",
        path: Some("/eks/nodes/"),
        attached: &[ECR_READ_ONLY_POLICY],
        inline: &[],
    },
];

/// The ARN the create of `row` passes as its `nodeRole`: an in-account IAM role ARN,
/// carrying the path the row sits under when it has one.
fn node_role_arn(row: &Row) -> String {
    match row.path {
        None => role_arn(row.role),
        Some(path) => {
            let rooted = role_arn(row.role);
            let (prefix, name) = rooted
                .split_once(":role/")
                .expect("role_arn mints an IAM role ARN");
            format!("{prefix}:role{path}{name}")
        }
    }
}

/// Put `row`'s role into IAM carrying exactly the documents it names, and answer the ARN
/// the create passes for it.
async fn node_role(router: &MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    let arn = node_role_arn(row);
    let mut parameters = vec![
        ("RoleName", row.role.to_string()),
        (
            "AssumeRolePolicyDocument",
            service_trust_policy("ec2.amazonaws.com"),
        ),
    ];
    if let Some(path) = row.path {
        parameters.push(("Path", path.to_string()));
    }
    let (status, body) = query(router, "iam", "2010-05-08", "CreateRole", &parameters).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole must succeed, got {status} {body}"
    );
    for policy in row.attached {
        let (status, body) = query(
            router,
            "iam",
            "2010-05-08",
            "AttachRolePolicy",
            &[
                ("RoleName", row.role.to_string()),
                ("PolicyArn", (*policy).to_string()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: attaching {policy} must succeed, got {status} {body}"
        );
    }
    if !row.inline.is_empty() {
        let document = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": row.inline,
                "Resource": "*",
            }],
        })
        .to_string();
        let (status, body) = query(
            router,
            "iam",
            "2010-05-08",
            "PutRolePolicy",
            &[
                ("RoleName", row.role.to_string()),
                ("PolicyName", "node-grants".to_string()),
                ("PolicyDocument", document),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the inline policy must be put, got {status} {body}"
        );
    }
    arn
}

/// Whether `status` is one a node group has come to REST in (see
/// [`TRANSIENT_STATUSES`]).
fn is_terminal(status: &Value) -> bool {
    status
        .as_str()
        .is_some_and(|token| !TRANSIENT_STATUSES.contains(&token))
}

#[tokio::test]
async fn whatever_its_node_role_carries_a_node_group_settles_into_a_terminal_status() {
    let router = emulator_with_identity();
    create_cluster(&router, CLUSTER).await;

    // The terminal set below is the published enum MINUS the statuses a node group is
    // still moving in, so every status it is read against has to be one the model
    // publishes: each transient one, and the in-service status the rows settle in.
    for status in TRANSIENT_STATUSES {
        assert!(
            NODEGROUP_STATUS_VALUES.contains(status),
            "the transient status {status:?} must be one the model publishes, got \
             {NODEGROUP_STATUS_VALUES:?}"
        );
    }
    assert!(
        NODEGROUP_STATUS_VALUES.contains(&STATUS_ACTIVE) && is_terminal(&json!(STATUS_ACTIVE)),
        "the status the rows settle in must be a published one a node group rests in, got \
         {NODEGROUP_STATUS_VALUES:?}"
    );

    for row in ROWS {
        let case = row.case;
        let role = node_role(&router, row).await;

        let mut request = minimal_request(row.nodegroup);
        request["nodeRole"] = json!(role);
        request["scalingConfig"] = json!({ "minSize": 1, "maxSize": 1, "desiredSize": 1 });
        let created = create_nodegroup_in(&router, REGION, CLUSTER, &request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateNodegroup, got {created:?}"
        );
        assert_eq!(
            created.body["nodegroup"]["status"],
            json!(STATUS_CREATING),
            "case {case:?}: the create reports the status the group comes up in, got {created:?}"
        );
        assert_eq!(
            created.body["nodegroup"]["nodeRole"],
            json!(role),
            "case {case:?}: the create reports the role it was passed, got {created:?}"
        );

        // And the clock owes it a status it has come to rest in: reached by LOOKING AGAIN,
        // with nothing but the read a waiting client was already making.
        let settled = read_until(
            case,
            "the node group to report a status it has come to rest in",
            || describe_nodegroup(&router, CLUSTER, row.nodegroup),
            |answer| is_terminal(&answer.body["nodegroup"]["status"]),
        )
        .await;
        assert_eq!(
            settled.body["nodegroup"]["status"],
            json!(STATUS_ACTIVE),
            "case {case:?}: a node group nothing failed on settles in service, got {settled:?}"
        );
        assert_eq!(
            settled.body["nodegroup"]["health"]["issues"],
            json!([]),
            "case {case:?}: a group that settled in service reports no health issue, got \
             {settled:?}"
        );
        assert_eq!(
            settled.body["nodegroup"]["nodeRole"],
            json!(role),
            "case {case:?}: the settled group reports the role its nodes run under, got \
             {settled:?}"
        );

        // A status a node group came to REST in is one it keeps: the next read a polling
        // client makes answers the same thing.
        let again = describe_nodegroup(&router, CLUSTER, row.nodegroup).await;
        assert_eq!(
            again.body["nodegroup"]["status"],
            json!(STATUS_ACTIVE),
            "case {case:?}: the settled status must hold across reads, got {again:?}"
        );
    }
}
