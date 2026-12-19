// SPDX-License-Identifier: CC0-1.0

//! The tags a resource carries, read back through `ListTagsForResource`, end to end over
//! HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded
//! request:
//!
//! * `ListTagsForResource` reports exactly the tags the resource its `ResourceArn` names
//!   carries in this service's store — the ones that resource's own create recorded — for
//!   EVERY resource kind this service mints an ARN for, and reports the empty list for a
//!   resource carrying none;
//! * the resource an ARN names is the one that carries that ARN, so an ARN of this service
//!   that no stored record carries — an unminted key, a resource a delete removed, the same
//!   resource in another Region — is a 404 worded for the ARN the request gave;
//! * a value that is no ARN of this service's namespace addresses nothing this API can
//!   reach, so it is refused as bad input before any lookup, naming that value back.
//!
//! The wire harness is the one every suite in this crate shares: `tests/all/*.rs` are
//! modules of ONE test target, so `router`, `call`, `error_code` and `call_signed_for` come
//! from there rather than being copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::destination_and_wireless_device_lifecycle::{
    call, error_code, router, ACCOUNT, REGION,
};
// The signed-for-a-chosen-region dispatch the sibling profile suite already has, and the
// Region a request that names none mints its ARNs in.
use super::device_profile_lifecycle::call_signed_for;
use service_com_amazonaws_iotwireless_iotwireless::state::DEFAULT_REGION;

/// Every resource kind a `ResourceArn` can address, as the service itself lists them, so
/// the table below cannot miss a kind this service grows.
const TAGGABLE_RESOURCE_TYPES: &[&str] =
    service_com_amazonaws_iotwireless_iotwireless::state::TAGGABLE_RESOURCE_TYPES;

/// The sentence a `ResourceArn` that is no ARN of this service is refused with: the fixed
/// text, then the rejected value itself. Spelled out here rather than imported, so a changed
/// sentence fails this suite.
fn invalid_arn_message(resource_arn: &str) -> String {
    format!("Invalid ARN {resource_arn}")
}

/// The sentence an ARN of this service that reaches no stored resource is refused with: the
/// fixed text, then the `ResourceArn` the request gave. Spelled out here rather than
/// imported, for the same reason.
fn arn_not_found_message(resource_arn: &str) -> String {
    format!("Cannot complete the step because resource is not found, with resource ARN {resource_arn}")
}

/// The IAM role a destination and a FUOTA task name.
pub(crate) const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/iotwireless-tags";

/// A key no create in this suite ever minted, in the uuid form this service's ids take.
const UNMINTED_KEY: &str = "4b9f0a1c-6d2e-4f3a-8b7c-5e6d7f809a1b";

/// One taggable resource kind: how one is created, and how its refusals read.
pub(crate) struct Kind {
    pub(crate) case: &'static str,
    /// The create's path.
    pub(crate) uri: &'static str,
    /// The kind as the resource segment of its ARN spells it.
    pub(crate) resource_type: &'static str,
    /// The create body, apart from `Tags`.
    pub(crate) body: Value,
}

