// SPDX-License-Identifier: CC0-1.0

//! The contact list a CONFIGURATION SET applies to the emails sent through it, end to end
//! over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — so routing, deserialization, the handler and serialization are all
//! exercised, and what a write persisted is read back through `GetConfigurationSet`.
//!
//! The rule these cases pin: a configuration set applies the contact list, and optionally
//! the topic, a request states on it, so the stated member is persisted and read back
//! exactly — whichever of the union's two members it is — a set no request has stated one on
//! carries none at all, and neither the list nor the topic can be applied before it exists:
//! a list the account does not hold is `NotFoundException` and a topic the named list does
//! not publish is `BadRequestException`. While a set uses a list, the list cannot be deleted,
//! and while a set uses a topic, a replacement of the list's metadata that drops that topic
//! is refused — until the set is set to apply no list at all, which releases both.
//!
//! The tables below span what the rule generalises over: each member of the union, stated by
//! the create and by the update, with and without a topic, and every refusal leg.

use serde_json::{json, Value};

use crate::configuration_sets::{Reply, Ses};

/// The configuration set the cases state the member on.
const SET: &str = "campaign-set";

/// The contact list the set applies.
const LIST: &str = "subscribers";

/// The topic that list publishes.
const TOPIC: &str = "weekly";

/// The emulator with the contact list created, publishing one topic.
async fn with_list() -> Ses {
    let ses = Ses::new();
    let created = ses
        .call(
            "POST",
            "/v2/email/contact-lists",
            Some(json!({
                "ContactListName": LIST,
                "Topics": [{
                    "TopicName": TOPIC,
                    "DisplayName": "Weekly digest",
                    "DefaultSubscriptionStatus": "OPT_IN",
                }],
            })),
        )
        .await;
    assert_eq!(
        created.status,
        200,
        "expected the contact list to be created, got {} {:?}",
        created.status,
        created.message()
    );
    ses
}

async fn update_set(ses: &Ses, body: Value) -> Reply {
    let mut request = json!({"ConfigurationSetName": SET});
    for (name, value) in body.as_object().cloned().unwrap_or_default() {
        request[name] = value;
    }
    ses.call(
        "POST",
        "/v2/email/update-configuration-sets",
        Some(request),
    )
    .await
}

#[tokio::test]
async fn the_contact_list_a_set_applies_is_read_back_as_it_was_stated() {
    // `(case, the member the request states)`. Each is one member of the union, and the
    // list-management one is stated both with and without a topic.
    let cases: Vec<(&str, Value)> = vec![
        (
            "no contact list or topic at all",
            json!({"NoContactListOptions": {}}),
        ),
        (
            "a contact list and no topic",
            json!({"ListManagementOptions": {"ContactListName": LIST}}),
        ),
        (
            "a contact list and one of its topics",
            json!({"ListManagementOptions": {"ContactListName": LIST, "TopicName": TOPIC}}),
        ),
    ];
    for (case, options) in cases {
        // Stated by the create.
        let created = with_list().await;
        let answered = created
            .create_set(json!({
                "ConfigurationSetName": SET,
                "ContactListOptions": options.clone(),
            }))
            .await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: expected HTTP 200 from the create, got {} {:?}",
            answered.status,
            answered.message()
        );
        assert_eq!(
            created.get_set(SET).await.member("ContactListOptions"),
            options,
            "case {case:?}: expected the create's member read back, got {:?}",
            created.get_set(SET).await.member("ContactListOptions")
        );

        // And stated by the update, on a set created without it.
        let updated = with_list().await;
        updated
            .create_set(json!({"ConfigurationSetName": SET}))
            .await;
        assert_eq!(
            updated.get_set(SET).await.member("ContactListOptions"),
            Value::Null,
            "case {case:?}: a set that stated no member must carry none, got {:?}",
            updated.get_set(SET).await.member("ContactListOptions")
        );
        let answered = update_set(&updated, json!({"ContactListOptions": options.clone()})).await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: expected HTTP 200 from the update, got {} {:?}",
            answered.status,
            answered.message()
        );
        assert_eq!(
            updated.get_set(SET).await.member("ContactListOptions"),
            options,
            "case {case:?}: expected the update's member read back, got {:?}",
            updated.get_set(SET).await.member("ContactListOptions")
        );
    }
}

