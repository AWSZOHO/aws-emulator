// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation-deployed Amazon EKS estate — a cluster, a managed node group and an
//! Amazon ECR pull through cache rule — settles into a data plane a pod runs on.
//!
//! The RULE under test: a stack whose template declares resource types this emulator
//! provides reaches `CREATE_COMPLETE` only once each declared resource is ready in the
//! service that owns it, so an `AWS::EKS::Nodegroup` a stack declares is a node group that
//! service reports `ACTIVE`, whose instances have joined the cluster as nodes carrying
//! `{type: Ready, status: "True"}`, and a pod scheduled there whose image is addressed
//! under a declared cache rule's prefix is pulled and run to a terminal phase.
//!
//! The rows differ along what the rule generalises over: the node group's declared
//! `AmiType` and instance type, and the registry spelling the pod's image names.
//!
//! Five crates have to agree for that to hold, which is why the suite lives here:
//! CloudFormation makes every create, IAM holds the roles the declarations name, Amazon EC2
//! and Amazon EC2 Auto Scaling own the instance the node is, Amazon EKS serves the cluster's
//! Kubernetes API and runs the pod's container, and Amazon ECR holds the cache rule the
//! image is pulled through.
//!
//! The first test drives that over the assembled router in process, reaching the published
//! Kubernetes API the way a client does — resolving the kind through the discovery documents
//! first, listing with the chunk size a stock command-line client asks for, keeping one
//! connection alive across the requests, and creating the pod with the field manager such a
//! client names. The second drives the SAME estate over the emulator a client actually runs:
//! the BUILT BINARY, on its own port, with request authentication on, so every control-plane
//! call carries a real signature and the cluster's API server is reached over TLS verified by
//! nothing but the published certificate authority, presenting the bearer token a
//! kubeconfig's credential plugin builds — in both the forms such a plugin produces, one
//! presigned against the published token-service host and one against an endpoint of this
//! emulator, which is how a client reaching it is configured.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{Started, REGION as STARTED_REGION};
use crate::eks_published_kubeconfig_is_usable_and_audited::tls_exchange;
// The request driver, the answer a client branches on, the poll cadence and the boot stack
// this crate already owns for a suite that dials a cluster's published Kubernetes API
// (`eks_service_endpoints`): a second copy of any of them would be the same code compiled
// into this crate's one test binary twice.
use crate::eks_service_endpoints::{
    connected, default_subnets, k8s, look_again, ApiAnswer, BOOT_STACK_SIZE, POLLS,
};
use crate::eks_wire::{base64url, eks, send, Answer, REGION};
use crate::query_wire::{elements, form_encode, outputs_of};

/// How many times the deploy below looks again for a settled stack, at the cadence every
/// wait of these suites looks at ([`crate::eks_service_endpoints::POLL_INTERVAL`]).
///
/// GENEROUS, and its own rather than the shared count: a stack that provisions a cluster, the
/// node group on it and that group's instances settles one transition span per dependency
/// level, so how long the whole chain takes is a property of the estate rather than of this
/// test — the same reason the started leg of this suite waits [`STARTED_DEADLINE`]. Nothing
/// here measures elapsed time; the deadline is only so a failure is a failure rather than a
/// hang, and the loop returns the moment the stack is no longer in progress.
const DEPLOY_POLLS: usize = 1_200;

/// The statuses a cluster's API server answers ABOUT ITSELF rather than about the cluster it
/// serves: `429 Too Many Requests` for a request it could not take at all while it was
/// already serving its maximum, and `504` for one it did not finish within the deadline it
/// puts on a request of its own.
///
/// Neither says anything about the estate under test — whether one arrives at all is decided
/// by what else this process is serving at that moment — so every read below LOOKS AGAIN on
/// one, exactly as a client of a Kubernetes API server retries a request it was told to send
/// again, rather than reading it as the cluster's answer. Reading one as the answer is what
/// makes a test pass or fail by how loaded the host is.
const SELF_REPORTED: &[u16] = &[429, 504];

