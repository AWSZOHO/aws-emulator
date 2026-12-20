// SPDX-License-Identifier: CC0-1.0

//! `PutIntegration` as an EDIT of the source a domain already holds, and the tag map it
//! refuses.
//!
//! RULE: a put addressing a source its domain already holds edits that one integration
//! rather than attaching a second — the record is replaced by the members the new put
//! states, the instant it was FIRST attached is kept, the instant it was last written is no
//! earlier, and the domain still holds exactly one integration for that source — and a put
//! carrying a tag key outside the bounds the tag map's key shape declares
//! (`smithy_query(query="shape",shape="TagKey")`: `@length(1..128)` and the pattern whose
//! lookahead excludes the reserved `aws:` prefix) is refused `BadRequestException` (400)
//! and attaches nothing, since a map's key is the one half of a tag map the request
//! boundary's constraint walk does not reach.
//!
//! Every case drives the real wire path — the router the emulator binary mounts, with a
//! restJson1 request — so what is asserted is what an SDK client sees. The first attach of
//! a source and the read that serves it back are driven by [`crate::put_integration`]; the
//! flow half of a put by [`crate::integration_appflow_flow`]; nothing here repeats either.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, Emulator};

/// `DefaultExpirationDays` for the domains these cases attach their integration to: inside
/// the modelled 1..1098 range and neither bound, which the domain's own suites cover.
const EXPIRATION_DAYS: u32 = 90;

/// One re-statement: the put that attaches the source, the put that re-states it, and the
/// record a read must then serve.
struct Case {
    /// The case name every assertion of this row reports.
    case: &'static str,
    /// The domain this row attaches its source to, so one row cannot see another's record.
    domain: &'static str,
    /// The `Uri` both puts name, and so the handle the integration is addressed by.
    uri: &'static str,
    /// The first put's body beside `Uri`.
    first: Value,
    /// The re-stating put's body beside `Uri`.
    again: Value,
    /// The members a read must report after the re-statement, each with the value it must
    /// carry or `None` for one the record no longer has.
    expected: Vec<(&'static str, Option<Value>)>,
}

/// The ways a re-statement differs from the put that attached the source: the object type
/// the data is mapped through, the scope the integration applies at, a move from the one
/// object type to the per-event-type map, the role/triggers/tags it carries, a re-statement
/// that drops every optional member, and a move to the unstructured template.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "the object type the source maps through",
            domain: "restated-mapping",
            uri: "s3://table-of-contacts/inbound/",
            first: json!({ "ObjectTypeName": "CTR" }),
            again: json!({ "ObjectTypeName": "CTR_v2" }),
            expected: vec![
                ("ObjectTypeName", Some(json!("CTR_v2"))),
                ("ObjectTypeNames", None),
                ("Scope", Some(json!("PROFILE"))),
                ("Tags", Some(json!({}))),
            ],
        },
        Case {
            case: "the scope the integration applies at",
            domain: "restated_scope",
            uri: "https://segment.example.invalid/webhook",
            first: json!({ "ObjectTypeName": "Segment_Identify", "Scope": "PROFILE" }),
            again: json!({ "ObjectTypeName": "Segment_Identify", "Scope": "DOMAIN" }),
            expected: vec![
                ("ObjectTypeName", Some(json!("Segment_Identify"))),
                ("Scope", Some(json!("DOMAIN"))),
            ],
        },
        Case {
            case: "from one object type to the per-event-type map",
            domain: "restated-event-map",
            uri: "https://shopify.example.invalid/webhook",
            first: json!({ "ObjectTypeName": "Shopify_Order" }),
            again: json!({
                "ObjectTypeNames": {
                    "ShopifyCreateOrders": "Shopify_Order",
                    "ShopifyUpdatedOrders": "Shopify_Order"
                }
            }),
            expected: vec![
                ("ObjectTypeName", None),
                (
                    "ObjectTypeNames",
                    Some(json!({
                        "ShopifyCreateOrders": "Shopify_Order",
                        "ShopifyUpdatedOrders": "Shopify_Order"
                    })),
                ),
            ],
        },
        Case {
            case: "the role, the event triggers and the tags it carries",
            domain: "restated-role",
            uri: "s3://ingested-orders/",
            first: json!({
                "ObjectTypeName": "Shopify_Order",
                "RoleArn": "arn:aws:iam::000000000000:role/sim-ingest",
                "EventTriggerNames": ["order-placed"],
                "Tags": { "team": "retail" }
            }),
            again: json!({
                "ObjectTypeName": "Shopify_Order",
                "RoleArn": "arn:aws:iam::000000000000:role/sim-ingest-v2",
                "EventTriggerNames": ["order-shipped"],
                "Tags": { "team": "wholesale" }
            }),
            expected: vec![
                (
                    "RoleArn",
                    Some(json!("arn:aws:iam::000000000000:role/sim-ingest-v2")),
                ),
                ("EventTriggerNames", Some(json!(["order-shipped"]))),
                ("Tags", Some(json!({ "team": "wholesale" }))),
            ],
        },
        Case {
            case: "a re-statement that states nothing but the mapping",
            domain: "restated-bare",
            uri: "s3://ingested-visits/",
            first: json!({
                "ObjectTypeName": "sim_visits",
                "Scope": "DOMAIN",
                "RoleArn": "arn:aws:iam::000000000000:role/sim-ingest",
                "EventTriggerNames": ["visit-observed"],
                "Tags": { "team": "analytics" }
            }),
            again: json!({ "ObjectTypeName": "sim_visits" }),
            expected: vec![
                ("ObjectTypeName", Some(json!("sim_visits"))),
                ("RoleArn", None),
                ("EventTriggerNames", None),
                // The put states the record rather than merging into it, so what it does
                // not carry the integration no longer has — and the scope it states none
                // of is the default the service fills in.
                ("Scope", Some(json!("PROFILE"))),
                ("Tags", Some(json!({}))),
            ],
        },
        Case {
            case: "to the unstructured template",
            domain: "restated-unstructured",
            uri: "s3://voice-recordings/transcripts/",
            first: json!({ "ObjectTypeName": "sim_transcripts" }),
            // `_unstructured` is the template AWS ingests unstructured data through, which
            // `IsUnstructured` reports an integration of.
            again: json!({ "ObjectTypeName": "_unstructured" }),
            expected: vec![
                ("ObjectTypeName", Some(json!("_unstructured"))),
                ("IsUnstructured", Some(json!(true))),
            ],
        },
    ]
}

