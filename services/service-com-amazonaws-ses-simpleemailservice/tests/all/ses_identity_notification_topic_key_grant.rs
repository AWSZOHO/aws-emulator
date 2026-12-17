// SPDX-License-Identifier: CC0-1.0

//! What the KEY an Amazon SNS topic seals its messages under decides about BINDING that topic to
//! an identity's notifications — end to end over the wire, with Amazon SNS and AWS KMS mounted
//! beside this service on ONE engine exactly as the assembled router mounts them.
//!
//! The RULE these cases pin: a topic reporting a `KmsMasterKeyId` has every message published to
//! it encrypted under that customer managed key as the publish is made, so the key's own policy
//! is a second authority over the publish and has to leave the Amazon SES service principal the
//! operations sealing one message performs — the data key the message is encrypted under is
//! generated (`kms:GenerateDataKey*`) and a data key already in use is decrypted to seal another
//! message under it (`kms:Decrypt`). A topic whose key withholds either of them takes no
//! notification at all, so `SetIdentityNotificationTopic` refuses it in the member that named it
//! — HTTP 400, `InvalidParameterValue`, `"SNS topic "` + the `SnsTopic` the request carried +
//! `" is invalid."` — and NOTHING is stored: the identity keeps the topic it already had. The
//! identical call is served the moment the key policy grants those operations.
//!
//! The table spans what the rule generalises over: whether the topic stands on a key at all,
//! whether that key is customer managed or Amazon Web Services managed, WHICH of the two sealing
//! operations the key policy grants (both, each alone, both under a wildcard action), WHO it
//! grants them to (this service principal, another service), what it says beside the grant (an
//! explicit deny of one of them), and the CONDITION a grant is scoped by (the account the
//! notifications belong to, another account, the identity's own ARN, and a condition key the
//! publish carries no value for). The recorded case is ONE row of it.
//!
//! Every key, key policy and topic here is made through KMS's and Amazon SNS's OWN operations
//! over the in-process callback, so what the admission check reads is what those services really
//! hold.
//!
//! The same reading backs the topic a receipt rule's action publishes to, which the last case
//! drives through `CreateReceiptRule` and its own modelled refusal.
//!
//! Each case also reads the binding back through `GetIdentityNotificationAttributes`, where a
//! class the identity has no topic for is reported by NO member at all — the member names "the
//! Amazon Resource Name (ARN) of the Amazon SNS topic where Amazon SES publishes" that class,
//! and a class with publishing disabled has none — which the last case drives through every
//! class and through the clearing call.

use crate::harness::{account, call, element, error_envelope, field, map_entries, sns, Field, REGION};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// The service principal Amazon SES acts under when it publishes an identity's notifications,
/// and so the principal a key policy names to let it seal one.
const SES_SERVICE_PRINCIPAL: &str = "ses.amazonaws.com";

/// An account that is NOT the one this emulator serves, for the row whose grant is scoped to
/// another account.
const ANOTHER_ACCOUNT: &str = "210987654321";

/// The predefined alias of the key Amazon Web Services manages for Amazon SNS: "if you use the
/// Amazon Web Services managed key, you don't need to perform any extra steps to give Amazon SES
/// permission to use the key", so a topic on it is bound.
const AWS_MANAGED_SNS_KEY: &str = "alias/aws/sns";

/// The topic attribute naming the key a topic seals its messages under, as `GetTopicAttributes`
/// and `SetTopicAttributes` name it.
const KMS_MASTER_KEY_ID: &str = "KmsMasterKeyId";

/// A router carrying this service plus the two the notification-topic pre-flight resolves its
/// destination against — Amazon SNS (the topic and its attributes) and KMS (the key, its manager
/// and its key policy) — all over ONE shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Verifying signatures is the emulator's concern, not this service's; the awsQuery calls
    // below sign nothing, so the check is off and the scope header is read for routing only.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ses_simpleemailservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// A KMS client over this emulator's own in-process callback, so every key and key policy here is
