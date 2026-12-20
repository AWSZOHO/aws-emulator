// SPDX-License-Identifier: CC0-1.0

//! WHOSE permissions decide whether the image a pod declares ever reaches the node that
//! took it.
//!
//! The RULE under test: **the kubelet of the node a pod was scheduled onto fetches the
//! container's image before it creates the container, and it makes that fetch as the IAM
//! role of the node group that node belongs to ("The IAM role associated with your node
//! group", `Nodegroup$nodeRole`) — so a reference into this account's private registry is
//! served only where the identity-based policies in force on THAT role permit each call a
//! pull makes (the registry-level authorization token, and the manifest read on the
//! repository), whichever document carries the grant; where one of those calls is not
//! permitted the pull is refused with the registry's own refusal, the container waits on
//! `ImagePullBackOff` and the pod reaches no terminal phase.** A node group whose role
//! carries the grant and one whose role does not are therefore distinguishable by what the
//! pod does, which is the whole point of attaching the grant.
//!
//! The rows differ along what the rule generalises over: WHICH document carries the grant
//! (the AWS-managed read-only policy AWS documents for a node role, and an inline policy on
//! the role itself) and WHICH of the pull's calls the role is short of (none, the registry's
//! authorization token, and the manifest read on the repository) — so what tells the rows
//! apart is the grant alone: every row runs the same container, from the same reference,
//! under a node group that is otherwise identical.
//!
//! The reference every row pulls is one under an Amazon ECR PULL THROUGH CACHE rule's
//! prefix, the way a node group's pods reach an upstream image, so the served rows also
//! show the import that first pull makes and the refused ones show that no import happens
//! for a pull nobody was permitted.
//!
//! Amazon ECR and IAM are mounted beside this service on the one shared engine, because the
//! registry that answers the pull is that service's and the documents in force on the node
//! role are IAM's. The nodes a node group registered are the instances the Amazon EC2
//! services launched for it and no Amazon EC2 service is mounted here, so each row writes
//! its instance into the same `NodegroupCapacity::nodes` the node-group create fills from
//! those services, through the crate's public `state` module. Every wait is for a
//! CONDITION, re-read until it holds or a generous deadline passes; nothing here measures
//! elapsed time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::state::{
    registry_host, registry_id,
};
use service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_image_pull::WAITING_REASON_IMAGE_PULL_BACK_OFF;
use service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_objects::POD_PHASE_SUCCEEDED;
use service_com_amazonaws_eks_awswesleyfrontend::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_authority::{create_cluster, REGION};
use crate::kubernetes_api::{dial, kubeconfig_of, poll_until_active, ApiAnswer, Kubeconfig};
use crate::kubernetes_cluster_resources::{instance, register_nodes};
use crate::nodegroup_lifecycle::create_nodegroup_in;
use crate::pod_identity_resolves_the_cluster_first::{role_arn, service_trust_policy};
use crate::wire::{call, encode_label, query};

/// How long a polled condition is given before the case fails, and how often it is looked
/// at again. Generous: the spans these cases wait out are the service's own node-group,
/// pod-start and image-pull spans.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The pull through cache rule every row pulls through: the prefix its mirrored
/// repositories are created under, and the upstream registry it caches from.
const CACHE_PREFIX: &str = "upstream";
const UPSTREAM_REGISTRY_URL: &str = "public.ecr.aws";

/// The upstream repository and release the rows ask for, which is the path under the rule's
/// prefix the mirrored repository is created at.
const UPSTREAM_REPOSITORY: &str = "amazonlinux/amazonlinux";
const TAG: &str = "latest";

/// The container every pod of this suite declares, and the one-shot program it runs once
/// its image has been fetched.
const CONTAINER: &str = "app";
const COMMAND: [&str; 3] = ["sh", "-c", "echo pulled-ok"];

/// The AWS-managed policy AWS documents for the pull half of an Amazon ECR registry, which
/// is the one a node group's node role carries. Its name and its grants are IAM's own
/// published catalog entry (`AmazonEC2ContainerRegistryReadOnly`,
/// `service-com-amazonaws-iam-awsidentitymanagementv20100508`'s published policies).
const ECR_READ_ONLY_POLICY: &str = "arn:aws:iam::aws:policy/AmazonEC2ContainerRegistryReadOnly";

