// SPDX-License-Identifier: CC0-1.0

//! A lifecycle hook's notification TARGET is proved against its own ENCRYPTION as the hook is
//! put: a target that seals what it receives under a customer managed key takes the test message
//! only where the authorities over that key let the hook's role have one sealed.
//!
//! The RULE under test, in one sentence: a `PutLifecycleHook` that names a notification target
//! publishes the `autoscaling:TEST_NOTIFICATION` message to it under the hook's role — "the ARN
//! of the IAM role that allows the Auto Scaling group to publish to the specified notification
//! target. Valid only if the notification target is an Amazon SNS topic or an Amazon SQS queue"
//! (`smithy_query(query="doc",shape="PutLifecycleHookType",member="RoleARN")`) — and a target
//! carrying a customer managed key has that message encrypted under the key as it is published,
//! so a key that withholds the operations sealing one message from the role is a publish that
//! does not happen: the call is refused with HTTP 400 `ValidationError` and the publish-failure
//! sentence, and NO hook is stored. Authorizing the role on the key makes the identical call
//! succeed and the message arrive.
//!
//! The rows span what the rule generalises over: which service holds the target (an Amazon SQS
//! queue, an Amazon SNS topic), what the target is encrypted with (no key at all, a customer
//! managed key, the Amazon Web Services managed key of the target's own service, a customer
//! managed key that is disabled), WHERE the role's authority over the key comes from (its own
//! identity policy, the key's own policy, neither), and WHAT that authority covers (both
//! operations sealing a message, one of them, every KMS action, the same pair on ANOTHER key, an
//! explicit deny beside an allow).
//!
//! Auto Scaling, Amazon EC2, IAM, Amazon SQS, Amazon SNS and KMS are mounted on ONE engine and
//! driven over their own wire protocols, so every key, key policy, role policy, queue and topic
//! is written and read where a client writes and reads it — and the delivery travels the real
//! in-process hop to a real queue.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;
use service_com_amazonaws_ec2_amazonec2 as ec2_service;
use service_com_amazonaws_iam_awsidentitymanagementv20100508 as iam_service;
use service_com_amazonaws_kms_trentservice as kms_service;

use crate::support::{
    borrowed, form_encode, iam_query, json_rpc, p, query, seed_launch_templates, tag_value,
    xml_unescape, REGION,
};

/// The event a test message carries, spelled out here rather than imported, so a wrong constant
/// in the implementation cannot make a row pass.
const TEST_NOTIFICATION: &str = "autoscaling:TEST_NOTIFICATION";

/// The launch template every group here is created from.
const TEMPLATE: &str = "lt-hook-encrypted-target";

/// The transition every hook here is put for.
const TRANSITION: &str = "autoscaling:EC2_INSTANCE_TERMINATING";

/// The API version an Amazon SNS awsQuery client sends.
const SNS_API_VERSION: &str = "2010-03-31";

/// The attribute Amazon SQS and Amazon SNS both report an encrypted resource's key under, as
/// each service's own `Attributes` documentation names it.
const KMS_MASTER_KEY_ID: &str = "KmsMasterKeyId";

/// The alias of the Amazon Web Services managed key Amazon SQS encrypts a queue with when the
/// queue names that alias instead of a key of the account's own.
///
/// SOURCE: an Amazon Web Services alias has "the format `aws/<service-name>`"
/// (`smithy_query(query="doc",shape="ListAliases")` in the KMS model), under the service name
/// Amazon SQS carries. Written out here rather than taken from an implementation constant.
const SQS_MANAGED_KEY_ALIAS: &str = "alias/aws/sqs";

/// The one key policy a KMS key carries: "the only valid name is `default`"
/// (`smithy_query(query="doc",shape="PutKeyPolicyRequest",member="PolicyName")`).
const DEFAULT_KEY_POLICY_NAME: &str = "default";

/// The KMS operations sealing ONE published message performs, which is the permission pair AWS
/// documents on the key of a queue or topic that receives messages. Written out here rather than
/// taken from the implementation's constant: a case re-using that literal would assert nothing.
const SEALING_ACTIONS: &[&str] = &["kms:GenerateDataKey", "kms:Decrypt"];