/// Every taggable kind, each created with a name unique to `suffix` so one router can hold
/// a whole table of them, and devices registered against the destination `destination`.
pub(crate) fn kinds(suffix: &str, destination: &str) -> Vec<Kind> {
    vec![
        Kind {
            case: "destination",
            uri: "/destinations",
            resource_type: "Destination",
            body: json!({
                "Name": format!("TagDest{suffix}"),
                "ExpressionType": "RuleName",
                "Expression": format!("rule-{suffix}"),
                "RoleArn": ROLE_ARN,
            }),
        },
        Kind {
            case: "wireless device",
            uri: "/wireless-devices",
            resource_type: "WirelessDevice",
            body: json!({ "Type": "LoRaWAN", "DestinationName": destination }),
        },
        Kind {
            case: "wireless gateway",
            uri: "/wireless-gateways",
            resource_type: "WirelessGateway",
            body: json!({ "LoRaWAN": {} }),
        },
        Kind {
            case: "device profile",
            uri: "/device-profiles",
            resource_type: "DeviceProfile",
            body: json!({ "LoRaWAN": {} }),
        },
        Kind {
            case: "service profile",
            uri: "/service-profiles",
            resource_type: "ServiceProfile",
            body: json!({ "LoRaWAN": {} }),
        },
        Kind {
            case: "multicast group",
            uri: "/multicast-groups",
            resource_type: "MulticastGroup",
            body: json!({ "LoRaWAN": { "RfRegion": "US915", "DlClass": "ClassC" } }),
        },
        Kind {
            case: "fuota task",
            uri: "/fuota-tasks",
            resource_type: "FuotaTask",
            body: json!({
                "LoRaWAN": { "RfRegion": "US915" },
                "FirmwareUpdateImage": "s3://fuota-images/tags.bin",
                "FirmwareUpdateRole": ROLE_ARN,
            }),
        },
        Kind {
            case: "wireless gateway task definition",
            uri: "/wireless-gateway-task-definitions",
            resource_type: "WirelessGatewayTaskDefinition",
            body: json!({
                "AutoCreateTasks": false,
                "Update": { "UpdateDataSource": "s3://gateway-firmware/tags.bin" },
            }),
        },
        Kind {
            case: "network analyzer configuration",
            uri: "/network-analyzer-configurations",
            resource_type: "NetworkAnalyzerConfiguration",
            body: json!({ "Name": format!("TagCfg{suffix}") }),
        },
    ]
}

/// One tag set a create may carry, and what a later read must report for it.
struct TagCase {
    case: &'static str,
    /// The `Tags` the create carries; `None` leaves the member out entirely.
    tags: Option<Value>,
}

/// The tag sets the table spans: no member at all, an empty list, one pair, several pairs,
/// a pair whose value is empty (`TagValue`'s published length floor is 0), and two keys
/// differing only in case (`TagKey` is case-sensitive).
/// Source: `smithy_query(query="shape", shape="Tag,TagList")`.
fn tag_cases() -> Vec<TagCase> {
    vec![
        TagCase {
            case: "no Tags member",
            tags: None,
        },
        TagCase {
            case: "an empty list",
            tags: Some(json!([])),
        },
        TagCase {
            case: "one tag",
            tags: Some(json!([{ "Key": "stage", "Value": "test" }])),
        },
        TagCase {
            case: "several tags",
            tags: Some(json!([
                { "Key": "owner", "Value": "fleet-a" },
                { "Key": "stage", "Value": "prod" },
                { "Key": "cost-centre", "Value": "4711" },
            ])),
        },
        TagCase {
            case: "a tag with an empty value",
            tags: Some(json!([{ "Key": "unset", "Value": "" }])),
        },
        TagCase {
            case: "keys differing only in case",
            tags: Some(json!([
                { "Key": "Env", "Value": "upper" },
                { "Key": "env", "Value": "lower" },
            ])),
        },
    ]
}

