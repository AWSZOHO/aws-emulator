// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that deployed an `AWS::ECS::Service` is deleted, and the service the
//! teardown removed is read back through Amazon ECS the instant the stack reports the deletion
//! done.
//!
//! RULE: **a stack resource whose delete the owning service only STARTS is removed when that
//! service's own read reports it in the TERMINAL state its deletion leads to — not when the work
//! the resource was holding has stopped — so a stack that reports `DELETE_COMPLETE` for an
//! `AWS::ECS::Service` has a service `DescribeServices` answers under `services` with status
//! `INACTIVE` and zero counts, and no `failures` entry.**
//!
//! The grounds. `DeleteService` documents the two steps and where they end: "When you delete a
//! service, if there are still running tasks that require cleanup, the service status moves from
//! `ACTIVE` to `DRAINING` ... After all tasks have transitioned to either `STOPPING` or `STOPPED`
//! status, the service status moves from `DRAINING` to `INACTIVE`. Services in the `DRAINING` or
//! `INACTIVE` status can still be viewed with the `DescribeServices` API operation"
//! (`smithy_query(query="operation",operation="DeleteService")`), and `Service$status`'s own
//! values are `ACTIVE`, `DRAINING` and `INACTIVE`. `DRAINING` is therefore the removal still
//! RUNNING and `INACTIVE` is the removal FINISHED, so a stack that reported the resource gone
//! while Amazon ECS still reported it `DRAINING` published a teardown its own client cannot
//! confirm: the identity it deleted reads back mid-removal, and a teardown assertion, a drain
//! monitor or a reconciler comparing desired against actual is told the deletion is still under
//! way by the very service that owns it.
//!
//! Three crates have to agree for that to hold, which is why this suite lives here:
//! CloudFormation drives the walk and decides when each resource is removed, Amazon ECS owns the
//! cluster, the service and the task its scheduler places, and Amazon EC2 owns the network the
//! `awsvpc` task is placed in. Everything goes through the real operations on ONE engine.
//!
//! The rows span what the rule generalises over: how much work the service was holding when the
//! stack deleted it — none at all, one task and two tasks, so a drain with nothing to clean up
//! and a drain that has to stop tasks both end in the same terminal status — and whether the
//! declaration NAMED the service or left CloudFormation to name it, which is what the teardown
//! addresses the delete and the probe by. Each row reads the removed service back in every
//! spelling of its identity, since the two names one service (the cluster by name and by ARN, the
//! service by name and by ARN).
//!
//! Every clock-owed move — the stack's walk, the tasks the scheduler places and the drain the
//! delete starts — is POLLED for until it holds, never slept for, and the deadline is generous: a
//! row asserts that the move HAPPENS, not how fast this host runs.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The ONE percent-encoder and the element/output readers this test crate keeps for awsQuery
// suites (`all/query_wire.rs`: "Nothing new should write another one — call this module").
use crate::query_wire::{form_encode, opt_element, outputs_of};

/// The region every request below is signed for.
const REGION: &str = "us-east-1";

/// The API versions a CloudFormation and an Amazon EC2 request carry.
const CFN_API_VERSION: &str = "2010-05-15";
const EC2_API_VERSION: &str = "2016-11-15";

/// The `X-Amz-Target` prefix of the awsJson service this suite reads the service back through.
const ECS_TARGET_PREFIX: &str = "AmazonEC2ContainerServiceV20141113";

/// The terminal stack statuses a create and a delete reach, and the suffix every status a stack
/// is still working in carries.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";
const IN_PROGRESS: &str = "_IN_PROGRESS";

/// `Service$status`: "The status of the service. The valid values are ACTIVE, DRAINING, or
/// INACTIVE" — the one a live service reports, and the terminal one a deleted service keeps.
const ACTIVE: &str = "ACTIVE";
const INACTIVE: &str = "INACTIVE";

/// The one container of the task definition every row declares.
const CONTAINER: &str = "app";

/// How long a wait for a clock-owed move gives up after, and how often it looks again. Generous
/// on purpose: the deadline is only here so a condition nothing will ever satisfy reads as a
/// failure instead of a hang, and every wait below looks for its CONDITION rather than for a span
/// to pass.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(100);

/// One deployment: how much work its service holds when the stack deletes it, and the names its
/// resources take so two rows never collide in the services that hold them.
struct Row {
    case: &'static str,
    /// The `DesiredCount` the declaration asks for, and so how many tasks the drain has to stop.
    desired: u64,
    stack: &'static str,
    cluster: &'static str,
    family: &'static str,
    /// The `ServiceName` the declaration states, or `None` to leave CloudFormation to name the
    /// service — in which case the teardown addresses it by the name inside the resource's own
    /// physical id.
    service: Option<&'static str>,
}