/// How often a poll re-reads the queue a delivery is observed on.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How long a poll keeps trying before it gives up — generous, because what it waits for is a
/// CONDITION and not a duration: the delivery is made inside the call it is asserted of.
const POLL_BUDGET: Duration = Duration::from_secs(60);

/// The whole message a request whose test message could not be published is refused with: fixed
/// text around the TWO ARNs the request carried. Spelled out here rather than taken from the
/// crate, so the assertion does not take the handler's own word for the sentence.
fn unable_to_publish_message(target_arn: &str, role_arn: &str) -> String {
    format!(
        "Unable to publish test message to notification target {target_arn} using IAM role \
         {role_arn}. Please check your target and role configuration and try to put lifecycle \
         hook again."
    )
}

/// One emulator: Auto Scaling, Amazon EC2, IAM, Amazon SQS, Amazon SNS and KMS over ONE shared
/// engine — the services the decision and the delivery travel through.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    seed_launch_templates(&engine, &[TEMPLATE]);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(autoscaling::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(ec2_service::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(iam_service::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(kms_service::EmulatedService::new(engine));
    router
}

/// One Amazon SQS call, which must succeed.
async fn sqs(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, parsed) = json_rpc(router, "sqs", "AmazonSQS", "1.0", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: SQS {operation} expected 200, got {status}: {parsed}"
    );
    parsed
}

/// One KMS call over its awsJson1.1 wire, which must succeed.
async fn kms(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, parsed) = json_rpc(router, "kms", "TrentService", "1.1", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: KMS {operation} expected 200, got {status}: {parsed}"
    );
    parsed
}