/// The `(Key, Value)` pairs a tag list carries, sorted, so a comparison is of the SET of
/// tags rather than of one order a response happened to use.
pub(crate) fn pairs(tags: &Value) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = tags
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|tag| {
            (
                tag["Key"].as_str().unwrap_or_default().to_string(),
                tag["Value"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    pairs.sort();
    pairs
}

/// Read a resource's tags: `GET /tags?resourceArn=<arn>`, the binding the model publishes.
pub(crate) async fn list_tags(
    router: &MultiServiceRouter,
    resource_arn: &str,
) -> (StatusCode, Value) {
    call(
        router,
        Method::GET,
        &format!("/tags?resourceArn={resource_arn}"),
        None,
    )
    .await
}

/// Create one destination the wireless devices below register against.
pub(crate) async fn seed_destination(router: &MultiServiceRouter, name: &str) {
    let (status, body) = call(
        router,
        Method::POST,
        "/destinations",
        Some(json!({
            "Name": name,
            "ExpressionType": "RuleName",
            "Expression": "rule-for-tag-host",
            "RoleArn": ROLE_ARN,
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "seeding destination {name}: expected 201, got {status} {body}"
    );
}

/// The create body for `kind` carrying `tags`.
pub(crate) fn body_with(kind: &Kind, tags: &Option<Value>) -> Value {
    let mut body = kind.body.clone();
    if let Some(tags) = tags {
        body["Tags"] = tags.clone();
    }
    body
}

/// Every taggable kind is covered by the table, so a kind this service grows cannot go
/// untested.
#[test]
fn the_table_covers_every_taggable_resource_kind() {
    let covered: Vec<&str> = kinds("Cover", "Host")
        .iter()
        .map(|kind| kind.resource_type)
        .collect();
    for resource_type in TAGGABLE_RESOURCE_TYPES {
        assert!(
            covered.contains(resource_type),
            "the table must cover the taggable kind {resource_type:?}, covered: {covered:?}"
        );
    }
    assert_eq!(
        covered.len(),
        TAGGABLE_RESOURCE_TYPES.len(),
        "the table must cover each kind once, covered: {covered:?}"
    );
}

/// A read reports exactly the tags the resource's own create recorded, for every taggable
/// kind and every tag set — and the empty list for a resource carrying none.
#[tokio::test]
async fn a_resources_tags_read_back_for_every_taggable_kind() {
    let router = router();
    let host = "TagHostDest";
    seed_destination(&router, host).await;

    for (index, tag_case) in tag_cases().into_iter().enumerate() {
        for kind in kinds(&format!("S{index}"), host) {
            let case = format!("{} / {}", kind.case, tag_case.case);
            let (status, created) = call(
                &router,
                Method::POST,
                kind.uri,
                Some(body_with(&kind, &tag_case.tags)),
            )
            .await;
            assert_eq!(
                status,
                StatusCode::CREATED,
                "case {case:?}: expected 201 from the create, got {status} {created}"
            );
            let arn = created["Arn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no Arn in {created}"))
                .to_string();

            let (status, listed) = list_tags(&router, &arn).await;
            assert_eq!(
                status,
                StatusCode::OK,
                "case {case:?}: expected 200 from ListTagsForResource for {arn}, got \
                 {status} {listed}"
            );
            let expected = pairs(tag_case.tags.as_ref().unwrap_or(&json!([])));
            assert_eq!(
                pairs(&listed["Tags"]),
                expected,
                "case {case:?}: expected the tags {expected:?} the create recorded, got {listed}"
            );
        }
    }
}

/// An ARN of this service that no stored record carries names no resource: an unminted key,
/// a resource a delete removed, and the same resource in another Region are each a 404 worded
/// for the `ResourceArn` the request gave.
#[tokio::test]
async fn an_arn_no_stored_record_carries_is_not_found() {
    let router = router();
    let host = "AbsentHostDest";
    seed_destination(&router, host).await;

    for kind in kinds("Absent", host) {
        // A key in the form this service mints that nothing was created under.
        let arn = format!(
            "arn:aws:iotwireless:{REGION}:{ACCOUNT}:{}/{UNMINTED_KEY}",
            kind.resource_type
        );
        let (status, answered) = list_tags(&router, &arn).await;
        let case = format!("{}, an unminted key", kind.case);
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "case {case:?}: expected 404 for {arn}, got {status} {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {answered}"
        );
        let message = arn_not_found_message(&arn);
        assert_eq!(
            answered["Message"].as_str(),
            Some(message.as_str()),
            "case {case:?}: expected Message {message:?}, got {answered}"
        );
        assert_eq!(
            (
                answered["ResourceId"].as_str(),
                answered["ResourceType"].as_str()
            ),
            (Some(UNMINTED_KEY), Some(kind.resource_type)),
            "case {case:?}: expected the kind and key the ARN spells, got {answered}"
        );

        // A real resource of this kind, whose tags do read back, is then addressed by an
        // ARN in ANOTHER Region: this service minted no such ARN for it, so that ARN names
        // no resource of this account either.
        let (status, created) = call(
            &router,
            Method::POST,
            kind.uri,
            Some(body_with(
                &kind,
                &Some(json!([{ "Key": "stage", "Value": "test" }])),
            )),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {:?}: expected 201 from the create, got {status} {created}",
            kind.case
        );
        let arn = created["Arn"].as_str().expect("an Arn").to_string();
        let (status, listed) = list_tags(&router, &arn).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {:?}: the stored resource's tags must read back, got {status} {listed}",
            kind.case
        );

        let elsewhere = arn.replace(&format!(":{REGION}:"), ":eu-central-1:");
        let (status, answered) = list_tags(&router, &elsewhere).await;
        let case = format!("{}, the same resource in another Region", kind.case);
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "case {case:?}: expected 404 for {elsewhere}, got {status} {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {answered}"
        );
        // The refusal names the ARN THE REQUEST gave, Region and all — not the one the
        // create minted, which the store does hold.
        let message = arn_not_found_message(&elsewhere);
        assert_eq!(
            answered["Message"].as_str(),
            Some(message.as_str()),
            "case {case:?}: expected Message {message:?}, got {answered}"
        );
    }
}

/// A resource a delete removed carries no tags to report: its ARN is a 404 from the next
/// caller on, through the same reader that reported its tags a moment before.
#[tokio::test]
async fn a_deleted_resources_arn_reports_no_tags() {
    let router = router();

    // The kinds whose delete this emulator serves, each addressed by the key its ARN
    // carries: a destination by `Name`, the profiles and the group by `Id`.
    let created = [
        (
            "destination",
            "/destinations",
            json!({
                "Name": "DeletedTagDest",
                "ExpressionType": "RuleName",
                "Expression": "rule-deleted",
                "RoleArn": ROLE_ARN,
                "Tags": [{ "Key": "stage", "Value": "test" }],
            }),
            "/destinations/DeletedTagDest".to_string(),
        ),
        (
            "service profile",
            "/service-profiles",
            json!({ "LoRaWAN": {}, "Tags": [{ "Key": "stage", "Value": "test" }] }),
            String::new(),
        ),
        (
            "device profile",
            "/device-profiles",
            json!({ "LoRaWAN": {}, "Tags": [{ "Key": "stage", "Value": "test" }] }),
            String::new(),
        ),
    ];

    for (case, uri, body, delete_uri) in created {
        let (status, created) = call(&router, Method::POST, uri, Some(body)).await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {case:?}: expected 201 from the create, got {status} {created}"
        );
        let arn = created["Arn"].as_str().expect("an Arn").to_string();

        let (status, listed) = list_tags(&router, &arn).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: the stored resource's tags must read back, got {status} {listed}"
        );
        assert_eq!(
            pairs(&listed["Tags"]),
            vec![("stage".to_string(), "test".to_string())],
            "case {case:?}: expected the create's one tag, got {listed}"
        );

        let delete_uri = if delete_uri.is_empty() {
            format!("{uri}/{}", created["Id"].as_str().expect("an Id"))
        } else {
            delete_uri
        };
        let (status, answered) = call(&router, Method::DELETE, &delete_uri, None).await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {case:?}: expected 204 from the delete, got {status} {answered}"
        );

        let (status, answered) = list_tags(&router, &arn).await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "case {case:?}: a deleted resource's ARN must be a 404, got {status} {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {answered}"
        );
        let message = arn_not_found_message(&arn);
        assert_eq!(
            answered["Message"].as_str(),
            Some(message.as_str()),
            "case {case:?}: expected Message {message:?}, got {answered}"
        );
    }
}