/// The two registry calls a pull of a private image makes, as IAM spells each action. The
/// token addresses the registry and the manifest read addresses the repository, so a role
/// short of either cannot complete a pull.
const GET_AUTHORIZATION_TOKEN: &str = "ecr:GetAuthorizationToken";
const BATCH_GET_IMAGE: &str = "ecr:BatchGetImage";

/// What the node role of one row carries, and what the pull of it must come to.
struct Row {
    case: &'static str,
    /// The cluster and the node group of this row: one node group per role, so the node
    /// the pod lands on is the one running under the role under test.
    cluster: &'static str,
    nodegroup: &'static str,
    /// The role's own name, and the instance its node group registers.
    role: &'static str,
    instance_id: &'static str,
    address: &'static str,
    pod: &'static str,
    /// The AWS-managed policies attached to the role.
    attached: &'static [&'static str],
    /// The actions an inline policy on the role allows, and empty for a role carrying no
    /// inline policy at all.
    inline: &'static [&'static str],
    /// The call the pull must be refused on, and `None` for a role every call of the pull
    /// is permitted to.
    withheld: Option<&'static str>,
}

/// The rows (see the module docs).
const ROWS: &[Row] = &[
    Row {
        case: "the AWS-managed read-only policy AWS documents for a node role",
        cluster: "pull-grant-managed",
        nodegroup: "managed-grant",
        role: "eksNodeRoleManagedGrant",
        instance_id: "i-0a1a1a1a1a1a1a1a1",
        address: "10.0.1.11",
        pod: "pull-managed",
        attached: &[ECR_READ_ONLY_POLICY],
        inline: &[],
        withheld: None,
    },
    Row {
        case: "an inline policy on the role allowing the same calls",
        cluster: "pull-grant-inline",
        nodegroup: "inline-grant",
        role: "eksNodeRoleInlineGrant",
        instance_id: "i-0b2b2b2b2b2b2b2b2",
        address: "10.0.2.22",
        pod: "pull-inline",
        attached: &[],
        inline: &[GET_AUTHORIZATION_TOKEN, BATCH_GET_IMAGE],
        withheld: None,
    },
    Row {
        case: "a node role carrying no grant at all",
        cluster: "pull-grant-none",
        nodegroup: "no-grant",
        role: "eksNodeRoleNoGrant",
        instance_id: "i-0c3c3c3c3c3c3c3c3",
        address: "10.0.3.33",
        pod: "pull-none",
        attached: &[],
        inline: &[],
        withheld: Some(GET_AUTHORIZATION_TOKEN),
    },
    Row {
        case: "a node role allowed the registry's token and not the manifest read",
        cluster: "pull-grant-partial",
        nodegroup: "partial-grant",
        role: "eksNodeRolePartialGrant",
        instance_id: "i-0d4d4d4d4d4d4d4d4",
        address: "10.0.4.44",
        pod: "pull-partial",
        attached: &[],
        inline: &[GET_AUTHORIZATION_TOKEN],
        withheld: Some(BATCH_GET_IMAGE),
    },
];

/// An emulator carrying this service, Amazon ECR and IAM over ONE engine, as the assembled
/// router mounts them.
fn emulator_with_registry_and_identity() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    (router, engine)
}

/// One `awsJson1_1` call to Amazon ECR, which must be answered.
async fn ecr(router: &MultiServiceRouter, what: &str, operation: &str, body: Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AmazonEC2ContainerRegistry_V20150921.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}\
                 /ecr/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "{what}: expected HTTP 200 from {operation}, got {status} with {parsed}"
    );
    parsed
}

/// Create the node role of `row` in IAM, carrying exactly the documents the row names, and
/// answer its ARN.
async fn node_role(router: &MultiServiceRouter, row: &Row) -> String {
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", row.role.to_string()),
            (
                "AssumeRolePolicyDocument",
                service_trust_policy("ec2.amazonaws.com"),
            ),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: CreateRole must succeed, got {status} {body}",
        row.case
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
            "case {:?}: attaching {policy} must succeed, got {status} {body}",
            row.case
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
                ("PolicyName", "ecr-pull".to_string()),
                ("PolicyDocument", document),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: the inline policy must be put, got {status} {body}",
            row.case
        );
    }
    role_arn(row.role)
}

