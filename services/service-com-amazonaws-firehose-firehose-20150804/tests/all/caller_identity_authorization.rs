// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the CALLER of a request to Firehose perform the action it asks for.
//!
//! The rule under test: every request is authorized against the identity-based policies in
//! force on the principal its credential speaks for, before the operation runs — and a request
//! that addresses NO resource of its own is about one statement only, the one whose own
//! resource element covers every resource and whose condition the request satisfies. The one
//! operation of this API that names no stream is `ListDeliveryStreams`
//! (`smithy_query(query="digest")`), so a grant written about particular streams, and one
//! conditioned on what a stream carries, authorizes none of it — while the very same policy
//! still authorizes `DescribeDeliveryStream` on the stream it is about. The refusal is
//! `AccessDeniedException` naming the calling principal and the action, and it names no
//! resource, because such a request addresses none.
//!
//! The rows span what the rule generalises over: WHICH resource a grant names (every resource,
//! the stream's own ARN, every stream of the account and Region), whether it carries a
//! CONDITION over the addressed resource's tags, which ACTION it names, and whether the caller
//! carries any firehose document at all. Two further tests pin the two ends the table cannot:
//! the account's own published credential, which no identity-based policy bounds, and the same
//! tag-conditioned grant asked about a stream that does NOT carry the tag — so the clause is
//! read from each addressed stream rather than answered once.
//!
//! Three services on ONE shared engine, as the router mounts them: the roles, their policies
//! and the account's users are IAM's, the session is the token service's, and the decision
//! about each Firehose call is Firehose's.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::delivery_stream_lifecycle::{error_code, error_message, BUCKET_ARN, REGION};
use crate::destination_delivery_errors::form_encode;

/// The endpoint every request here reaches the emulator on.
const HOST: &str = "127.0.0.1:9297";

/// The error code and status an authorization refusal of this service carries.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 400;

/// The access-key id standing for the account's own published credential: neither the token
/// service nor IAM holds a record for it, so it resolves to the account's ambient identity,
/// which holds no IAM policies. Every fixture is made with it.
const ACCOUNT_KEY: &str = "AKIDEXAMPLE";

/// The `RoleSessionName` every `AssumeRole` here asks for — the last segment of the
/// assumed-role ARN a refusal names as the principal.
const SESSION: &str = "probe";

/// The stream every row addresses, and the tag it carries.
const STREAM: &str = "caller-authorization";
const TAG_KEY: &str = "owner";
const TAG_VALUE: &str = "search";

/// A sibling stream carrying NO tag, so the same tag clause can be asked about two streams.
const UNTAGGED_STREAM: &str = "caller-authorization-untagged";

/// The role a destination delivers under. IAM is mounted here, so the `RoleARN` a create
/// names has to be a role the account really holds.
const DELIVERY_ROLE: &str = "firehose-delivery";

/// A principal a call is signed as: the access key id it presents, and the ARN a refusal must
/// blame it by — what `sts:GetCallerIdentity` reports for that key.
struct Principal {
    access_key_id: String,
    arn: String,
}