/// A `ResourceArn` that is no ARN of this service's namespace addresses nothing this API
/// can reach, so it is refused as bad input — whatever the store holds.
#[tokio::test]
async fn a_value_that_is_no_resource_arn_of_this_service_is_refused() {
    let router = router();
    seed_destination(&router, "RefusedHostDest").await;
    let (_, created) = call(
        &router,
        Method::POST,
        "/service-profiles",
        Some(json!({ "LoRaWAN": {}, "Tags": [{ "Key": "stage", "Value": "test" }] })),
    )
    .await;
    let stored = created["Arn"].as_str().expect("an Arn").to_string();

    // The rows differ along HOW the value departs from an ARN of this service: no ARN at
    // all, an ARN with too few fields, no vendor, another vendor, another vendor's resource
    // path, and an ARN of this service naming a kind it mints nothing of.
    let rows = [
        ("a resource name, not an ARN", "RefusedHostDest".to_string()),
        ("one character", "x".to_string()),
        (
            "too few fields",
            format!("arn:aws:iotwireless:{REGION}:{ACCOUNT}"),
        ),
        ("no vendor", format!("arn:aws::{REGION}:{ACCOUNT}:Destination/RefusedHostDest")),
        (
            "another vendor",
            format!("arn:aws:iot:{REGION}:{ACCOUNT}:thing/RefusedHostDest"),
        ),
        (
            "another vendor's resource path",
            format!("arn:aws:iam::{ACCOUNT}:role/iotwireless-tags"),
        ),
        (
            "a kind this service mints nothing of",
            format!("arn:aws:iotwireless:{REGION}:{ACCOUNT}:Thing/RefusedHostDest"),
        ),
        (
            "the vendor in another case",
            format!("arn:aws:IoTWireless:{REGION}:{ACCOUNT}:Destination/RefusedHostDest"),
        ),
    ];

    for (case, value) in rows {
        let (status, answered) = list_tags(&router, &value).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case {case:?}: expected 400 for {value:?}, got {status} {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {answered}"
        );
        let message = invalid_arn_message(&value);
        assert_eq!(
            answered["Message"].as_str(),
            Some(message.as_str()),
            "case {case:?}: expected Message {message:?}, got {answered}"
        );
    }

    // Every refusal above left the store alone: the stored profile's tags still read back.
    let (status, listed) = list_tags(&router, &stored).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the stored profile's tags must still read back, got {status} {listed}"
    );
    assert_eq!(
        pairs(&listed["Tags"]),
        vec![("stage".to_string(), "test".to_string())],
        "expected the create's one tag, got {listed}"
    );
}

