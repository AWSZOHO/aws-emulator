// SPDX-License-Identifier: CC0-1.0

//! Which KIND of policy the "either in the request body, or in the PolicyDetails
//! request structure, but not both" refusal names, end to end over HTTP.
//!
//! The rule under test: a refusal names the kind of policy the request it refuses
//! describes, by the one name this service gives that kind — a default policy
//! "default", a policy of the MultiAvailabilityZone class "MultiAvailabilityZone"
//! — so a policy the service reports with `DefaultPolicy: false` is never called a
//! default policy by a message about it. `LifecyclePolicy$DefaultPolicy` is
//! documented "`false` - the policy is a custom policy or a MultiAvailabilityZone
//! policy" (`smithy_query(query="shape", shape="LifecyclePolicy")`), and
//! `CreateLifecyclePolicyRequest$PolicyClass` documents its one class as the one
//! that "Creates a MultiAvailabilityZone policy", which is the name every
//! kind-only parameter refusal of this service already uses for such a policy.
//!
//! The rows differ along what the rule generalises over: the kind of policy
//! addressed, which configuration member one request states in both places, how
//! many members it states at once, and the member's value type — a boolean, a
//! structure and the copy-settings structure of the class.
//!
//! Every case drives the router, so each one exercises routing, deserialization,
//! the handler, the persisted record and serialization — the path a client takes.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The modelled client error this service answers for a refused parameter, its
/// `@httpError` status and its `Code`.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

/// The configuration structure the request-body parameters are an alternative to.
const POLICY_DETAILS_MEMBER: &str = "PolicyDetails";

/// `PolicyClassValues`' one class, which "Creates a MultiAvailabilityZone policy".
const MULTI_AVAILABILITY_ZONE_POLICY_CLASS: &str = "MULTI_AVAILABILITY_ZONE_POLICY";

/// How this service's refusals name each kind of policy: the vocabulary the
/// kind-only parameter refusals use ("The parameter X is supported for default
/// policies only.", "... is not supported for MultiAvailabilityZone policies.").
const DEFAULT_POLICY_KIND: &str = "default";
const MULTI_AVAILABILITY_ZONE_POLICY_KIND: &str = "MultiAvailabilityZone";

/// `PolicyDetails$PolicyLanguage`: "`SIMPLIFIED` To create a default or
/// MultiAvailabilityZone policy."
const SIMPLIFIED_POLICY_LANGUAGE: &str = "SIMPLIFIED";

/// An `ExecutionRoleArn` satisfying `^arn:aws(-[a-z]{1,3}){0,2}:iam::\d+:role/` in
/// the emulator's own account, so `iam:PassRole` is granted.
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/AWSDataLifecycleManagerDefaultRole",
        engine::emulator_account_id()
    )
}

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

    fn message(&self) -> &str {
        self.body["Message"].as_str().unwrap_or_default()
    }
}

/// A SigV4 credential scope naming this service in `region` — what routes the
/// request to that region's dlm endpoint.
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

fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// The copy settings a policy of the class states, matching
/// `CrossRegionCopyTargets`' `TargetRegion` pattern `^([a-z]+-){2,3}\d$`.
fn copy_configuration(interval: u32, region: &str) -> Value {
    json!({
        "CopyInterval": {"Interval": interval, "IntervalUnit": "HOURS"},
        "Destinations": [{"TargetRegion": region}],
    })
}

/// The subject policy of one row: what it is, which region holds it (a region
/// holds one policy of the class), and what the create states beside the three
/// members the model marks `@required`.
struct Subject {
    kind_name: &'static str,
    region: &'static str,
    created_with: Value,
}