/// One request to the cluster's published Kubernetes API address, looking again while the
/// server answers only about itself ([`SELF_REPORTED`]).
///
/// For a read made ONCE, whose answer is asserted on straight away. A read already inside a
/// loop of its own needs no second loop around it: it skips a self-report and looks again
/// with the loop it is in, so no wait here is ever multiplied by another.
///
/// Answers the LAST answer either way, so a caller's assertion names what actually arrived.
fn api_answer(
    runtime: &tokio::runtime::Runtime,
    endpoint: &str,
    case: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> ApiAnswer {
    let mut answered = k8s(runtime, endpoint, case, method, path, body);
    for _ in 0..POLLS {
        if !SELF_REPORTED.contains(&answered.status) {
            break;
        }
        look_again(runtime);
        answered = k8s(runtime, endpoint, case, method, path, body);
    }
    answered
}

/// The statuses `paths` are answered with on ONE kept-alive connection, looking again while
/// any of them is the server's own self-report ([`SELF_REPORTED`]): what the connection is
/// under test for is that every request on it is answered, which a shed request leaves
/// undecided.
fn kept_alive_answers(
    runtime: &tokio::runtime::Runtime,
    endpoint: &str,
    case: &str,
    paths: &[&str],
) -> Vec<u16> {
    let mut statuses = kept_alive(runtime, endpoint, case, paths);
    for _ in 0..POLLS {
        if !statuses.iter().any(|status| SELF_REPORTED.contains(status)) {
            break;
        }
        look_again(runtime);
        statuses = kept_alive(runtime, endpoint, case, paths);
    }
    statuses
}

/// The CloudFormation API version a client sends in an awsQuery body.
const CFN_VERSION: &str = "2010-05-15";

/// The capability a create has to acknowledge for a template that declares IAM resources.
const CAPABILITY_IAM: &str = "CAPABILITY_IAM";

/// The stack status a create that provisioned every declared resource settles in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The stack status a teardown that released every declared resource settles in.
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The upstream registry the declared cache rule caches from, and the repository a row's
/// image names under the rule's prefix.
const UPSTREAM_REGISTRY_URL: &str = "public.ecr.aws";
const UPSTREAM_REPOSITORY: &str = "amazonlinux/amazonlinux";
const TAG: &str = "latest";

/// The AWS-managed policies the deployed roles carry, as AWS documents them for an EKS
/// control plane role and for a node role that pulls from the account's registry.
const CLUSTER_POLICY: &str = "arn:aws:iam::aws:policy/AmazonEKSClusterPolicy";
const WORKER_NODE_POLICY: &str = "arn:aws:iam::aws:policy/AmazonEKSWorkerNodePolicy";
const CNI_POLICY: &str = "arn:aws:iam::aws:policy/AmazonEKS_CNI_Policy";
const ECR_READ_POLICY: &str = "arn:aws:iam::aws:policy/AmazonEC2ContainerRegistryReadOnly";

/// How long ONE answer of a kept-alive connection is waited for before the wait is called a
/// hang rather than a server that is busy.
///
/// GENEROUS, for the reason [`DEPLOY_POLLS`] is: nothing here measures elapsed time, and a
/// host that is running everything else at once answers every request later than an idle one
/// — so the bound is only there to make a server that will never answer a failure rather
/// than a hang, not to judge how fast this one is.
const ANSWER_DEADLINE: Duration = Duration::from_secs(60);

/// The statuses answered for `paths` sent one after another on ONE connection, the way a
/// stock client that keeps its connection alive sends them.
///
/// A client of a Kubernetes API server makes many requests in a row — the discovery
/// documents it resolves a kind against, then the collection it asked for — and reuses the
/// connection for them, so a server that answered only the first would leave such a client
/// waiting on the second for good.
fn kept_alive(
    runtime: &tokio::runtime::Runtime,
    endpoint: &str,
    what: &str,
    paths: &[&str],
) -> Vec<u16> {
    let authority = endpoint
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("{what}: expected an https endpoint, got {endpoint:?}"))
        .to_string();
    let (_, port) = authority
        .rsplit_once(':')
        .unwrap_or_else(|| panic!("{what}: the endpoint must carry a port, got {authority:?}"));
    let port: u16 = port
        .parse()
        .unwrap_or_else(|error| panic!("{what}: {port:?} must be a port: {error}"));
    let requests: Vec<String> = paths
        .iter()
        .map(|path| {
            format!(
                "GET {path} HTTP/1.1\r\nHost: {authority}\r\nAuthorization: Bearer {}\r\n\
                 Accept: application/json\r\nConnection: keep-alive\r\n\r\n",
                crate::eks_wire::account_kubernetes_bearer_token(),
            )
        })
        .collect();
    runtime.block_on(async move {
        let mut stream = connected(port, what).await;
        let mut held = Vec::new();
        let mut statuses = Vec::new();
        for request in &requests {
            stream
                .write_all(request.as_bytes())
                .await
                .unwrap_or_else(|error| panic!("{what}: the request must be written: {error}"));
            // One whole answer: its head, then the body its own framing states. Waited for
            // until it ARRIVES, with [`ANSWER_DEADLINE`] only so a server that answers
            // nothing at all fails this test rather than hanging it.
            let arrives_by = tokio::time::Instant::now() + ANSWER_DEADLINE;
            let answer = loop {
                if let Some(answer) = whole_answer(&held) {
                    break answer;
                }
                let mut chunk = [0u8; 4096];
                let read = tokio::time::timeout_at(arrives_by, stream.read(&mut chunk))
                    .await
                    .unwrap_or_else(|_| {
                        panic!(
                            "{what}: the answer to every request of one connection must arrive; \
                             {} answered so far",
                            statuses.len()
                        )
                    })
                    .unwrap_or_else(|error| panic!("{what}: the answer must be read: {error}"));
                assert!(
                    read > 0,
                    "{what}: the connection must stay open for the next request; {} answered \
                     so far",
                    statuses.len()
                );
                held.extend_from_slice(&chunk[..read]);
            };
            let text = String::from_utf8_lossy(&held[..answer]).to_string();
            statuses.push(
                text.lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .and_then(|code| code.parse::<u16>().ok())
                    .unwrap_or_else(|| panic!("{what}: expected a status line, got {text:?}")),
            );
            held.drain(..answer);
        }
        statuses
    })
}

/// How many bytes of `held` ONE complete HTTP/1.1 answer occupies, or `None` while the
/// answer is still arriving: the head, then the body as the answer's own framing states it
/// (a `Content-Length`, or chunks up to the terminating one).
fn whole_answer(held: &[u8]) -> Option<usize> {
    let text = String::from_utf8_lossy(held);
    let head_end = text.find("\r\n\r\n")? + 4;
    let head = text[..head_end].to_ascii_lowercase();
    if let Some(at) = head.find("content-length:") {
        let length: usize = head[at + "content-length:".len()..]
            .lines()
            .next()
            .unwrap_or_default()
            .trim()
            .parse()
            .ok()?;
        return (held.len() >= head_end + length).then_some(head_end + length);
    }
    if head.contains("transfer-encoding: chunked") {
        let terminator = "0\r\n\r\n";
        return text[head_end..]
            .find(terminator)
            .map(|at| head_end + at + terminator.len());
    }
    None
}