/// Firehose beside the IAM and token services its callers are made with, all on ONE shared
/// engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Nothing here signs: the `Authorization` header carries only the credential scope,
        // which is where a service reads the caller's access key id and Region from.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_firehose_firehose_20150804::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router }
    }

    /// One Firehose operation signed with `access_key_id` in the credential scope.
    async fn firehose_as(
        &self,
        access_key_id: &str,
        operation: &str,
        body: Value,
    ) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{HOST}/"))
            .header("host", HOST)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("Firehose_20150804.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/firehose/\
                     aws4_request, SignedHeaders=host, Signature=not-verified"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("the request builds");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One Firehose operation made with the account's own credential that must be served.
    async fn firehose_ok(&self, operation: &str, body: Value) -> Value {
        let (status, answered) = self.firehose_as(ACCOUNT_KEY, operation, body).await;
        assert_eq!(
            status, 200,
            "setup {operation}: the call must succeed, got {status} with {answered}"
        );
        answered
    }

    /// One awsQuery call to IAM or the token service, made with the account's own credential,
    /// that must be served.
    async fn query(
        &self,
        signing_name: &str,
        version: &str,
        action: &str,
        params: &[(&str, String)],
    ) -> String {
        let mut body = format!("Action={action}&Version={version}");
        for (name, value) in params {
            body.push('&');
            body.push_str(name);
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{HOST}/"))
            .header("host", HOST)
            .header("content-type", "application/x-www-form-urlencoded")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/{REGION}/{signing_name}/\
                     aws4_request, SignedHeaders=host, Signature=not-verified"
                ),
            )
            .body(bytes::Bytes::from(body))
            .expect("a well-formed awsQuery request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(response.body()).to_string();
        assert_eq!(
            status, 200,
            "setup {action}: the call must succeed, got {status} with {text}"
        );
        text
    }
}

/// The text of the first `<name>` element of an awsQuery answer.
fn xml_element(document: &str, name: &str) -> Option<String> {
    let mut reader = quick_xml::Reader::from_str(document);
    let mut inside = false;
    let mut text = String::new();
    loop {
        match reader
            .read_event()
            .unwrap_or_else(|error| panic!("the answer must be well-formed XML: {error}"))
        {
            quick_xml::events::Event::Start(start) => {
                inside = start.name().as_ref() == name.as_bytes();
                text.clear();
            }
            quick_xml::events::Event::Text(chunk) if inside => {
                text.push_str(&chunk.xml10_content().unwrap_or_default());
            }
            quick_xml::events::Event::End(end) => {
                if end.name().as_ref() == name.as_bytes() && !text.is_empty() {
                    return Some(text);
                }
                inside = false;
                text.clear();
            }
            quick_xml::events::Event::Eof => return None,
            _ => {}
        }
    }
}

/// The ARN a Firehose stream of this account carries in [`REGION`].
fn stream_arn(name: &str) -> String {
    format!(
        "arn:aws:firehose:{REGION}:{}:deliverystream/{name}",
        engine::emulator_account_id()
    )
}

/// A policy document allowing `action` on `resource`, under `condition` where a row carries
/// one.
fn allow(action: &str, resource: &str, condition: Option<Value>) -> String {
    let mut statement = json!({"Effect": "Allow", "Action": action, "Resource": resource});
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    json!({"Version": "2012-10-17", "Statement": [statement]}).to_string()
}

/// The clause a grant scoped to the stream's own tag carries.
fn resource_tag_clause() -> Value {
    json!({"StringEquals": {format!("aws:ResourceTag/{TAG_KEY}"): TAG_VALUE}})
}

/// Create the role `role_name` carrying `policy` as its one inline policy, assume it, and
/// answer the session's access key id with the session ARN a refusal must name.
async fn assumed_role(aws: &Emulator, role_name: &str, policy: Option<String>) -> Principal {
    let account = engine::emulator_account_id();
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{account}:root")},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    aws.query(
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    if let Some(policy) = policy {
        aws.query(
            "iam",
            "2010-05-08",
            "PutRolePolicy",
            &[
                ("RoleName", role_name.to_string()),
                ("PolicyName", "firehose-access".to_string()),
                ("PolicyDocument", policy),
            ],
        )
        .await;
    }
    let assumed = aws
        .query(
            "sts",
            "2011-06-15",
            "AssumeRole",
            &[
                ("RoleArn", format!("arn:aws:iam::{account}:role/{role_name}")),
                ("RoleSessionName", SESSION.to_string()),
            ],
        )
        .await;
    Principal {
        access_key_id: xml_element(&assumed, "AccessKeyId")
            .unwrap_or_else(|| panic!("AssumeRole answers an AccessKeyId, got {assumed}")),
        arn: xml_element(&assumed, "Arn")
            .unwrap_or_else(|| panic!("AssumeRole answers the session's Arn, got {assumed}")),
    }
}

