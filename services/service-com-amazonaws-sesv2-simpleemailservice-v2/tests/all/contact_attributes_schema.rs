// SPDX-License-Identifier: CC0-1.0

//! The contact attributes SCHEMA of a contact list, and what it makes of a contact's
//! attribute data — end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — so routing, deserialization, the handler and serialization are all
//! exercised, and what a write persisted is read back through `GetContactList`,
//! `GetContact` and `ListContacts`.
//!
//! The rule these cases pin: the schema a list declares is persisted as declared and read
//! back whole, each attribute reported as still being indexed until the instant its indexing
//! fell due and as indexed afterwards; a list that declares a schema accepts only attribute
//! data that schema admits and refuses anything else with `BadRequestException`, while a
//! list that declares none stores whatever document the caller supplies; a listing reports
//! only the attributes the request names and none at all where it names none; and a filter
//! on attributes selects exactly the contacts whose values satisfy it, and is refused where
//! it names an attribute the list cannot be selected by or is combined with the subscription
//! filters.
//!
//! The tables below span what the rule generalises over: every `ContactAttributeType`, a
//! nested attribute and a flat one, each rule an attribute name must satisfy, each way a
//! document can fail the schema, each expression kind and both logical operators, and every
//! refusal leg.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::state::{
    CONTACT_ATTRIBUTE_STATUS_ACTIVE, CONTACT_ATTRIBUTE_STATUS_PENDING,
};

use crate::configuration_sets::{Reply, Ses};

/// The contact list every case declares its schema on.
const LIST: &str = "subscribers";

/// The contact every case writes attribute data for.
const CONTACT: &str = "reader@example.com";

/// The schema the cases declare: one attribute of every `ContactAttributeType` the model
/// names, plus a nested one — "in an attribute name, a period (.) separates nesting levels".
fn schema() -> Value {
    json!({
        "tier": "STRING",
        "orders": "NUMBER",
        "subscribed": "BOOLEAN",
        "joined": "DATE",
        "address.city": "STRING",
    })
}

async fn create_list(ses: &Ses, body: Value) -> Reply {
    ses.call("POST", "/v2/email/contact-lists", Some(body)).await
}

async fn get_list(ses: &Ses) -> Reply {
    ses.call("GET", &format!("/v2/email/contact-lists/{LIST}"), None)
        .await
}

async fn create_contact(ses: &Ses, address: &str, body: Value) -> Reply {
    let mut request = json!({"EmailAddress": address});
    for (name, value) in body.as_object().cloned().unwrap_or_default() {
        request[name] = value;
    }
    ses.call(
        "POST",
        &format!("/v2/email/contact-lists/{LIST}/contacts"),
        Some(request),
    )
    .await
}

async fn list_contacts(ses: &Ses, body: Value) -> Reply {
    ses.call(
        "POST",
        &format!("/v2/email/contact-lists/{LIST}/contacts/list"),
        Some(body),
    )
    .await
}

/// Make every attribute of the list's schema indexed, as the clock does once the span has
/// passed, without sleeping for it.
fn make_indexing_due(ses: &Ses) {
    ses.with_store(|store| {
        let due = SystemTime::now() - Duration::from_secs(1);
        if let Some(list) = store.contact_lists.get_mut(LIST) {
            for entry in list.attributes_schema.values_mut() {
                entry.active_at = due;
            }
        }
    });
}

/// The emulator with the list created, carrying `attributes_schema` when one is supplied.
async fn with_list(attributes_schema: Option<Value>) -> Ses {
    let ses = Ses::new();
    let mut body = json!({"ContactListName": LIST});
    if let Some(attributes_schema) = attributes_schema {
        body["AttributesSchema"] = attributes_schema;
    }
    let created = create_list(&ses, body).await;
    assert_eq!(
        created.status,
        200,
        "expected the list to be created, got {} {:?}",
        created.status,
        created.message()
    );
    ses
}