/// Drive one awsQuery CloudFormation action.
fn cfn(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    action: &str,
    params: &[(&str, &str)],
) -> Answer {
    let mut body = format!("Action={action}&Version={CFN_VERSION}");
    for (name, value) in params {
        body.push_str(&format!("&{name}={}", form_encode(value)));
    }
    send(
        router,
        runtime,
        "cloudformation",
        "POST",
        "/",
        "application/x-www-form-urlencoded",
        body,
    )
}

/// One Amazon ECR call (`awsJson1_1`).
fn ecr(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    operation: &str,
    body: &Value,
) -> Answer {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://ecr.{REGION}.amazonaws.com/"))
        .header("host", format!("ecr.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/ecr/aws4_request, \
                 SignedHeaders=host, Signature=deadbeef"
            ),
        )
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AmazonEC2ContainerRegistry_V20150921.{operation}"),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = runtime.block_on(router.dispatch(request));
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    let parsed = serde_json::from_str(&text).unwrap_or(Value::Null);
    Answer {
        status,
        error_type: None,
        text,
        body: parsed,
    }
}

/// The `AWS::EKS::Cluster` properties one row declares: the role the control plane assumes,
/// the access configuration and the network it sits in — and its `Name` only for a row that
/// states one, a row that does not leaving the name for CloudFormation to generate, which is
/// what a declaration that omits the property gets.
fn cluster_properties(row: &Row, subnets: &[String]) -> Value {
    let mut properties = serde_json::Map::new();
    if let Some(name) = row.cluster {
        properties.insert("Name".to_string(), json!(name));
    }
    properties.insert(
        "RoleArn".to_string(),
        json!({ "Fn::GetAtt": ["ClusterRole", "Arn"] }),
    );
    properties.insert(
        "AccessConfig".to_string(),
        json!({
            "AuthenticationMode": "API_AND_CONFIG_MAP",
            "BootstrapClusterCreatorAdminPermissions": true,
        }),
    );
    properties.insert(
        "ResourcesVpcConfig".to_string(),
        json!({ "SubnetIds": subnets, "EndpointPublicAccess": true }),
    );
    Value::Object(properties)
}

/// One row: the node group a stack declares and the image spelling its pod addresses.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The `Name` the cluster's declaration states, and `None` for a declaration that states
    /// none — whose cluster is named by the physical id CloudFormation generates for it.
    cluster: Option<&'static str>,
    nodegroup: &'static str,
    prefix: &'static str,
    /// The `AmiType` the declaration states, which decides the image its nodes boot.
    ami_type: &'static str,
    /// The instance type the declaration states.
    instance_type: &'static str,
    /// Whether the pod addresses its image by the `proxyEndpoint` Amazon ECR hands a client
    /// rather than by the published spelling of the account's private registry.
    by_proxy_endpoint: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "an unnamed x86 cluster pulling by the registry's published spelling",
        stack: "eks-ecr-readonly-x86",
        cluster: None,
        nodegroup: "readonly-x86",
        prefix: "cache-x86",
        ami_type: "AL2023_x86_64_STANDARD",
        instance_type: "t3.medium",
        by_proxy_endpoint: false,
    },
    Row {
        case: "a named Arm cluster pulling by the proxyEndpoint the registry handed out",
        stack: "eks-ecr-readonly-arm",
        cluster: Some("ecr-readonly-arm"),
        nodegroup: "readonly-arm",
        prefix: "cache-arm",
        ami_type: "AL2023_ARM_64_STANDARD",
        instance_type: "t4g.medium",
        by_proxy_endpoint: true,
    },
];

/// The template one row deploys: the two roles, the cluster, the node group and the cache
/// rule, as the recorded client declares them.
fn template(row: &Row, subnets: &[String], region: &str) -> String {
    let account = engine::emulator_account_id();
    json!({
        "Resources": {
            "ClusterRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "eks.amazonaws.com" },
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "ManagedPolicyArns": [CLUSTER_POLICY],
                },
            },
            "NodeRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "ec2.amazonaws.com" },
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "ManagedPolicyArns": [WORKER_NODE_POLICY, CNI_POLICY, ECR_READ_POLICY],
                    "Policies": [{
                        "PolicyName": "CachePull",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": [
                                    "ecr:BatchImportUpstreamImage",
                                    "ecr:CreateRepository",
                                ],
                                "Resource": format!(
                                    "arn:aws:ecr:{region}:{account}:repository/{}/*",
                                    row.prefix
                                ),
                            }],
                        },
                    }],
                },
            },
            "Cluster": {
                "Type": "AWS::EKS::Cluster",
                "Properties": cluster_properties(row, subnets),
            },
            "Nodegroup": {
                "Type": "AWS::EKS::Nodegroup",
                "Properties": {
                    "ClusterName": { "Ref": "Cluster" },
                    "NodegroupName": row.nodegroup,
                    "NodeRole": { "Fn::GetAtt": ["NodeRole", "Arn"] },
                    "Subnets": subnets,
                    "ScalingConfig": { "MinSize": 1, "MaxSize": 1, "DesiredSize": 1 },
                    "InstanceTypes": [row.instance_type],
                    "AmiType": row.ami_type,
                },
            },
            "CacheRule": {
                "Type": "AWS::ECR::PullThroughCacheRule",
                "Properties": {
                    "EcrRepositoryPrefix": row.prefix,
                    "UpstreamRegistryUrl": UPSTREAM_REGISTRY_URL,
                },
            },
        },
        "Outputs": {
            "ClusterName": { "Value": { "Ref": "Cluster" } },
            "NodegroupName": { "Value": { "Ref": "Nodegroup" } },
        },
    })
    .to_string()
}