#[tokio::test]
async fn a_contact_list_a_set_cannot_apply_is_refused() {
    // `(case, the member the request states, the status and error shape)`.
    let cases: Vec<(&str, Value, u16, &str)> = vec![
        (
            "a contact list the account does not hold",
            json!({"ListManagementOptions": {"ContactListName": "absent"}}),
            404,
            "NotFoundException",
        ),
        (
            "a topic the named list does not publish",
            json!({"ListManagementOptions": {"ContactListName": LIST, "TopicName": "monthly"}}),
            400,
            "BadRequestException",
        ),
    ];
    for (case, options, status, error) in cases {
        let ses = with_list().await;
        let refused = ses
            .create_set(json!({
                "ConfigurationSetName": SET,
                "ContactListOptions": options.clone(),
            }))
            .await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (status, error),
            "case {case:?}: expected HTTP {status} {error} from the create, got {} {:?}",
            refused.status,
            refused.message()
        );
        assert_eq!(
            ses.get_set(SET).await.status,
            404,
            "case {case:?}: a refused create must store nothing"
        );

        ses.create_set(json!({"ConfigurationSetName": SET})).await;
        let refused = update_set(&ses, json!({"ContactListOptions": options})).await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (status, error),
            "case {case:?}: expected HTTP {status} {error} from the update, got {} {:?}",
            refused.status,
            refused.message()
        );
        assert_eq!(
            ses.get_set(SET).await.member("ContactListOptions"),
            Value::Null,
            "case {case:?}: a refused update must store nothing"
        );
    }
}

#[tokio::test]
async fn a_contact_list_a_set_uses_is_held_until_the_set_releases_it() {
    let ses = with_list().await;
    ses.create_set(json!({
        "ConfigurationSetName": SET,
        "ContactListOptions": {"ListManagementOptions": {"ContactListName": LIST, "TopicName": TOPIC}},
    }))
    .await;

    // While the set uses the list, the list cannot go.
    let held = ses
        .call("DELETE", &format!("/v2/email/contact-lists/{LIST}"), None)
        .await;
    assert_eq!(
        (held.status, held.error_code().as_str()),
        (400, "BadRequestException"),
        "case the list in use: expected the modelled 400, got {} {:?}",
        held.status,
        held.message()
    );
    assert!(
        held.message().contains(LIST) && held.message().contains(SET),
        "case the list in use: the refusal must name the list and the set, got {:?}",
        held.message()
    );

    // And while the set uses the topic, a replacement that drops the topic cannot go
    // through either.
    let dropped = ses
        .call(
            "PUT",
            &format!("/v2/email/contact-lists/{LIST}"),
            Some(json!({"Topics": []})),
        )
        .await;
    assert_eq!(
        (dropped.status, dropped.error_code().as_str()),
        (400, "BadRequestException"),
        "case the topic in use: expected the modelled 400, got {} {:?}",
        dropped.status,
        dropped.message()
    );
    assert!(
        dropped.message().contains(TOPIC),
        "case the topic in use: the refusal must name the topic, got {:?}",
        dropped.message()
    );
    // A replacement that keeps the topic is accepted, so what is refused is dropping the
    // topic and not the replacement itself.
    let kept = ses
        .call(
            "PUT",
            &format!("/v2/email/contact-lists/{LIST}"),
            Some(json!({"Topics": [{
                "TopicName": TOPIC,
                "DisplayName": "Weekly digest",
                "DefaultSubscriptionStatus": "OPT_IN",
            }]})),
        )
        .await;
    assert_eq!(
        kept.status,
        200,
        "case the topic kept: expected HTTP 200, got {} {:?}",
        kept.status,
        kept.message()
    );

    // Setting the set to apply no list at all releases both.
    update_set(
        &ses,
        json!({"ContactListOptions": {"NoContactListOptions": {}}}),
    )
    .await;
    let released = ses
        .call("DELETE", &format!("/v2/email/contact-lists/{LIST}"), None)
        .await;
    assert_eq!(
        released.status,
        200,
        "case the list released: expected HTTP 200, got {} {:?}",
        released.status,
        released.message()
    );
}