/// `PutIntegration`: `PUT /domains/{DomainName}/integrations`.
async fn put_integration(emulator: &Emulator, domain: &str, body: Value) -> (u16, Value) {
    emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/integrations"),
            Some(body),
        )
        .await
}

/// `GetIntegration`: `POST /domains/{DomainName}/integrations`.
async fn get_integration(emulator: &Emulator, domain: &str, uri: &str) -> (u16, Value) {
    emulator
        .post(
            &format!("/domains/{domain}/integrations"),
            json!({ "Uri": uri }),
        )
        .await
}

/// The `Uri`s `ListIntegrations` (`GET /domains/{DomainName}/integrations`) reports for
/// `domain`, in the order it reported them.
async fn listed_uris(emulator: &Emulator, case: &str, domain: &str) -> Vec<String> {
    let (status, body) = emulator
        .send("GET", &format!("/domains/{domain}/integrations"), None)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListIntegrations 200, got {status} {body:?}"
    );
    body.get("Items")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected an Items list, got {body:?}"))
        .iter()
        .map(|item| {
            item.get("Uri")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// A timestamp member of a response, in seconds since the epoch.
fn instant(case: &str, body: &Value, member: &str) -> f64 {
    body.get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} timestamp, got {body:?}"))
}

/// RULE: a put of a source the domain already holds edits that one integration — keeping
/// the instant it was first attached, replacing the members it states, and leaving the
/// domain holding one integration for that source.
#[tokio::test]
async fn restating_a_source_edits_the_one_integration_that_reads_it() {
    for case in cases() {
        let name = case.case;
        let emulator = Emulator::new();
        emulator.create_domain(case.domain, EXPIRATION_DAYS).await;

        let mut first = case.first;
        first["Uri"] = json!(case.uri);
        let (status, attached) = put_integration(&emulator, case.domain, first).await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected the first PutIntegration 200, got {status} {attached:?}"
        );

        let mut again = case.again;
        again["Uri"] = json!(case.uri);
        let (status, restated) = put_integration(&emulator, case.domain, again).await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected the re-stating PutIntegration 200, got {status} \
             {restated:?}"
        );

        // The source was attached once, so the instant it was created at is the one the
        // first put stored, whatever the re-statement changed.
        assert_eq!(
            restated.get("CreatedAt"),
            attached.get("CreatedAt"),
            "case {name:?}: expected the re-statement to keep the instant the source was \
             first attached ({:?}), got {:?}",
            attached.get("CreatedAt"),
            restated.get("CreatedAt")
        );
        let created_at = instant(name, &restated, "CreatedAt");
        let last_updated_at = instant(name, &restated, "LastUpdatedAt");
        assert!(
            last_updated_at >= created_at,
            "case {name:?}: expected LastUpdatedAt at or after CreatedAt, got \
             {last_updated_at} and {created_at}"
        );

        // The read serves the record the re-statement left, member for member — including
        // the members it dropped, which the record no longer carries.
        let (status, served) = get_integration(&emulator, case.domain, case.uri).await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected GetIntegration 200, got {status} {served:?}"
        );
        for (member, want) in &case.expected {
            for (answer, operation) in [(&restated, "PutIntegration"), (&served, "GetIntegration")]
            {
                assert_eq!(
                    answer.get(member),
                    want.as_ref(),
                    "case {name:?}: expected {operation} {member} = {want:?}, got {:?}",
                    answer.get(member)
                );
            }
        }
        assert_eq!(
            served.get("CreatedAt"),
            restated.get("CreatedAt"),
            "case {name:?}: the read serves the instant the put stored, got {served:?}"
        );

        // One source, so one integration: the re-statement edited the record rather than
        // attaching a second one beside it.
        let listed = listed_uris(&emulator, name, case.domain).await;
        assert_eq!(
            listed,
            vec![case.uri.to_string()],
            "case {name:?}: expected the domain to hold exactly one integration, got \
             {listed:?}"
        );
    }
}