/// Deploy `template` as `stack` and answer the `DescribeStacks` body of the settled stack.
fn deployed(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    stack: &str,
    template: &str,
) -> String {
    let created = cfn(
        router,
        runtime,
        "CreateStack",
        &[
            ("StackName", stack),
            ("TemplateBody", template),
            ("Capabilities.member.1", CAPABILITY_IAM),
        ],
    );
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateStack must be accepted, got {created:?}"
    );
    for _ in 0..DEPLOY_POLLS {
        let described = cfn(router, runtime, "DescribeStacks", &[("StackName", stack)]);
        let status = elements(&described.text, "StackStatus")
            .into_iter()
            .next()
            .unwrap_or_default();
        if !status.ends_with("_IN_PROGRESS") {
            assert_eq!(
                status, CREATE_COMPLETE,
                "case {case:?}: the deploy must complete, got {status} with the stack's own \
                 reasons {:?}",
                elements(
                    &cfn(
                        router,
                        runtime,
                        "DescribeStackEvents",
                        &[("StackName", stack)],
                    )
                    .text,
                    "ResourceStatusReason",
                )
            );
            return described.text;
        }
        look_again(runtime);
    }
    panic!("case {case:?}: the deploy of {stack:?} must settle");
}

/// Tear `stack` down and answer once CloudFormation has settled the teardown.
///
/// The same rule the deploy is held to, read from the other end: a stack reaches
/// `DELETE_COMPLETE` only once the service that owns each declared resource no longer holds
/// it, so a client that deleted the stack converges rather than waiting on a status nothing
/// will move. A stack whose deletion finished is no longer held BY NAME at all, which is the
/// other answer a read of it gives.
fn torn_down(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    stack: &str,
) {
    let deleted = cfn(router, runtime, "DeleteStack", &[("StackName", stack)]);
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: DeleteStack must be accepted, got {deleted:?}"
    );
    for _ in 0..DEPLOY_POLLS {
        let described = cfn(router, runtime, "DescribeStacks", &[("StackName", stack)]);
        // A deleted stack is not held by its name any more, so a read that no longer
        // resolves it is the teardown having finished.
        if described.status != 200 {
            return;
        }
        let status = elements(&described.text, "StackStatus")
            .into_iter()
            .next()
            .unwrap_or_default();
        if !status.ends_with("_IN_PROGRESS") {
            assert_eq!(
                status, DELETE_COMPLETE,
                "case {case:?}: the teardown must complete, got {status} with the stack's own \
                 reasons {:?}",
                elements(
                    &cfn(
                        router,
                        runtime,
                        "DescribeStackEvents",
                        &[("StackName", stack)],
                    )
                    .text,
                    "ResourceStatusReason",
                )
            );
            return;
        }
        look_again(runtime);
    }
    panic!("case {case:?}: the teardown of {stack:?} must settle");
}

