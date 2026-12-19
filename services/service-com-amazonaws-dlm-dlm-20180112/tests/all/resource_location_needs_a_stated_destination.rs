// SPDX-License-Identifier: CC0-1.0

//! What a write materializes onto a configuration that states NOTHING for the
//! member to be read off, end to end over HTTP.
//!
//! The rule under test: the `PolicyDetails$ResourceLocations` a write fills in
//! for a configuration that states none is read off the creation destinations
//! that configuration's own schedules state — "The allowed destinations depend on
//! the location of the targeted resources" (`smithy_query(query="doc",
//! shape="CreateRule", member="Location")`) paired with where
//! `PolicyDetails$ResourceLocations` says those resources live
//! (`smithy_query(query="doc", shape="PolicyDetails",
//! member="ResourceLocations")`) — so a configuration that configures NO SCHEDULE
//! states no destination for a location to be read off and gets none filled in:
//! the member stays exactly as the request left it, unstated.
//!
//! The rows differ along what the rule generalises over: which kind of policy
//! configures no schedule (a MultiAvailabilityZone policy, whose replacement
//! structure is complete stating nothing, and an event-based policy, which
//! configures an `EventSource` and `Actions` instead), what such a policy holds
//! when the update arrives, what the replacement structure beside it states, and
//! — as the other half of the same rule — every destination a configuration that
//! DOES configure a schedule can state, each of which still gets the one location
//! whose documented bullet allows it.
//!
//! Every case drives the router, so each one exercises routing, deserialization,
//! the handler, the persisted record and serialization — the only path on which a
//! member invented by a write can be seen.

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

/// The destination a schedule states and the `ResourceLocationValues` member
/// whose own bullet allows it, as `CreateRule$Location` pairs them: resources in
/// a Region must create their snapshots in the same Region (`CLOUD`), resources
/// in a Local Zone may use the same Local Zone or its parent Region, and
/// resources on an Outpost may use the same Outpost or its parent Region. The
/// unstated destination asks for the member's documented default, `CLOUD`.
/// Source: `smithy_query(query="shape", shape="LocationValues")` and
/// `smithy_query(query="shape", shape="ResourceLocationValues")`.
const DESTINATION_PAIRING: [(Option<&str>, &str); 4] = [
    (None, "CLOUD"),
    (Some("CLOUD"), "CLOUD"),
    (Some("LOCAL_ZONE"), "LOCAL_ZONE"),
    (Some("OUTPOST_LOCAL"), "OUTPOST"),
];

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

/// An event-based policy's configuration: `EventSource` and `Actions`, the two
/// members such a policy is built from, and no schedule at all.
fn event_based_details() -> Value {
    json!({
        "PolicyType": "EVENT_BASED_POLICY",
        "EventSource": {
            "Type": "MANAGED_CWE",
            "Parameters": {
                "EventType": "shareSnapshot",
                "SnapshotOwner": ["000000000000"],
                "DescriptionRegex": "^.*$",
            },
        },
        "Actions": [{
            "Name": "copy",
            "CrossRegionCopy": [{
                "Target": "us-west-2",
                "EncryptionConfiguration": {"Encrypted": false},
                "RetainRule": {"Interval": 1, "IntervalUnit": "DAYS"},
            }],
        }],
    })
}

/// A custom snapshot policy's configuration whose single schedule creates its
/// snapshots in `destination` (or states no destination at all), stating no
/// `ResourceLocations` of its own.
fn snapshot_details(destination: Option<&str>) -> Value {
    let mut create_rule = json!({"Interval": 24, "IntervalUnit": "HOURS"});
    if let Some(destination) = destination {
        create_rule["Location"] = json!(destination);
    }
    json!({
        "PolicyType": "EBS_SNAPSHOT_MANAGEMENT",
        "ResourceTypes": ["VOLUME"],
        "TargetTags": [{"Key": "backup", "Value": "daily"}],
        "Schedules": [{
            "Name": "daily",
            "CreateRule": create_rule,
            "RetainRule": {"Count": 7},
        }],
    })
}

/// One row of the no-schedule table: what the create states beside the three
/// required members, and the replacement `PolicyDetails` structure the update
/// states.
struct Row {
    case: &'static str,
    created_with: Value,
    replacement: Value,
}

/// The exclusions one row restates (`smithy_query(query="shape",
/// shape="Exclusions")`).
fn excluded_tags() -> Value {
    json!({"ExcludeTags": [{"Key": "tier", "Value": "dev"}]})
}

/// The cross-Region copy settings of a MultiAvailabilityZone policy
/// (`smithy_query(query="shape", shape="CrossRegionCopyConfiguration")`).
fn copy_configuration() -> Value {
    json!({
        "CopyInterval": {"Interval": 1, "IntervalUnit": "HOURS"},
        "Destinations": [{"TargetRegion": "us-west-2"}],
    })
}