/// RULE: a tag key outside the bounds the tag map's key shape declares is refused
/// `BadRequestException` (400) and attaches nothing; a key inside them is admitted.
#[tokio::test]
async fn a_tag_key_outside_the_modelled_bounds_is_refused() {
    let emulator = Emulator::new();
    emulator.create_domain("tagged-ingest", EXPIRATION_DAYS).await;

    let request = |uri: &str, key: &str| {
        json!({
            "Uri": uri,
            "ObjectTypeName": "CTR",
            "Tags": { key: "crm" },
        })
    };

    // The rows span every way the key shape's own constraints are broken: the prefix its
    // pattern's lookahead reserves, a character the pattern admits nowhere, the empty key
    // one below its minimum length, and a key one past its maximum.
    let refused = [
        ("the prefix AWS reserves", "aws:owner".to_string()),
        ("a character the pattern admits nowhere", "team name".to_string()),
        ("the empty key, one below the declared minimum", String::new()),
        ("one character past the declared maximum", "k".repeat(129)),
    ];
    for (index, (case, key)) in refused.into_iter().enumerate() {
        let uri = format!("s3://refused-source/{index}/");
        let (status, body) =
            put_integration(&emulator, "tagged-ingest", request(&uri, &key)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 for tag key {key:?}, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {body:?}"
        );

        // A refused put attaches nothing, so the source it named is not a source of the
        // domain.
        let (status, read) = get_integration(&emulator, "tagged-ingest", &uri).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the refused put to attach nothing, got {status} {read:?}"
        );
    }

    for (index, (case, key)) in [
        ("a key at the declared maximum length", "k".repeat(128)),
        ("a key one character long, the declared minimum", "t".to_string()),
        (
            "a key of the characters the pattern admits",
            "team-1_a.b:c/d".to_string(),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let uri = format!("s3://admitted-source/{index}/");
        let (status, attached) =
            put_integration(&emulator, "tagged-ingest", request(&uri, &key)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 for tag key {key:?}, got {status} {attached:?}"
        );
        assert_eq!(
            attached.get("Tags"),
            Some(&json!({ key.as_str(): "crm" })),
            "case {case:?}: expected the tag map the put carried, got {:?}",
            attached.get("Tags")
        );
    }
}