#[test]
fn a_stack_deployed_node_group_runs_a_pod_on_its_cached_image() {
    std::thread::Builder::new()
        .name("eks-stack-nodegroup-pull".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_io()
                .enable_time()
                .build()
                .expect("a current-thread runtime");

            let subnets = default_subnets(&router, &runtime);
            let account = engine::emulator_account_id();

            for row in ROWS {
                let case = row.case;
                let body = deployed(
                    &router,
                    &runtime,
                    case,
                    row.stack,
                    &template(row, &subnets, REGION),
                );
                let outputs = outputs_of(&body);
                assert_eq!(
                    outputs.get("NodegroupName").map(String::as_str),
                    Some(row.nodegroup),
                    "case {case:?}: the stack must publish the node group it declared, got \
                     {outputs:?}"
                );
                // The cluster the deploy created, as the stack itself reports it: the name a
                // declaration stated, or the physical id CloudFormation generated for one that
                // stated none.
                let cluster_name = outputs
                    .get("ClusterName")
                    .cloned()
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: the stack must publish the cluster it created, got \
                             {outputs:?}"
                        )
                    });
                if let Some(declared) = row.cluster {
                    assert_eq!(
                        cluster_name, declared,
                        "case {case:?}: a declaration that states a name must get it"
                    );
                }

                // THE NODE GROUP IS READY IN THE SERVICE THAT OWNS IT.
                let described = eks(
                    &router,
                    &runtime,
                    "GET",
                    &format!("/clusters/{cluster_name}/node-groups/{}", row.nodegroup),
                    None,
                );
                assert_eq!(
                    described.body["nodegroup"]["status"],
                    json!("ACTIVE"),
                    "case {case:?}: a completed deploy must leave the node group ACTIVE, got {}",
                    described.text
                );

                let cluster = eks(
                    &router,
                    &runtime,
                    "GET",
                    &format!("/clusters/{cluster_name}"),
                    None,
                );
                let endpoint = cluster.body["cluster"]["endpoint"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: the cluster must publish its API server address, \
                             got {}",
                            cluster.text
                        )
                    })
                    .to_string();

                // The discovery documents a stock command-line client resolves a kind
                // against before it addresses anything.
                for path in [
                    "/version",
                    "/api",
                    "/apis",
                    "/api/v1",
                    "/openapi/v2",
                    "/openapi/v3",
                ] {
                    let discovered = api_answer(&runtime, &endpoint, case, "GET", path, None);
                    assert_eq!(
                        discovered.status, 200,
                        "case {case:?}: {path} must be served, got {discovered:?}"
                    );
                }

                // A client that keeps its connection alive is answered every request it
                // sends on it, which is how a stock command-line client sends them.
                let kept = kept_alive_answers(
                    &runtime,
                    &endpoint,
                    case,
                    &["/version", "/api", "/apis", "/api/v1", "/api/v1/nodes?limit=500"],
                );
                assert_eq!(
                    kept,
                    vec![200, 200, 200, 200, 200],
                    "case {case:?}: every request of one kept-alive connection must be \
                     answered, got {kept:?}"
                );

                // AND ITS INSTANCES HAVE JOINED THE CLUSTER AS READY NODES.
                let mut ready: Vec<Value> = Vec::new();
                for _ in 0..POLLS {
                    let nodes = k8s(
                        &runtime,
                        &endpoint,
                        case,
                        "GET",
                        "/api/v1/nodes?limit=500",
                        None,
                    );
                    // An answer the server gave about ITSELF says nothing about the nodes,
                    // and this loop is the looking again ([`SELF_REPORTED`]).
                    if SELF_REPORTED.contains(&nodes.status) {
                        look_again(&runtime);
                        continue;
                    }
                    assert_eq!(
                        nodes.status, 200,
                        "case {case:?}: the node collection must be served, got {nodes:?}"
                    );
                    ready = ready_nodes(&nodes);
                    if !ready.is_empty() {
                        break;
                    }
                    look_again(&runtime);
                }
                assert!(
                    !ready.is_empty(),
                    "case {case:?}: the node group's instances must register as Ready nodes"
                );

                // A POD ON AN IMAGE UNDER THE DECLARED RULE'S PREFIX RUNS TO COMPLETION.
                let registry = if row.by_proxy_endpoint {
                    let token = ecr(&router, &runtime, "GetAuthorizationToken", &json!({}));
                    assert_eq!(
                        token.status, 200,
                        "case {case:?}: GetAuthorizationToken must be served, got {token:?}"
                    );
                    token.body["authorizationData"][0]["proxyEndpoint"]
                        .as_str()
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: the token must report a proxyEndpoint, got {}", token.text)
                        })
                        .strip_prefix("https://")
                        .unwrap_or_default()
                        .trim_end_matches('/')
                        .to_string()
                } else {
                    format!("{account}.dkr.ecr.{REGION}.amazonaws.com")
                };
                let image = format!(
                    "{registry}/{}/{UPSTREAM_REPOSITORY}:{TAG}",
                    row.prefix
                );
                let pod = "cache-pull";
                let created = api_answer(
                    &runtime,
                    &endpoint,
                    case,
                    "POST",
                    "/api/v1/namespaces/default/pods?fieldManager=kubectl-client-side-apply\
                     &fieldValidation=Strict",
                    Some(&json!({
                        "metadata": { "name": pod },
                        "spec": {
                            "restartPolicy": "Never",
                            "containers": [{
                                "name": "app",
                                "image": image,
                                "command": ["sh", "-c", "echo pulled-ok"],
                            }],
                        },
                    })),
                );
                assert_eq!(
                    created.status, 201,
                    "case {case:?}: the pod must be created, got {created:?}"
                );
                let mut concluded = None;
                let mut last = None;
                for _ in 0..POLLS {
                    let read = k8s(
                        &runtime,
                        &endpoint,
                        case,
                        "GET",
                        &format!("/api/v1/namespaces/default/pods/{pod}"),
                        None,
                    );
                    // An answer the server gave about itself carries no phase at all, so it
                    // is one more look rather than a conclusion ([`SELF_REPORTED`]).
                    let phase = read.body["status"]["phase"].clone();
                    if phase == json!("Succeeded") || phase == json!("Failed") {
                        concluded = Some(read);
                        break;
                    }
                    last = Some(read);
                    look_again(&runtime);
                }
                let concluded = concluded.unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the pod must reach a terminal phase; the last read \
                         answered {last:?}"
                    )
                });
                assert_eq!(
                    concluded.body["status"]["phase"],
                    json!("Succeeded"),
                    "case {case:?}: the pod must run to completion, got {}",
                    concluded.body
                );
                // THE PULL WAS REAL, AND THE DECLARED RULE PERFORMED IT: the container
                // reports the digest the registry resolved, and the mirrored repository the
                // first pull materialised is one the registry's own read reports.
                let image_id = concluded.body["status"]["containerStatuses"][0]["imageID"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    image_id.contains("@sha256:"),
                    "case {case:?}: the container must report the digest the registry \
                     resolved, got {image_id:?}"
                );
                let repositories = ecr(&router, &runtime, "DescribeRepositories", &json!({}));
                assert_eq!(
                    repositories.status, 200,
                    "case {case:?}: DescribeRepositories must be served, got {repositories:?}"
                );
                let mirrored = format!("{}/{UPSTREAM_REPOSITORY}", row.prefix);
                let held: Vec<String> = repositories.body["repositories"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|repository| {
                        repository["repositoryName"].as_str().map(str::to_string)
                    })
                    .collect();
                assert!(
                    held.contains(&mirrored),
                    "case {case:?}: the pull must materialise {mirrored:?} in the private \
                     registry, got {held:?}"
                );

                // AND THE ESTATE TEARS DOWN AGAIN: the stack a client deletes reaches
                // `DELETE_COMPLETE`, and Amazon EKS then holds neither the node group nor the
                // cluster it was declared on — the same rule the deploy is held to, read from
                // the other end.
                torn_down(&router, &runtime, case, row.stack);
                let nodegroup_gone = eks(
                    &router,
                    &runtime,
                    "GET",
                    &format!("/clusters/{cluster_name}/node-groups/{}", row.nodegroup),
                    None,
                );
                assert_eq!(
                    nodegroup_gone.status, 404,
                    "case {case:?}: a completed teardown must leave no node group, got {}",
                    nodegroup_gone.text
                );
                let cluster_gone = eks(
                    &router,
                    &runtime,
                    "GET",
                    &format!("/clusters/{cluster_name}"),
                    None,
                );
                assert_eq!(
                    cluster_gone.status, 404,
                    "case {case:?}: a completed teardown must leave no cluster, got {}",
                    cluster_gone.text
                );
            }
        })
        .expect("the test thread must start")
        .join()
        .expect("the test body must not panic");
}

