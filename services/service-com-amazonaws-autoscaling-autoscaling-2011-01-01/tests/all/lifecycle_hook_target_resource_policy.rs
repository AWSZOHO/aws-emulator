// SPDX-License-Identifier: CC0-1.0

//! The notification TARGET's own resource policy decides the test publish beside the hook's role.
//!
//! The RULE under test: `PutLifecycleHook` publishes an `autoscaling:TEST_NOTIFICATION` message to
//! the target as part of the call — "when you specify a notification target, Amazon EC2 Auto
//! Scaling sends it a test message"
//! (`smithy_query(query="doc",shape="PutLifecycleHookType",member="NotificationTargetARN")`) —
//! under "the ARN of the IAM role that allows the Auto Scaling group to publish to the specified
//! notification target" (same shape, `RoleARN`). Such a publish is authorized the ordinary IAM
//! way, by the documents in force on the ROLE *and* by the policy the TARGET itself carries, and
//! an explicit `Deny` in either refuses it whatever the other allows. So a hook whose target's own
//! policy denies that role the publish is refused — HTTP 400 `ValidationError`, the
//! publish-failure sentence naming the target and the role, and NO hook stored — and the
//! identical call is served once the denying statement is taken off.
//!
//! Why it matters: the refusal is what tells a mis-permissioned hook from a working one at
//! configuration time. A hook accepted against a target that denies it delivers nothing when an
//! instance is held hours later, and the negative case is indistinguishable from the positive one.
//!
//! The rows span what the rule generalises over: which service owns the target (an Amazon SQS
//! queue, an Amazon SNS topic), what the document states (a deny of this publish, a deny naming
//! every principal, an allow of it, a deny naming another role, a deny of another action, no
//! document at all) and which principal spelling it names. Every row's role is granted the publish
//! on every resource by its own inline policy, so no row's outcome can come from a withheld
//! permission — `lifecycle_hook_notification_target_test_message.rs` pins that half of the pair.
//!
//! IAM, Amazon SQS and Amazon SNS are mounted BESIDE Auto Scaling and Amazon EC2 on the SAME
//! engine, so the document each row is judged against is the one the target's own service holds.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;
use service_com_amazonaws_ec2_amazonec2 as ec2_service;
use service_com_amazonaws_iam_awsidentitymanagementv20100508 as iam_service;

use crate::lifecycle_hooks::{create_group, described_hooks, put_hook};
use crate::support::{
    form_encode, iam_query, json_rpc, new_engine, p, seed_launch_templates, tag_value, REGION,
};

/// The launch template every group here is created from — the name the hook harness's own group
/// create names, seeded in the account's Amazon EC2 store.
const TEMPLATE: &str = "lt-1";

/// The transition every hook here is put for, spelled out rather than imported from the crate so a
/// wrong constant in the implementation cannot make a row pass.
const TRANSITION: &str = "autoscaling:EC2_INSTANCE_LAUNCHING";

/// The API version an Amazon SNS awsQuery client sends.
const SNS_API_VERSION: &str = "2010-03-31";

/// The whole message a request whose target would not take the test publish is refused with:
/// fixed text around the TWO ARNs the request carried. Spelled out here rather than taken from the
/// crate, so the assertion does not take the handler's own word for the sentence.
fn unable_to_publish_message(target_arn: &str, role_arn: &str) -> String {
    format!(
        "Unable to publish test message to notification target {target_arn} using IAM role \
         {role_arn}. Please check your target and role configuration and try to put lifecycle \
         hook again."
    )
}