/// made through KMS's own operations and nothing leaves this process.
fn kms(router: &MultiServiceRouter) -> aws_sdk_kms::Client {
    let callback = smithy_server_runtime::EmbeddedEmulator::from_router(router.clone());
    let config = aws_sdk_kms::Config::builder()
        .behavior_version(aws_sdk_kms::config::BehaviorVersion::latest())
        .region(aws_sdk_kms::config::Region::new(REGION))
        .endpoint_url(format!("https://kms.{REGION}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(aws_sdk_kms::config::retry::RetryConfig::disabled())
        .timeout_config(aws_sdk_kms::config::timeout::TimeoutConfig::disabled())
        .identity_cache(aws_sdk_kms::config::IdentityCache::no_cache())
        .stalled_stream_protection(aws_sdk_kms::config::StalledStreamProtectionConfig::disabled())
        .build();
    aws_sdk_kms::Client::from_conf(config)
}

/// The statement every key policy below carries so KMS accepts it at all: "the key policy must
/// allow the calling principal to make a subsequent PutKeyPolicy request on the KMS key"
/// (`PutKeyPolicyRequest$Policy`), which the account root keeps open.
fn root_statement() -> Value {
    json!({
        "Sid": "Enable IAM User Permissions",
        "Effect": "Allow",
        "Principal": {"AWS": format!("arn:aws:iam::{}:root", account())},
        "Action": "kms:*",
        "Resource": "*",
    })
}

/// A key policy carrying the root statement and `statements` after it.
fn key_policy(statements: Vec<Value>) -> String {
    let mut all = vec![root_statement()];
    all.extend(statements);
    json!({"Version": "2012-10-17", "Statement": all}).to_string()
}

/// One statement about a SERVICE principal: `effect` on `actions` over this key (`Resource` is
/// `*`, which in a key policy means the key the policy is attached to), under `condition` when
/// the row writes one.
fn service_statement(
    effect: &str,
    principal: &str,
    actions: Value,
    condition: Option<Value>,
) -> Value {
    let mut statement = json!({
        "Sid": "AboutAServicePrincipal",
        "Effect": effect,
        "Principal": {"Service": principal},
        "Action": actions,
        "Resource": "*",
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    statement
}

/// The two operations sealing one message under a customer managed key performs, as AWS
/// documents the permissions on the key of a topic a service publishes to: `kms:GenerateDataKey*`
/// and `kms:Decrypt`.
fn sealing_actions() -> Value {
    json!(["kms:GenerateDataKey*", "kms:Decrypt"])
}

/// The key policy that grants Amazon SES the seal, which is the one an operator adds before
/// pointing an identity's notifications at an encrypted topic.
fn granting_policy() -> String {
    key_policy(vec![service_statement(
        "Allow",
        SES_SERVICE_PRINCIPAL,
        sealing_actions(),
        None,
    )])
}

/// A key policy naming nobody but the account root: the policy a freshly created customer managed
/// key carries, which grants Amazon SES nothing.
fn root_only_policy() -> String {
    key_policy(Vec::new())
}

/// Create a customer managed key carrying `policy` and answer the ARN KMS minted for it.
async fn create_key(router: &MultiServiceRouter, case: &str, policy: &str) -> String {
    let created = kms(router)
        .create_key()
        .policy(policy)
        .description("the key a notification topic seals its messages under")
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: creating the key: {error}"));
    created
        .key_metadata()
        .and_then(|metadata| metadata.arn())
        .unwrap_or_else(|| panic!("case {case:?}: the created key has an ARN"))
        .to_string()
}

/// Write `policy` as the key policy of `key_arn`, the call an operator adds the grant with.
async fn put_key_policy(router: &MultiServiceRouter, case: &str, key_arn: &str, policy: &str) {
    kms(router)
        .put_key_policy()
        .key_id(key_arn)
        .policy_name("default")
        .policy(policy)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: writing the key policy: {error}"));
}

/// Create the topic `name` through Amazon SNS, standing on `master_key_id` when the row names
/// one, and answer the ARN Amazon SNS resolved it to.
async fn create_topic(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    master_key_id: Option<&str>,
) -> String {
    let mut request = sns(router).create_topic().name(name);
    if let Some(master_key_id) = master_key_id {
        request = request.attributes(KMS_MASTER_KEY_ID, master_key_id);
    }
    let created = request
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: creating the topic {name}: {error}"));
    created
        .topic_arn()
        .unwrap_or_else(|| panic!("case {case:?}: the created topic has an ARN"))
        .to_string()
}

/// `VerifyEmailIdentity`, which is what puts an address in the identity list.
async fn verify_email(router: &MultiServiceRouter, address: &str) {
    let (status, body) = call(
        router,
        "VerifyEmailIdentity",
        &[field("EmailAddress", address)],
    )
    .await;
    assert_eq!(
        status, 200,
        "VerifyEmailIdentity({address:?}): expected 200, got {status} with {body}"
    );
}

/// `SetIdentityNotificationTopic`, as `(status, body)`.
async fn set_topic(
    router: &MultiServiceRouter,
    identity: &str,
    notification_type: &str,
    topic: &str,
) -> (u16, String) {
    call(
        router,
        "SetIdentityNotificationTopic",
        &[
            field("Identity", identity),
            field("NotificationType", notification_type),
            field("SnsTopic", topic),
        ],
    )
    .await
}

/// The topic `GetIdentityNotificationAttributes` reports for `notification_type`, read from the
/// identity's own entry — the round trip through the reader that reports what was bound. `None`
/// when the identity reports no member for that class at all, which is how this wire states that
/// the class has no topic.
async fn reported_topic(
    router: &MultiServiceRouter,
    identity: &str,
    notification_type: &str,
) -> Option<String> {
    let (status, body) = call(
        router,
        "GetIdentityNotificationAttributes",
        &[field("Identities.member.1", identity)],
    )
    .await;
    assert_eq!(
        status, 200,
        "GetIdentityNotificationAttributes({identity:?}): expected 200, got {status} with {body}"
    );
    let attributes = map_entries(&body)
        .into_iter()
        .find(|(key, _)| key == identity)
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("{identity:?} must be reported"));
    element(&attributes, &format!("{notification_type}Topic"))
}

/// The sentence Amazon SES refuses an `SnsTopic` it could not publish to with.
fn invalid_message(value: &str) -> String {
    format!("SNS topic {value} is invalid.")
}

/// Assert that `body` is the modelled refusal of the topic `value`, at HTTP 400.
fn assert_refused(case: &str, status: u16, body: &str, value: &str) {
    let answered = (status, error_envelope(body).0, error_envelope(body).1);
    let expected = (
        400,
        Some("InvalidParameterValue".to_string()),
        Some(invalid_message(value)),
    );
    assert_eq!(
        answered, expected,
        "case {case:?}: expected {expected:?}, got {answered:?} with {body}"
    );
}

/// What the row's topic stands on.
enum KeyFixture {
    /// No `KmsMasterKeyId` at all: no key document is in force over the publish.
    NoKey,
    /// The key Amazon Web Services manages for Amazon SNS, named by its predefined alias.
    AwsManaged,
    /// A customer managed key created with this key policy.
    CustomerManaged(fn() -> String),
}

/// One row: what the topic's key is, and whether binding it must be refused.
struct Row {
    case: &'static str,
    key: KeyFixture,
    refused: bool,
}

/// The rows the table spans. Every policy here is a key policy a client really writes, and the
/// grant it may carry is the one AWS documents on the key of a topic a service publishes to.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a topic standing on no encryption key at all",
            key: KeyFixture::NoKey,
            refused: false,
        },
        Row {
            case: "a topic on the Amazon Web Services managed key for Amazon SNS",
            key: KeyFixture::AwsManaged,
            refused: false,
        },
        Row {
            case: "a customer managed key whose policy names only the account root",
            key: KeyFixture::CustomerManaged(root_only_policy),
            refused: true,
        },
        Row {
            case: "a key granting the service principal both sealing operations",
            key: KeyFixture::CustomerManaged(granting_policy),
            refused: false,
        },
        Row {
            case: "a key granting the service principal the data-key operation only",
            key: KeyFixture::CustomerManaged(|| {
                key_policy(vec![service_statement(
                    "Allow",
                    SES_SERVICE_PRINCIPAL,
                    json!("kms:GenerateDataKey*"),
                    None,
                )])
            }),
            refused: true,
        },
        Row {
            case: "a key granting the service principal the decrypt only",
            key: KeyFixture::CustomerManaged(|| {
                key_policy(vec![service_statement(
                    "Allow",
                    SES_SERVICE_PRINCIPAL,
                    json!("kms:Decrypt"),
                    None,
                )])
            }),
            refused: true,
        },
        Row {
            case: "a key granting the service principal every KMS action",
            key: KeyFixture::CustomerManaged(|| {
                key_policy(vec![service_statement(
                    "Allow",
                    SES_SERVICE_PRINCIPAL,
                    json!("kms:*"),
                    None,
                )])
            }),
            refused: false,
        },
        Row {
            case: "a key granting both sealing operations to another service principal",
            key: KeyFixture::CustomerManaged(|| {
                key_policy(vec![service_statement(
                    "Allow",
                    "sns.amazonaws.com",
                    sealing_actions(),
                    None,
                )])
            }),
            refused: true,
        },
        Row {
            case: "a key granting both sealing operations and denying the decrypt",
            key: KeyFixture::CustomerManaged(|| {
                key_policy(vec![
                    service_statement("Allow", SES_SERVICE_PRINCIPAL, sealing_actions(), None),
                    service_statement(
                        "Deny",
                        SES_SERVICE_PRINCIPAL,
                        json!("kms:Decrypt"),
                        None,
                    ),
                ])
            }),
            refused: true,
        },
        Row {
            case: "a key granting both, scoped to the account the notifications belong to",
            key: KeyFixture::CustomerManaged(|| {
                key_policy(vec![service_statement(
                    "Allow",
                    SES_SERVICE_PRINCIPAL,
                    sealing_actions(),
                    Some(json!({"StringEquals": {"aws:SourceAccount": account()}})),
                )])
            }),
            refused: false,
        },
        Row {
            case: "a key granting both, scoped to another account",
            key: KeyFixture::CustomerManaged(|| {
                key_policy(vec![service_statement(
                    "Allow",
                    SES_SERVICE_PRINCIPAL,
                    sealing_actions(),
                    Some(json!({"StringEquals": {"aws:SourceAccount": ANOTHER_ACCOUNT}})),
                )])
            }),
            refused: true,
        },
        Row {
            case: "a key granting both, scoped to the identities of this account",
            key: KeyFixture::CustomerManaged(|| {
                key_policy(vec![service_statement(
                    "Allow",
                    SES_SERVICE_PRINCIPAL,
                    sealing_actions(),
                    Some(json!({"ArnLike": {"aws:SourceArn": format!(
                        "arn:aws:ses:{REGION}:{}:identity/*",
                        account()
                    )}})),
                )])
            }),
            refused: false,
        },
        Row {
            case: "a key granting both, scoped to the identities of another account",
            key: KeyFixture::CustomerManaged(|| {
                key_policy(vec![service_statement(
                    "Allow",
                    SES_SERVICE_PRINCIPAL,
                    sealing_actions(),
                    Some(json!({"ArnLike": {"aws:SourceArn": format!(
                        "arn:aws:ses:{REGION}:{ANOTHER_ACCOUNT}:identity/*"
                    )}})),
                )])
            }),
            refused: true,
        },
    ]
}