/// The table: every kind of policy that configures no schedule, against the
/// replacement structures an update of one can state.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a MultiAvailabilityZone policy holding nothing, replaced by an empty structure",
            created_with: json!({"PolicyClass": MULTI_AVAILABILITY_ZONE_POLICY}),
            replacement: json!({}),
        },
        Row {
            case: "a MultiAvailabilityZone policy holding its copy settings",
            created_with: json!({
                "PolicyClass": MULTI_AVAILABILITY_ZONE_POLICY,
                "CopyTags": true,
                "CrossRegionCopyConfiguration": copy_configuration(),
            }),
            replacement: json!({}),
        },
        Row {
            case: "a MultiAvailabilityZone policy whose replacement restates CopyTags",
            created_with: json!({
                "PolicyClass": MULTI_AVAILABILITY_ZONE_POLICY,
                "CopyTags": false,
            }),
            replacement: json!({"CopyTags": true}),
        },
        Row {
            case: "a MultiAvailabilityZone policy whose replacement states other exclusions",
            created_with: json!({
                "PolicyClass": MULTI_AVAILABILITY_ZONE_POLICY,
                "Exclusions": excluded_tags(),
            }),
            replacement: json!({"Exclusions": {"ExcludeBootVolumes": true}}),
        },
        Row {
            case: "an event-based policy, which configures an EventSource instead",
            created_with: json!({"PolicyDetails": event_based_details()}),
            replacement: event_based_details(),
        },
    ]
}

/// RULE — a configuration that configures no schedule states no creation
/// destination for a resource location to be read off, so neither write path
/// fills one in and every read of such a policy reports the member exactly as the
/// requests left it: unstated.
#[tokio::test]
async fn a_configuration_with_no_schedules_gets_no_resource_location() {
    for Row {
        case,
        created_with,
        replacement,
    } in rows()
    {
        // One emulator per row: "You can create one MultiAvailabilityZone policy
        // per Region."
        let router = emulator();
        let created = create(&router, create_request(created_with)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must be accepted, got {} with {:?}",
            created.status, created.body
        );
        let id = created.policy_id();

        let before = at(get(&router, &id).await.policy(), "/PolicyDetails");
        assert_eq!(
            at(&before, "/ResourceLocations"),
            Value::Null,
            "case {case:?}: the create must invent no ResourceLocations, got {:?}",
            at(&before, "/ResourceLocations")
        );

        let answer = update(
            &router,
            &id,
            json!({"Description": "renamed", "PolicyDetails": replacement}),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the update must be accepted, got {} with {:?}",
            answer.status, answer.body
        );

        let after = at(get(&router, &id).await.policy(), "/PolicyDetails");
        assert_eq!(
            at(&after, "/Schedules"),
            Value::Null,
            "case {case:?}: the policy must still configure no schedule, got {:?}",
            at(&after, "/Schedules")
        );
        assert_eq!(
            at(&after, "/ResourceLocations"),
            Value::Null,
            "case {case:?}: the update must invent no ResourceLocations, got {:?}",
            at(&after, "/ResourceLocations")
        );
    }
}

/// RULE, the other half — a configuration that DOES configure a schedule states a
/// destination for the location to be read off, so each write fills in the one
/// `ResourceLocationValues` member whose documented bullet allows that
/// destination, the member's documented default `CLOUD` included for a schedule
/// that states none.
#[tokio::test]
async fn a_configuration_with_schedules_gets_the_location_its_destination_allows() {
    let router = emulator();

    for (destination, expected) in DESTINATION_PAIRING {
        let case = format!("a schedule creating in {destination:?}");
        let details = snapshot_details(destination);

        let created = create(
            &router,
            create_request(json!({"PolicyDetails": details.clone()})),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must be accepted, got {} with {:?}",
            created.status, created.body
        );
        let id = created.policy_id();
        let read = at(get(&router, &id).await.policy(), "/PolicyDetails");
        assert_eq!(
            at(&read, "/ResourceLocations"),
            json!([expected]),
            "case {case:?}: the create must store the location that destination is allowed \
             under, got {:?}",
            at(&read, "/ResourceLocations")
        );

        // The update runs the same materialization, so a replacement structure
        // stating the same schedule and no resource location owes the same
        // location.
        let answer = update(&router, &id, json!({"PolicyDetails": details})).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the update must be accepted, got {} with {:?}",
            answer.status, answer.body
        );
        let read = at(get(&router, &id).await.policy(), "/PolicyDetails");
        assert_eq!(
            at(&read, "/ResourceLocations"),
            json!([expected]),
            "case {case:?}: the update must store the location that destination is allowed \
             under, got {:?}",
            at(&read, "/ResourceLocations")
        );
    }
}