/// The destination configuration every stream here is created with.
fn destination() -> Value {
    json!({
        "RoleARN": format!("arn:aws:iam::{}:role/{DELIVERY_ROLE}", engine::emulator_account_id()),
        "BucketARN": BUCKET_ARN,
    })
}

/// Firehose, IAM and the token service, with the delivery role and the two streams this suite
/// addresses already created by the account's own credential.
async fn given_streams() -> Emulator {
    let aws = Emulator::new();
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "firehose.amazonaws.com"},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    aws.query(
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", DELIVERY_ROLE.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    aws.firehose_ok(
        "CreateDeliveryStream",
        json!({
            "DeliveryStreamName": STREAM,
            "ExtendedS3DestinationConfiguration": destination(),
            "Tags": [{"Key": TAG_KEY, "Value": TAG_VALUE}],
        }),
    )
    .await;
    aws.firehose_ok(
        "CreateDeliveryStream",
        json!({
            "DeliveryStreamName": UNTAGGED_STREAM,
            "ExtendedS3DestinationConfiguration": destination(),
        }),
    )
    .await;
    aws
}

/// Assert that `answered` is this service's authorization refusal of `action`, worded as IAM
/// words it for a request addressing `resource` — or no resource at all, where `resource` is
/// `None`.
fn refused(
    case: &str,
    call: &str,
    status: u16,
    answered: &Value,
    principal: &str,
    action: &str,
    resource: Option<&str>,
) {
    assert_eq!(
        (status, error_code(answered)),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED.to_string()),
        "case {case:?} / {call}: expected HTTP {ACCESS_DENIED_STATUS} {ACCESS_DENIED}, got \
         {status} with {answered}"
    );
    let expected = match resource {
        Some(resource) => format!(
            "User: {principal} is not authorized to perform: {action} on resource: {resource} \
             because no identity-based policy allows the {action} action"
        ),
        None => format!(
            "User: {principal} is not authorized to perform: {action} because no identity-based \
             policy allows the {action} action"
        ),
    };
    assert_eq!(
        error_message(answered),
        expected,
        "case {case:?} / {call}: expected IAM's own sentence, got {answered}"
    );
}

/// One row: the policy a session carries, and what it may then do.
struct Row {
    case: &'static str,
    role: &'static str,
    policy: Option<String>,
    /// Whether `ListDeliveryStreams`, which addresses no resource, is served.
    lists: bool,
    /// Whether `DescribeDeliveryStream` on the tagged stream is served.
    describes: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an unconditional allow over every resource",
            role: "reader-unconditional",
            policy: Some(allow("firehose:*", "*", None)),
            lists: true,
            describes: true,
        },
        Row {
            case: "an allow over every resource conditioned on the stream's tag",
            role: "reader-tag-conditioned",
            policy: Some(allow("firehose:*", "*", Some(resource_tag_clause()))),
            lists: false,
            describes: true,
        },
        Row {
            case: "an allow scoped to the stream's own ARN",
            role: "reader-one-stream",
            policy: Some(allow("firehose:*", &stream_arn(STREAM), None)),
            lists: false,
            describes: true,
        },
        Row {
            case: "an allow over every stream of the account and Region",
            role: "reader-every-stream",
            policy: Some(allow("firehose:*", &stream_arn("*"), None)),
            lists: false,
            describes: true,
        },
        Row {
            case: "an allow naming only the listing action, over every resource",
            role: "reader-list-only",
            policy: Some(allow("firehose:ListDeliveryStreams", "*", None)),
            lists: true,
            describes: false,
        },
        Row {
            case: "no firehose document at all",
            role: "reader-no-policy",
            policy: None,
            lists: false,
            describes: false,
        },
    ]
}

