// SPDX-License-Identifier: CC0-1.0

//! The documented default of a configuration member, over the kinds of policy that
//! member's own sentence names, end to end over HTTP.
//!
//! The rule under test: a configuration member publishes its default once, for every
//! kind of policy its own `[... only]` sentence names, so a read of a policy of ANY
//! of those kinds that stated no value for the member reports that default, and a
//! read of a policy of a kind the sentence does not name reports no such member at
//! all. `PolicyDetails$CopyTags` is the member whose sentence names two kinds at once
//! (`smithy_query(query="doc", shape="PolicyDetails", member="CopyTags")`: "[Default
//! and MultiAvailabilityZone policies only] Indicates whether the policy should copy
//! tags from the source resource to the snapshot or AMI. If you do not specify a
//! value, the default is `false`." / "Default: false"), so the default reaches a
//! default policy and a MultiAvailabilityZone policy alike, and a custom policy of no
//! class — named by neither half of the sentence — reports none.
//!
//! The rows differ along what the rule generalises over: which kind of policy holds
//! the member (both kinds of default policy, a MultiAvailabilityZone policy, a custom
//! snapshot policy, a custom AMI policy), which of the two places a request may state
//! the member in, and whether the create states it `true`, states it `false` or states
//! it nowhere. Every case drives the router, so it exercises routing,
//! deserialization, the handler, the persisted record and serialization — the path a
//! client takes.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// An `ExecutionRoleArn` satisfying `^arn:aws(-[a-z]{1,4}){0,2}:iam::\d+:role/` in the
/// emulator's own account, so `iam:PassRole` is granted.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AWSDataLifecycleManagerDefaultRole";

/// The class that "Creates a MultiAvailabilityZone policy"
/// (`smithy_query(query="shape", shape="PolicyClassValues")`).
const MULTI_AVAILABILITY_ZONE_CLASS: &str = "MULTI_AVAILABILITY_ZONE_POLICY";

/// `PolicyDetails$PolicyLanguage`: "`SIMPLIFIED` To create a default or
/// MultiAvailabilityZone policy."
const SIMPLIFIED_POLICY_LANGUAGE: &str = "SIMPLIFIED";

/// The member under test, and the default its own sentence publishes for every kind
/// of policy that sentence names: "If you do not specify a value, the default is
/// `false`." / "Default: false".
const COPY_TAGS_MEMBER: &str = "CopyTags";
const DOCUMENTED_DEFAULT: bool = false;