/// The addresses one listing reported, in the order reported.
fn addresses(reply: &Reply) -> Vec<String> {
    reply
        .member("Contacts")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|contact| {
            contact
                .get("EmailAddress")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn a_declared_schema_is_read_back_with_the_status_of_each_attribute() {
    let ses = with_list(Some(schema())).await;
    let declared = get_list(&ses).await;
    let details = declared.member("AttributesSchemaDetails");
    for (name, declared_type) in schema().as_object().cloned().unwrap_or_default() {
        let detail = details.get(&name).cloned().unwrap_or(Value::Null);
        assert_eq!(
            detail.get("Type").cloned().unwrap_or(Value::Null),
            declared_type,
            "case {name:?}: expected the declared type, got {detail:?}"
        );
        assert_eq!(
            detail
                .get("Status")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            CONTACT_ATTRIBUTE_STATUS_PENDING,
            "case {name:?}: expected the attribute to still be indexing, got {detail:?}"
        );
    }

    // Once the indexing the clock owed has fallen due, every attribute is one the list can
    // be filtered by.
    make_indexing_due(&ses);
    let indexed = get_list(&ses).await;
    for (name, _) in schema().as_object().cloned().unwrap_or_default() {
        assert_eq!(
            indexed
                .member("AttributesSchemaDetails")
                .get(&name)
                .and_then(|detail| detail.get("Status"))
                .and_then(Value::as_str)
                .unwrap_or_default(),
            CONTACT_ATTRIBUTE_STATUS_ACTIVE,
            "case {name:?}: expected the attribute to be indexed, got {:?}",
            indexed.member("AttributesSchemaDetails")
        );
    }

    // A list that declares no schema carries no such member at all.
    let plain = with_list(None).await;
    assert_eq!(
        get_list(&plain).await.member("AttributesSchemaDetails"),
        Value::Null,
        "case no schema: expected no member at all, got {:?}",
        get_list(&plain).await.member("AttributesSchemaDetails")
    );

    // A replacement declares the schema whole: an attribute it re-declares keeps the
    // indexing it already finished, and one it drops is gone.
    make_indexing_due(&ses);
    let replaced = ses
        .call(
            "PUT",
            &format!("/v2/email/contact-lists/{LIST}"),
            Some(json!({"AttributesSchema": {"tier": "STRING", "region": "STRING"}})),
        )
        .await;
    assert_eq!(
        replaced.status,
        200,
        "case a replacement: expected HTTP 200, got {} {:?}",
        replaced.status,
        replaced.message()
    );
    let after = get_list(&ses).await;
    let details = after.member("AttributesSchemaDetails");
    assert_eq!(
        details
            .as_object()
            .map(|members| members.len())
            .unwrap_or_default(),
        2,
        "case a replacement: expected exactly the declared attributes, got {details:?}"
    );
    assert_eq!(
        (
            details
                .pointer("/tier/Status")
                .and_then(|status| status.as_str().map(str::to_string))
                .unwrap_or_default(),
            details
                .pointer("/region/Status")
                .and_then(|status| status.as_str().map(str::to_string))
                .unwrap_or_default()
        ),
        (
            CONTACT_ATTRIBUTE_STATUS_ACTIVE.to_string(),
            CONTACT_ATTRIBUTE_STATUS_PENDING.to_string()
        ),
        "case a replacement: a re-declared attribute keeps its indexing and a new one starts it, got {details:?}"
    );
}

#[tokio::test]
async fn a_schema_this_service_cannot_declare_is_refused() {
    // `(case, the schema the request declares)`. Each names one rule the member states
    // beyond the ones the model binds.
    let cases: Vec<(&str, Value)> = vec![
        ("the name every attribute is reserved by", json!({"*": "STRING"})),
        (
            "a name of Amazon SES's own",
            json!({"ses:opened": "STRING"}),
        ),
        ("a nesting level with no name", json!({"address..city": "STRING"})),
        ("a name that is only a separator", json!({".": "STRING"})),
        ("a type outside the modelled value set", json!({"tier": "TEXT"})),
        (
            "a modelled type spelled in the wrong case",
            json!({"tier": "string"}),
        ),
    ];
    for (case, attributes_schema) in cases {
        let ses = Ses::new();
        let refused = create_list(
            &ses,
            json!({"ContactListName": LIST, "AttributesSchema": attributes_schema}),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (400, "BadRequestException"),
            "case {case:?}: expected the modelled 400, got {} {:?}",
            refused.status,
            refused.message()
        );
        // A refused declaration stores nothing: the list the request would have created is
        // not there.
        assert_eq!(
            get_list(&ses).await.status,
            404,
            "case {case:?}: a refused create must store nothing"
        );
    }
}

#[tokio::test]
async fn attribute_data_is_accepted_only_where_the_schema_admits_it() {
    // `(case, the document the write supplies, whether the schema admits it)`.
    let cases: Vec<(&str, Value, bool)> = vec![
        (
            "a value of every declared type",
            json!({"tier": "gold", "orders": 7, "subscribed": true, "joined": "2024-01-02T03:04:05Z"}),
            true,
        ),
        (
            "a nested attribute the schema declares",
            json!({"address": {"city": "Berlin"}}),
            true,
        ),
        ("an empty object", json!({}), true),
        (
            "a null, which states no value for the attribute",
            json!({"tier": null}),
            true,
        ),
        (
            "an attribute the schema does not declare",
            json!({"nickname": "ace"}),
            false,
        ),
        (
            "a nested attribute the schema does not declare",
            json!({"address": {"street": "Hauptstr"}}),
            false,
        ),
        (
            "a value of the wrong declared type",
            json!({"orders": "seven"}),
            false,
        ),
        (
            "a date that is no timestamp",
            json!({"joined": "last tuesday"}),
            false,
        ),
        (
            "a nested attribute sent as one dotted key",
            json!({"address.city": "Berlin"}),
            false,
        ),
        ("an array value", json!({"tier": ["gold", "silver"]}), false),
        ("a document that is no object", json!(["gold"]), false),
    ];
    for (case, document, admitted) in cases {
        let ses = with_list(Some(schema())).await;
        let written = create_contact(
            &ses,
            CONTACT,
            json!({"AttributesData": document.to_string()}),
        )
        .await;
        if admitted {
            assert_eq!(
                written.status,
                200,
                "case {case:?}: expected the document to be accepted, got {} {:?}",
                written.status,
                written.message()
            );
            let read = ses
                .call(
                    "GET",
                    &format!("/v2/email/contact-lists/{LIST}/contacts/{CONTACT}"),
                    None,
                )
                .await;
            assert_eq!(
                read.member("AttributesData")
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                document.to_string(),
                "case {case:?}: expected the document to be stored as supplied, got {:?}",
                read.member("AttributesData")
            );
        } else {
            assert_eq!(
                (written.status, written.error_code().as_str()),
                (400, "BadRequestException"),
                "case {case:?}: expected the modelled 400, got {} {:?}",
                written.status,
                written.message()
            );
            let read = ses
                .call(
                    "GET",
                    &format!("/v2/email/contact-lists/{LIST}/contacts/{CONTACT}"),
                    None,
                )
                .await;
            assert_eq!(
                read.status, 404,
                "case {case:?}: a refused write must store nothing, got {} {:?}",
                read.status,
                read.member("AttributesData")
            );
        }
    }

    // A list that declares NO schema validates nothing: the same document a schema would
    // have refused is stored as supplied.
    let plain = with_list(None).await;
    let unvalidated = create_contact(
        &plain,
        CONTACT,
        json!({"AttributesData": json!({"nickname": "ace"}).to_string()}),
    )
    .await;
    assert_eq!(
        unvalidated.status, 200,
        "case no schema: expected the document to be stored as supplied, got {} {:?}",
        unvalidated.status,
        unvalidated.message()
    );
}

#[tokio::test]
async fn a_listing_reports_only_the_attributes_the_request_names() {
    let ses = with_list(Some(schema())).await;
    let document = json!({"tier": "gold", "orders": 7, "address": {"city": "Berlin"}});
    create_contact(
        &ses,
        CONTACT,
        json!({"AttributesData": document.to_string()}),
    )
    .await;

    // `(case, the request's AttributesToGet, the document the listing must report)`.
    let cases: Vec<(&str, Value, Value)> = vec![
        ("no attributes named", Value::Null, Value::Null),
        (
            "the reserved name for every attribute",
            json!(["*"]),
            json!(document.to_string()),
        ),
        (
            "one flat attribute",
            json!(["tier"]),
            json!(json!({"tier": "gold"}).to_string()),
        ),
        (
            "a nested attribute",
            json!(["address.city"]),
            json!(json!({"address": {"city": "Berlin"}}).to_string()),
        ),
        (
            "an attribute the contact does not carry",
            json!(["subscribed"]),
            json!(json!({}).to_string()),
        ),
    ];
    for (case, attributes_to_get, expected) in cases {
        let mut body = json!({});
        if !attributes_to_get.is_null() {
            body["AttributesToGet"] = attributes_to_get;
        }
        let listed = list_contacts(&ses, body).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected HTTP 200, got {} {:?}",
            listed.status,
            listed.message()
        );
        let reported = listed
            .member("Contacts")
            .as_array()
            .and_then(|contacts| contacts.first().cloned())
            .and_then(|contact| contact.get("AttributesData").cloned())
            .unwrap_or(Value::Null);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the attribute data {expected:?}, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_filter_on_attributes_selects_the_contacts_whose_values_satisfy_it() {
    let ses = with_list(Some(schema())).await;
    // Three contacts whose attributes differ along every type the filter reads.
    for (address, document) in [
        (
            "gold@example.com",
            json!({"tier": "gold", "orders": 12, "subscribed": true, "joined": "2024-01-02T03:04:05Z"}),
        ),
        (
            "silver@example.com",
            json!({"tier": "silver", "orders": 3, "subscribed": false, "joined": "2020-01-02T03:04:05Z"}),
        ),
        ("plain@example.com", json!({})),
    ] {
        let written = create_contact(
            &ses,
            address,
            json!({"AttributesData": document.to_string()}),
        )
        .await;
        assert_eq!(
            written.status, 200,
            "expected {address:?} to be created, got {} {:?}",
            written.status,
            written.message()
        );
    }
    // A filter reads only attributes whose indexing has fallen due.
    make_indexing_due(&ses);

    // `(case, the expression the filter carries, the addresses it must select)`.
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "a string equal to one of the values",
            json!({"StringExpression": {"AttributeName": "tier", "Operator": "EQUALS", "Values": ["gold"]}}),
            vec!["gold@example.com"],
        ),
        (
            "a string containing one of the values",
            json!({"StringExpression": {"AttributeName": "tier", "Operator": "CONTAINS", "Values": ["ilve"]}}),
            vec!["silver@example.com"],
        ),
        (
            "a string equal to none of the values, which matches only contacts that have it",
            json!({"StringExpression": {"AttributeName": "tier", "Operator": "NOT_EQUALS", "Values": ["gold"]}}),
            vec!["silver@example.com"],
        ),
        (
            "a number above a bound",
            json!({"NumberExpression": {"AttributeName": "orders", "Operator": "GREATER_THAN", "Value": 5.0}}),
            vec!["gold@example.com"],
        ),
        (
            "a number at a bound the operator includes",
            json!({"NumberExpression": {"AttributeName": "orders", "Operator": "LESS_THAN_OR_EQUAL", "Value": 3.0}}),
            vec!["silver@example.com"],
        ),
        (
            "a boolean that is false",
            json!({"BooleanExpression": {"AttributeName": "subscribed", "Operator": "IS_FALSE"}}),
            vec!["silver@example.com"],
        ),
        (
            "a date after an instant",
            json!({"DateExpression": {"AttributeName": "joined", "Operator": "AFTER", "Value": 1_700_000_000}}),
            vec!["gold@example.com"],
        ),
        (
            "an attribute a contact does not have",
            json!({"ExistenceExpression": {"AttributeName": "tier", "Operator": "NOT_EXISTS"}}),
            vec!["plain@example.com"],
        ),
        (
            "an attribute a contact has",
            json!({"ExistenceExpression": {"AttributeName": "tier", "Operator": "EXISTS"}}),
            vec!["gold@example.com", "silver@example.com"],
        ),
    ];
    for (case, expression, expected) in cases {
        let listed = list_contacts(
            &ses,
            json!({
                "Filter": {
                    "AttributeFilter": {
                        "LogicalOperator": "AND",
                        "FilterGroups": [{
                            "LogicalOperator": "AND",
                            "Expressions": [expression],
                        }],
                    }
                }
            }),
        )
        .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected HTTP 200, got {} {:?}",
            listed.status,
            listed.message()
        );
        let mut selected = addresses(&listed);
        selected.sort();
        let mut wanted: Vec<String> = expected.iter().map(|address| (*address).to_string()).collect();
        wanted.sort();
        assert_eq!(
            selected, wanted,
            "case {case:?}: expected the filter to select {wanted:?}, got {selected:?}"
        );
    }

    // Two groups, combined by each logical operator: `AND` needs both, `OR` either.
    let groups = |operator: &str| {
        json!({
            "Filter": {
                "AttributeFilter": {
                    "LogicalOperator": operator,
                    "FilterGroups": [
                        {
                            "LogicalOperator": "AND",
                            "Expressions": [{"StringExpression": {"AttributeName": "tier", "Operator": "EQUALS", "Values": ["gold"]}}],
                        },
                        {
                            "LogicalOperator": "AND",
                            "Expressions": [{"NumberExpression": {"AttributeName": "orders", "Operator": "LESS_THAN", "Value": 5.0}}],
                        },
                    ],
                }
            }
        })
    };
    assert!(
        addresses(&list_contacts(&ses, groups("AND")).await).is_empty(),
        "case AND over two groups: expected no contact to match both, got {:?}",
        addresses(&list_contacts(&ses, groups("AND")).await)
    );
    let mut either = addresses(&list_contacts(&ses, groups("OR")).await);
    either.sort();
    assert_eq!(
        either,
        vec![
            "gold@example.com".to_string(),
            "silver@example.com".to_string()
        ],
        "case OR over two groups: expected the contacts matching either, got {either:?}"
    );
}

