// SPDX-License-Identifier: CC0-1.0

//! A stack that owns an ECS-on-EC2 capacity-provider estate is torn down to the end.
//!
//! The rule under test: **a resource whose delete the owning service only STARTS — leaving a
//! transient state that service's own read reports — is not removed until that read says it is,
//! so the teardown holds the stack's deletion open and asks nothing of what that resource
//! depends on meanwhile.** The deletion then reaches its terminal status, and the stack is gone:
//! `DescribeStacks` of its name refuses with `ValidationError` / `Stack with id <name> does not
//! exist`, and a second `DeleteStack` is a clean no-op.
//!
//! The resource this estate turns on is the cluster's capacity-provider configuration: its
//! delete is `PutClusterCapacityProviders` with nothing associated, which leaves the cluster's
//! `attachmentsStatus` `UPDATE_IN_PROGRESS` — "the available capacity providers for the cluster
//! are updating" — and Amazon ECS refuses every further mutation of that cluster, its own
//! `DeleteCluster` included, while it is in that state. A teardown that reported the
//! configuration removed as its call answered went on to delete the cluster and had that delete
//! refused, so the stack's deletion failed on a resource nothing was wrong with.
//!
//! The same rule on the CREATE side: **a resource whose create the owning service only STARTS —
//! leaving a transient state that service's own read reports — is not created until that read
//! says it is.** That configuration is applied on its own clock whichever resource declares it,
//! so a cluster whose own properties associate the providers is in that very state when
//! `CreateCluster` answers; a stack that reported such a cluster created straight away went on
//! to deploy, be read as complete and then torn down with the update still in flight, and the
//! `DeleteCluster` of its own teardown was refused as "an update already in flight" — the same
//! failure, reached by how fast the host paced the walk rather than by anything being wrong.
//! Both halves are asserted below, for every shape the configuration is declared in.
//!
//! Four crates have to agree for the teardown to converge — CloudFormation drives it, Amazon ECS
//! owns the cluster, the provider, the revision and the service, Amazon EC2 Auto Scaling owns the
//! group the provider binds onto and Amazon EC2 the network underneath — so this leg lives here,
//! where the whole mounted set is reachable.
//!
//! Every wait here is for a CONDITION the emulator's own clock makes true, looked for again until
//! it holds and given up on after a number of LOOKS rather than past an instant ([`looking`]), so
//! nothing in this file sleeps for a span, reads the clock or passes or fails by how fast the
//! host runs.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The ONE percent-encoder and element readers this test crate keeps for awsQuery suites
// (`all/query_wire.rs`: "Nothing new should write another one — call this module").
use crate::query_wire::{elements, form_encode, members_of, opt_element, outputs_of};

/// The Region every request here is signed for, and so the Region every resource below belongs
/// to.
const REGION: &str = "us-east-1";

/// The `X-Amz-Target` prefix Amazon ECS's model fixes (service shape
/// `AmazonEC2ContainerServiceV20141113`), whose `sigv4Name` is `ecs`. It speaks awsJson1.1.
const ECS_TARGET_PREFIX: &str = "AmazonEC2ContainerServiceV20141113";

/// How long a wait of this suite leaves between one look and the next: short enough that the
/// wait is the condition's own, long enough not to spin.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(100);

/// How many times one wait of this suite LOOKS for its condition before giving up.
///
/// The bound is on LOOKS, not on elapsed time. Every span waited out here is one the emulator's
/// own clock owes — a stack status that falls due, an owning service reporting a resource ready
/// or gone — and each look sleeps [`LOOK_AGAIN_AFTER`] before the next, so a handful of looks
/// covers those spans on any host while a slow or loaded one simply takes longer over the same
/// number of looks instead of failing the test. Generously past what those spans need, so this
/// bounds only a condition that cannot arrive. What each case asserts is the CONDITION, never
/// how long it took.
const SETTLE_LOOKS: usize = 900;

/// The status Amazon ECS reports a cluster, a provider, a service and a revision it still holds
/// LIVE in — what none of this estate's resources may be reported in once the stack is gone.
const ECS_ACTIVE: &str = "ACTIVE";