/// The modelled refusal of a parameter the kind of policy a request writes does not
/// take, and its `@httpError` status.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The `LifecyclePolicy` a `GetLifecyclePolicy` reported.
    fn policy(&self) -> &Value {
        &self.body["Policy"]
    }

    fn policy_id(&self) -> String {
        self.body["PolicyId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    /// The `CopyTags` the read reports, or `Value::Null` when it reports none.
    fn reported_copy_tags(&self) -> Value {
        self.policy()
            .pointer("/PolicyDetails/CopyTags")
            .cloned()
            .unwrap_or(Value::Null)
    }
}

/// A SigV4 credential scope naming this service in `region` — what makes a call a call
/// to that region's endpoint.
fn signed_for(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/dlm/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn call(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("dlm.{region}.amazonaws.com"))
        .header("authorization", signed_for(region));
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

async fn create(router: &MultiServiceRouter, region: &str, request: Value) -> Answer {
    call(router, region, "POST", "/policies", Some(request)).await
}

async fn get(router: &MultiServiceRouter, region: &str, id: &str) -> Answer {
    call(router, region, "GET", &format!("/policies/{id}"), None).await
}

async fn update(router: &MultiServiceRouter, region: &str, id: &str, request: Value) -> Answer {
    call(
        router,
        region,
        "PATCH",
        &format!("/policies/{id}"),
        Some(request),
    )
    .await
}

/// A custom EBS snapshot policy's `PolicyDetails`, as a client sends it.
fn snapshot_details() -> Value {
    json!({
        "PolicyType": "EBS_SNAPSHOT_MANAGEMENT",
        "ResourceTypes": ["VOLUME"],
        "TargetTags": [{"Key": "backup", "Value": "daily"}],
        "Schedules": [{
            "Name": "daily",
            "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"},
            "RetainRule": {"Count": 7},
        }],
    })
}

/// A custom EBS-backed AMI policy's `PolicyDetails`.
fn image_details() -> Value {
    json!({
        "PolicyType": "IMAGE_MANAGEMENT",
        "ResourceTypes": ["INSTANCE"],
        "TargetTags": [{"Key": "backup", "Value": "weekly"}],
        "Schedules": [{
            "Name": "weekly",
            "CreateRule": {"CronExpression": "cron(0 12 * * ? *)"},
            "RetainRule": {"Count": 2},
        }],
    })
}

/// Where a request states a configuration member: `CreateLifecyclePolicy` documents
/// the two as alternatives ("either in the request body, or in the PolicyDetails
/// request structure, but not both").
#[derive(Clone, Copy, Debug)]
enum Place {
    Body,
    Details,
}

/// One kind of policy the rule is asserted over.
struct Kind {
    label: &'static str,
    /// The region its cases are signed for.
    region: &'static str,
    /// What a create states beside the three members the model marks `@required`.
    base: fn() -> Value,
    /// Where a request for this kind states the member under test.
    place: Place,
    /// Whether the member's own sentence names this kind of policy, so a policy of it
    /// holds the member and every read reports it.
    holds_the_member: bool,
}

/// The kinds: both kinds of default policy (stating their configuration in either of
/// the two places), a MultiAvailabilityZone policy, and the two kinds of custom
/// policy, which the member's sentence does not name.
fn kinds() -> Vec<Kind> {
    vec![
        Kind {
            label: "a default policy for volumes, configured in the request body",
            region: "us-east-1",
            base: || json!({"DefaultPolicy": "VOLUME"}),
            place: Place::Body,
            holds_the_member: true,
        },
        Kind {
            label: "a default policy for EBS-backed AMIs, configured in the request body",
            region: "us-east-2",
            base: || json!({"DefaultPolicy": "INSTANCE"}),
            place: Place::Body,
            holds_the_member: true,
        },
        Kind {
            label: "a default policy configured inside PolicyDetails",
            region: "eu-west-3",
            base: || {
                json!({"PolicyDetails": {
                    "PolicyLanguage": SIMPLIFIED_POLICY_LANGUAGE,
                    "ResourceType": "VOLUME",
                }})
            },
            place: Place::Details,
            holds_the_member: true,
        },
        Kind {
            label: "a MultiAvailabilityZone policy",
            region: "us-west-1",
            base: || json!({"PolicyClass": MULTI_AVAILABILITY_ZONE_CLASS}),
            place: Place::Body,
            holds_the_member: true,
        },
        Kind {
            label: "a custom snapshot policy, of no class",
            region: "eu-north-1",
            base: || json!({"PolicyDetails": snapshot_details()}),
            place: Place::Details,
            holds_the_member: false,
        },
        Kind {
            label: "a custom AMI policy, of no class",
            region: "ap-south-1",
            base: || json!({"PolicyDetails": image_details()}),
            place: Place::Details,
            holds_the_member: false,
        },
    ]
}

/// A create request for `kind` carrying `stated` for the member under test, in the
/// place that kind of request states it, or nothing for it at all.
///
/// The description is spelled in the characters `PolicyDescription`'s
/// `@pattern(^[0-9A-Za-z _-]+$)` admits, so a case name is never what gets refused.
fn create_request(kind: &Kind, description: &str, stated: Option<bool>) -> Value {
    let spelled: String = description
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, ' ' | '_' | '-') {
                character
            } else {
                '-'
            }
        })
        .take(500)
        .collect();
    let mut request = json!({
        "ExecutionRoleArn": ROLE_ARN,
        "Description": if spelled.is_empty() { "a policy".to_string() } else { spelled },
        "State": "ENABLED",
    });
    {
        let body = request.as_object_mut().expect("the request is an object");
        for (name, value) in (kind.base)()
            .as_object()
            .expect("the base members are an object")
        {
            body.insert(name.clone(), value.clone());
        }
    }
    if let Some(value) = stated {
        match kind.place {
            Place::Body => {
                request[COPY_TAGS_MEMBER] = json!(value);
            }
            Place::Details => {
                request["PolicyDetails"][COPY_TAGS_MEMBER] = json!(value);
            }
        }
    }
    request
}