/// RULE: a request that addresses no resource of its own is granted only by a statement
/// covering every resource whose condition the request satisfies, while the same documents
/// still decide a stream-addressed request against the stream's own ARN and tags.
#[tokio::test]
async fn a_session_may_list_only_under_a_grant_that_covers_every_resource() {
    let aws = given_streams().await;
    let list = "firehose:ListDeliveryStreams";
    let describe = "firehose:DescribeDeliveryStream";
    let tagged = stream_arn(STREAM);
    for row in rows() {
        let principal = assumed_role(&aws, row.role, row.policy.clone()).await;
        let (status, answered) = aws
            .firehose_as(&principal.access_key_id, "ListDeliveryStreams", json!({}))
            .await;
        if row.lists {
            assert_eq!(
                status, 200,
                "case {:?} / ListDeliveryStreams: expected the call to be served, got {status} \
                 with {answered}",
                row.case
            );
            assert!(
                answered["DeliveryStreamNames"]
                    .as_array()
                    .is_some_and(|names| names.iter().any(|name| name == STREAM)),
                "case {:?} / ListDeliveryStreams: a served listing reports the account's \
                 streams, got {answered}",
                row.case
            );
        } else {
            refused(
                row.case,
                "ListDeliveryStreams",
                status,
                &answered,
                &principal.arn,
                list,
                None,
            );
        }
        let (status, answered) = aws
            .firehose_as(
                &principal.access_key_id,
                "DescribeDeliveryStream",
                json!({"DeliveryStreamName": STREAM}),
            )
            .await;
        if row.describes {
            assert_eq!(
                status, 200,
                "case {:?} / DescribeDeliveryStream: expected the call to be served, got \
                 {status} with {answered}",
                row.case
            );
            assert_eq!(
                answered["DeliveryStreamDescription"]["DeliveryStreamARN"],
                json!(tagged),
                "case {:?} / DescribeDeliveryStream: a served read reports the stream, got \
                 {answered}",
                row.case
            );
        } else {
            refused(
                row.case,
                "DescribeDeliveryStream",
                status,
                &answered,
                &principal.arn,
                describe,
                Some(&tagged),
            );
        }
    }
}

/// RULE: a grant conditioned on a resource tag is decided from the tags of the stream the
/// request ADDRESSES, so one document serves the tagged stream and refuses its untagged
/// sibling.
#[tokio::test]
async fn a_resource_tag_clause_is_decided_from_each_addressed_stream() {
    let aws = given_streams().await;
    let principal = assumed_role(
        &aws,
        "reader-per-stream",
        Some(allow("firehose:*", "*", Some(resource_tag_clause()))),
    )
    .await;
    // (case, the stream the request addresses, whether the read is served)
    let rows: &[(&str, &str, bool)] = &[
        ("the stream carrying the tag the clause names", STREAM, true),
        ("a sibling carrying no tag", UNTAGGED_STREAM, false),
        ("a stream the account does not hold", "absent-stream", false),
    ];
    for (case, stream, served) in rows {
        let (status, answered) = aws
            .firehose_as(
                &principal.access_key_id,
                "DescribeDeliveryStream",
                json!({"DeliveryStreamName": stream}),
            )
            .await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the read to be served, got {status} with {answered}"
            );
        } else {
            refused(
                case,
                "DescribeDeliveryStream",
                status,
                &answered,
                &principal.arn,
                "firehose:DescribeDeliveryStream",
                Some(&stream_arn(stream)),
            );
        }
    }
}