#[tokio::test]
async fn a_filter_on_attributes_this_list_cannot_be_selected_by_is_refused() {
    let ses = with_list(Some(schema())).await;
    create_contact(
        &ses,
        CONTACT,
        json!({"AttributesData": json!({"tier": "gold"}).to_string()}),
    )
    .await;
    let filter = |expression: Value| {
        json!({
            "Filter": {
                "AttributeFilter": {
                    "LogicalOperator": "AND",
                    "FilterGroups": [{"LogicalOperator": "AND", "Expressions": [expression]}],
                }
            }
        })
    };

    // An attribute whose indexing has not fallen due cannot be filtered on yet.
    let indexing = list_contacts(
        &ses,
        filter(json!({"StringExpression": {"AttributeName": "tier", "Operator": "EQUALS", "Values": ["gold"]}})),
    )
    .await;
    assert_eq!(
        (indexing.status, indexing.error_code().as_str()),
        (400, "BadRequestException"),
        "case an attribute still indexing: expected the modelled 400, got {} {:?}",
        indexing.status,
        indexing.message()
    );
    make_indexing_due(&ses);

    // `(case, the request body, the status and error shape)`.
    let cases: Vec<(&str, Value)> = vec![
        (
            "an attribute the schema does not declare",
            filter(json!({"StringExpression": {"AttributeName": "nickname", "Operator": "EQUALS", "Values": ["ace"]}})),
        ),
        (
            "an attribute of Amazon SES's own",
            filter(json!({"StringExpression": {"AttributeName": "ses:opened", "Operator": "EQUALS", "Values": ["yes"]}})),
        ),
        (
            "an expression of the wrong kind for the declared type",
            filter(json!({"NumberExpression": {"AttributeName": "tier", "Operator": "EQUALS", "Value": 1.0}})),
        ),
        (
            "an operator the expression does not admit",
            filter(json!({"StringExpression": {"AttributeName": "tier", "Operator": "STARTS_WITH", "Values": ["go"]}})),
        ),
    ];
    for (case, body) in cases {
        let refused = list_contacts(&ses, body).await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (400, "BadRequestException"),
            "case {case:?}: expected the modelled 400, got {} {:?}",
            refused.status,
            refused.message()
        );
        assert!(
            !refused.message().is_empty(),
            "case {case:?}: expected a refusal that says why, got {:?}",
            refused.message()
        );
    }

    // The attribute filter cannot be combined with the subscription filters.
    for (case, combined) in [
        ("with a status to filter by", json!({"FilteredStatus": "OPT_IN"})),
        (
            "with a topic to filter by",
            json!({"TopicFilter": {"TopicName": "weekly"}}),
        ),
    ] {
        let mut body = filter(
            json!({"StringExpression": {"AttributeName": "tier", "Operator": "EQUALS", "Values": ["gold"]}}),
        );
        for (name, value) in combined.as_object().cloned().unwrap_or_default() {
            body["Filter"][name] = value;
        }
        let refused = list_contacts(&ses, body).await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (400, "BadRequestException"),
            "case {case:?}: expected the modelled 400, got {} {:?}",
            refused.status,
            refused.message()
        );
    }
}