/// The topic a row binds: its key is created first, through KMS, and the topic is created on it
/// through Amazon SNS.
async fn given_topic(router: &MultiServiceRouter, row: &Row, name: &str) -> String {
    let master_key_id = match &row.key {
        KeyFixture::NoKey => None,
        KeyFixture::AwsManaged => Some(AWS_MANAGED_SNS_KEY.to_string()),
        KeyFixture::CustomerManaged(policy) => {
            Some(create_key(router, row.case, &policy()).await)
        }
    };
    create_topic(router, row.case, name, master_key_id.as_deref()).await
}

/// A topic is bound to an identity's notifications only where the key it seals its messages under
/// lets Amazon SES seal one, and a refused call leaves the identity's last-good topic in place.
#[tokio::test]
async fn the_notification_topic_key_decides_whether_the_topic_is_bound() {
    let router = emulator();
    // The rule holds for every class of notification, so the rows are driven through them in
    // turn.
    let classes =
        service_com_amazonaws_ses_simpleemailservice::ops::NOTIFICATION_TYPE_VALUES;
    for (index, row) in rows().iter().enumerate() {
        let notification_type = classes[index % classes.len()];
        let case = format!("{} as the {notification_type} topic", row.case);
        let identity = format!("key-notify-{index}@example.com");
        verify_email(&router, &identity).await;
        // The identity starts out with a topic on no key at all, so what a refused call must
        // leave behind is an observable last-good state.
        let live = create_topic(&router, &case, &format!("ses-key-control-{index}"), None).await;
        let (status, body) = set_topic(&router, &identity, notification_type, &live).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the identity's first topic: expected 200, got {status} with {body}"
        );

        let topic = given_topic(&router, row, &format!("ses-key-topic-{index}")).await;
        let (status, body) = set_topic(&router, &identity, notification_type, &topic).await;
        let reported = reported_topic(&router, &identity, notification_type).await;

        if row.refused {
            assert_refused(&case, status, &body, &topic);
            assert_eq!(
                reported.as_deref(),
                Some(live.as_str()),
                "case {case:?}: the refused call must leave the bound topic on {live}, got \
                 {reported:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the topic to be bound, got {status} with {body}"
            );
            assert_eq!(
                reported.as_deref(),
                Some(topic.as_str()),
                "case {case:?}: expected the identity to report {topic}, got {reported:?}"
            );
        }
    }
}