/// One awsQuery form call against Amazon SNS, which must succeed.
async fn sns(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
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

/// Create the queue `name`, carrying `attributes` as the attributes its create names — which is
/// where a queue's `KmsMasterKeyId` is written by a client.
async fn given_queue(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    attributes: Value,
) -> Queue {
    let created = sqs(
        router,
        case,
        "CreateQueue",
        json!({ "QueueName": name, "Attributes": attributes }),
    )
    .await;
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

/// Create the topic `name`, carrying the customer managed key `master_key_id` when it carries
/// one at all, and answer the ARN Amazon SNS reports for it.
async fn given_topic(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    master_key_id: Option<&str>,
) -> String {
    let mut params = vec![p("Name", name)];
    if let Some(key) = master_key_id {
        params.push(p("Attributes.entry.1.key", KMS_MASTER_KEY_ID));
        params.push(p("Attributes.entry.1.value", key));
    }
    let created = sns(router, case, "CreateTopic", &params).await;
    let arn = tag_value(&created, "TopicArn");
    assert!(
        !arn.is_empty(),
        "case {case:?}: CreateTopic must report the topic's ARN, got {created}"
    );
    arn
}

/// Create one symmetric customer managed key and answer its ARN, as KMS minted it.
async fn given_key(router: &MultiServiceRouter, case: &str) -> String {
    let created = kms(router, case, "CreateKey", json!({})).await;
    let arn = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no key ARN in {created}"))
        .to_string();
    arn
}

/// Disable the key `key_id` names, through the service that owns it.
async fn disable_key(router: &MultiServiceRouter, case: &str, key_id: &str) {
    kms(router, case, "DisableKey", json!({ "KeyId": key_id })).await;
}

/// The statement a key policy's default `Enable IAM User Permissions` is: the account root, which
/// delegates the decision about every other principal to that account's own IAM documents.
fn account_root_statement() -> Value {
    json!({
        "Sid": "Enable IAM User Permissions",
        "Effect": "Allow",
        "Principal": { "AWS": format!("arn:aws:iam::{}:root", ::engine::emulator_account_id()) },
        "Action": "kms:*",
        "Resource": "*",
    })
}

/// Write `statements` beside the default root statement as the key policy of `key_id`, through
/// the service that owns the key.
async fn put_key_policy(
    router: &MultiServiceRouter,
    case: &str,
    key_id: &str,
    statements: Vec<Value>,
) {
    let mut all = vec![account_root_statement()];
    all.extend(statements);
    kms(
        router,
        case,
        "PutKeyPolicy",
        json!({
            "KeyId": key_id,
            "PolicyName": DEFAULT_KEY_POLICY_NAME,
            "Policy": json!({ "Version": "2012-10-17", "Statement": all }).to_string(),
        }),
    )
    .await;
}

/// One policy statement: an effect, the actions it is about and the resources it names.
fn statement(effect: &str, actions: &[&str], resources: &[&str]) -> Value {
    json!({ "Effect": effect, "Action": actions, "Resource": resources })
}

/// The same statement with a principal, which is what a RESOURCE policy's statements carry.
fn principal_statement(effect: &str, principal: &str, actions: &[&str]) -> Value {
    json!({
        "Effect": effect,
        "Principal": { "AWS": principal },
        "Action": actions,
        "Resource": "*",
    })
}

/// One identity policy document holding `statements`.
fn document(statements: Vec<Value>) -> String {
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// Create the IAM role `role_name`, trusted by this service's own principal, carrying `document`
/// as its one inline permissions policy. Answers the ARN IAM ITSELF reports for it.
async fn given_role(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    document: &str,
) -> String {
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
    put_role_policy(router, case, role_name, "publish", document).await;
    arn
}

/// Write `document` as the inline policy `policy_name` of the role `role_name`.
async fn put_role_policy(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    policy_name: &str,
    document: &str,
) {
    let (status, body) = iam_query(
        router,
        "PutRolePolicy",
        &[
            p("RoleName", role_name),
            p("PolicyName", policy_name),
            p("PolicyDocument", document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: storing the inline policy {policy_name:?} of {role_name:?} expected 200, \
         got {status}: {body}"
    );
}

/// Create one empty group, so nothing settles on the clock while the hooks are written and read.
async fn given_group(router: &MultiServiceRouter, case: &str, name: &str) {
    let params = vec![
        p("AutoScalingGroupName", name),
        p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
        p("MinSize", "0"),
        p("MaxSize", "1"),
        p("DesiredCapacity", "0"),
        p("AvailabilityZones.member.1", "us-west-2a"),
    ];
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: creating the group {name:?} expected 200, got {status}: {body}"
    );
}

/// Post one `PutLifecycleHook` naming `target` and `role`, and answer its status, wire error
/// code and message.
async fn put_hook(
    router: &MultiServiceRouter,
    group: &str,
    hook: &str,
    target: &str,
    role: &str,
) -> (u16, String, String) {
    let params = vec![
        p("AutoScalingGroupName", group),
        p("LifecycleHookName", hook),
        p("LifecycleTransition", TRANSITION),
        p("NotificationTargetARN", target),
        p("RoleARN", role),
    ];
    let (status, body) = query(router, "PutLifecycleHook", &borrowed(&params)).await;
    (
        status,
        tag_value(&body, "Code"),
        xml_unescape(&tag_value(&body, "Message")),
    )
}

/// The `NotificationTargetARN` the group's own reader reports for the hook `hook`, and `None`
/// when it reports no such hook at all.
async fn stored_target(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    hook: &str,
) -> Option<String> {
    let (status, body) = query(
        router,
        "DescribeLifecycleHooks",
        &[
            ("AutoScalingGroupName", group),
            ("LifecycleHookNames.member.1", hook),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeLifecycleHooks expected 200, got {status}: {body}"
    );
    let reported = tag_value(&body, "LifecycleHookName");
    if reported.is_empty() {
        return None;
    }
    Some(tag_value(&body, "NotificationTargetARN"))
}

/// Every message waiting on the queue right now, each parsed as the document Auto Scaling
/// published.
async fn drain(router: &MultiServiceRouter, case: &str, queue: &Queue) -> Vec<Value> {
    let received = sqs(
        router,
        case,
        "ReceiveMessage",
        json!({ "QueueUrl": queue.url, "MaxNumberOfMessages": 10 }),
    )
    .await;
    received["Messages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|message| {
            serde_json::from_str(message["Body"].as_str().unwrap_or_default())
                .unwrap_or(Value::Null)
        })
        .collect()
}

/// Poll the queue — and ONLY the queue — until it has delivered a message carrying
/// `TEST_NOTIFICATION`, or the budget runs out. Nothing in this loop calls Auto Scaling.
async fn await_test_notification(
    router: &MultiServiceRouter,
    case: &str,
    queue: &Queue,
) -> Option<Value> {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let found = drain(router, case, queue)
            .await
            .into_iter()
            .find(|document| document["Event"] == json!(TEST_NOTIFICATION));
        if found.is_some() || Instant::now() >= deadline {
            return found;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// What a row's target is encrypted with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Encryption {
    /// Nothing of the account's: the queue is on the key Amazon SQS owns.
    None,
    /// A customer managed key of this account, created for this row alone.
    CustomerManagedKey,
    /// The same, disabled through `kms:DisableKey` before the put.
    DisabledCustomerManagedKey,
    /// The Amazon Web Services managed key of the target's own service, named by its alias.
    AwsManagedKey,
}

/// Which service holds a row's target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// An Amazon SQS queue.
    Queue,
    /// An Amazon SNS topic.
    Topic,
}

/// Where a row's role draws its authority over the target's key from, and what that authority
/// covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyAuthority {
    /// Nothing at all: the role carries only the publish grant, and the key's policy names
    /// nobody but the account root.
    None,
    /// The role's own identity policy allows both operations sealing a message on the key.
    IdentityPolicy,
    /// The role's own identity policy allows ONE of them.
    IdentityPolicyGenerateOnly,
    /// The role's own identity policy allows every KMS action on every resource.
    IdentityPolicyEveryAction,
    /// The role's own identity policy allows the pair on ANOTHER key of the account.
    IdentityPolicyOnAnotherKey,
    /// The KEY's own policy names the role for the pair, and the role carries no KMS statement.
    KeyPolicy,
    /// The key's own policy explicitly denies the role the pair, beside an identity policy
    /// allowing every KMS action.
    KeyPolicyDeny,
}

/// One row of the table: a target, what it is encrypted with, what the role may do with that
/// key, and whether the put must be refused for it.
struct Row {
    case: &'static str,
    kind: Kind,
    encryption: Encryption,
    authority: KeyAuthority,
    refused: bool,
}

/// RULE: a put naming a notification target that seals what it receives under a customer managed
/// key is refused — with `ValidationError`, the publish-failure sentence and NO hook stored —
/// exactly when the authorities over that key withhold the operations sealing one message from
/// the hook's role.
#[tokio::test]
async fn a_hook_is_refused_when_its_targets_key_withholds_the_publish_from_its_role() {
    let router = emulator();
    let group = "hook-sealed-target-group";
    given_group(&router, "the table", group).await;

    let rows = vec![
        Row {
            case: "a queue on the key Amazon SQS owns, which needs nothing of the account",
            kind: Kind::Queue,
            encryption: Encryption::None,
            authority: KeyAuthority::None,
            refused: false,
        },
        Row {
            case: "a sealed queue whose role holds no permission on the key",
            kind: Kind::Queue,
            encryption: Encryption::CustomerManagedKey,
            authority: KeyAuthority::None,
            refused: true,
        },
        Row {
            case: "a sealed queue whose role is allowed only one of the sealing pair",
            kind: Kind::Queue,
            encryption: Encryption::CustomerManagedKey,
            authority: KeyAuthority::IdentityPolicyGenerateOnly,
            refused: true,
        },
        Row {
            case: "a sealed queue whose role is allowed the sealing pair on the key",
            kind: Kind::Queue,
            encryption: Encryption::CustomerManagedKey,
            authority: KeyAuthority::IdentityPolicy,
            refused: false,
        },
        Row {
            case: "a sealed queue whose role is allowed every KMS action",
            kind: Kind::Queue,
            encryption: Encryption::CustomerManagedKey,
            authority: KeyAuthority::IdentityPolicyEveryAction,
            refused: false,
        },
        Row {
            case: "a sealed queue whose KEY policy names the role for the sealing pair",
            kind: Kind::Queue,
            encryption: Encryption::CustomerManagedKey,
            authority: KeyAuthority::KeyPolicy,
            refused: false,
        },
        Row {
            case: "a sealed queue whose key policy denies the role beside an identity allow",
            kind: Kind::Queue,
            encryption: Encryption::CustomerManagedKey,
            authority: KeyAuthority::KeyPolicyDeny,
            refused: true,
        },
        Row {
            case: "a sealed queue whose role is allowed the pair on ANOTHER key",
            kind: Kind::Queue,
            encryption: Encryption::CustomerManagedKey,
            authority: KeyAuthority::IdentityPolicyOnAnotherKey,
            refused: true,
        },
        Row {
            case: "a queue on the Amazon Web Services managed key of its own service",
            kind: Kind::Queue,
            encryption: Encryption::AwsManagedKey,
            authority: KeyAuthority::None,
            refused: false,
        },
        Row {
            case: "a sealed queue whose key is disabled, which seals nothing for anybody",
            kind: Kind::Queue,
            encryption: Encryption::DisabledCustomerManagedKey,
            authority: KeyAuthority::IdentityPolicy,
            refused: true,
        },
        Row {
            case: "a sealed topic whose role holds no permission on the key",
            kind: Kind::Topic,
            encryption: Encryption::CustomerManagedKey,
            authority: KeyAuthority::None,
            refused: true,
        },
        Row {
            case: "a sealed topic whose role is allowed the sealing pair on the key",
            kind: Kind::Topic,
            encryption: Encryption::CustomerManagedKey,
            authority: KeyAuthority::IdentityPolicy,
            refused: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        // Every row gets a key and a target of its own, so what one row writes on a key policy
        // cannot decide another.
        let key = match row.encryption {
            Encryption::None | Encryption::AwsManagedKey => None,
            Encryption::CustomerManagedKey | Encryption::DisabledCustomerManagedKey => {
                Some(given_key(&router, case).await)
            }
        };
        let named_key = match row.encryption {
            Encryption::None => None,
            Encryption::AwsManagedKey => Some(SQS_MANAGED_KEY_ALIAS.to_string()),
            Encryption::CustomerManagedKey | Encryption::DisabledCustomerManagedKey => key.clone(),
        };
        let (target, publish_action) = match row.kind {
            Kind::Queue => {
                let attributes = match named_key.as_deref() {
                    Some(key) => json!({ KMS_MASTER_KEY_ID: key }),
                    None => json!({}),
                };
                let queue =
                    given_queue(&router, case, &format!("sealed-target-{index}"), attributes).await;
                (queue.arn, "sqs:SendMessage")
            }
            Kind::Topic => {
                let topic = given_topic(
                    &router,
                    case,
                    &format!("sealed-target-{index}"),
                    named_key.as_deref(),
                )
                .await;
                (topic, "sns:Publish")
            }
        };
        // Another key of the account, for the row whose role is granted the pair on the wrong
        // key: a well-formed grant that is simply not about this target's key.
        let other_key = if row.authority == KeyAuthority::IdentityPolicyOnAnotherKey {
            Some(given_key(&router, case).await)
        } else {
            None
        };
        let key_arn = key.clone().unwrap_or_default();
        let mut statements = vec![statement("Allow", &[publish_action], &[&target])];
        match row.authority {
            KeyAuthority::None | KeyAuthority::KeyPolicy => {}
            KeyAuthority::IdentityPolicy => {
                statements.push(statement("Allow", SEALING_ACTIONS, &[&key_arn]));
            }
            KeyAuthority::IdentityPolicyGenerateOnly => {
                statements.push(statement("Allow", &[SEALING_ACTIONS[0]], &[&key_arn]));
            }
            KeyAuthority::IdentityPolicyEveryAction | KeyAuthority::KeyPolicyDeny => {
                statements.push(statement("Allow", &["kms:*"], &["*"]));
            }
            KeyAuthority::IdentityPolicyOnAnotherKey => {
                let other = other_key.clone().unwrap_or_default();
                statements.push(statement("Allow", SEALING_ACTIONS, &[&other]));
            }
        }
        let role = given_role(
            &router,
            case,
            &format!("sealed-target-role-{index}"),
            &document(statements),
        )
        .await;
        match row.authority {
            KeyAuthority::KeyPolicy => {
                put_key_policy(
                    &router,
                    case,
                    &key_arn,
                    vec![principal_statement("Allow", &role, SEALING_ACTIONS)],
                )
                .await;
            }
            KeyAuthority::KeyPolicyDeny => {
                put_key_policy(
                    &router,
                    case,
                    &key_arn,
                    vec![principal_statement("Deny", &role, SEALING_ACTIONS)],
                )
                .await;
            }
            _ => {}
        }
        if row.encryption == Encryption::DisabledCustomerManagedKey {
            disable_key(&router, case, &key_arn).await;
        }

        let hook = format!("hook-{index}");
        let (status, code, message) = put_hook(&router, group, &hook, &target, &role).await;
        let stored = stored_target(&router, case, group, &hook).await;
        if row.refused {
            assert_eq!(
                (status, code.as_str()),
                (400, "ValidationError"),
                "case {case:?}: expected a 400 ValidationError, got {status} {code:?}: {message:?}"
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
                "case {case:?}: expected 200, got {status} {code:?}: {message:?}"
            );
            assert_eq!(
                stored,
                Some(target.clone()),
                "case {case:?}: the stored hook must carry the target the put named, got \
                 {stored:?}"
            );
        }
    }
}

/// RULE: the authority is read at the instant of the PUT, so the identical call that was refused
/// while the role held nothing on the target's key is served once the role is authorized on it —
/// and then, and only then, the encrypted target holds the test message.
#[tokio::test]
async fn authorizing_the_role_on_the_key_serves_the_identical_put() {
    let router = emulator();
    let case = "a queue sealed under a customer managed key";
    let group = "hook-sealed-restore-group";
    given_group(&router, case, group).await;
    let key = given_key(&router, case).await;
    let queue = given_queue(
        &router,
        case,
        "sealed-restore-q",
        json!({ KMS_MASTER_KEY_ID: key }),
    )
    .await;
    let role_name = "sealed-restore-role";
    let role = given_role(
        &router,
        case,
        role_name,
        &document(vec![statement(
            "Allow",
            &["sqs:SendMessage", "sqs:GetQueueUrl"],
            &[&queue.arn],
        )]),
    )
    .await;

    let hook = "to-sealed-queue";
    let (status, code, message) = put_hook(&router, group, hook, &queue.arn, &role).await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationError"),
        "case {case:?}: a role holding nothing on the key must be refused, got {status} \
         {code:?}: {message:?}"
    );
    assert_eq!(
        message,
        unable_to_publish_message(&queue.arn, &role),
        "case {case:?}: expected the publish-failure sentence, got {message:?}"
    );
    let stored = stored_target(&router, case, group, hook).await;
    assert_eq!(
        stored, None,
        "case {case:?}: a refused put must store no hook, got {stored:?}"
    );
    let waiting = drain(&router, case, &queue).await;
    assert!(
        waiting.is_empty(),
        "case {case:?}: a refused put must leave the encrypted queue empty, got {waiting:?}"
    );

    let case = "the same call once the role may use the key";
    put_role_policy(
        &router,
        case,
        role_name,
        "use-the-key",
        &document(vec![statement("Allow", SEALING_ACTIONS, &[&key])]),
    )
    .await;
    let (status, code, message) = put_hook(&router, group, hook, &queue.arn, &role).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200, got {status} {code:?}: {message:?}"
    );
    let stored = stored_target(&router, case, group, hook).await;
    assert_eq!(
        stored,
        Some(queue.arn.clone()),
        "case {case:?}: the served put must store the hook it named, got {stored:?}"
    );
    let delivered = await_test_notification(&router, case, &queue).await;
    let document = delivered.unwrap_or_else(|| {
        panic!("case {case:?}: the encrypted queue must receive one {TEST_NOTIFICATION} message")
    });
    for (member, value) in [
        ("Event", TEST_NOTIFICATION),
        ("AutoScalingGroupName", group),
        ("AccountId", ::engine::emulator_account_id()),
    ] {
        let actual = &document[member];
        assert_eq!(
            actual,
            &json!(value),
            "case {case:?}: expected {member} == {value:?}, got {actual:?} in {document}"
        );
    }
}
