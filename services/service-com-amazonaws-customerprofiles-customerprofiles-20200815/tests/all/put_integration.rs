// SPDX-License-Identifier: CC0-1.0

//! The INTEGRATION RECORD a `PutIntegration` persists, over the forms the request takes.
//!
//! RULE: a put attaches a data source to the domain it addresses and PERSISTS the
//! integration keyed by the `Uri` that source is named by, filling in the members the
//! service decides rather than the caller — the `Scope` a request that states none applies
//! at ("The default value is PROFILE"), and the `IsUnstructured` the mapping decides
//! ("Boolean that shows if the Flow that's associated with the Integration is created in
//! Amazon Appflow, or with ObjectTypeName equals _unstructured via API/CLI in
//! flowDefinition") — and answers with that stored record; `GetIntegration` then serves the
//! same record, member for member. The mapping the ingested data is read through is stated
//! either as the one `ObjectTypeName` or as the per-event-type `ObjectTypeNames` map, and
//! whichever the put carried is the one a read reports.
//!
//! Every row drives the real wire path — `MultiServiceRouter::dispatch` with a restJson1
//! request — so what is asserted is what an SDK client sees. The rows differ along what the
//! rule generalises over: how the mapping is stated, whether the request states a `Scope`,
//! whether it ingests through the unstructured template, and which of the optional members
//! it carries.
//!
//! The flow half of a put — the Amazon AppFlow flow a `FlowDefinition` has that service
//! create, the ARN such an integration is addressed by, the re-statement of one, the delete
//! of one, and every refusal a put is answered with — is driven by
//! [`crate::integration_appflow_flow`], so nothing here repeats it.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::Emulator;

/// `DefaultExpirationDays` for the domain each row attaches its integration to: inside the
/// modelled 1..1098 range and neither bound, which the domain's own suites cover.
const EXPIRATION_DAYS: u32 = 90;

/// One form of `PutIntegration` request, and the record a read of the integration must
/// then report.
struct Case {
    /// The case name every assertion of this row reports.
    name: &'static str,
    /// The domain the put addresses.
    domain: &'static str,
    /// The `Uri` the integration reads, and so the handle it is addressed by.
    uri: &'static str,
    /// The request body beside `Uri`, which carries every other member except the
    /// `DomainName` URI label.
    request: fn() -> Value,
    /// `ObjectTypeName` a read must report, or `None` for a row that maps per event type.
    object_type_name: Option<&'static str>,
    /// `ObjectTypeNames` a read must report, or `None` for a row that maps through one
    /// object type.
    object_type_names: Option<fn() -> Value>,
    /// `Scope` a read must report — the value the request named, or the default the service
    /// applies to a request that named none.
    scope: &'static str,
    /// `IsUnstructured` a read must report, or `None` for a row whose mapping is structured
    /// and so reports the member not at all.
    is_unstructured: Option<bool>,
    /// `RoleArn` a read must report.
    role_arn: Option<&'static str>,
    /// `EventTriggerNames` a read must report.
    event_trigger_names: Option<&'static [&'static str]>,
    /// `Tags` a read must report.
    tags: Option<fn() -> Value>,
}

/// The forms a put of a `Uri`-named source takes, one row each.
fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "one object type, with no scope stated",
            domain: "contact-records",
            uri: "s3://table-of-contacts/inbound/",
            request: || json!({ "ObjectTypeName": "CTR" }),
            object_type_name: Some("CTR"),
            object_type_names: None,
            // The request states no `Scope`, so the service fills in the default and every
            // read of the integration reports it.
            scope: "PROFILE",
            is_unstructured: None,
            role_arn: None,
            event_trigger_names: None,
            tags: None,
        },
        Case {
            name: "the per-event-type map, with no single object type",
            domain: "segment_events",
            uri: "https://segment.example.invalid/webhook",
            request: || json!({ "ObjectTypeNames": { "SegmentIdentify": "Segment_Identify" } }),
            object_type_name: None,
            object_type_names: Some(|| json!({ "SegmentIdentify": "Segment_Identify" })),
            scope: "PROFILE",
            is_unstructured: None,
            role_arn: None,
            event_trigger_names: None,
            tags: None,
        },
        Case {
            name: "a map of several event types, scoped to the domain",
            domain: "Shopify-Orders",
            uri: "https://shopify.example.invalid/webhook",
            request: || {
                json!({
                    "ObjectTypeNames": {
                        "ShopifyCreateOrders": "Shopify_Order",
                        "ShopifyUpdatedOrders": "Shopify_Order"
                    },
                    "Scope": "DOMAIN"
                })
            },
            object_type_name: None,
            object_type_names: Some(|| {
                json!({
                    "ShopifyCreateOrders": "Shopify_Order",
                    "ShopifyUpdatedOrders": "Shopify_Order"
                })
            }),
            scope: "DOMAIN",
            is_unstructured: None,
            role_arn: None,
            event_trigger_names: None,
            tags: None,
        },
        Case {
            name: "one object type with a role, an event trigger and tags",
            domain: "ingested-orders",
            uri: "s3://ingested-orders/",
            request: || {
                json!({
                    "ObjectTypeName": "Shopify_Order",
                    "Scope": "PROFILE",
                    "RoleArn": "arn:aws:iam::000000000000:role/sim-ingest",
                    "EventTriggerNames": ["order-placed"],
                    "Tags": { "team": "retail" }
                })
            },
            object_type_name: Some("Shopify_Order"),
            object_type_names: None,
            scope: "PROFILE",
            is_unstructured: None,
            role_arn: Some("arn:aws:iam::000000000000:role/sim-ingest"),
            event_trigger_names: Some(&["order-placed"]),
            tags: Some(|| json!({ "team": "retail" })),
        },
        Case {
            name: "the unstructured template",
            domain: "voice-recordings",
            uri: "s3://voice-recordings/transcripts/",
            // `_unstructured` is the template AWS ingests unstructured data through, which
            // `IsUnstructured` reports an integration of; the member's own pattern
            // (`smithy_query(query="shape",shape="typeName")`) admits the leading
            // underscore.
            request: || json!({ "ObjectTypeName": "_unstructured" }),
            object_type_name: Some("_unstructured"),
            object_type_names: None,
            scope: "PROFILE",
            is_unstructured: Some(true),
            role_arn: None,
            event_trigger_names: None,
            tags: None,
        },
    ]
}

