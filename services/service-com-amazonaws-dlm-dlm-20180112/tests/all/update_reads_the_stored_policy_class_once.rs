// SPDX-License-Identifier: CC0-1.0

//! Every admission rule an `UpdateLifecyclePolicy` is judged by reads the
//! stored policy's MultiAvailabilityZone class from ONE derivation, end to end
//! over HTTP.
//!
//! The rule under test: whether a stored policy carries the class that creates a
//! MultiAvailabilityZone policy is a fact about the RECORD — the class is fixed
//! when the policy is created, `UpdateLifecyclePolicyRequest` declaring no
//! `PolicyClass` member (`smithy_query(query="shape",
//! shape="UpdateLifecyclePolicyRequest")`) — so every rule that reads it reads
//! the same derivation: which `[Default policies only]` parameters the update
//! admits, whether it admits the `[MultiAvailabilityZone policies only]`
//! parameter, and which target resource type the members documented for one
//! target are judged against ("For MultiAvailabilityZone policies, this value is
//! always `VOLUME`", `smithy_query(query="doc", shape="PolicyDetails",
//! member="ResourceType")`). A policy the read path calls a
//! MultiAvailabilityZone policy is therefore updated as one, and a policy of any
//! other kind is not.
//!
//! The rows span the three rules that fact decides, both of its values for each
//! of them, every other kind of policy an update can address (a default policy
//! for EBS snapshots, a default policy for EBS-backed AMIs and a custom policy of
//! no class), the members the class admits beside the default policies and the
//! ones it does not, and a refusal naming two members at once.
//!
//! Every case drives the router, so each one exercises routing, deserialization,
//! the handler, the persisted record and serialization — the path on which a
//! rule reading the class one way while the record reports it another can be
//! seen.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these requests are signed for.
const REGION: &str = "us-east-1";

/// A destination Region for the cross-Region copy settings: `Destinations` says
/// "you can't specify the Region in which the policy is created"
/// (`smithy_query(query="doc", shape="CrossRegionCopyConfiguration",
/// member="Destinations")`), so it is another Region than [`REGION`].
const COPY_DESTINATION: &str = "us-west-2";

/// The one `PolicyClassValues` member (`smithy_query(query="shape",
/// shape="PolicyClassValues")`), the class that "Creates a MultiAvailabilityZone
/// policy".
const MULTI_AVAILABILITY_ZONE_POLICY: &str = "MULTI_AVAILABILITY_ZONE_POLICY";

/// The `ResourceTypeValues` member the class fixes as the target of a policy of
/// that class, and the other member of the same enum
/// (`smithy_query(query="shape", shape="ResourceTypeValues")`).
const CLASS_TARGET: &str = "VOLUME";
const OTHER_TARGET: &str = "INSTANCE";

/// The `PolicyTypeValues` member a snapshot policy manages
/// (`smithy_query(query="shape", shape="PolicyTypeValues")`).
const SNAPSHOT_TYPE: &str = "EBS_SNAPSHOT_MANAGEMENT";

/// How a refusal names the kind of policy the `[Default policies only]`
/// parameters belong to, and the kind the `[MultiAvailabilityZone policies
/// only]` parameter belongs to.
const DEFAULT_POLICY_KIND: &str = "default";
const MULTI_AVAILABILITY_ZONE_POLICY_KIND: &str = "MultiAvailabilityZone";

/// The modelled client error a refused parameter is answered with, its
/// `@httpError` status and its `Code`.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

/// An `ExecutionRoleArn` in the emulator's own account, so `iam:PassRole` is
/// granted.
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/AWSDataLifecycleManagerDefaultRole",
        engine::emulator_account_id()
    )
}

/// One emulator: a router carrying only this service, over one shared engine.
///
/// One per case, because "You can create one MultiAvailabilityZone policy per
/// Region" (`smithy_query(query="doc", shape="CreateLifecyclePolicyRequest",
/// member="PolicyClass")`).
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
        self.body["Message"]
            .as_str()
            .or_else(|| self.body["message"].as_str())
            .unwrap_or_default()
    }
}