// ---------------------------------------------------------------------------
// The same estate on the emulator a client actually runs: the BUILT BINARY, on its own
// port, with request authentication on — so every call is signed as an SDK signs it and
// the cluster's Kubernetes API is reached the way a kubeconfig built from
// `DescribeCluster` reaches it: over TLS verified by nothing but the published
// certificate authority, presenting the bearer token a credential plugin builds.
// ---------------------------------------------------------------------------

/// The EC2 API version a client sends in an ec2Query form body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The header a kubeconfig's credential plugin signs the cluster's name into, which is the
/// only place a token says which cluster it was built for.
const CLUSTER_ID_HEADER: &str = "x-k8s-aws-id";

/// How long the presigned request a token carries states it is valid for.
const TOKEN_WINDOW: Duration = Duration::from_secs(60);

/// How long the started leg waits for a condition, and how often it looks again. Generous:
/// nothing here measures elapsed time, and the deadline is only so a failure is a failure
/// rather than a hang.
const STARTED_DEADLINE: Duration = Duration::from_secs(120);
const STARTED_LOOK: Duration = Duration::from_millis(200);

/// The stack the started leg deploys.
const STARTED_STACK: &str = "eks-ecr-readonly-started";

/// The bearer token a kubeconfig's credential plugin presents for `cluster`: `k8s-aws-v1.`
/// and the base64url of a presigned `sts:GetCallerIdentity` request signed with the
/// credentials this emulator published, carrying the cluster's name as the signed
/// `x-k8s-aws-id` header.
///
/// `sts_authority` is the address that request is addressed to, which is the token service's
/// endpoint as the plugin resolved it: the published AWS host for a plugin that resolves
/// AWS's own endpoints, and the emulator's own authority for one configured with an endpoint
/// of this emulator — the form every client reaching this emulator is configured with.
fn kubeconfig_token(emulator: &Started, cluster: &str, sts_authority: &str) -> String {
    use aws_sigv4::http_request::{
        sign, SignableBody, SignableRequest, SignatureLocation, SigningSettings,
    };
    use aws_sigv4::sign::v4::SigningParams;

    let (key, secret) = emulator.credentials();
    let identity =
        aws_credential_types::Credentials::new(key, secret, None, None, "the published key pair")
            .into();
    let mut settings = SigningSettings::default();
    settings.signature_location = SignatureLocation::QueryParams;
    settings.expires_in = Some(TOKEN_WINDOW);
    let params = SigningParams::builder()
        .identity(&identity)
        .region(STARTED_REGION)
        .name("sts")
        .time(SystemTime::now())
        .settings(settings)
        .build()
        .expect("signing parameters")
        .into();
    let url = format!("https://{sts_authority}/?Action=GetCallerIdentity&Version=2011-06-15");
    let headers = [("host", sts_authority), (CLUSTER_ID_HEADER, cluster)];
    let signable = SignableRequest::new(
        "GET",
        &url,
        headers.iter().map(|(name, value)| (*name, *value)),
        SignableBody::Bytes(&[]),
    )
    .expect("the request is signable");
    let (instructions, _) = sign(signable, &params)
        .expect("the request presigns")
        .into_parts();
    let mut request = ::http::Request::get(&url)
        .header("host", sts_authority)
        .header(CLUSTER_ID_HEADER, cluster)
        .body(Vec::<u8>::new())
        .expect("a well-formed request");
    instructions.apply_to_request_http1x(&mut request);
    format!("k8s-aws-v1.{}", base64url(&request.uri().to_string()))
}