/// RULE: the gate stands in front of EVERY operation this API publishes, because
/// authorization is a fact of the credential the request presented rather than of the
/// operation it named — so a principal carrying no grant is refused each of the twelve
/// (`smithy_query(query="digest")`), each with IAM's own sentence for the resource that
/// operation's input addresses.
#[tokio::test]
async fn every_operation_of_this_api_is_decided_by_iam() {
    let aws = given_streams().await;
    let principal = assumed_role(&aws, "reader-every-operation", None).await;
    let tagged = stream_arn(STREAM);
    let destination_update = json!({
        "RoleARN": format!("arn:aws:iam::{}:role/{DELIVERY_ROLE}", engine::emulator_account_id()),
        "BucketARN": BUCKET_ARN,
    });
    // (the operation, a request satisfying its modelled input, the resource it addresses)
    let calls: &[(&str, Value, Option<&str>)] = &[
        // The one operation of this API that names no stream, so it addresses no resource.
        ("ListDeliveryStreams", json!({}), None),
        (
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": STREAM,
                "ExtendedS3DestinationConfiguration": destination(),
            }),
            Some(&tagged),
        ),
        (
            "DeleteDeliveryStream",
            json!({"DeliveryStreamName": STREAM}),
            Some(&tagged),
        ),
        (
            "DescribeDeliveryStream",
            json!({"DeliveryStreamName": STREAM}),
            Some(&tagged),
        ),
        (
            "ListTagsForDeliveryStream",
            json!({"DeliveryStreamName": STREAM}),
            Some(&tagged),
        ),
        (
            "PutRecord",
            json!({"DeliveryStreamName": STREAM, "Record": {"Data": "aGk="}}),
            Some(&tagged),
        ),
        (
            "PutRecordBatch",
            json!({"DeliveryStreamName": STREAM, "Records": [{"Data": "aGk="}]}),
            Some(&tagged),
        ),
        (
            "StartDeliveryStreamEncryption",
            json!({"DeliveryStreamName": STREAM}),
            Some(&tagged),
        ),
        (
            "StopDeliveryStreamEncryption",
            json!({"DeliveryStreamName": STREAM}),
            Some(&tagged),
        ),
        (
            "TagDeliveryStream",
            json!({"DeliveryStreamName": STREAM, "Tags": [{"Key": "stage", "Value": "prod"}]}),
            Some(&tagged),
        ),
        (
            "UntagDeliveryStream",
            json!({"DeliveryStreamName": STREAM, "TagKeys": ["stage"]}),
            Some(&tagged),
        ),
        (
            "UpdateDestination",
            json!({
                "DeliveryStreamName": STREAM,
                "CurrentDeliveryStreamVersionId": "1",
                "DestinationId": "destinationId-000000000000",
                "ExtendedS3DestinationUpdate": destination_update,
            }),
            Some(&tagged),
        ),
    ];
    for (operation, body, resource) in calls {
        let (status, answered) = aws
            .firehose_as(&principal.access_key_id, operation, body.clone())
            .await;
        refused(
            operation,
            operation,
            status,
            &answered,
            &principal.arn,
            &format!("firehose:{operation}"),
            *resource,
        );
    }
}

/// RULE: the account's own published credential is bounded by no identity-based policy, so it
/// is served every operation — including the one that addresses no resource.
#[tokio::test]
async fn the_accounts_own_credential_is_served_every_operation() {
    let aws = given_streams().await;
    // (the operation, the request it is made with)
    let calls: &[(&str, Value)] = &[
        ("ListDeliveryStreams", json!({})),
        (
            "DescribeDeliveryStream",
            json!({"DeliveryStreamName": STREAM}),
        ),
        (
            "ListTagsForDeliveryStream",
            json!({"DeliveryStreamName": STREAM}),
        ),
        (
            "TagDeliveryStream",
            json!({"DeliveryStreamName": STREAM, "Tags": [{"Key": "stage", "Value": "prod"}]}),
        ),
    ];
    for (operation, body) in calls {
        let (status, answered) = aws.firehose_as(ACCOUNT_KEY, operation, body.clone()).await;
        assert_eq!(
            status, 200,
            "case {operation:?}: the account's own credential is served, got {status} with \
             {answered}"
        );
    }
}