/// A SigV4 credential scope naming this service — what routes the request to dlm.
fn signed_for(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/dlm/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("dlm.{REGION}.amazonaws.com"))
        .header("authorization", signed_for(REGION));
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

/// The cross-Region copy settings a policy of the class states: `CopyInterval`
/// is `{Interval, IntervalUnit}` and `Destinations` a list of
/// `CrossRegionCopyTarget` (`smithy_query(query="shape",
/// shape="CrossRegionCopyConfiguration")`).
fn copy_configuration() -> Value {
    json!({
        "CopyInterval": {"Interval": 1, "IntervalUnit": "HOURS"},
        "Destinations": [{"TargetRegion": COPY_DESTINATION}],
    })
}

/// Which KIND of policy a row addresses: the class under test, and every other
/// kind an update can address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A policy of the MultiAvailabilityZone class.
    MultiAvailabilityZone,
    /// A default policy for EBS snapshots, which targets volumes like the class.
    DefaultVolume,
    /// A default policy for EBS-backed AMIs, which targets instances.
    DefaultInstance,
    /// A custom policy of no class, which is neither a default policy nor a
    /// policy of the class.
    Custom,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::MultiAvailabilityZone => "a MultiAvailabilityZone policy",
            Kind::DefaultVolume => "a default VOLUME policy",
            Kind::DefaultInstance => "an INSTANCE default policy",
            Kind::Custom => "a custom policy",
        }
    }

    /// The create of a policy of this kind, which carries the members the model
    /// marks `@required` plus whatever makes it that kind.
    fn create_request(self, case: &str) -> Value {
        let mut request = json!({
            "ExecutionRoleArn": role_arn(),
            "Description": description(case),
            "State": "ENABLED",
        });
        match self {
            Kind::MultiAvailabilityZone => {
                request["PolicyClass"] = json!(MULTI_AVAILABILITY_ZONE_POLICY)
            }
            Kind::DefaultVolume => request["DefaultPolicy"] = json!(CLASS_TARGET),
            Kind::DefaultInstance => request["DefaultPolicy"] = json!(OTHER_TARGET),
            Kind::Custom => {
                request["PolicyDetails"] = json!({
                    "PolicyType": SNAPSHOT_TYPE,
                    "ResourceTypes": [CLASS_TARGET],
                    "TargetTags": [{"Key": "backup", "Value": "daily"}],
                    "Schedules": [{
                        "Name": "daily",
                        "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"},
                        "RetainRule": {"Count": 7},
                    }],
                })
            }
        }
        request
    }
}

/// `text` as a `PolicyDescription`: the member is `@pattern(^[0-9A-Za-z _-]+$)`
/// and `@length(0..500)` (`smithy_query(query="shape",
/// shape="PolicyDescription")`), so anything else a case name spells is written
/// as a dash.
fn description(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, ' ' | '_' | '-') {
                character
            } else {
                '-'
            }
        })
        .take(500)
        .collect()
}

/// How this service states the refusal of parameters belonging to ONE kind of
/// policy, stated for a policy of another kind.
fn supported_for_one_kind_only(parameters: &[&str], policy_kind: &str) -> String {
    let (parameter, is) = if parameters.len() == 1 {
        ("parameter", "is")
    } else {
        ("parameters", "are")
    };
    format!(
        "The {parameter} {} {is} supported for {policy_kind} policies only.",
        parameters.join(", ")
    )
}

/// How it states the refusal of members the resource type a policy targets does
/// not admit.
fn invalid_for_target(target: &str, members: &[&str]) -> String {
    format!(
        "The following parameter(s) are invalid for Resource Type {{{target}}}: {}",
        members.join(", ")
    )
}