/// RULE — the member's documented default reaches every kind of policy its own
/// sentence names, and only those kinds hold the member at all.
#[tokio::test]
async fn the_documented_default_reaches_every_kind_the_members_sentence_names() {
    // Whether the create states the member, and what every read of the policy it
    // mints must then report for a kind that holds it: the stated value, or the
    // documented default where nothing stated one. A stated `false` is a stated
    // member, so it is a row of its own beside the unstated case.
    let statements: [(&str, Option<bool>); 3] = [
        ("stating no value for it", None),
        ("stating it true", Some(true)),
        ("stating it false", Some(false)),
    ];

    for kind in kinds() {
        for (statement, stated) in statements {
            // One emulator per case: the MultiAvailabilityZone class is bounded at
            // one policy per Region, so no case shares a store with another.
            let router = emulator();
            let case = format!("{} {statement}", kind.label);
            let created = create(
                &router,
                kind.region,
                create_request(&kind, &case, stated),
            )
            .await;

            if !kind.holds_the_member && stated.is_some() {
                // A kind the sentence does not name takes no such member: the write
                // is refused, which is WHY a read of such a policy reports none.
                assert_eq!(
                    created.status, INVALID_REQUEST_STATUS,
                    "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with {:?}",
                    created.status, created.body
                );
                assert!(
                    created.error_code().ends_with(INVALID_REQUEST_EXCEPTION),
                    "case {case:?}: expected the modelled {INVALID_REQUEST_EXCEPTION}, got {:?}",
                    created.error_code()
                );
                continue;
            }

            assert_eq!(
                created.status, 200,
                "case {case:?}: the create must be accepted, got {} with {:?}",
                created.status, created.body
            );
            let read = get(&router, kind.region, &created.policy_id()).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: the read must be served, got {} with {:?}",
                read.status, read.body
            );
            let expected = if kind.holds_the_member {
                json!(stated.unwrap_or(DOCUMENTED_DEFAULT))
            } else {
                Value::Null
            };
            assert_eq!(
                read.reported_copy_tags(),
                expected,
                "case {case:?}: expected /PolicyDetails/CopyTags {expected:?}, got {:?}",
                read.reported_copy_tags()
            );
        }
    }
}

/// RULE, the write boundary the read sits on — the configuration a read reports is
/// one the update accepts back, so the default a read reports for an unstated member
/// can be written back unchanged, and the member it reports afterwards is the stored
/// one rather than a constant.
#[tokio::test]
async fn the_default_a_read_reports_is_a_value_the_update_accepts_back() {
    for kind in kinds() {
        if !kind.holds_the_member {
            continue;
        }
        let router = emulator();
        let case = kind.label;
        let created = create(
            &router,
            kind.region,
            create_request(&kind, case, None),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must be accepted, got {} with {:?}",
            created.status, created.body
        );
        let id = created.policy_id();

        // The value the read reports for the member nothing stated, written back as
        // the request body states it, then each of the two values a client can set.
        let reported = get(&router, kind.region, &id).await.reported_copy_tags();
        assert_eq!(
            reported,
            json!(DOCUMENTED_DEFAULT),
            "case {case:?}: expected the documented default {DOCUMENTED_DEFAULT:?}, got \
             {reported:?}"
        );
        for written in [reported.clone(), json!(true), json!(false)] {
            let patched = update(
                &router,
                kind.region,
                &id,
                json!({COPY_TAGS_MEMBER: written.clone()}),
            )
            .await;
            assert_eq!(
                patched.status, 200,
                "case {case:?}: writing {written:?} back must be accepted, got {} with {:?}",
                patched.status, patched.body
            );
            let after = get(&router, kind.region, &id).await.reported_copy_tags();
            assert_eq!(
                after, written,
                "case {case:?}: expected /PolicyDetails/CopyTags {written:?} after the \
                 update, got {after:?}"
            );
        }
    }
}