/// One emulator: Auto Scaling, Amazon EC2, IAM, Amazon SQS and Amazon SNS over ONE shared engine.
fn emulator() -> MultiServiceRouter {
    let engine = new_engine();
    seed_launch_templates(&engine, &[TEMPLATE]);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(autoscaling::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(ec2_service::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(iam_service::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router
}

/// One Amazon SQS call over its own wire, which must succeed.
async fn sqs(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, parsed) = json_rpc(router, "sqs", "AmazonSQS", "1.0", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: SQS {operation} expected 200, got {status}: {parsed}"
    );
    parsed
}

/// One awsQuery form call against Amazon SNS, which must succeed.
async fn sns(router: &MultiServiceRouter, case: &str, action: &str, params: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version={SNS_API_VERSION}");
    for (key, value) in params {
        body.push('&');
        body.push_str(key);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sns.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/sns/aws4_request, \
                 SignedHeaders=host, Signature=abc"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: SNS {action} expected 200, got {status}: {text}"
    );
    text
}

/// One queue of this emulator: its URL and its ARN, both as Amazon SQS reports them.
#[derive(Debug, Clone)]
struct Queue {
    url: String,
    arn: String,
}

/// Create the queue `name` through Amazon SQS's own wire.
async fn given_queue(router: &MultiServiceRouter, case: &str, name: &str) -> Queue {
    let created = sqs(router, case, "CreateQueue", json!({ "QueueName": name })).await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {created}"))
        .to_string();
    let reported = sqs(
        router,
        case,
        "GetQueueAttributes",
        json!({ "QueueUrl": url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let arn = reported["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn in {reported}"))
        .to_string();
    Queue { url, arn }
}

/// Write `policy` as the queue's `Policy` attribute, or clear it when `policy` is empty.
async fn set_queue_policy(router: &MultiServiceRouter, case: &str, queue: &Queue, policy: &str) {
    sqs(
        router,
        case,
        "SetQueueAttributes",
        json!({ "QueueUrl": queue.url.clone(), "Attributes": { "Policy": policy } }),
    )
    .await;
}

/// Create the IAM role `role_name`, trusted by this service's principal and carrying one inline
/// policy that ALLOWS both publish actions on every resource — so no row below can be refused for
/// a withheld permission. Answers the ARN IAM itself reports for it.
async fn given_permitted_role(router: &MultiServiceRouter, case: &str, role_name: &str) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "autoscaling.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, body) = iam_query(
        router,
        "CreateRole",
        &[
            p("RoleName", role_name),
            p("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: creating the role {role_name:?} expected 200, got {status}: {body}"
    );
    let arn = tag_value(&body, "Arn");
    assert!(
        !arn.is_empty(),
        "case {case:?}: CreateRole must report the role's ARN, got {body}"
    );
    // "Actions defined by Amazon SQS" / "Actions defined by Amazon SNS" (IAM Service Authorization
    // Reference): the actions a delivery to a queue and to a topic perform.
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["sqs:SendMessage", "sns:Publish"],
            "Resource": "*",
        }],
    })
    .to_string();
    let (status, body) = iam_query(
        router,
        "PutRolePolicy",
        &[
            p("RoleName", role_name),
            p("PolicyName", "publish"),
            p("PolicyDocument", document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: storing the inline policy of {role_name:?} expected 200, got {status}: \
         {body}"
    );
    arn
}

/// One statement of a resource policy: `effect` on `action` for `principal`, over `resource`.
fn document(effect: &str, principal: &str, action: &str, resource: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "one",
            "Effect": effect,
            "Principal": { "AWS": principal },
            "Action": action,
            "Resource": resource,
        }],
    })
    .to_string()
}

/// The `NotificationTargetARN` the group's own reader reports for `hook`, and `None` when it
/// reports no such hook at all.
async fn stored_target(router: &MultiServiceRouter, group: &str, hook: &str) -> Option<String> {
    described_hooks(router, group, &[hook])
        .await
        .first()
        .map(|reported| reported.notification_target_arn.clone())
}

/// Which principal a row's statement names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Named {
    /// The role the hook stands with.
    TheRole,
    /// Every principal.
    Everyone,
    /// Another role of the same account.
    AnotherRole,
}

/// Which service owns the target a row names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    Queue,
    Topic,
}

/// One row: the target's owner, the statement its policy carries, and whether the put must be
/// refused.
struct Row {
    case: &'static str,
    owner: Owner,
    /// `None` for a target carrying no document at all.
    statement: Option<(&'static str, Named, &'static str)>,
    refused: bool,
}

/// The rows, spanning the owning service, the effect, the principal and the action.
const ROWS: &[Row] = &[
    Row {
        case: "a queue whose policy denies this role the publish",
        owner: Owner::Queue,
        statement: Some(("Deny", Named::TheRole, "sqs:SendMessage")),
        refused: true,
    },
    Row {
        case: "a queue whose policy denies the publish to every principal",
        owner: Owner::Queue,
        statement: Some(("Deny", Named::Everyone, "sqs:SendMessage")),
        refused: true,
    },
    Row {
        case: "a queue whose policy allows this role the publish",
        owner: Owner::Queue,
        statement: Some(("Allow", Named::TheRole, "sqs:SendMessage")),
        refused: false,
    },
    Row {
        case: "a queue whose policy denies the publish to another role",
        owner: Owner::Queue,
        statement: Some(("Deny", Named::AnotherRole, "sqs:SendMessage")),
        refused: false,
    },
    Row {
        case: "a queue whose policy denies this role another action",
        owner: Owner::Queue,
        statement: Some(("Deny", Named::TheRole, "sqs:DeleteMessage")),
        refused: false,
    },
    Row {
        case: "a queue carrying no policy at all",
        owner: Owner::Queue,
        statement: None,
        refused: false,
    },
    Row {
        case: "a topic whose policy denies this role the publish",
        owner: Owner::Topic,
        statement: Some(("Deny", Named::TheRole, "sns:Publish")),
        refused: true,
    },
    Row {
        case: "a topic whose policy allows this role the publish",
        owner: Owner::Topic,
        statement: Some(("Allow", Named::TheRole, "sns:Publish")),
        refused: false,
    },
];