/// What the update must answer.
enum Expected {
    /// Accepted, and a later read reports each member at the pointer named,
    /// relative to the policy the read answers.
    Accepted(Vec<(&'static str, Value)>),
    /// Refused with this message, leaving the stored configuration as it was.
    Refused(String),
}

/// One row: the kind of policy to create, the update's request body, and what
/// must happen.
struct Row {
    case: &'static str,
    kind: Kind,
    request: Value,
    expected: Expected,
}

/// The table: every rule the stored class decides, in both of its values.
fn rows() -> Vec<Row> {
    vec![
        // The `[Default policies only]` admission set, read against the class.
        Row {
            case: "CopyTags, which the class takes beside the default policies, \
                   patched onto a policy of the class",
            kind: Kind::MultiAvailabilityZone,
            request: json!({"CopyTags": true}),
            expected: Expected::Accepted(vec![("/PolicyDetails/CopyTags", json!(true))]),
        },
        Row {
            case: "Exclusions, which the class takes too, patched onto a policy of the class",
            kind: Kind::MultiAvailabilityZone,
            request: json!({"Exclusions": {"ExcludeTags": [{"Key": "skip", "Value": "true"}]}}),
            expected: Expected::Accepted(vec![(
                "/PolicyDetails/Exclusions/ExcludeTags/0/Key",
                json!("skip"),
            )]),
        },
        Row {
            case: "CreateInterval, a default policies only parameter, \
                   patched onto a policy of the class",
            kind: Kind::MultiAvailabilityZone,
            request: json!({"CreateInterval": 3}),
            expected: Expected::Refused(supported_for_one_kind_only(
                &["CreateInterval"],
                DEFAULT_POLICY_KIND,
            )),
        },
        Row {
            case: "CrossRegionCopyTargets, which the class is told to state as \
                   CrossRegionCopyConfiguration instead",
            kind: Kind::MultiAvailabilityZone,
            request: json!({"CrossRegionCopyTargets": [{"TargetRegion": COPY_DESTINATION}]}),
            expected: Expected::Refused(supported_for_one_kind_only(
                &["CrossRegionCopyTargets"],
                DEFAULT_POLICY_KIND,
            )),
        },
        Row {
            case: "two default policies only parameters at once on a policy of the class",
            kind: Kind::MultiAvailabilityZone,
            request: json!({"RetainInterval": 9, "ExtendDeletion": true}),
            expected: Expected::Refused(supported_for_one_kind_only(
                &["RetainInterval", "ExtendDeletion"],
                DEFAULT_POLICY_KIND,
            )),
        },
        Row {
            // The same member the class admits, on a policy of NO class: the
            // admission follows the class the record carries, not the member.
            case: "CopyTags patched onto a custom policy of no class",
            kind: Kind::Custom,
            request: json!({"CopyTags": true}),
            expected: Expected::Refused(supported_for_one_kind_only(
                &["CopyTags"],
                DEFAULT_POLICY_KIND,
            )),
        },
        Row {
            case: "CreateInterval patched onto a default policy, which takes it",
            kind: Kind::DefaultVolume,
            request: json!({"CreateInterval": 3}),
            expected: Expected::Accepted(vec![("/PolicyDetails/CreateInterval", json!(3))]),
        },
        // The `[MultiAvailabilityZone policies only]` parameter, read against the
        // same fact.
        Row {
            case: "CrossRegionCopyConfiguration patched onto a policy of the class",
            kind: Kind::MultiAvailabilityZone,
            request: json!({"CrossRegionCopyConfiguration": copy_configuration()}),
            expected: Expected::Accepted(vec![(
                "/PolicyDetails/CrossRegionCopyConfiguration/Destinations/0/TargetRegion",
                json!(COPY_DESTINATION),
            )]),
        },
        Row {
            case: "CrossRegionCopyConfiguration patched onto a default policy",
            kind: Kind::DefaultVolume,
            request: json!({"CrossRegionCopyConfiguration": copy_configuration()}),
            expected: Expected::Refused(supported_for_one_kind_only(
                &["CrossRegionCopyConfiguration"],
                MULTI_AVAILABILITY_ZONE_POLICY_KIND,
            )),
        },
        Row {
            case: "CrossRegionCopyConfiguration patched onto a custom policy of no class",
            kind: Kind::Custom,
            request: json!({"CrossRegionCopyConfiguration": copy_configuration()}),
            expected: Expected::Refused(supported_for_one_kind_only(
                &["CrossRegionCopyConfiguration"],
                MULTI_AVAILABILITY_ZONE_POLICY_KIND,
            )),
        },
        // And the target resource type the class FIXES, which the members
        // documented for one target are judged against.
        Row {
            case: "ExcludeBootVolumes, documented for policies that target volumes, \
                   patched onto a policy of the class",
            kind: Kind::MultiAvailabilityZone,
            request: json!({"Exclusions": {"ExcludeBootVolumes": true}}),
            expected: Expected::Accepted(vec![(
                "/PolicyDetails/Exclusions/ExcludeBootVolumes",
                json!(true),
            )]),
        },
        Row {
            case: "ExcludeVolumeTypes, documented for the same target, \
                   patched onto a policy of the class",
            kind: Kind::MultiAvailabilityZone,
            request: json!({"Exclusions": {"ExcludeVolumeTypes": ["gp2", "io1"]}}),
            expected: Expected::Accepted(vec![(
                "/PolicyDetails/Exclusions/ExcludeVolumeTypes",
                json!(["gp2", "io1"]),
            )]),
        },
        Row {
            // The same member on a policy that holds the OTHER target, so the
            // refusal names that target: the target follows the record, exactly
            // as the class does.
            case: "ExcludeBootVolumes patched onto an INSTANCE default policy",
            kind: Kind::DefaultInstance,
            request: json!({"Exclusions": {"ExcludeBootVolumes": true}}),
            expected: Expected::Refused(invalid_for_target(OTHER_TARGET, &["ExcludeBootVolumes"])),
        },
    ]
}

/// Assert `answer` is the modelled refusal stating `message`.
fn assert_refused(case: &str, answer: &Answer, message: &str) {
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
    assert_eq!(
        answer.message(),
        message,
        "case {case:?}: expected {message:?}, got {:?}",
        answer.message()
    );
}

/// Create the row's policy and answer its id.
async fn created(router: &MultiServiceRouter, case: &str, kind: Kind) -> String {
    let answer = create(router, kind.create_request(case)).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: {} must be created, got {} with {:?}",
        kind.label(),
        answer.status,
        answer.body
    );
    answer.policy_id()
}

/// RULE — one update reads the stored policy's MultiAvailabilityZone class once:
/// the `[Default policies only]` set it admits, the `[MultiAvailabilityZone
/// policies only]` parameter it admits and the target its members are judged
/// against all follow the class the record carries, so every rule admits the
/// members of the kind of policy a read calls it.
#[tokio::test]
async fn every_admission_rule_reads_the_stored_class_the_same_way() {
    for Row {
        case,
        kind,
        request,
        expected,
    } in rows()
    {
        let router = emulator();
        let id = created(&router, case, kind).await;
        let before = at(get(&router, &id).await.policy(), "/PolicyDetails");

        let answer = update(&router, &id, request).await;
        match expected {
            Expected::Accepted(reports) => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: the update must be accepted, got {} with {:?}",
                    answer.status, answer.body
                );
                let read = get(&router, &id).await;
                for (pointer, expected) in reports {
                    let actual = at(read.policy(), pointer);
                    assert_eq!(
                        actual, expected,
                        "case {case:?}: expected {pointer} to report {expected:?}, got {actual:?}"
                    );
                }
            }
            Expected::Refused(message) => {
                assert_refused(case, &answer, &message);
                let after = at(get(&router, &id).await.policy(), "/PolicyDetails");
                assert_eq!(
                    after, before,
                    "case {case:?}: a refused update must leave the stored configuration as it \
                     was, got {after:?}"
                );
            }
        }
    }
}
