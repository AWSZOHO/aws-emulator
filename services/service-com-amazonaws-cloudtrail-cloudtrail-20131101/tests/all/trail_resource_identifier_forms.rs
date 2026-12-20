// SPDX-License-Identifier: CC0-1.0

//! A resource is the SAME resource whichever identifier a call addressed it by, and a record
//! says what kind of resource the call named.
//!
//! Every operation of this service that addresses a resource takes both forms of its
//! identifier — "the name of the trail or trail ARN" is how the model documents one — so the
//! two forms name one resource everywhere the service reads an identifier, event history
//! included: a record names the resource by the identifier its own call carried, and a
//! lookup by `ResourceName` folds both the value it is given and the value a record holds,
//! so a client auditing a resource finds every call that touched it whichever form each of
//! those calls was made in.
//!
//! What a record TYPES is a separate fact: a request member declared for ONE kind of
//! resource says what kind the call acted on, while a member carrying the ARN of any
//! CloudTrail resource — the tagging pair's `ResourceId`, the resource-policy operations'
//! `ResourceArn` — says only WHICH resource, so a record of such a call names the resource
//! and states no type for it. That is the distinction a lookup by `ResourceType` selects on.

use serde_json::{json, Value};

use super::emulator::{Emulator, HOME_REGION};

/// The account every ARN this emulator mints belongs to.
const ACCOUNT: &str = "000000000000";

/// A CloudTrail resource ARN, as the model's example ARN formats write them.
fn arn(resource_type: &str, id: &str) -> String {
    format!("arn:aws:cloudtrail:{HOME_REGION}:{ACCOUNT}:{resource_type}/{id}")
}

/// The events a lookup on one attribute reports.
async fn lookup(emulator: &Emulator, key: &str, value: &str) -> Vec<Value> {
    let reply = emulator
        .call(
            "LookupEvents",
            &json!({"LookupAttributes": [{"AttributeKey": key, "AttributeValue": value}]}),
        )
        .await;
    reply
        .expect_ok(&format!("a lookup for {key}={value}"))
        .get("Events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The names of the calls `events` holds.
fn event_names(events: &[Value]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| event.get("EventName").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// The `Resources` entries the record of `operation` carries, or `None` when `events` holds
/// no record of that call.
fn resources_of(events: &[Value], operation: &str) -> Option<Vec<Value>> {
    events
        .iter()
        .find(|event| event.get("EventName").and_then(Value::as_str) == Some(operation))
        .map(|event| {
            event
                .get("Resources")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        })
}

/// One resource kind this suite drives: how a call creates it, the identifier its ARN
/// carries, and the type a record states for it.
struct ResourceCase {
    /// What the row is called in a failure message.
    case: &'static str,
    /// The operation that creates the resource.
    create: &'static str,
    /// The resource's user-created name, which is also the id its ARN carries.
    name: &'static str,
    /// The `<type>/` segment of its ARN.
    arn_type: &'static str,
    /// The `Resource$ResourceType` a record states for it.
    resource_type: &'static str,
    /// The rest of the create's request, beside `Name`.
    extra: Value,
}

/// RULE: a lookup by `ResourceName` selects the records of every call that addressed the
/// resource, whether the call named it by its bare name or by its ARN and whichever of the
/// two forms the lookup itself is given — the two forms name one resource.
///
/// RULE: a record states the resource's TYPE when the request member it was addressed
/// through names one kind of resource, and states no type when that member carries the ARN
/// of any CloudTrail resource — so a `ResourceType` lookup selects the first kind of call
/// and not the second.
///
/// The rows are two resource KINDS whose ARN carries the user-created name, each created by
/// name and then tagged by ARN, which is what makes the rule one about identifier forms
/// rather than about one operation.
#[tokio::test]
async fn a_resource_is_found_by_either_form_of_its_identifier() {
    let rows = [
        ResourceCase {
            case: "a trail",
            create: "CreateTrail",
            name: "audited-trail",
            arn_type: "trail",
            resource_type: "AWS::CloudTrail::Trail",
            extra: json!({"S3BucketName": "audited-trail-bucket"}),
        },
        ResourceCase {
            case: "a dashboard",
            create: "CreateDashboard",
            name: "audited-dashboard",
            arn_type: "dashboard",
            resource_type: "AWS::CloudTrail::Dashboard",
            extra: json!({}),
        },
    ];

    for row in rows {
        // A fresh emulator per row, so each row's history holds only its own calls.
        let emulator = Emulator::new();
        let mut request = json!({"Name": row.name});
        for (member, value) in row.extra.as_object().expect("the row's extra is an object") {
            request[member] = value.clone();
        }
        emulator
            .call(row.create, &request)
            .await
            .expect_ok(&format!("{}: {}", row.case, row.create));

        // … then TAGGED by its ARN: the one call of the pair that addresses the resource
        // through a member carrying the ARN of any CloudTrail resource.
        let resource_arn = arn(row.arn_type, row.name);
        emulator
            .call(
                "AddTags",
                &json!({
                    "ResourceId": resource_arn,
                    "TagsList": [{"Key": "owner", "Value": "audit"}],
                }),
            )
            .await
            .expect_ok(&format!("{}: AddTags", row.case));

        // Both forms of the identifier select the same records, and both calls are among
        // them whichever form each of them was made in.
        for (form, value) in [("its ARN", resource_arn.clone()), ("its name", row.name.to_string())]
        {
            let case = format!("{} looked up by {form}", row.case);
            let found = lookup(&emulator, "ResourceName", &value).await;
            let names = event_names(&found);
            for expected in [row.create, "AddTags"] {
                assert!(
                    names.contains(&expected.to_string()),
                    "case {case:?}: a ResourceName lookup must report {expected}, got {names:?}"
                );
            }
        }

        // The create names the resource's KIND, because the member it was addressed through
        // is declared for that kind.
        let found = lookup(&emulator, "ResourceName", &resource_arn).await;
        let created = resources_of(&found, row.create)
            .unwrap_or_else(|| panic!("case {:?}: no record of {}", row.case, row.create));
        assert!(
            created.iter().any(|resource| {
                resource.get("ResourceType").and_then(Value::as_str) == Some(row.resource_type)
                    && resource.get("ResourceName").and_then(Value::as_str) == Some(row.name)
            }),
            "case {:?}: the {} record must name the resource typed {}, got {created:?}",
            row.case,
            row.create,
            row.resource_type
        );

        // The tagging call states no type: `ResourceId` carries the ARN of ANY CloudTrail
        // resource, so the call says which resource and not what kind it is — and it names
        // the resource by the ARN it was given, the identifier that call carried.
        let tagged = resources_of(&found, "AddTags")
            .unwrap_or_else(|| panic!("case {:?}: no record of AddTags", row.case));
        assert!(
            tagged.iter().any(|resource| {
                resource.get("ResourceType").is_none()
                    && resource.get("ResourceName").and_then(Value::as_str)
                        == Some(resource_arn.as_str())
            }),
            "case {:?}: the AddTags record must name the resource untyped, got {tagged:?}",
            row.case
        );

        // Which is exactly what a `ResourceType` lookup selects on.
        let typed = lookup(&emulator, "ResourceType", row.resource_type).await;
        let typed_names = event_names(&typed);
        assert!(
            typed_names.contains(&row.create.to_string()),
            "case {:?}: a ResourceType lookup must report {}, got {typed_names:?}",
            row.case,
            row.create
        );
        assert!(
            !typed_names.contains(&"AddTags".to_string()),
            "case {:?}: a ResourceType lookup must not report the untyped AddTags record, \
             got {typed_names:?}",
            row.case
        );
    }
}