/// Create the cluster and the node group of `row` — the node group running under `role` —
/// wait for the node group to report `ACTIVE`, register its instance the way the Amazon EC2
/// services report one, and answer the kubeconfig members a client dials the cluster with.
async fn cluster_with_a_node(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    row: &Row,
    role: &str,
) -> Kubeconfig {
    let case = row.case;
    let created = create_cluster(router, REGION, row.cluster).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the cluster must be created, got {created:?}"
    );
    let described = poll_until_active(router, REGION, row.cluster).await;
    let config = kubeconfig_of(row.cluster, &described);

    let nodegroup = create_nodegroup_in(
        router,
        REGION,
        row.cluster,
        &json!({
            "nodegroupName": row.nodegroup,
            "nodeRole": role,
            "subnets": ["subnet-aaaa1111", "subnet-bbbb2222"],
            "scalingConfig": { "minSize": 1, "maxSize": 1, "desiredSize": 1 },
        }),
    )
    .await;
    assert_eq!(
        nodegroup.status, 200,
        "case {case:?}: the node group must be created, got {nodegroup:?}"
    );
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = call(
            router,
            REGION,
            "GET",
            &format!(
                "/clusters/{}/node-groups/{}",
                encode_label(row.cluster),
                encode_label(row.nodegroup)
            ),
            "",
        )
        .await;
        if read.body["nodegroup"]["status"] == json!("ACTIVE") {
            assert_eq!(
                read.body["nodegroup"]["nodeRole"],
                json!(role),
                "case {case:?}: the node group must report the role its nodes run under, got \
                 {read:?}"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the node group must reach ACTIVE, the last answer was {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    register_nodes(
        engine,
        row.cluster,
        row.nodegroup,
        std::slice::from_ref(&instance(
            row.instance_id,
            "us-west-2a",
            "t3.medium",
            row.address,
        )),
    );
    config
}

/// The events the cluster recorded about `pod`, narrowed by the field the API server
/// indexes an event's object by.
async fn pod_events(config: &Kubeconfig, case: &str, pod: &str) -> Vec<Value> {
    let answered = dial(
        config,
        case,
        "GET",
        &format!("/api/v1/namespaces/default/events?fieldSelector=involvedObject.name%3D{pod}"),
        None,
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: the pod's events must be served, got {answered:?}"
    );
    answered.body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The pod `pod`, read again until `holds` answers true; panics naming `case` and the last
/// answer when the deadline passes first.
async fn pod_until(
    config: &Kubeconfig,
    case: &str,
    pod: &str,
    what: &str,
    holds: impl Fn(&ApiAnswer) -> bool,
) -> ApiAnswer {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = dial(
            config,
            case,
            "GET",
            &format!("/api/v1/namespaces/default/pods/{pod}"),
            None,
        )
        .await;
        if holds(&read) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what}; the last answer was {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The repository names Amazon ECR itself reports for this account's registry.
async fn held_repositories(router: &MultiServiceRouter, what: &str) -> Vec<String> {
    let described = ecr(router, what, "DescribeRepositories", json!({})).await;
    described["repositories"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|repository| repository["repositoryName"].as_str().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn the_node_roles_grant_decides_whether_the_cached_image_reaches_the_pod() {
    let (router, engine) = emulator_with_registry_and_identity();

    // THE REGISTRY'S OWN RECORD: one pull through cache rule, and nothing under its prefix
    // yet, so what the served rows show is the import their pull made.
    ecr(
        &router,
        "setup",
        "CreatePullThroughCacheRule",
        json!({
            "ecrRepositoryPrefix": CACHE_PREFIX,
            "upstreamRegistryUrl": UPSTREAM_REGISTRY_URL,
        }),
    )
    .await;
    let mirrored = format!("{CACHE_PREFIX}/{UPSTREAM_REPOSITORY}");
    assert!(
        !held_repositories(&router, "setup").await.contains(&mirrored),
        "setup: the registry must hold no mirrored repository before any pull"
    );

    // The reference every row's container runs: the repository the rule covers, in this
    // account's registry, spelled the way Amazon ECR publishes a registry's own host.
    let image = format!(
        "{}/{mirrored}:{TAG}",
        registry_host(registry_id(), REGION)
    );

    for row in ROWS {
        let case = row.case;
        let role = node_role(&router, row).await;
        let config = cluster_with_a_node(&router, &engine, row, &role).await;

        let created = dial(
            &config,
            case,
            "POST",
            "/api/v1/namespaces/default/pods",
            Some(&json!({
                "metadata": { "name": row.pod },
                "spec": {
                    "restartPolicy": "Never",
                    "containers": [{
                        "name": CONTAINER,
                        "image": image,
                        "command": COMMAND,
                    }],
                },
            })),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: the pod must be created, got {created:?}"
        );

        match row.withheld {
            // Every call the pull makes is permitted to this role, so the registry serves
            // the reference — importing the upstream image under the rule's prefix on the
            // first pull — and the container then runs the program it declares.
            None => {
                let concluded = pod_until(
                    &config,
                    case,
                    row.pod,
                    "the pod to reach a terminal phase",
                    |read| {
                        read.body["status"]["phase"] == json!(POD_PHASE_SUCCEEDED)
                            || read.body["status"]["phase"] == json!("Failed")
                    },
                )
                .await;
                assert_eq!(
                    concluded.body["status"]["phase"],
                    json!(POD_PHASE_SUCCEEDED),
                    "case {case:?}: the program exits zero, so the pod succeeds, got {}",
                    concluded.body
                );
                let held = concluded.body["status"]["containerStatuses"][0].clone();
                assert!(
                    held["imageID"]
                        .as_str()
                        .is_some_and(|image_id| image_id.contains("@sha256:")),
                    "case {case:?}: the container must report the digest the registry \
                     resolved, got {held}"
                );
                let pulled = pod_events(&config, case, row.pod)
                    .await
                    .into_iter()
                    .find(|event| {
                        event["reason"] == json!("Pulled")
                            && event["message"]
                                == json!(format!("Successfully pulled image \"{image}\""))
                    });
                assert!(
                    pulled.is_some(),
                    "case {case:?}: expected the pull the registry served, got {:?}",
                    pod_events(&config, case, row.pod).await
                );
                assert!(
                    held_repositories(&router, case).await.contains(&mirrored),
                    "case {case:?}: the pull must leave the mirrored repository in the \
                     registry, got {:?}",
                    held_repositories(&router, case).await
                );
            }
            // One of the pull's calls is not permitted to this role, so the registry
            // refuses it: the kubelet records what it answered and the container waits on
            // the pull instead of running.
            Some(action) => {
                let waiting = pod_until(
                    &config,
                    case,
                    row.pod,
                    "the container to wait on the pull that was refused",
                    |read| {
                        read.body["status"]["containerStatuses"][0]["state"]["waiting"]["reason"]
                            == json!(WAITING_REASON_IMAGE_PULL_BACK_OFF)
                    },
                )
                .await;
                assert_ne!(
                    waiting.body["status"]["phase"],
                    json!(POD_PHASE_SUCCEEDED),
                    "case {case:?}: a pod whose image was never fetched runs nothing, got {}",
                    waiting.body
                );
                let held = waiting.body["status"]["containerStatuses"][0].clone();
                assert_eq!(
                    held["imageID"],
                    json!(""),
                    "case {case:?}: no digest was resolved for it, got {held}"
                );
                let recorded = pod_events(&config, case, row.pod).await;
                let failed = recorded
                    .iter()
                    .find(|event| {
                        event["reason"] == json!("Failed")
                            && event["message"].as_str().is_some_and(|message| {
                                message.starts_with(&format!("Failed to pull image \"{image}\": "))
                            })
                    })
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: expected the refusal the registry answered, got \
                             {recorded:?}"
                        )
                    });
                let message = failed["message"].as_str().unwrap_or_default().to_string();
                assert!(
                    message.contains(&role),
                    "case {case:?}: the refusal must name the role the pull was made as, got \
                     {message:?}"
                );
                assert!(
                    message.contains(action),
                    "case {case:?}: the refusal must name the call that was withheld, got \
                     {message:?}"
                );
            }
        }
    }

    // AND THE REFUSALS IMPORTED NOTHING: the registry holds the one repository the served
    // pulls mirrored, which is what shows a refused pull reached no image at all.
    let held = held_repositories(&router, "the registry after every row").await;
    assert_eq!(
        held.iter().filter(|name| *name == &mirrored).count(),
        1,
        "the mirrored repository must be the one the served pulls created, got {held:?}"
    );
}