/// One request's worth of duplication: the members it states in the request BODY
/// and, identically, inside the replacement configuration structure.
struct Row {
    case: &'static str,
    /// The subject's kind, so a row names the policy it is stated against.
    subject: usize,
    /// The members stated twice, with the value each is stated with, in the order
    /// the refusal must name them — the order `PolicyDetails` declares them.
    duplicated: Vec<(&'static str, Value)>,
}

/// The policies the rows are stated against: both kinds of default policy, and a
/// policy of the MultiAvailabilityZone class — which the service reports with
/// `DefaultPolicy: false`.
fn subjects() -> Vec<Subject> {
    vec![
        Subject {
            kind_name: DEFAULT_POLICY_KIND,
            region: "eu-north-1",
            created_with: json!({"DefaultPolicy": "VOLUME"}),
        },
        Subject {
            kind_name: DEFAULT_POLICY_KIND,
            region: "eu-west-1",
            created_with: json!({"DefaultPolicy": "INSTANCE"}),
        },
        Subject {
            kind_name: MULTI_AVAILABILITY_ZONE_POLICY_KIND,
            region: "us-east-1",
            created_with: json!({
                "PolicyClass": MULTI_AVAILABILITY_ZONE_POLICY_CLASS,
                "CrossRegionCopyConfiguration": copy_configuration(1, "us-west-2"),
            }),
        },
    ]
}

/// The rows: each kind of policy, stating in both places the members its own
/// documentation admits for it.
///
/// A default policy admits the whole `[Default policies only]` set; a policy of
/// the class admits the members whose sentence names it beside the default ones
/// (`CopyTags`, "[Default and MultiAvailabilityZone policies only]", and
/// `Exclusions`) plus the member its class alone takes
/// (`CrossRegionCopyConfiguration`, "[MultiAvailabilityZone policies only]").
/// Source: `smithy_query(query="shape", shape="UpdateLifecyclePolicyRequest")`
/// and `smithy_query(query="shape", shape="PolicyDetails")`.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a default policy restating the creation frequency",
            subject: 0,
            duplicated: vec![("CreateInterval", json!(3))],
        },
        Row {
            case: "a default policy restating the tag copying",
            subject: 0,
            duplicated: vec![("CopyTags", json!(true))],
        },
        Row {
            case: "a default AMI policy restating the exclusions structure",
            subject: 1,
            duplicated: vec![("Exclusions", json!({"ExcludeBootVolumes": true}))],
        },
        Row {
            case: "a default AMI policy restating three members at once",
            subject: 1,
            duplicated: vec![
                ("RetainInterval", json!(10)),
                ("CopyTags", json!(false)),
                ("ExtendDeletion", json!(true)),
            ],
        },
        Row {
            case: "a MultiAvailabilityZone policy restating the tag copying",
            subject: 2,
            duplicated: vec![("CopyTags", json!(true))],
        },
        Row {
            case: "a MultiAvailabilityZone policy restating the exclusions structure",
            subject: 2,
            duplicated: vec![("Exclusions", json!({"ExcludeVolumeTypes": ["gp3"]}))],
        },
        Row {
            case: "a MultiAvailabilityZone policy restating both members it admits",
            subject: 2,
            duplicated: vec![
                ("CopyTags", json!(false)),
                ("Exclusions", json!({"ExcludeBootVolumes": false})),
            ],
        },
        Row {
            case: "a MultiAvailabilityZone policy restating its cross-Region copy settings",
            subject: 2,
            duplicated: vec![(
                "CrossRegionCopyConfiguration",
                copy_configuration(12, "eu-central-1"),
            )],
        },
    ]
}

/// The create of one subject, as a client sends it.
fn create_request(subject: &Subject, description: &str) -> Value {
    let mut request = json!({
        "ExecutionRoleArn": role_arn(),
        "Description": description,
        "State": "ENABLED",
    });
    let body = request.as_object_mut().expect("the request is an object");
    for (name, value) in subject
        .created_with
        .as_object()
        .expect("the created-with members are an object")
    {
        body.insert(name.clone(), value.clone());
    }
    request
}

