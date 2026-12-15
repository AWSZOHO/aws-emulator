// SPDX-License-Identifier: CC0-1.0

//! WHICH configuration an `UpdateLifecyclePolicy` replacement `PolicyDetails`
//! structure speaks for, end to end over HTTP.
//!
//! The rule under test: the structure a request states IS "the configuration of
//! the lifecycle policy" for the kind of policy that keeps its configuration IN
//! it — a default policy's, whose `[Default policies only]` parameters it carries
//! — so a replacement of the structure replaces that configuration WHOLESALE and
//! every parameter the replacement omits goes back to the default its own
//! documentation publishes. A kind of policy that keeps those parameters at the
//! REQUEST-BODY level instead keeps them outside the structure, so a replacement
//! structure speaks only for the parameters it STATES and every parameter it says
//! nothing about keeps the value stored for it. The MultiAvailabilityZone class
//! is such a kind: `CreateLifecyclePolicyRequest$PolicyDetails` gives a create of
//! one the request body as its ONE place ("If you create a MultiAvailabilityZone
//! policy, specify the request parameters in the request body. You can't use the
//! PolicyDetails request structure"), while
//! `UpdateLifecyclePolicyRequest$PolicyDetails` carries no such paragraph ("The
//! configuration of the lifecycle policy. You cannot update the policy type or
//! the resource type"), so an update of one may state a replacement structure and
//! that structure is complete stating none of those parameters.
//!
//! The parameters it covers are the ones such a policy holds: its
//! `CrossRegionCopyConfiguration` ("[MultiAvailabilityZone policies only]"), and
//! the two whose own sentence names that class beside the default ones —
//! `CopyTags` and `Exclusions` ("[Default and MultiAvailabilityZone policies
//! only]"). Source: `smithy_query(query="operation",
//! operation="UpdateLifecyclePolicy")` and `smithy_query(query="doc",
//! shape="PolicyDetails", member="CopyTags")`.
//!
//! The rows differ along what the rule generalises over: which of those
//! parameters the policy holds when the update arrives (one of them, two of them,
//! all three, none), which of them the replacement structure states (none, each
//! of them, a different value for one), whether the request states one in the
//! body beside the structure, and both truth values of the boolean one — with the
//! contrast case, a DEFAULT policy, pinning the wholesale reset the same code
//! path owes the kind that keeps its configuration in the structure.
//!
//! Every case drives the router, so each one exercises routing, deserialization,
//! the handler, the persisted record and serialization — the only path on which a
//! setting silently dropped by a write can be seen.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every case is signed for.
const REGION: &str = "us-east-1";

/// The one `PolicyClassValues` member (`smithy_query(query="shape",
/// shape="PolicyClassValues")`), which "Creates a MultiAvailabilityZone policy".
const MULTI_AVAILABILITY_ZONE_POLICY: &str = "MULTI_AVAILABILITY_ZONE_POLICY";

/// `PolicyDetails$CopyTags`: "If you do not specify a value, the default is
/// `false`" — the value a policy that holds the member but was never configured
/// with one runs on, for every kind of policy the member's sentence names.
const DEFAULT_COPY_TAGS: bool = false;

/// `PolicyDetails$CreateInterval` ("If you do not specify a value, the default is
/// 1") and `PolicyDetails$RetainInterval` ("If you do not specify a value, the
/// default is 7"): the two a default policy's replacement falls back to.
const DEFAULT_CREATE_INTERVAL: i64 = 1;
const DEFAULT_RETAIN_INTERVAL: i64 = 7;

/// An `ExecutionRoleArn` satisfying `^arn:aws(-[a-z]{1,4}){0,2}:iam::\d+:role/`
/// in the emulator's own account, so `iam:PassRole` is granted.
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
}

/// A SigV4 credential scope naming this service in `REGION` — what makes a call a
/// call to that region's endpoint.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/dlm/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("dlm.{REGION}.amazonaws.com"))
        .header("authorization", authorization());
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

async fn create(router: &MultiServiceRouter, request: Value) -> Answer {
    call(router, "POST", "/policies", Some(request)).await
}

async fn get(router: &MultiServiceRouter, id: &str) -> Answer {
    call(router, "GET", &format!("/policies/{id}"), None).await
}

async fn update(router: &MultiServiceRouter, id: &str, request: Value) -> Answer {
    call(router, "PATCH", &format!("/policies/{id}"), Some(request)).await
}

/// The value at `pointer`, or `Value::Null`.
fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// A create request carrying `extra` on top of the three members the model marks
/// `@required`.
fn create_request(extra: Value) -> Value {
    let mut request = json!({
        "ExecutionRoleArn": role_arn(),
        "Description": "a policy under test",
        "State": "ENABLED",
    });
    for (member, value) in extra.as_object().expect("the extra members are an object") {
        request[member] = value.clone();
    }
    request
}