/// RULE: a put persists the integration under the source it reads, with the members the
/// service decides filled in, and `GetIntegration` serves that stored record member for
/// member.
#[tokio::test]
async fn a_put_integration_persists_the_record_a_read_then_serves() {
    for case in cases() {
        let emulator = Emulator::new();
        let name = case.name;
        emulator.create_domain(case.domain, EXPIRATION_DAYS).await;

        let mut request = (case.request)();
        request["Uri"] = json!(case.uri);
        let (status, reported) = emulator
            .send(
                "PUT",
                &format!("/domains/{}/integrations", case.domain),
                Some(request),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected PutIntegration 200, got {status} {reported:?}"
        );

        // The put answers the record it stored, so the read answers exactly it.
        let (status, served) = emulator
            .post(
                &format!("/domains/{}/integrations", case.domain),
                json!({ "Uri": case.uri }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected GetIntegration 200, got {status} {served:?}"
        );

        for (answer, operation) in [(&reported, "PutIntegration"), (&served, "GetIntegration")] {
            let expected: Vec<(&str, Option<Value>)> = vec![
                ("DomainName", Some(json!(case.domain))),
                ("Uri", Some(json!(case.uri))),
                ("ObjectTypeName", case.object_type_name.map(|v| json!(v))),
                ("ObjectTypeNames", case.object_type_names.map(|v| v())),
                ("Scope", Some(json!(case.scope))),
                ("IsUnstructured", case.is_unstructured.map(|v| json!(v))),
                ("RoleArn", case.role_arn.map(|v| json!(v))),
                (
                    "EventTriggerNames",
                    case.event_trigger_names.map(|v| json!(v)),
                ),
                // `Tags` is reported for as long as the object type exists: the map the
                // put carried, or the empty map for one that carries none.
                (
                    "Tags",
                    Some(case.tags.map(|v| v()).unwrap_or_else(|| json!({}))),
                ),
                // A put attaches an integration without running an ingestion workflow —
                // that is `CreateIntegrationWorkflow`'s job — so there is no `WorkflowId`
                // to name.
                ("WorkflowId", None),
            ];
            for (member, want) in expected {
                assert_eq!(
                    answer.get(member),
                    want.as_ref(),
                    "case {name:?}: expected {operation} {member} = {want:?}, got {:?}",
                    answer.get(member)
                );
            }
            // Both instants are required members, and the integration was written once, so
            // it was last written no earlier than it was attached.
            let created_at = instant(name, operation, answer, "CreatedAt");
            let last_updated_at = instant(name, operation, answer, "LastUpdatedAt");
            assert!(
                last_updated_at >= created_at,
                "case {name:?}: expected {operation} LastUpdatedAt at or after CreatedAt, got \
                 {last_updated_at} and {created_at}"
            );
        }
        assert_eq!(
            served.get("CreatedAt"),
            reported.get("CreatedAt"),
            "case {name:?}: the read serves the instant the put stored, got {served:?}"
        );

        // A read reports, so a second one answers exactly the same.
        let (status, again) = emulator
            .post(
                &format!("/domains/{}/integrations", case.domain),
                json!({ "Uri": case.uri }),
            )
            .await;
        assert_eq!(
            (status, &again),
            (200, &served),
            "case {name:?}: a read of the integration must not change what a later caller sees"
        );
    }
}

/// A timestamp member of a response, in seconds since the epoch.
fn instant(case: &str, operation: &str, body: &Value, member: &str) -> f64 {
    body.get(member).and_then(Value::as_f64).unwrap_or_else(|| {
        panic!("case {case:?}: expected a {operation} {member} timestamp, got {body:?}")
    })
}