/// RULE: a put naming a notification target is refused exactly when the target's OWN policy denies
/// the hook's role that publish, whatever the role's own permissions allow — and no hook is stored
/// for it.
#[tokio::test]
async fn a_target_whose_policy_denies_the_role_refuses_the_hook() {
    let router = emulator();
    let group = "hook-target-policy-group";
    create_group(&router, group).await;
    let role = given_permitted_role(&router, "the role every row stands with", "hook-policy-role")
        .await;
    // A second role that really exists: a document may only name a principal the account holds,
    // which is what the target's own service checks when the policy is written.
    let another_role = given_permitted_role(
        &router,
        "the other role a row's statement names",
        "hook-policy-other-role",
    )
    .await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let target = match row.owner {
            Owner::Queue => {
                let queue =
                    given_queue(&router, case, &format!("hook-policy-q-{index}")).await;
                if let Some((effect, named, action)) = row.statement {
                    let principal = match named {
                        Named::TheRole => role.clone(),
                        Named::Everyone => "*".to_string(),
                        Named::AnotherRole => another_role.clone(),
                    };
                    let policy = document(effect, &principal, action, &queue.arn);
                    set_queue_policy(&router, case, &queue, &policy).await;
                }
                queue.arn
            }
            Owner::Topic => {
                let created = sns(
                    &router,
                    case,
                    "CreateTopic",
                    &[("Name", &format!("hook-policy-t-{index}"))],
                )
                .await;
                let arn = tag_value(&created, "TopicArn");
                assert!(
                    !arn.is_empty(),
                    "case {case:?}: CreateTopic must report the topic's ARN, got {created}"
                );
                if let Some((effect, named, action)) = row.statement {
                    let principal = match named {
                        Named::TheRole => role.clone(),
                        Named::Everyone => "*".to_string(),
                        Named::AnotherRole => another_role.clone(),
                    };
                    let policy = document(effect, &principal, action, &arn);
                    sns(
                        &router,
                        case,
                        "SetTopicAttributes",
                        &[
                            ("TopicArn", &arn),
                            ("AttributeName", "Policy"),
                            ("AttributeValue", &policy),
                        ],
                    )
                    .await;
                }
                arn
            }
        };

        let hook = format!("hook-{index}");
        let (status, code, message) = put_hook(
            &router,
            group,
            &hook,
            &[
                p("LifecycleTransition", TRANSITION),
                p("NotificationTargetARN", target.clone()),
                p("RoleARN", role.clone()),
            ],
        )
        .await;
        let stored = stored_target(&router, group, &hook).await;
        if row.refused {
            assert_eq!(
                (status, code.as_str()),
                (400, "ValidationError"),
                "case {case:?}: expected a 400 ValidationError for {target:?}, got {status} \
                 {code:?}: {message:?}"
            );
            assert_eq!(
                message,
                unable_to_publish_message(&target, &role),
                "case {case:?}: expected the publish-failure sentence, got {message:?}"
            );
            assert_eq!(
                stored, None,
                "case {case:?}: a refused put must store no hook, got {stored:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 for {target:?}, got {status} {code:?}: {message:?}"
            );
            assert_eq!(
                stored,
                Some(target.clone()),
                "case {case:?}: the stored hook must carry the target the put named, got {stored:?}"
            );
        }
    }
}

/// RULE: the refusal stands on the DOCUMENT in force, so the identical call is served once the
/// denying statement is taken off the target — and refused again when it is put back.
#[tokio::test]
async fn the_identical_call_is_served_once_the_deny_is_removed() {
    let router = emulator();
    let group = "hook-target-policy-removal-group";
    create_group(&router, group).await;
    let case = "a queue whose policy denies the role";
    let queue = given_queue(&router, case, "hook-policy-removal-q").await;
    let role = given_permitted_role(&router, case, "hook-policy-removal-role").await;
    let denying = document("Deny", &role, "sqs:SendMessage", &queue.arn);
    set_queue_policy(&router, case, &queue, &denying).await;

    let hook = "gated";
    let members = [
        p("LifecycleTransition", TRANSITION),
        p("NotificationTargetARN", queue.arn.clone()),
        p("RoleARN", role.clone()),
    ];
    let (status, code, message) = put_hook(&router, group, hook, &members).await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationError"),
        "case {case:?}: expected a 400 ValidationError, got {status} {code:?}: {message:?}"
    );
    assert_eq!(
        message,
        unable_to_publish_message(&queue.arn, &role),
        "case {case:?}: expected the publish-failure sentence, got {message:?}"
    );
    assert_eq!(
        stored_target(&router, group, hook).await,
        None,
        "case {case:?}: a refused put must store no hook"
    );

    // The denying statement removed: the identical call is served and the hook is listed.
    let case = "the same queue once the denying statement is removed";
    set_queue_policy(&router, case, &queue, "").await;
    let (status, code, message) = put_hook(&router, group, hook, &members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200, got {status} {code:?}: {message:?}"
    );
    assert_eq!(
        stored_target(&router, group, hook).await,
        Some(queue.arn.clone()),
        "case {case:?}: the hook must be listed once the deny is gone"
    );

    // And put back: the next call of the same pair is refused again, the stored hook standing.
    let case = "the deny written again";
    set_queue_policy(&router, case, &queue, &denying).await;
    let (status, code, message) = put_hook(&router, group, hook, &members).await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationError"),
        "case {case:?}: expected a 400 ValidationError, got {status} {code:?}: {message:?}"
    );
    assert_eq!(
        stored_target(&router, group, hook).await,
        Some(queue.arn.clone()),
        "case {case:?}: a refused update must leave the stored hook alone"
    );
}
