// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT each view of a vended-log delivery resource carries, and for the
//! sentence the tagging surface refuses an unheld resource with.
//!
//! The rules under test:
//!
//! * The account's delivery LISTING is the delivery's own stored record: a setting the service
//!   resolves from what the SENDING SERVICE publishes — the record fields and the S3 object
//!   layout — is a member of the listed delivery only for a delivery that CONFIGURED it, while
//!   the per-resource read resolves both for every delivery. A configured setting is listed as
//!   the delivery holds it, so a layout stated in part is listed whole, its unstated members at
//!   their published defaults. Everything held on the delivery itself (the id, the ARN, the
//!   pair of resources, the destination type, the field delimiter and the tag set) is the same
//!   in both views.
//! * A delivery destination's resource body carries its configuration and NOT its tag set:
//!   neither the write that stored it nor any read of it embeds the tags, which are read
//!   through `ListTagsForResource` by the destination's ARN.
//! * The tagging operations refuse an ARN naming a resource this account does not hold with
//!   the sentence THAT resource kind's own operations refuse an unheld name or id with, so one
//!   resource is reported absent in one wording whichever operation was asked about it.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a response
//! a handler does not actually compute from the shared store cannot pass.
//!
//! The tables span what the rules generalise over rather than one request: every subset of the
//! delivery settings a create can state (none, each one alone, the object layout stated in
//! part, all three) and a reconfiguration that states one afterwards; destinations of three
//! vendors with tag sets of zero, one and several entries; and every resource kind the tagging
//! surface resolves an ARN to, through each of its three operations.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use service_com_amazonaws_cloudwatchlogs_logs_20140328::state::{
    delivery_arn, delivery_destination_arn, delivery_source_arn, destination_arn, log_group_arn,
    lookup_table_arn,
};

use crate::harness::{delivery_as_listed, Logs, DELIVERY_SETTING_MEMBERS, REGION};

/// The operations under test.
const CREATE: &str = "CreateDelivery";
const GET: &str = "GetDelivery";
const UPDATE: &str = "UpdateDeliveryConfiguration";
const DESCRIBE: &str = "DescribeDeliveries";
const PUT_DESTINATION: &str = "PutDeliveryDestination";
const GET_DESTINATION: &str = "GetDeliveryDestination";
const DESCRIBE_DESTINATIONS: &str = "DescribeDeliveryDestinations";
const LIST_TAGS: &str = "ListTagsForResource";
const TAG: &str = "TagResource";
const UNTAG: &str = "UntagResource";

/// The modelled error code every refusal below carries.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The `logType` every delivery source below sends, and the record fields the template that
/// governs it publishes as allowed — a selection may name no others.
const LOG_TYPE: &str = "INSIGHTS_QUERY_LOGS";
const PUBLISHED_RECORD_FIELDS: [&str; 4] = ["event_timestamp", "query_id", "query_text", "status"];

/// The `fieldDelimiter` the reconfiguration below states: one of the delimiters this service
/// offers for a delivery to an object store.
const RECONFIGURED_DELIMITER: &str = "\t";

/// A delivery source over one log group of this account.
async fn delivery_source(logs: &Logs, name: &str, group: &str) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    let (_, group_arn) = logs.group_arns(group).await;
    logs.ok(
        "PutDeliverySource",
        &json!({"name": name, "resourceArn": group_arn, "logType": LOG_TYPE}),
    )
    .await;
}

/// A delivery destination over `resource_arn`, answering the destination's own ARN.
async fn delivery_destination(logs: &Logs, name: &str, resource_arn: &str) -> String {
    let answer = logs
        .ok(
            PUT_DESTINATION,
            &json!({
                "name": name,
                "deliveryDestinationConfiguration": {"destinationResourceArn": resource_arn},
            }),
        )
        .await;
    answer["deliveryDestination"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("a put answers the destination's ARN, got {answer}"))
        .to_string()
}

/// The `delivery` member of a response that carries one.
fn delivery(case: &str, answer: &Value) -> Value {
    answer
        .get("delivery")
        .filter(|delivery| !delivery.is_null())
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: expected a delivery, got {answer}"))
}

/// The delivery `GetDelivery` reports under `id`.
async fn read(logs: &Logs, case: &str, id: &str) -> Value {
    delivery(case, &logs.ok(GET, &json!({"id": id})).await)
}

/// The delivery the account's listing reports under `id`.
async fn listed(logs: &Logs, case: &str, id: &str) -> Value {
    let page = logs.ok(DESCRIBE, &json!({"limit": 50})).await;
    page["deliveries"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: {DESCRIBE} reports a deliveries list, got {page}"))
        .iter()
        .find(|delivery| delivery.get("id").and_then(Value::as_str) == Some(id))
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: {DESCRIBE} must report {id}, got {page}"))
}

/// The setting members a reported delivery carries, in the order
/// [`DELIVERY_SETTING_MEMBERS`] names them.
fn settings_on(delivery: &Value) -> Vec<&'static str> {
    DELIVERY_SETTING_MEMBERS
        .into_iter()
        .filter(|member| delivery.get(*member).is_some())
        .collect()
}