/// The status Amazon ECS reports a deregistered task-definition revision in
/// (`TaskDefinition$status`), which is what a stack delete leaves one in rather than removing it.
const ECS_INACTIVE: &str = "INACTIVE";

/// The emulator with the services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here; the in-process callback CloudFormation makes signs its request either way (the
/// credential scope is what routes it).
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
    // Amazon EC2 Auto Scaling owns the group a capacity provider binds onto, and Amazon EC2 the
    // launch template it launches from and the network it launches into: the stack really creates
    // all of them, so each owning service is mounted beside CloudFormation or those resources'
    // creates are refused and the stack never reaches the teardown this suite is about.
    router.register_service(
        service_com_amazonaws_autoscaling_autoscaling_2011_01_01::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: this router runs with request authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one operation over an awsQuery wire: the form-encoded body an AWS SDK sends, answered
/// with the HTTP status and the XML body.
async fn form_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in params {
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

/// One CloudFormation call.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    form_call(router, "cloudformation", "2010-05-15", action, params).await
}

/// Call one Amazon ECS operation over its awsJson1_1 wire.
async fn ecs(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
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
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// Look again until `look` answers the value the wait is for, or `looks` looks have gone by —
/// answering what the LAST look saw when it gives up.
///
/// Every wait of this suite goes through here, and the bound it takes is a NUMBER OF LOOKS
/// ([`SETTLE_LOOKS`]): nothing here reads the clock, so what is waited for is the condition the
/// emulator's own clock makes true and a host that runs that work slowly takes longer over the
/// same looks rather than failing. Exactly `looks` calls are made to `look`, one
/// [`LOOK_AGAIN_AFTER`] apart.
async fn looking<T, F, Fut>(looks: usize, mut look: F) -> Result<T, String>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, String>>,
{
    let mut last = String::new();
    for look_number in 0..looks {
        if look_number > 0 {
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        }
        match look().await {
            Ok(found) => return Ok(found),
            Err(seen) => last = seen,
        }
    }
    Err(last)
}

/// Read a stack until it reports a status that is no longer in progress — answering the HTTP
/// status and the body of that last read, so a stack that is GONE (a refusal) is an answer like
/// any other. The bound on the looks is only here so a failure is a failure rather than a hang.
async fn poll_to_terminal(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> (u16, String) {
    let answered = looking(SETTLE_LOOKS, || async {
        let (status, body) = cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        let settled = status != 200
            || !opt_element(&body, "StackStatus")
                .unwrap_or_default()
                .ends_with("_IN_PROGRESS");
        match settled {
            true => Ok((status, body)),
            false => Err(format!("{status} {body}")),
        }
    })
    .await;
    match answered {
        Ok(settled) => settled,
        Err(last) => panic!(
            "case {case:?}: looked {SETTLE_LOOKS} times for {stack} to settle, last read {last}; \
             events {:?}",
            events_of(router, stack).await,
        ),
    }
}

/// Every event the stack recorded, as `(logical id, resource status, reason)` — read from the
/// member that carries all three, so no event's reason is paired with another's id.
async fn events_of(router: &MultiServiceRouter, stack: &str) -> Vec<(String, String, String)> {
    let (_, body) = cloudformation(router, "DescribeStackEvents", &[("StackName", stack)]).await;
    members_of(&body)
        .into_iter()
        .filter_map(|member| {
            let status = elements(member, "ResourceStatus").into_iter().next()?;
            let id = elements(member, "LogicalResourceId").into_iter().next()?;
            let reason = elements(member, "ResourceStatusReason")
                .into_iter()
                .next()
                .unwrap_or_default();
            Some((id, status, reason))
        })
        .collect()
}

/// The status Amazon ECS reports for one entry of a read that answers a list under `listed` and
/// the misses under `failures`, and `None` where that read reports no such resource at all.
fn reported_status(answer: &Value, listed: &str) -> Option<String> {
    answer[listed]
        .as_array()
        .and_then(|entries| entries.first())
        .and_then(|entry| entry["status"].as_str())
        .map(str::to_string)
}

/// `Cluster$attachmentsStatus` while the cluster's capacity-provider configuration is still
/// being applied — the member's doc: "UPDATE_IN_PROGRESS: The available capacity providers for
/// the cluster are updating" — which is the state Amazon ECS refuses every further mutation of
/// that cluster in, its own `DeleteCluster` included.
const ATTACHMENTS_UPDATE_IN_PROGRESS: &str = "UPDATE_IN_PROGRESS";

/// How Amazon ECS reports the cluster `cluster`'s capacity-provider configuration right now:
/// `Cluster$attachmentsStatus`, which `DescribeClusters` reports only for a read that ASKS for
/// the cluster's attachments (`ClusterField$ATTACHMENTS`), and `None` for a cluster it reports
/// no such status for at all.
async fn attachments_status(router: &MultiServiceRouter, cluster: &str) -> Option<String> {
    let (_, answered) = ecs(
        router,
        "DescribeClusters",
        &json!({ "clusters": [cluster], "include": ["ATTACHMENTS"] }),
    )
    .await;
    answered["clusters"]
        .as_array()
        .and_then(|entries| entries.first())
        .and_then(|entry| entry["attachmentsStatus"].as_str())
        .map(str::to_string)
}

/// One row of the table: the shape the estate's capacity-provider configuration takes.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The number of Auto Scaling groups and capacity providers the estate declares, which is
    /// how many providers the cluster's configuration associates.
    providers: usize,
    /// Whether the configuration also declares a `DefaultCapacityProviderStrategy` over them.
    default_strategy: bool,
    /// Whether the configuration is its own `AWS::ECS::ClusterCapacityProviderAssociations`
    /// resource; otherwise the `AWS::ECS::Cluster` declares the providers itself.
    own_resource: bool,
}

/// The template one row deploys: the VPC, subnet and security group the fleet runs in, one Auto
/// Scaling group and one `AWS::ECS::CapacityProvider` per declared provider, the ECS cluster, its
/// capacity-provider configuration, a task definition and a service of desired count 0 on it.
fn template(row: &Row) -> String {
    let mut resources = json!({
        "Vpc": {
            "Type": "AWS::EC2::VPC",
            "Properties": { "CidrBlock": "10.83.0.0/16" },
        },
        "Subnet": {
            "Type": "AWS::EC2::Subnet",
            "Properties": {
                "VpcId": { "Ref": "Vpc" },
                "CidrBlock": "10.83.1.0/24",
                "AvailabilityZone": "us-east-1a",
            },
        },
        "SecurityGroup": {
            "Type": "AWS::EC2::SecurityGroup",
            "Properties": {
                "GroupDescription": "the group the estate instances run in",
                "VpcId": { "Ref": "Vpc" },
            },
        },
        "LaunchTemplate": {
            "Type": "AWS::EC2::LaunchTemplate",
            "Properties": {
                "LaunchTemplateData": {
                    "ImageId": "ami-00000000000000001",
                    "InstanceType": "t3.micro",
                    "SecurityGroupIds": [{ "Ref": "SecurityGroup" }],
                },
            },
        },
        "TaskDefinition": {
            "Type": "AWS::ECS::TaskDefinition",
            "Properties": {
                "Family": format!("{}-app", row.stack),
                "NetworkMode": "bridge",
                "RequiresCompatibilities": ["EC2"],
                "ContainerDefinitions": [{
                    // A tag the estate's repository does not hold, which is the deployed fault
                    // the recorded estate carries: it changes nothing about the teardown.
                    "Image": "000000000000.dkr.ecr.us-east-1.amazonaws.com/app:absent",
                    "Name": "app",
                    "Essential": true,
                    "Cpu": 128,
                    "Memory": 256,
                }],
            },
        },
        "Service": {
            "Type": "AWS::ECS::Service",
            "Properties": {
                "Cluster": { "Ref": "Cluster" },
                "TaskDefinition": { "Ref": "TaskDefinition" },
                "DesiredCount": 0,
                "LaunchType": "EC2",
            },
        },
    });
    let members = resources
        .as_object_mut()
        .expect("the resources are an object");
    let mut provider_names: Vec<Value> = Vec::new();
    for index in 1..=row.providers {
        let group = format!("Asg{index}");
        let provider = format!("CapacityProvider{index}");
        members.insert(
            group.clone(),
            json!({
                "Type": "AWS::AutoScaling::AutoScalingGroup",
                "Properties": {
                    "MinSize": "0",
                    "MaxSize": "2",
                    "DesiredCapacity": "0",
                    "NewInstancesProtectedFromScaleIn": true,
                    "VPCZoneIdentifier": [{ "Ref": "Subnet" }],
                    "LaunchTemplate": {
                        "LaunchTemplateId": { "Ref": "LaunchTemplate" },
                        "Version": { "Fn::GetAtt": ["LaunchTemplate", "LatestVersionNumber"] },
                    },
                },
            }),
        );
        members.insert(
            provider.clone(),
            json!({
                "Type": "AWS::ECS::CapacityProvider",
                "Properties": {
                    "AutoScalingGroupProvider": {
                        "AutoScalingGroupArn": { "Ref": group },
                        "ManagedScaling": { "Status": "ENABLED", "TargetCapacity": 100 },
                        "ManagedTerminationProtection": "ENABLED",
                    },
                },
            }),
        );
        provider_names.push(json!({ "Ref": provider }));
    }
    let strategy: Vec<Value> = match row.default_strategy {
        true => provider_names
            .iter()
            .map(|provider| json!({ "CapacityProvider": provider, "Weight": 1, "Base": 0 }))
            .collect(),
        false => Vec::new(),
    };
    match row.own_resource {
        true => {
            members.insert(
                "Cluster".to_string(),
                json!({ "Type": "AWS::ECS::Cluster", "Properties": {} }),
            );
            members.insert(
                "ClusterProviders".to_string(),
                json!({
                    "Type": "AWS::ECS::ClusterCapacityProviderAssociations",
                    "Properties": {
                        "Cluster": { "Ref": "Cluster" },
                        "CapacityProviders": provider_names,
                        "DefaultCapacityProviderStrategy": strategy,
                    },
                }),
            );
        }
        false => {
            members.insert(
                "Cluster".to_string(),
                json!({
                    "Type": "AWS::ECS::Cluster",
                    "Properties": {
                        "CapacityProviders": provider_names,
                        "DefaultCapacityProviderStrategy": strategy,
                    },
                }),
            );
        }
    }
    json!({
        "Resources": resources,
        "Outputs": {
            "ClusterName": { "Value": { "Ref": "Cluster" } },
            "ServiceName": { "Value": { "Fn::GetAtt": ["Service", "Name"] } },
            "TaskDefinitionArn": { "Value": { "Ref": "TaskDefinition" } },
            "CapacityProviderName": { "Value": { "Ref": "CapacityProvider1" } },
        },
    })
    .to_string()
}

#[tokio::test]
async fn an_ecs_on_ec2_estates_teardown_reaches_its_end() {
    // The shapes the cluster's capacity-provider configuration is declared in: its own resource
    // or the cluster's own properties, over one provider or two, with and without a default
    // strategy over them. Every row's teardown has to converge and leave nothing of the estate
    // behind.
    let rows: &[Row] = &[
        Row {
            case: "the configuration as its own resource, one provider, no default strategy",
            stack: "nrt-estate-one",
            providers: 1,
            default_strategy: false,
            own_resource: true,
        },
        Row {
            case: "the configuration as its own resource, one provider and a default strategy",
            stack: "nrt-estate-defaulted",
            providers: 1,
            default_strategy: true,
            own_resource: true,
        },
        Row {
            case: "the configuration as its own resource, two providers",
            stack: "nrt-estate-two",
            providers: 2,
            default_strategy: true,
            own_resource: true,
        },
        Row {
            case: "the providers declared on the cluster itself",
            stack: "nrt-estate-on-cluster",
            providers: 1,
            default_strategy: false,
            own_resource: false,
        },
        Row {
            case: "two providers and a default strategy declared on the cluster itself",
            stack: "nrt-estate-on-cluster-two",
            providers: 2,
            default_strategy: true,
            own_resource: false,
        },
    ];

    for row in rows {
        let case = row.case;
        let router = build_router();
        let (status, body) = cloudformation(
            &router,
            "CreateStack",
            &[
                ("StackName", row.stack),
                ("TemplateBody", &template(row)),
                ("Capabilities.member.1", "CAPABILITY_IAM"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
        );
        let (_, described) = poll_to_terminal(&router, case, row.stack).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the estate to deploy, events {:?}",
            events_of(&router, row.stack).await,
        );
        // The stack's OWN id, which is what a DELETED stack is still read under: its name is
        // gone from the live set once the deletion completes, so the records of the teardown are
        // reached by the id.
        let stack_id = opt_element(&described, "StackId")
            .unwrap_or_else(|| panic!("case {case:?}: no StackId in {described}"));
        let outputs = outputs_of(&described);
        let cluster = outputs
            .get("ClusterName")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no ClusterName output in {described}"));
        let service = outputs
            .get("ServiceName")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no ServiceName output in {described}"));
        let revision = outputs
            .get("TaskDefinitionArn")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no TaskDefinitionArn output in {described}"));
        let provider = outputs
            .get("CapacityProviderName")
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: no CapacityProviderName output in {described}")
            });

        // THE RULE on the CREATE side: a resource whose create leaves the service that owns it
        // reporting a transient state — one that service refuses every further mutation of the
        // resource in — is not reported created until that service's own read says the state is
        // over. The estate's cluster is created WITH a capacity-provider configuration wherever
        // the declaration puts it, and Amazon ECS applies that configuration on its own clock
        // (`Cluster$attachmentsStatus` `UPDATE_IN_PROGRESS`, in which "cluster attachments must
        // be in UPDATE_COMPLETE or UPDATE_FAILED state before they can be updated"), so a stack
        // that reports the estate deployed has it applied and nothing of that cluster is refused
        // as an update already in flight — which is what the teardown below then asks of it.
        let applied = attachments_status(&router, &cluster).await;
        assert_ne!(
            applied.as_deref(),
            Some(ATTACHMENTS_UPDATE_IN_PROGRESS),
            "case {case:?}: expected the deployed cluster {cluster} to have its \
             capacity-provider configuration applied, got attachmentsStatus {applied:?}"
        );

        let (status, body) =
            cloudformation(&router, "DeleteStack", &[("StackName", row.stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {body}"
        );

        // THE RULE: the deletion reaches its end. Nothing of this estate is a resource an owning
        // service refuses to delete, so the stack settles in DELETE_COMPLETE and no event reports
        // a failed deletion — the configuration being applied is a resource still being REMOVED,
        // not one that could not be.
        let (status, settled) = poll_to_terminal(&router, case, &stack_id).await;
        let events = events_of(&router, &stack_id).await;
        assert!(
            !events
                .iter()
                .any(|(_, status, _)| status.ends_with("_FAILED")),
            "case {case:?}: expected no failed deletion, events {events:?}"
        );
        assert_eq!(
            (status, opt_element(&settled, "StackStatus").as_deref()),
            (200, Some("DELETE_COMPLETE")),
            "case {case:?}: expected the teardown to converge, got {status} {settled}; \
             events {events:?}"
        );

        // ...and the stack is GONE: a read of its NAME is refused, naming the stack the request
        // asked for.
        let (status, gone) =
            cloudformation(&router, "DescribeStacks", &[("StackName", row.stack)]).await;
        assert_eq!(
            (status, opt_element(&gone, "Code").as_deref()),
            (400, Some("ValidationError")),
            "case {case:?}: expected the deleted stack's name to resolve to nothing, got \
             {status} {gone}"
        );
        assert!(
            gone.contains(&format!("Stack with id {} does not exist", row.stack)),
            "case {case:?}: expected the refusal to name the stack, got {gone}"
        );

        // A second delete of the same name is a clean no-op: the request asks for the state the
        // service is already in.
        let (status, body) =
            cloudformation(&router, "DeleteStack", &[("StackName", row.stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the second DeleteStack to be a no-op, got {status} {body}"
        );

        // ...and the estate is really gone from the service that owned each resource: the cluster
        // and the service no longer live, the provider deleted, and the revision DEREGISTERED
        // rather than removed ("INACTIVE" is the status `DeregisterTaskDefinition` leaves one in).
        let (_, clusters) = ecs(&router, "DescribeClusters", &json!({"clusters": [&cluster]})).await;
        assert_ne!(
            reported_status(&clusters, "clusters").as_deref(),
            Some(ECS_ACTIVE),
            "case {case:?}: expected the cluster {cluster} to be gone, got {clusters}"
        );
        let (_, services) = ecs(
            &router,
            "DescribeServices",
            &json!({"cluster": &cluster, "services": [&service]}),
        )
        .await;
        assert_ne!(
            reported_status(&services, "services").as_deref(),
            Some(ECS_ACTIVE),
            "case {case:?}: expected the service {service} to be gone, got {services}"
        );
        let (_, providers) = ecs(
            &router,
            "DescribeCapacityProviders",
            &json!({"capacityProviders": [&provider]}),
        )
        .await;
        assert_ne!(
            reported_status(&providers, "capacityProviders").as_deref(),
            Some(ECS_ACTIVE),
            "case {case:?}: expected the provider {provider} to be gone, got {providers}"
        );
        let (_, definition) = ecs(
            &router,
            "DescribeTaskDefinition",
            &json!({"taskDefinition": &revision}),
        )
        .await;
        assert_eq!(
            definition["taskDefinition"]["status"].as_str(),
            Some(ECS_INACTIVE),
            "case {case:?}: expected the revision {revision} deregistered, got {definition}"
        );
    }
}

/// RULE: a wait of this suite ends on the CONDITION it is waiting for and gives up after a
/// NUMBER OF LOOKS, never after a span of the wall clock — so what it waits out is the work the
/// emulator's own clock owes, and a host that runs that work slowly takes longer over the same
/// looks instead of failing.
#[tokio::test]
async fn a_wait_of_this_suite_is_bounded_by_looks_and_never_by_the_clock() {
    // (case, the look the condition first holds on, the bound in looks). A condition that never
    // holds is one no look of any bound finds.
    let rows: &[(&str, usize, usize)] = &[
        ("a condition that already holds, under a bound of one look", 1, 1),
        ("a condition that already holds, under a wider bound", 1, 6),
        ("a condition the clock makes true a few looks in", 3, 6),
        ("a condition that holds on the very last look of the bound", 4, 4),
        ("a condition that never holds", usize::MAX, 3),
    ];
    for (case, holds_on, bound) in rows {
        let looked = std::cell::Cell::new(0_usize);
        let answered = looking(*bound, || async {
            looked.set(looked.get() + 1);
            match looked.get() >= *holds_on {
                true => Ok(looked.get()),
                false => Err(format!("look {} of {bound}", looked.get())),
            }
        })
        .await;
        // The wait ends the moment the condition holds, and otherwise after exactly the looks
        // the bound allows — the only thing that bounds it.
        let expected_looks = (*holds_on).min(*bound);
        assert_eq!(
            looked.get(),
            expected_looks,
            "case {case:?}: expected {expected_looks} looks, got {}",
            looked.get()
        );
        match holds_on <= bound {
            true => assert_eq!(
                answered,
                Ok(*holds_on),
                "case {case:?}: expected the wait to answer the condition's own look \
                 {holds_on}, got {answered:?}"
            ),
            false => assert_eq!(
                answered,
                Err(format!("look {bound} of {bound}")),
                "case {case:?}: expected the give-up to carry what the last look saw, got \
                 {answered:?}"
            ),
        }
    }
}