/// One request to the published Kubernetes API address of the started emulator's cluster.
fn k8s_published(
    published: &(String, u16, String),
    token: &str,
    what: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> ApiAnswer {
    let (host, port, authority_pem) = published;
    let payload = body.map(Value::to_string).unwrap_or_default();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\n\
         Authorization: Bearer {token}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    let text = tls_exchange(
        host.clone(),
        *port,
        authority_pem.clone(),
        Some(request),
    )
    .unwrap_or_else(|error| panic!("{what}: the published kubeconfig must work: {error}"));
    let (head, answered) = text
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| panic!("{what}: expected an HTTP answer, got {text:?}"));
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("{what}: expected a status line, got {head:?}"));
    ApiAnswer {
        status,
        body: serde_json::from_str(answered).unwrap_or(Value::Null),
    }
}

/// The same request, looking again while the server answers only about itself
/// ([`SELF_REPORTED`]): the started leg reaches the SAME API server, so a shed request or one
/// the server's own deadline ended says as little here as it does in process.
///
/// For a read made ONCE, as in process ([`api_answer`]): a read already inside a loop of its
/// own skips a self-report and looks again with that loop instead.
///
/// Answers the LAST answer either way, so a caller's assertion names what actually arrived.
fn published_answer(
    published: &(String, u16, String),
    token: &str,
    what: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> ApiAnswer {
    let deadline = Instant::now() + STARTED_DEADLINE;
    loop {
        let answered = k8s_published(published, token, what, method, path, body);
        if !SELF_REPORTED.contains(&answered.status) || Instant::now() >= deadline {
            return answered;
        }
        std::thread::sleep(STARTED_LOOK);
    }
}

/// The nodes of the cluster whose `Ready` condition is `True`.
///
/// `pub(crate)` because the node group's own capacity suite
/// (`crate::eks_nodegroup_lifecycle_convergence`) reads the same condition off the same
/// collection: a second copy of this reading would let the two suites disagree about what
/// a Ready node is.
pub(crate) fn ready_nodes(answered: &ApiAnswer) -> Vec<Value> {
    answered.body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|node| {
            node["status"]["conditions"]
                .as_array()
                .is_some_and(|conditions| {
                    conditions.iter().any(|condition| {
                        condition["type"] == json!("Ready") && condition["status"] == json!("True")
                    })
                })
        })
        .collect()
}