/// The emulator with the three services that have to agree, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: this router runs with request authentication
/// off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one operation on a service whose model declares awsQuery, answered with its status and
/// XML body.
async fn query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One CloudFormation call that must be served, answered with its XML body.
async fn cloudformation(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) = query(router, "cloudformation", CFN_API_VERSION, action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CloudFormation {action}, got {status} with body \
         {body}"
    );
    body
}

/// One Amazon ECS call that must be served, answered with its parsed body.
async fn ecs(router: &MultiServiceRouter, case: &str, operation: &str, request: &Value) -> Value {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ecs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{ECS_TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization("ecs"))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ECS {operation}, got {status} with {parsed}"
    );
    parsed
}

/// A default subnet of the account's own default VPC, read out of Amazon EC2 itself: the network
/// a deployment that declares none of its own places its `awsvpc` tasks in.
async fn default_subnet(router: &MultiServiceRouter, case: &str) -> String {
    let (status, body) = query(
        router,
        "ec2",
        EC2_API_VERSION,
        "DescribeSubnets",
        &[
            ("Filter.1.Name", "default-for-az"),
            ("Filter.1.Value.1", "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from EC2 DescribeSubnets, got {status} with {body}"
    );
    let subnet = opt_element(&body, "subnetId").unwrap_or_default();
    assert!(
        !subnet.is_empty(),
        "case {case:?}: the account's default VPC must hold a default subnet, got {body}"
    );
    subnet
}

/// The template one row deploys: the cluster, the Fargate task definition and the service on it,
/// with the identities a later read addresses published as outputs.
fn template(row: &Row, subnet: &str) -> String {
    let named = match row.service {
        Some(name) => format!("\n      ServiceName: {name}"),
        None => String::new(),
    };
    format!(
        r#"Resources:
  Cluster:
    Type: AWS::ECS::Cluster
    Properties:
      ClusterName: {cluster}
  Task:
    Type: AWS::ECS::TaskDefinition
    Properties:
      Family: {family}
      Cpu: "256"
      Memory: "512"
      NetworkMode: awsvpc
      RequiresCompatibilities:
        - FARGATE
      ContainerDefinitions:
        - Name: {CONTAINER}
          Image: public.ecr.aws/nginx/nginx:latest
          Essential: true
  Service:
    Type: AWS::ECS::Service
    Properties:{named}
      Cluster: !Ref Cluster
      TaskDefinition: !Ref Task
      DesiredCount: {desired}
      LaunchType: FARGATE
      NetworkConfiguration:
        AwsvpcConfiguration:
          AssignPublicIp: ENABLED
          Subnets:
            - {subnet}
Outputs:
  ClusterArn:
    Value: !GetAtt Cluster.Arn
  ClusterName:
    Value: !Ref Cluster
  ServiceArn:
    Value: !Ref Service
  ServiceName:
    Value: !GetAtt Service.Name
"#,
        cluster = row.cluster,
        family = row.family,
        desired = row.desired,
    )
}

/// The stack as `DescribeStacks` reports it once the operation in flight on it has SETTLED:
/// looked at again until its status is a terminal one, or the deadline passes.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = cloudformation(router, case, "DescribeStacks", &[("StackName", stack)]).await;
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        if !reported.ends_with(IN_PROGRESS) || Instant::now() >= deadline {
            return body;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// One value an output must carry, panicking with the whole map when it does not.
fn output(outputs: &BTreeMap<String, String>, case: &str, key: &str) -> String {
    outputs
        .get(key)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {outputs:?}"))
}

/// The one service `DescribeServices` reports for `service` in `cluster`, and the `failures` the
/// same answer carries.
async fn describe_service(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    service: &str,
) -> (Vec<Value>, Vec<Value>) {
    let answer = ecs(
        router,
        case,
        "DescribeServices",
        &json!({ "cluster": cluster, "services": [service] }),
    )
    .await;
    let described = answer["services"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let failures = answer["failures"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    (described, failures)
}

/// The service's `status` once the scheduler has placed the tasks the declaration asked for: read
/// again until `runningCount` reaches that count, or the deadline passes.
///
/// A row whose declaration asks for no task has its count the moment the stack reports the
/// service created, so the first read already satisfies this.
async fn settled_service(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    service: &str,
    desired: u64,
) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (described, _) = describe_service(router, case, cluster, service).await;
        let reported = described.first().cloned().unwrap_or(Value::Null);
        if reported["runningCount"].as_u64() == Some(desired) || Instant::now() >= deadline {
            return reported;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// Deploy one row's stack, let its service reach the count it declared, delete the stack, and
/// assert the service reads back in its terminal status in every spelling of its identity.
async fn deploy_delete_and_read_back(row: &Row) {
    let case = row.case;
    let router = build_router();
    let subnet = default_subnet(&router, case).await;

    cloudformation(
        &router,
        case,
        "CreateStack",
        &[
            ("StackName", row.stack),
            ("TemplateBody", &template(row, &subnet)),
        ],
    )
    .await;
    let created = settled_stack(&router, case, row.stack).await;
    assert_eq!(
        opt_element(&created, "StackStatus").as_deref(),
        Some(CREATE_COMPLETE),
        "case {case:?}: expected the stack to deploy, got {created}"
    );
    // A deleted stack's NAME resolves to nothing, so the walk of the teardown is read under the
    // stack's own id.
    let stack_id = opt_element(&created, "StackId")
        .unwrap_or_else(|| panic!("case {case:?}: no StackId in {created}"));

    let outputs = outputs_of(&created);
    let cluster_arn = output(&outputs, case, "ClusterArn");
    let cluster_name = output(&outputs, case, "ClusterName");
    let service_arn = output(&outputs, case, "ServiceArn");
    let service_name = output(&outputs, case, "ServiceName");

    // The positive control: while the stack holds it, the service the rows read back is `ACTIVE`
    // and really maintains the tasks its declaration asked for — so what the delete below leaves
    // is the end of a service that was running, not of one that never came up.
    let live = settled_service(&router, case, &cluster_arn, &service_arn, row.desired).await;
    assert_eq!(
        (live["status"].as_str(), live["runningCount"].as_u64()),
        (Some(ACTIVE), Some(row.desired)),
        "case {case:?}: expected the deployed service {ACTIVE} with {} task(s) running, got \
         {live}",
        row.desired
    );

    cloudformation(&router, case, "DeleteStack", &[("StackName", row.stack)]).await;
    let deleted = settled_stack(&router, case, &stack_id).await;
    assert_eq!(
        opt_element(&deleted, "StackStatus").as_deref(),
        Some(DELETE_COMPLETE),
        "case {case:?}: expected the teardown to converge, got {deleted}; the reasons its events \
         recorded were {:?}",
        cloudformation(
            &router,
            case,
            "DescribeStackEvents",
            &[("StackName", stack_id.as_str())],
        )
        .await,
    );

    // THE RULE, in every spelling of the identity the stack published: the removed service is
    // reported under `services` in its terminal status with nothing left running, and never as a
    // failure — the stack reported the resource gone because Amazon ECS says the removal is over.
    let spellings: [(&str, &str, &str); 4] = [
        ("the cluster and the service by ARN", &cluster_arn, &service_arn),
        ("the cluster and the service by name", &cluster_name, &service_name),
        ("the cluster by ARN and the service by name", &cluster_arn, &service_name),
        ("the cluster by name and the service by ARN", &cluster_name, &service_arn),
    ];
    for (spelling, cluster, service) in spellings {
        let case = format!("{case}: {spelling}");
        let (described, failures) = describe_service(&router, &case, cluster, service).await;
        assert!(
            failures.is_empty(),
            "case {case:?}: expected no failures for the deleted service, got {failures:?}"
        );
        assert_eq!(
            described.len(),
            1,
            "case {case:?}: expected exactly one service described, got {described:?}"
        );
        let reported = &described[0];
        assert_eq!(
            reported["serviceArn"].as_str(),
            Some(service_arn.as_str()),
            "case {case:?}: expected the entry to carry the ARN the stack published, got \
             {reported}"
        );
        assert_eq!(
            reported["status"].as_str(),
            Some(INACTIVE),
            "case {case:?}: expected the deleted service to read back {INACTIVE}, got {reported}"
        );
        assert_eq!(
            (
                reported["desiredCount"].as_u64(),
                reported["runningCount"].as_u64(),
                reported["pendingCount"].as_u64(),
            ),
            (Some(0), Some(0), Some(0)),
            "case {case:?}: expected the deleted service to keep no tasks, got {reported}"
        );
    }
}

#[tokio::test]
async fn a_stack_that_deleted_a_service_holding_no_task_leaves_it_inactive() {
    deploy_delete_and_read_back(&Row {
        case: "a declaration asking for no task at all",
        desired: 0,
        stack: "cfn-ecs-inactive-none",
        cluster: "cfninactivenone",
        family: "cfninactivenonetask",
        service: Some("cfn-inactive-none-service"),
    })
    .await;
}

#[tokio::test]
async fn a_stack_that_deleted_a_service_holding_one_task_leaves_it_inactive() {
    deploy_delete_and_read_back(&Row {
        case: "a declaration asking for one task, the service named by CloudFormation",
        desired: 1,
        stack: "cfn-ecs-inactive-one",
        cluster: "cfninactiveone",
        family: "cfninactiveonetask",
        service: None,
    })
    .await;
}

#[tokio::test]
async fn a_stack_that_deleted_a_service_holding_two_tasks_leaves_it_inactive() {
    deploy_delete_and_read_back(&Row {
        case: "a declaration asking for two tasks",
        desired: 2,
        stack: "cfn-ecs-inactive-two",
        cluster: "cfninactivetwo",
        family: "cfninactivetwotask",
        service: Some("cfn-inactive-two-service"),
    })
    .await;
}