/// RULE: the listing is the delivery's own stored record, so it carries a published setting
/// only for a delivery that CONFIGURED it, while the per-resource read resolves every setting.
#[tokio::test]
async fn the_listing_reports_only_the_settings_a_delivery_was_configured_with() {
    let logs = Logs::new();
    delivery_source(&logs, "projected-source", "/vended/projections").await;

    let every_field: Vec<&str> = PUBLISHED_RECORD_FIELDS.to_vec();

    // (case, the settings the create states, the setting members the listing must then carry,
    // in `DELIVERY_SETTING_MEMBERS` order — the delimiter every delivery is assigned, plus the
    // published settings this create configured)
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        ("no setting at all", json!({}), vec!["fieldDelimiter"]),
        (
            "record fields only",
            json!({"recordFields": every_field}),
            vec!["recordFields", "fieldDelimiter"],
        ),
        (
            // `RecordFields` is `@length(min: 0)`: the empty list is a list the caller named,
            // which is not the same as naming none.
            "the empty record-field list only",
            json!({"recordFields": []}),
            vec!["recordFields", "fieldDelimiter"],
        ),
        (
            "a field delimiter only",
            json!({"fieldDelimiter": ","}),
            vec!["fieldDelimiter"],
        ),
        (
            "the whole object layout only",
            json!({"s3DeliveryConfiguration": {
                "suffixPath": "AWSLogs/{account-id}/{source-type}",
                "enableHiveCompatiblePath": true,
            }}),
            vec!["fieldDelimiter", "s3DeliveryConfiguration"],
        ),
        (
            // Each member of the layout stands on its own, so a create stating it in part
            // configures the SETTING and leaves the rest of the layout at its published
            // default — which is what the listing then carries.
            "the object layout stated in part",
            json!({"s3DeliveryConfiguration": {"enableHiveCompatiblePath": true}}),
            vec!["fieldDelimiter", "s3DeliveryConfiguration"],
        ),
        (
            "all three settings at once",
            json!({
                "recordFields": ["event_timestamp", "query_id"],
                "fieldDelimiter": "\t",
                "s3DeliveryConfiguration": {
                    "suffixPath": "raw/{yyyy}",
                    "enableHiveCompatiblePath": false,
                },
            }),
            vec!["recordFields", "fieldDelimiter", "s3DeliveryConfiguration"],
        ),
    ];

    for (case, stated, configured) in cases {
        // One destination per case, so each case is a delivery of its own pair.
        let destination = format!("dst-{}", case.replace(' ', "-"));
        let destination_arn = delivery_destination(
            &logs,
            &destination,
            &format!("arn:aws:s3:::vended-logs-{}", case.replace(' ', "-")),
        )
        .await;

        let mut body = json!({
            "deliverySourceName": "projected-source",
            "deliveryDestinationArn": destination_arn,
        });
        for (member, value) in stated.as_object().expect("the stated settings are a map") {
            body[member] = value.clone();
        }
        let created = delivery(case, &logs.ok(CREATE, &body).await);
        let id = created["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: a created delivery carries an id"))
            .to_string();

        // The per-resource read resolves EVERY setting, whatever the create stated.
        let fetched = read(&logs, case, &id).await;
        let resolved = settings_on(&fetched);
        assert_eq!(
            resolved,
            DELIVERY_SETTING_MEMBERS.to_vec(),
            "case {case:?}: {GET} resolves every setting, expected \
             {DELIVERY_SETTING_MEMBERS:?}, got {resolved:?} in {fetched}"
        );

        // The listing carries exactly the delimiter and the published settings the create
        // configured, each as the delivery holds it, and agrees with the read on every other
        // member.
        let item = listed(&logs, case, &id).await;
        let carried = settings_on(&item);
        assert_eq!(
            carried, configured,
            "case {case:?}: expected {DESCRIBE} to carry the settings {configured:?}, got \
             {carried:?} in {item}"
        );
        for member in &configured {
            assert_eq!(
                item.get(*member),
                fetched.get(*member),
                "case {case:?}: a configured setting is listed as the delivery holds it — a \
                 layout stated in part whole, its unstated members at their published \
                 defaults; expected {member} {:?}, got {:?}",
                fetched.get(*member),
                item.get(*member)
            );
        }
        assert_eq!(
            item,
            delivery_as_listed(&fetched, &stated),
            "case {case:?}: expected the listed delivery to be the read with the published \
             settings it was never configured with dropped, got {item}"
        );

        // A reconfiguration that states a setting adds it to the listing, and leaves the ones
        // it did not state as they were. The delimiter is one of the offered set
        // (`crate::delivery_configuration_admission`).
        logs.ok(UPDATE, &json!({"id": &id, "fieldDelimiter": RECONFIGURED_DELIMITER}))
            .await;
        let mut after_stated = stated.clone();
        after_stated["fieldDelimiter"] = json!(RECONFIGURED_DELIMITER);
        let after_read = read(&logs, case, &id).await;
        let after_item = listed(&logs, case, &id).await;
        assert_eq!(
            after_item,
            delivery_as_listed(&after_read, &after_stated),
            "case {case:?}: expected the reconfigured delivery to be listed with the settings \
             it is now configured with, got {after_item}"
        );
        assert_eq!(
            after_item.get("fieldDelimiter").and_then(Value::as_str),
            Some(RECONFIGURED_DELIMITER),
            "case {case:?}: a setting the reconfiguration stated is listed, got {after_item}"
        );
    }
}