/// The cross-Region copy settings of a MultiAvailabilityZone policy:
/// `{"CopyInterval": {...}, "Destinations": [...]}` (`smithy_query(query="shape",
/// shape="CrossRegionCopyConfiguration")` — `CopyInterval` is `{Interval,
/// IntervalUnit}` with `CopyIntervalUnitValues` `DAYS | HOURS`, and
/// `Destinations` is 1..3 `CrossRegionCopyTarget`).
fn copy_configuration(interval: i64, unit: &str, destinations: &[&str]) -> Value {
    json!({
        "CopyInterval": {"Interval": interval, "IntervalUnit": unit},
        "Destinations": destinations
            .iter()
            .map(|region| json!({"TargetRegion": region}))
            .collect::<Vec<Value>>(),
    })
}

/// One row of the MultiAvailabilityZone table: the parameters the create states
/// in the request body, the update that follows it, and what every parameter of
/// the set must report afterwards.
struct Row {
    case: &'static str,
    /// The request-body parameters the create states beside the class.
    created_with: Value,
    /// The update request, `PolicyDetails` included.
    update: Value,
    /// `/PolicyDetails/<member>` → the value the read must report, `Value::Null`
    /// where the policy holds none.
    reports: Vec<(&'static str, Value)>,
}

/// An exclusion naming the tags of resources the policy skips, and one naming
/// volume kinds (`smithy_query(query="shape", shape="Exclusions")`).
fn excluded_tags() -> Value {
    json!({"ExcludeTags": [{"Key": "tier", "Value": "dev"}]})
}

fn excluded_volumes() -> Value {
    json!({"ExcludeBootVolumes": true, "ExcludeVolumeTypes": ["gp2", "st1"]})
}

/// The table: every combination of what a MultiAvailabilityZone policy holds and
/// what the replacement structure beside it states.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a replacement structure stating nothing at all",
            created_with: json!({
                "CopyTags": true,
                "Exclusions": excluded_tags(),
                "CrossRegionCopyConfiguration": copy_configuration(1, "HOURS", &["us-west-2"]),
            }),
            update: json!({"Description": "renamed", "PolicyDetails": {}}),
            reports: vec![
                ("CopyTags", json!(true)),
                ("Exclusions", excluded_tags()),
                (
                    "CrossRegionCopyConfiguration",
                    copy_configuration(1, "HOURS", &["us-west-2"]),
                ),
            ],
        },
        Row {
            case: "a replacement structure restating the copy settings",
            created_with: json!({
                "CopyTags": true,
                "CrossRegionCopyConfiguration": copy_configuration(1, "HOURS", &["us-west-2"]),
            }),
            update: json!({
                "PolicyDetails": {
                    "CrossRegionCopyConfiguration": copy_configuration(
                        3,
                        "DAYS",
                        &["eu-west-1", "ap-northeast-1"],
                    ),
                },
            }),
            reports: vec![
                ("CopyTags", json!(true)),
                ("Exclusions", Value::Null),
                (
                    "CrossRegionCopyConfiguration",
                    copy_configuration(3, "DAYS", &["eu-west-1", "ap-northeast-1"]),
                ),
            ],
        },
        Row {
            case: "a replacement structure turning CopyTags off",
            created_with: json!({
                "CopyTags": true,
                "CrossRegionCopyConfiguration": copy_configuration(12, "HOURS", &["us-west-2"]),
            }),
            update: json!({"PolicyDetails": {"CopyTags": false}}),
            reports: vec![
                ("CopyTags", json!(false)),
                ("Exclusions", Value::Null),
                (
                    "CrossRegionCopyConfiguration",
                    copy_configuration(12, "HOURS", &["us-west-2"]),
                ),
            ],
        },
        Row {
            case: "a replacement structure turning CopyTags on",
            created_with: json!({
                "CopyTags": false,
                "Exclusions": excluded_volumes(),
            }),
            update: json!({"PolicyDetails": {"CopyTags": true}}),
            reports: vec![
                ("CopyTags", json!(true)),
                ("Exclusions", excluded_volumes()),
                ("CrossRegionCopyConfiguration", Value::Null),
            ],
        },
        Row {
            case: "a replacement structure stating other exclusions",
            created_with: json!({
                "CopyTags": true,
                "Exclusions": excluded_tags(),
                "CrossRegionCopyConfiguration": copy_configuration(2, "DAYS", &["us-west-2"]),
            }),
            update: json!({"PolicyDetails": {"Exclusions": excluded_volumes()}}),
            reports: vec![
                ("CopyTags", json!(true)),
                ("Exclusions", excluded_volumes()),
                (
                    "CrossRegionCopyConfiguration",
                    copy_configuration(2, "DAYS", &["us-west-2"]),
                ),
            ],
        },
        Row {
            case: "a parameter stated in the request body beside the structure",
            created_with: json!({
                "CopyTags": false,
                "CrossRegionCopyConfiguration": copy_configuration(1, "HOURS", &["eu-west-1"]),
            }),
            update: json!({"CopyTags": true, "PolicyDetails": {}}),
            reports: vec![
                ("CopyTags", json!(true)),
                ("Exclusions", Value::Null),
                (
                    "CrossRegionCopyConfiguration",
                    copy_configuration(1, "HOURS", &["eu-west-1"]),
                ),
            ],
        },
        Row {
            case: "a policy that holds none of the parameters",
            created_with: json!({}),
            update: json!({"Description": "renamed", "PolicyDetails": {}}),
            reports: vec![
                ("CopyTags", json!(DEFAULT_COPY_TAGS)),
                ("Exclusions", Value::Null),
                ("CrossRegionCopyConfiguration", Value::Null),
            ],
        },
    ]
}