/// The ARN a create minted — in whichever Region the request was signed for, or the default
/// Region when it was signed for none — is the ARN that reads the resource's tags back, read
/// in that same Region.
#[tokio::test]
async fn the_arn_a_create_minted_reads_its_tags_back() {
    let router = router();

    for scope_region in [Some("us-east-2"), Some("ap-south-1"), None] {
        let case = scope_region.unwrap_or("<unsigned>");
        let (status, created) = call_signed_for(
            &router,
            scope_region,
            Method::POST,
            "/service-profiles",
            Some(json!({
                "LoRaWAN": {},
                "Tags": [{ "Key": "region", "Value": case }],
            })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {case:?}: expected 201 from CreateServiceProfile, got {status} {created}"
        );
        let arn = created["Arn"].as_str().expect("an Arn").to_string();
        let expected_region = scope_region.unwrap_or(DEFAULT_REGION);
        assert!(
            arn.contains(&format!(":{expected_region}:")),
            "case {case:?}: expected the ARN minted in {expected_region}, got {arn}"
        );

        // Read in the SAME Region the resource was created in, by the ARN that create
        // minted: that ARN is the one which names the resource.
        let (status, listed) = call_signed_for(
            &router,
            scope_region,
            Method::GET,
            &format!("/tags?resourceArn={arn}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: expected 200 for {arn}, got {status} {listed}"
        );
        assert_eq!(
            pairs(&listed["Tags"]),
            vec![("region".to_string(), case.to_string())],
            "case {case:?}: expected the create's one tag, got {listed}"
        );
    }
}