/// One delivery destination to stand up: its vendor's resource and the tag set the put names.
struct DestinationCase {
    /// What this row varies, for the assertion messages.
    label: &'static str,
    name: &'static str,
    resource_arn: &'static str,
    tags: Vec<(&'static str, &'static str)>,
}

/// The tag map the tagging surface reports for `arn`.
async fn reported_tags(logs: &Logs, case: &str, arn: &str) -> BTreeMap<String, String> {
    let answer = logs.ok(LIST_TAGS, &json!({"resourceArn": arn})).await;
    answer
        .get("tags")
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("case {case}: {LIST_TAGS} reports a tag map, got {answer}"))
        .iter()
        .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string()))
        .collect()
}

/// RULE: no view of a delivery destination embeds its tags; they are read through the tagging
/// surface by the destination's ARN.
#[tokio::test]
async fn a_delivery_destination_view_never_embeds_its_tags() {
    let logs = Logs::new();
    logs.ok("CreateLogGroup", &json!({"logGroupName": "/vended/destination"}))
        .await;
    let (group_arn, _) = logs.group_arns("/vended/destination").await;

    let cases = vec![
        DestinationCase {
            label: "a bucket destination with several tags",
            name: "tagged-bucket",
            resource_arn: "arn:aws:s3:::vended-logs-tagged",
            tags: vec![("env", "prod"), ("owner", "obs"), ("tier", "gold")],
        },
        DestinationCase {
            label: "a Firehose destination with one tag",
            name: "tagged-firehose",
            resource_arn: "arn:aws:firehose:eu-west-2:123456789012:deliverystream/vended-logs",
            tags: vec![("team", "platform")],
        },
        DestinationCase {
            label: "a log-group destination with no tag at all",
            name: "untagged-logs",
            resource_arn: "",
            tags: Vec::new(),
        },
    ];

    for case in &cases {
        let resource_arn = if case.resource_arn.is_empty() {
            group_arn.clone()
        } else {
            case.resource_arn.to_string()
        };
        let mut body = json!({
            "name": case.name,
            "deliveryDestinationConfiguration": {"destinationResourceArn": resource_arn},
        });
        if !case.tags.is_empty() {
            body["tags"] = Value::Object(
                case.tags
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), json!(value)))
                    .collect::<Map<String, Value>>(),
            );
        }
        let put = logs.ok(PUT_DESTINATION, &body).await;
        let written = put["deliveryDestination"].clone();
        let read = logs
            .ok(GET_DESTINATION, &json!({"name": case.name}))
            .await["deliveryDestination"]
            .clone();
        let page = logs.ok(DESCRIBE_DESTINATIONS, &json!({"limit": 50})).await;
        let enumerated = page["deliveryDestinations"]
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: {DESCRIBE_DESTINATIONS} reports a list, got {page}",
                    case.label
                )
            })
            .iter()
            .find(|destination| {
                destination.get("name").and_then(Value::as_str) == Some(case.name)
            })
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: {DESCRIBE_DESTINATIONS} must report {}, got {page}",
                    case.label, case.name
                )
            });

        for (view, destination) in [
            ("put", &written),
            ("get", &read),
            ("list", &enumerated),
        ] {
            assert!(
                destination.get("tags").is_none(),
                "case {:?}: the {view} view of a destination embeds no tags, got {destination}",
                case.label
            );
        }
        assert_eq!(
            read, written,
            "case {:?}: the read reports what the put reported, got {read}",
            case.label
        );
        assert_eq!(
            enumerated, read,
            "case {:?}: the listing reports what the read reports, got {enumerated}",
            case.label
        );

        // The tags are the resource's all the same: the put stored exactly the ones it named,
        // and the tagging surface reads them back by the destination's own ARN.
        let arn = delivery_destination_arn(REGION, case.name);
        let expected: BTreeMap<String, String> = case
            .tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        let reported = reported_tags(&logs, case.label, &arn).await;
        assert_eq!(
            reported, expected,
            "case {:?}: expected the destination's tags to read back as {expected:?}, got \
             {reported:?}",
            case.label
        );

        // A tag written through the tagging surface is read back there too, and still does not
        // appear in any view of the destination.
        logs.ok(
            TAG,
            &json!({"resourceArn": &arn, "tags": {"added": "later"}}),
        )
        .await;
        let after = reported_tags(&logs, case.label, &arn).await;
        assert_eq!(
            after.get("added").map(String::as_str),
            Some("later"),
            "case {:?}: a tag written through {TAG} is read back, got {after:?}",
            case.label
        );
        let read_again = logs
            .ok(GET_DESTINATION, &json!({"name": case.name}))
            .await["deliveryDestination"]
            .clone();
        assert_eq!(
            read_again, read,
            "case {:?}: tagging the destination changed no view of it, got {read_again}",
            case.label
        );
    }
}