#[test]
fn a_stack_deployed_node_group_serves_a_ready_node_on_the_started_emulator() {
    let emulator = Started::start();
    let case = "the deployed estate on the started emulator";

    // The account's own default subnets, read from the EC2 that binary serves.
    let (status, described) = emulator.form_call(
        "ec2",
        EC2_API_VERSION,
        "DescribeSubnets",
        &[
            ("Filter.1.Name", "default-for-az"),
            ("Filter.1.Value.1", "true"),
        ],
    );
    assert_eq!(
        status, 200,
        "setup: DescribeSubnets must succeed, got {status} with {described}"
    );
    let available = elements(&described, "subnetId");
    assert!(
        available.len() >= 2,
        "setup: the account must have default subnets, got {available:?}"
    );
    let subnets = vec![available[0].clone(), available[1].clone()];

    // THE DEPLOY, as the client makes it.
    let row = &ROWS[0];
    let declared = template(row, &subnets, STARTED_REGION);
    let (status, created) = emulator.cloudformation(
        "CreateStack",
        &[
            ("StackName", STARTED_STACK),
            ("TemplateBody", &declared),
            ("Capabilities.member.1", CAPABILITY_IAM),
        ],
    );
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must be accepted, got {status} with {created}"
    );
    let deadline = Instant::now() + STARTED_DEADLINE;
    let mut reached = String::new();
    let mut settled = String::new();
    while Instant::now() < deadline {
        let (_, body) = emulator.cloudformation("DescribeStacks", &[("StackName", STARTED_STACK)]);
        reached = elements(&body, "StackStatus")
            .into_iter()
            .next()
            .unwrap_or_default();
        settled = body;
        if !reached.is_empty() && !reached.ends_with("_IN_PROGRESS") {
            break;
        }
        std::thread::sleep(STARTED_LOOK);
    }
    let (_, events) =
        emulator.cloudformation("DescribeStackEvents", &[("StackName", STARTED_STACK)]);
    assert_eq!(
        reached,
        CREATE_COMPLETE,
        "case {case:?}: the deploy must complete, got {reached:?} with the stack's own reasons \
         {:?}",
        elements(&events, "ResourceStatusReason")
    );
    let outputs = outputs_of(&settled);
    let cluster_name = outputs.get("ClusterName").cloned().unwrap_or_else(|| {
        panic!("case {case:?}: the stack must publish the cluster it created, got {outputs:?}")
    });

    // WHAT A KUBECONFIG IS BUILT FROM: the address the cluster published and the authority
    // published beside it.
    let (status, text) = emulator.call(
        "eks",
        "GET",
        &format!("/clusters/{cluster_name}"),
        &[],
        Vec::new(),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: the deployed cluster must be readable, got {status} with {text}"
    );
    let cluster: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    // EVERY MEMBER A KUBECONFIG IS BUILT FROM: the command that writes one reads the
    // cluster's name, its ARN, the address its API server answers on and the authority
    // published beside it, so a cluster missing any of them yields no kubeconfig at all.
    for member in ["name", "arn", "endpoint"] {
        assert!(
            cluster["cluster"][member]
                .as_str()
                .is_some_and(|value| !value.is_empty()),
            "case {case:?}: the cluster must publish {member}, got {text}"
        );
    }
    let endpoint = cluster["cluster"]["endpoint"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the cluster must publish its API server address, got {text}")
        })
        .to_string();
    let data = cluster["cluster"]["certificateAuthority"]["data"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the cluster must publish its authority, got {text}")
        });
    let authority_pem = String::from_utf8(
        aws_smithy_types::base64::decode(data)
            .unwrap_or_else(|error| panic!("case {case:?}: the authority must be Base64: {error}")),
    )
    .unwrap_or_else(|error| panic!("case {case:?}: the authority must be text: {error}"));
    let authority = endpoint
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("case {case:?}: expected an https endpoint, got {endpoint:?}"));
    let (host, port) = authority
        .rsplit_once(':')
        .unwrap_or_else(|| panic!("case {case:?}: the endpoint must carry a port, got {authority}"));
    let published = (
        host.to_string(),
        port.parse::<u16>()
            .unwrap_or_else(|error| panic!("case {case:?}: {port:?} must be a port: {error}")),
        authority_pem,
    );
    let token = kubeconfig_token(
        &emulator,
        &cluster_name,
        &format!("sts.{STARTED_REGION}.amazonaws.com"),
    );
    // The SAME token built by a plugin configured with an endpoint of this emulator, which
    // is how every client reaching it is configured: the request it presigns is addressed to
    // that endpoint, and the cluster authenticates it for the same credential.
    let token_at_the_emulator =
        kubeconfig_token(&emulator, &cluster_name, &emulator.authority());
    for (presented, by) in [
        (&token, "the published token service host"),
        (&token_at_the_emulator, "an endpoint of this emulator"),
    ] {
        let probed = published_answer(&published, presented, case, "GET", "/version", None);
        assert_eq!(
            probed.status,
            200,
            "case {case:?}: a token presigned against {by} must authenticate, got {probed:?}"
        );
    }

    // THE NODE GROUP'S INSTANCE HAS JOINED THE CLUSTER, and the request that reads it is
    // authenticated by the token the credential plugin built and no other.
    let deadline = Instant::now() + STARTED_DEADLINE;
    let nodes = loop {
        let answered = k8s_published(
            &published,
            &token,
            case,
            "GET",
            "/api/v1/nodes?limit=500",
            None,
        );
        // An answer the server gave about ITSELF says nothing about the nodes, and this loop
        // is the looking again ([`SELF_REPORTED`]).
        if SELF_REPORTED.contains(&answered.status) && Instant::now() < deadline {
            std::thread::sleep(STARTED_LOOK);
            continue;
        }
        assert_eq!(
            answered.status, 200,
            "case {case:?}: the published kubeconfig must be served the node collection, got \
             {answered:?}"
        );
        let nodes = ready_nodes(&answered);
        if !nodes.is_empty() || Instant::now() >= deadline {
            break nodes;
        }
        std::thread::sleep(STARTED_LOOK);
    };
    assert!(
        !nodes.is_empty(),
        "case {case:?}: the deployed node group's instance must register as a Ready node; the \
         emulator's own log says {}",
        emulator.log()
    );

    // AND A POD ON AN IMAGE UNDER THE DECLARED CACHE RULE'S PREFIX RUNS TO COMPLETION.
    let (status, token_answer) = emulator.rpc(
        "ecr",
        "AmazonEC2ContainerRegistry_V20150921.GetAuthorizationToken",
        "application/x-amz-json-1.1",
        &json!({}),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: GetAuthorizationToken must be served, got {status} with {token_answer}"
    );
    let issued: Value = serde_json::from_str(&token_answer).unwrap_or(Value::Null);
    let registry = issued["authorizationData"][0]["proxyEndpoint"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the token must report a proxyEndpoint, got {token_answer}")
        })
        .strip_prefix("https://")
        .unwrap_or_default()
        .trim_end_matches('/')
        .to_string();
    let image = format!(
        "{registry}/{}/{UPSTREAM_REPOSITORY}:{TAG}",
        row.prefix
    );
    let pod = "cache-pull-started";
    let created = published_answer(
        &published,
        &token,
        case,
        "POST",
        "/api/v1/namespaces/default/pods",
        Some(&json!({
            "metadata": { "name": pod },
            "spec": {
                "restartPolicy": "Never",
                "containers": [{
                    "name": "app",
                    "image": image,
                    "command": ["sh", "-c", "echo pulled-ok"],
                }],
            },
        })),
    );
    assert_eq!(
        created.status, 201,
        "case {case:?}: the pod must be created, got {created:?}"
    );
    let deadline = Instant::now() + STARTED_DEADLINE;
    let concluded = loop {
        let read = k8s_published(
            &published,
            &token,
            case,
            "GET",
            &format!("/api/v1/namespaces/default/pods/{pod}"),
            None,
        );
        let phase = read.body["status"]["phase"].clone();
        if phase == json!("Succeeded") || phase == json!("Failed") || Instant::now() >= deadline {
            break read;
        }
        std::thread::sleep(STARTED_LOOK);
    };
    assert_eq!(
        concluded.body["status"]["phase"],
        json!("Succeeded"),
        "case {case:?}: the pod must run to completion on the node the deploy brought up, got {}",
        concluded.body
    );
    // THE PULL WAS REAL: the kubelet's pull of a reference under the declared rule's prefix
    // resolved to a manifest digest the registry now holds.
    let image_id = concluded.body["status"]["containerStatuses"][0]["imageID"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        image_id.contains("@sha256:"),
        "case {case:?}: the container must report the digest the registry resolved, got \
         {image_id:?}"
    );
}