/// The restore leg: the refusal is about the key's policy, not about the request, so the
/// IDENTICAL call is served the moment the key policy grants the seal — and refused again the
/// moment the grant is taken away, because nothing about the key is cached.
#[tokio::test]
async fn the_same_call_is_served_once_the_key_policy_grants_the_seal() {
    let router = emulator();
    let case = "a call re-issued once the key grants the seal";
    let identity = "key-restore@example.com";
    verify_email(&router, identity).await;
    let key_arn = create_key(&router, case, &root_only_policy()).await;
    let topic = create_topic(&router, case, "ses-key-restored", Some(&key_arn)).await;

    let (status, body) = set_topic(&router, identity, "Bounce", &topic).await;
    assert_refused(case, status, &body, &topic);
    let reported = reported_topic(&router, identity, "Bounce").await;
    assert_eq!(
        reported, None,
        "case {case:?}: the refused call must bind no topic, and a class with no topic is \
         reported by no member at all, got {reported:?}"
    );

    put_key_policy(&router, case, &key_arn, &granting_policy()).await;
    let (status, body) = set_topic(&router, identity, "Bounce", &topic).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the re-issued call to be served, got {status} with {body}"
    );
    let reported = reported_topic(&router, identity, "Bounce").await;
    assert_eq!(
        reported.as_deref(),
        Some(topic.as_str()),
        "case {case:?}: expected the identity to report {topic}, got {reported:?}"
    );

    put_key_policy(&router, case, &key_arn, &root_only_policy()).await;
    let (status, body) = set_topic(&router, identity, "Bounce", &topic).await;
    assert_refused(case, status, &body, &topic);
    let reported = reported_topic(&router, identity, "Bounce").await;
    assert_eq!(
        reported.as_deref(),
        Some(topic.as_str()),
        "case {case:?}: the refused call must leave the bound topic in place, got {reported:?}"
    );
}