/// RULE: the tagging operations refuse an ARN naming a resource this account does not hold
/// with the sentence that resource KIND's own operations refuse an unheld name or id with.
#[tokio::test]
async fn the_tagging_surface_refuses_an_unheld_resource_with_its_kinds_sentence() {
    let logs = Logs::new();
    let absent = "never-created";

    // (case, the ARN of a resource the account does not hold, the whole sentence its kind is
    // refused with). The three delivery kinds state that the requested resource is not in this
    // account; the older kinds name the kind that is missing.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a log group",
            log_group_arn(REGION, absent, false),
            "The specified log group does not exist.",
        ),
        (
            "a logical destination",
            destination_arn(REGION, absent),
            "The specified destination does not exist.",
        ),
        (
            "a lookup table",
            lookup_table_arn(REGION, absent),
            "The specified lookup table does not exist.",
        ),
        (
            "a delivery",
            delivery_arn(REGION, "0123456789abcdef"),
            "Requested Delivery does not exist in this account.",
        ),
        (
            "a delivery source",
            delivery_source_arn(REGION, absent),
            "Requested Delivery Source does not exist in this account.",
        ),
        (
            "a delivery destination",
            delivery_destination_arn(REGION, absent),
            "Requested Delivery Destination does not exist in this account.",
        ),
    ];

    for (kind, arn, expected) in &rows {
        for (operation, body) in [
            (LIST_TAGS, json!({"resourceArn": arn})),
            (TAG, json!({"resourceArn": arn, "tags": {"owner": "obs"}})),
            (UNTAG, json!({"resourceArn": arn, "tagKeys": ["owner"]})),
        ] {
            let (code, message) = logs.refusal(operation, &body).await;
            assert_eq!(
                code, NOT_FOUND,
                "case {kind} / {operation}: a resource that is not there is a not-found, got \
                 {code} {message:?}"
            );
            assert_eq!(
                &message, expected,
                "case {kind} / {operation}: expected {expected:?}, got {message:?}"
            );
        }
    }

    // The recorded shape of the defect: a delivery source the account HELD and then deleted is
    // a resource it does not hold, so the tagging surface answers it the same sentence
    // `GetDeliverySource` does.
    logs.ok("CreateLogGroup", &json!({"logGroupName": "/vended/deleted"}))
        .await;
    let (_, group_arn) = logs.group_arns("/vended/deleted").await;
    logs.ok(
        "PutDeliverySource",
        &json!({"name": "deleted-source", "resourceArn": group_arn, "logType": LOG_TYPE}),
    )
    .await;
    let arn = delivery_source_arn(REGION, "deleted-source");
    // While it is held, its tags are served rather than refused.
    reported_tags(&logs, "a held delivery source", &arn).await;
    logs.ok("DeleteDeliverySource", &json!({"name": "deleted-source"}))
        .await;

    let (get_code, get_message) = logs
        .refusal("GetDeliverySource", &json!({"name": "deleted-source"}))
        .await;
    let (tags_code, tags_message) = logs.refusal(LIST_TAGS, &json!({"resourceArn": &arn})).await;
    assert_eq!(
        (tags_code.as_str(), tags_message.as_str()),
        (get_code.as_str(), get_message.as_str()),
        "case a deleted delivery source: expected {LIST_TAGS} to answer what GetDeliverySource \
         answers ({get_code} {get_message:?}), got {tags_code} {tags_message:?}"
    );
    assert_eq!(
        tags_message, "Requested Delivery Source does not exist in this account.",
        "case a deleted delivery source: expected the sentence the kind states, got \
         {tags_message:?}"
    );
}