/// RULE — an update of a policy whose parameters live at the request-body level
/// writes exactly the parameters the request states, wherever it states them, and
/// a replacement `PolicyDetails` structure saying nothing about one of them asks
/// for no change to it.
#[tokio::test]
async fn a_replacement_structure_keeps_the_parameters_it_states_nothing_about() {
    for Row {
        case,
        created_with,
        update: update_request,
        reports,
    } in rows()
    {
        // One emulator per row: "You can create one MultiAvailabilityZone policy
        // per Region."
        let router = emulator();
        let mut body = created_with;
        body["PolicyClass"] = json!(MULTI_AVAILABILITY_ZONE_POLICY);
        let created = create(&router, create_request(body)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must be accepted, got {} with {:?}",
            created.status, created.body
        );
        let id = created.policy_id();

        let answer = update(&router, &id, update_request).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the update must be accepted, got {} with {:?}",
            answer.status, answer.body
        );

        let read = get(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the policy must be readable, got {} with {:?}",
            read.status, read.body
        );
        for (member, expected) in reports {
            let pointer = format!("/PolicyDetails/{member}");
            let actual = at(read.policy(), &pointer);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {pointer} to report {expected:?}, got {actual:?}"
            );
        }
    }
}

/// RULE, the other half — a DEFAULT policy keeps that same configuration INSIDE
/// the structure, so a replacement structure IS its configuration: every
/// parameter the replacement omits goes back to the default its own documentation
/// publishes, and only the resource type an update may not change stays in place.
#[tokio::test]
async fn a_replacement_structure_replaces_a_default_policys_configuration_wholesale() {
    // Both `DefaultPolicyTypeValues` members (`smithy_query(query="shape",
    // shape="DefaultPolicyTypeValues")`), so the reset is pinned for each kind of
    // default policy rather than for one of them.
    for resource_type in ["VOLUME", "INSTANCE"] {
        let case = format!("a default {resource_type} policy");
        let router = emulator();
        let created = create(
            &router,
            create_request(json!({
                "DefaultPolicy": resource_type,
                "CopyTags": true,
                "CreateInterval": 3,
                "RetainInterval": 8,
                "ExtendDeletion": true,
                "CrossRegionCopyTargets": [{"TargetRegion": "us-west-2"}],
                "Exclusions": excluded_tags(),
            })),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must be accepted, got {} with {:?}",
            created.status, created.body
        );
        let id = created.policy_id();

        let answer = update(&router, &id, json!({"PolicyDetails": {}})).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the update must be accepted, got {} with {:?}",
            answer.status, answer.body
        );

        let read = get(&router, &id).await;
        for (member, expected) in [
            ("CopyTags", json!(DEFAULT_COPY_TAGS)),
            ("CreateInterval", json!(DEFAULT_CREATE_INTERVAL)),
            ("RetainInterval", json!(DEFAULT_RETAIN_INTERVAL)),
            ("ExtendDeletion", json!(false)),
            ("CrossRegionCopyTargets", Value::Null),
            ("Exclusions", Value::Null),
            // The one member the replacement does not reset: "You cannot update
            // the policy type or the resource type."
            ("ResourceType", json!(resource_type)),
        ] {
            let pointer = format!("/PolicyDetails/{member}");
            let actual = at(read.policy(), &pointer);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {pointer} to report {expected:?}, got {actual:?}"
            );
        }
    }
}