/// A class the identity has no topic for is reported by NO member: the attributes carry the
/// member only where a topic is really bound, which is how a reader tells "no topic" from a
/// topic whose ARN is empty text. Driven through every class, and through the clearing call that
/// takes a bound topic away again.
#[tokio::test]
async fn a_class_with_no_topic_is_reported_by_no_member() {
    let router = emulator();
    let case = "an identity whose classes are bound and cleared in turn";
    let identity = "unset-topics@example.com";
    verify_email(&router, identity).await;
    let classes = service_com_amazonaws_ses_simpleemailservice::ops::NOTIFICATION_TYPE_VALUES;
    for class in classes {
        let reported = reported_topic(&router, identity, class).await;
        assert_eq!(
            reported, None,
            "case {case:?}: a fresh identity reports no {class} topic member, got {reported:?}"
        );
    }

    for (index, class) in classes.iter().enumerate() {
        let topic = create_topic(&router, case, &format!("ses-unset-{index}"), None).await;
        let (status, body) = set_topic(&router, identity, class, &topic).await;
        assert_eq!(
            status, 200,
            "case {case:?}: binding the {class} topic: expected 200, got {status} with {body}"
        );
        // Only the class that was bound reports a member; the others still report none.
        for other in classes {
            let reported = reported_topic(&router, identity, other).await;
            let expected = (*other == *class).then(|| topic.clone());
            assert_eq!(
                reported, expected,
                "case {case:?}: with the {class} topic bound, expected the {other} member to be \
                 {expected:?}, got {reported:?}"
            );
        }
        // "If the parameter is omitted from the request or a null value is passed, SnsTopic is
        // cleared and publishing is disabled" — and a cleared class reports no member again.
        let (status, body) = call(
            &router,
            "SetIdentityNotificationTopic",
            &[
                field("Identity", identity),
                field("NotificationType", *class),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: clearing the {class} topic: expected 200, got {status} with {body}"
        );
        let reported = reported_topic(&router, identity, class).await;
        assert_eq!(
            reported, None,
            "case {case:?}: the cleared {class} class reports no member, got {reported:?}"
        );
    }
}

/// The same reading decides the topic a receipt rule's action publishes to, where it is reported
/// in the refusal THAT member carries (`InvalidSnsTopic`, "Could not publish to SNS topic:
/// <TopicArn>") — one rule, read once, wherever this service binds a topic it will publish to.
#[tokio::test]
async fn a_receipt_rule_action_topic_is_held_to_the_same_key_grant() {
    let router = emulator();
    let case = "a receipt rule publishing to a topic on a customer managed key";
    let rule_set = "key-grant-rules";
    let (status, body) = call(
        &router,
        "CreateReceiptRuleSet",
        &[field("RuleSetName", rule_set)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: creating the rule set: expected 200, got {status} with {body}"
    );
    let key_arn = create_key(&router, case, &root_only_policy()).await;
    let topic = create_topic(&router, case, "ses-rule-key-topic", Some(&key_arn)).await;
    let rule: Vec<Field> = vec![
        field("RuleSetName", rule_set),
        field("Rule.Name", "notify-rule"),
        field("Rule.Enabled", "true"),
        field("Rule.Actions.member.1.SNSAction.TopicArn", topic.clone()),
        field("Rule.Actions.member.1.SNSAction.Encoding", "UTF-8"),
    ];

    let (status, body) = call(&router, "CreateReceiptRule", &rule).await;
    let answered = (status, error_envelope(&body).0, error_envelope(&body).1);
    let expected = (
        400,
        Some("InvalidSnsTopic".to_string()),
        Some(format!("Could not publish to SNS topic: {topic}")),
    );
    assert_eq!(
        answered, expected,
        "case {case:?}: expected {expected:?}, got {answered:?} with {body}"
    );

    put_key_policy(&router, case, &key_arn, &granting_policy()).await;
    let (status, body) = call(&router, "CreateReceiptRule", &rule).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the rule to be stored once the key grants the seal, got \
         {status} with {body}"
    );
    let (status, body) = call(
        &router,
        "DescribeReceiptRule",
        &[
            field("RuleSetName", rule_set),
            field("RuleName", "notify-rule"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading the stored rule: expected 200, got {status} with {body}"
    );
    let reported = element(&body, "TopicArn");
    assert_eq!(
        reported.as_deref(),
        Some(topic.as_str()),
        "case {case:?}: expected the stored rule to carry {topic}, got {reported:?}"
    );
}