/// The refusal this row must get: the kind of policy it addresses, then the body
/// members it stated twice.
fn expected_message(kind_name: &str, duplicated: &[(&'static str, Value)]) -> String {
    let names: Vec<&str> = duplicated.iter().map(|(member, _)| *member).collect();
    format!(
        "a {kind_name} policy specifies {} either in the request body or in \
         {POLICY_DETAILS_MEMBER}, but not both",
        names.join(", ")
    )
}

/// Each kind of policy's "stated in both places" refusal names that kind, and the
/// policy it is answered for is left exactly as it was.
#[tokio::test]
async fn the_stated_twice_refusal_names_the_kind_of_policy_it_is_about() {
    let router = emulator();
    let subjects = subjects();
    let mut subject_ids: Vec<String> = Vec::new();
    let mut stored: Vec<Value> = Vec::new();

    for subject in &subjects {
        let created = create(
            &router,
            subject.region,
            create_request(subject, "a policy to patch"),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "the {} subject policy must be created, got {} with {:?}",
            subject.kind_name, created.status, created.body
        );
        let id = created.policy_id();
        let read = get(&router, subject.region, &id).await;
        // The service's own report of the kind: a policy of the class is not a
        // default policy.
        assert_eq!(
            at(read.policy(), "/DefaultPolicy"),
            json!(subject.kind_name == DEFAULT_POLICY_KIND),
            "the {} subject must report DefaultPolicy {}, got {:?}",
            subject.kind_name,
            subject.kind_name == DEFAULT_POLICY_KIND,
            at(read.policy(), "/DefaultPolicy")
        );
        stored.push(at(read.policy(), "/PolicyDetails"));
        subject_ids.push(id);
    }

    for row in rows() {
        let subject = &subjects[row.subject];
        let case = row.case;
        let mut patch = json!({});
        let mut details = json!({"PolicyLanguage": SIMPLIFIED_POLICY_LANGUAGE});
        for (member, value) in &row.duplicated {
            patch[*member] = value.clone();
            details[*member] = value.clone();
        }
        patch[POLICY_DETAILS_MEMBER] = details;

        let answer = update(&router, subject.region, &subject_ids[row.subject], patch).await;
        assert_eq!(
            answer.status, INVALID_REQUEST_STATUS,
            "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with {:?}",
            answer.status, answer.body
        );
        assert!(
            answer.error_code().ends_with(INVALID_REQUEST_EXCEPTION),
            "case {case:?}: expected the modelled {INVALID_REQUEST_EXCEPTION}, got {:?}",
            answer.error_code()
        );
        assert_eq!(
            at(&answer.body, "/Code"),
            json!(INVALID_PARAMETER_CODE),
            "case {case:?}: expected Code {INVALID_PARAMETER_CODE:?}, got {:?}",
            at(&answer.body, "/Code")
        );

        let expected = expected_message(subject.kind_name, &row.duplicated);
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected the refusal {expected:?}, got {:?}",
            answer.message()
        );
        // And it names no OTHER kind of policy than the one it is about.
        for other in [DEFAULT_POLICY_KIND, MULTI_AVAILABILITY_ZONE_POLICY_KIND] {
            if other == subject.kind_name {
                continue;
            }
            assert!(
                !answer.message().contains(&format!("a {other} policy")),
                "case {case:?}: a {} policy must not be called a {other} policy, got {:?}",
                subject.kind_name,
                answer.message()
            );
        }

        // The structure and the very members the request duplicated, in order.
        let listed: Vec<Value> = std::iter::once(json!(POLICY_DETAILS_MEMBER))
            .chain(row.duplicated.iter().map(|(member, _)| json!(member)))
            .collect();
        assert_eq!(
            at(&answer.body, "/MutuallyExclusiveParameters"),
            Value::Array(listed.clone()),
            "case {case:?}: expected MutuallyExclusiveParameters {:?}, got {:?}",
            Value::Array(listed),
            at(&answer.body, "/MutuallyExclusiveParameters")
        );

        let read = get(&router, subject.region, &subject_ids[row.subject]).await;
        assert_eq!(
            at(read.policy(), "/PolicyDetails"),
            stored[row.subject],
            "case {case:?}: a refused update must leave the stored configuration alone, got {:?}",
            at(read.policy(), "/PolicyDetails")
        );
    }
}

/// The same policy, stating the same members ONCE, is updated — so each row above
/// is refused for stating its member twice and for nothing else, and the kind
/// named is the kind of the policy addressed rather than of the member stated.
#[tokio::test]
async fn one_place_each_is_accepted_for_the_kind_that_admits_the_member() {
    let router = emulator();
    let region = "ap-south-1";
    let created = create(
        &router,
        region,
        json!({
            "ExecutionRoleArn": role_arn(),
            "Description": "a MultiAvailabilityZone policy to patch",
            "State": "ENABLED",
            "PolicyClass": MULTI_AVAILABILITY_ZONE_POLICY_CLASS,
            "CrossRegionCopyConfiguration": copy_configuration(1, "us-west-2"),
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the subject policy must be created, got {} with {:?}",
        created.status, created.body
    );
    let id = created.policy_id();

    let accepted: Vec<(&str, Value, &str, Value)> = vec![
        (
            "the tag copying in the request body alone",
            json!({"CopyTags": true}),
            "/PolicyDetails/CopyTags",
            json!(true),
        ),
        (
            "the exclusions inside the configuration structure alone",
            json!({
                POLICY_DETAILS_MEMBER: {
                    "PolicyLanguage": SIMPLIFIED_POLICY_LANGUAGE,
                    "Exclusions": {"ExcludeVolumeTypes": ["gp3"]},
                },
            }),
            "/PolicyDetails/Exclusions",
            json!({"ExcludeVolumeTypes": ["gp3"]}),
        ),
        (
            "the cross-Region copy settings in the request body alone",
            json!({"CrossRegionCopyConfiguration": copy_configuration(12, "eu-central-1")}),
            "/PolicyDetails/CrossRegionCopyConfiguration",
            copy_configuration(12, "eu-central-1"),
        ),
    ];
    for (case, patch, pointer, expected) in accepted {
        let answer = update(&router, region, &id, patch).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        );
        let read = get(&router, region, &id).await;
        assert_eq!(
            at(read.policy(), pointer),
            expected,
            "case {case:?}: expected {pointer} to report {expected:?}, got {:?}",
            at(read.policy(), pointer)
        );
    }
}
