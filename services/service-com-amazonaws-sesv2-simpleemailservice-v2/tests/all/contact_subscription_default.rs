// SPDX-License-Identifier: CC0-1.0

//! What a contact's DEFAULT SUBSCRIPTION STATUS settles, end to end over HTTP: which of the
//! list's topic defaults reach the contact, and whether Amazon SES keeps the contact at all.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — so routing, deserialization, the handler and serialization are all
//! exercised, and what a write persisted is read back through `GetContact` and
//! `ListContacts`.
//!
//! The rule these cases pin: the status is persisted as stated and reported by every read of
//! the contact, a contact no request has stated one for reports none at all; a contact for
//! which only explicit opt-ins count has no topic default applied to it and carries the
//! instant Amazon SES deletes it, and Amazon SES deletes it at that instant; and a contact
//! that inherits the topic defaults, or that has opted in to a topic, is one Amazon SES
//! keeps.
//!
//! The tables below span what the rule generalises over: every
//! `DefaultContactSubscriptionStatus` and the absence of one, stated by the create and by
//! the update, with and without an explicit opt-in.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::state::{
    identity_key, DEFAULT_SUBSCRIPTION_STATUS_INHERIT, DEFAULT_SUBSCRIPTION_STATUS_OPT_OUT,
};

use crate::configuration_sets::{Reply, Ses};

/// The contact list the cases write contacts on.
const LIST: &str = "subscribers";

/// The topic that list publishes, with the status it gives a contact that has stated none.
const TOPIC: &str = "weekly";

/// The contact the cases write.
const CONTACT: &str = "reader@example.com";

/// The emulator with the list created, publishing one topic whose default subscribes a
/// contact that has stated no preference.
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

async fn create_contact(ses: &Ses, body: Value) -> Reply {
    let mut request = json!({"EmailAddress": CONTACT});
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

async fn get_contact(ses: &Ses) -> Reply {
    ses.call(
        "GET",
        &format!("/v2/email/contact-lists/{LIST}/contacts/{CONTACT}"),
        None,
    )
    .await
}

/// Make the deletion Amazon SES owes the contact due, as the clock does once the span has
/// passed, without sleeping for it.
fn make_expiry_due(ses: &Ses) {
    ses.with_store(|store| {
        let due = SystemTime::now() - Duration::from_secs(1);
        if let Some(contact) = store
            .contact_lists
            .get_mut(LIST)
            .and_then(|list| list.contacts.get_mut(&identity_key(CONTACT)))
        {
            contact.expires_at = contact.expires_at.map(|_| due);
        }
    });
}

#[tokio::test]
async fn the_default_subscription_status_is_read_back_as_it_was_stated() {
    // `(case, the status the request states, whether Amazon SES keeps the contact, whether
    // the list's topic default is applied to it)`.
    let cases: Vec<(&str, Option<&str>, bool, bool)> = vec![
        ("no status stated at all", None, true, true),
        (
            "the topic's own default applies",
            Some(DEFAULT_SUBSCRIPTION_STATUS_INHERIT),
            true,
            true,
        ),
        (
            "only explicit opt-ins count",
            Some(DEFAULT_SUBSCRIPTION_STATUS_OPT_OUT),
            false,
            false,
        ),
    ];
    for (case, status, kept, defaults_applied) in cases {
        let ses = with_list().await;
        let mut body = json!({});
        if let Some(status) = status {
            body["DefaultSubscriptionStatus"] = json!(status);
        }
        let created = create_contact(&ses, body).await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: expected HTTP 200, got {} {:?}",
            created.status,
            created.message()
        );

        let read = get_contact(&ses).await;
        assert_eq!(
            read.member("DefaultSubscriptionStatus"),
            match status {
                Some(status) => json!(status),
                None => Value::Null,
            },
            "case {case:?}: expected the stated status read back, got {:?}",
            read.member("DefaultSubscriptionStatus")
        );
        assert_eq!(
            read.member("TopicDefaultPreferences") != Value::Null,
            defaults_applied,
            "case {case:?}: expected the topic defaults applied {defaults_applied}, got {:?}",
            read.member("TopicDefaultPreferences")
        );
        assert_eq!(
            read.member("ContactExpiryTime") == Value::Null,
            kept,
            "case {case:?}: expected Amazon SES to keep the contact {kept}, got {:?}",
            read.member("ContactExpiryTime")
        );
        // A listing of the same contact cannot disagree with the read of it.
        let listed = ses
            .call(
                "POST",
                &format!("/v2/email/contact-lists/{LIST}/contacts/list"),
                Some(json!({})),
            )
            .await;
        let reported = listed
            .member("Contacts")
            .as_array()
            .and_then(|contacts| contacts.first().cloned())
            .unwrap_or(Value::Null);
        assert_eq!(
            (
                reported
                    .get("DefaultSubscriptionStatus")
                    .cloned()
                    .unwrap_or(Value::Null),
                reported.get("ContactExpiryTime").is_none()
            ),
            (read.member("DefaultSubscriptionStatus"), kept),
            "case {case:?}: a listing must report the contact as a read of it does, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_contact_amazon_ses_keeps_nothing_subscribed_to_is_deleted_when_its_time_comes() {
    let ses = with_list().await;
    create_contact(
        &ses,
        json!({"DefaultSubscriptionStatus": DEFAULT_SUBSCRIPTION_STATUS_OPT_OUT}),
    )
    .await;
    assert_ne!(
        get_contact(&ses).await.member("ContactExpiryTime"),
        Value::Null,
        "expected the instant Amazon SES deletes the contact to be reported"
    );

    // The deletion was owed at that instant whether or not anybody called, so the next read
    // of the contact reports it gone.
    make_expiry_due(&ses);
    let read = get_contact(&ses).await;
    assert_eq!(
        (read.status, read.error_code().as_str()),
        (404, "NotFoundException"),
        "expected the contact to be gone once its time came, got {} {:?}",
        read.status,
        read.message()
    );
}

#[tokio::test]
async fn a_contact_that_subscribes_to_something_is_one_amazon_ses_keeps() {
    // `(case, what the write states beside the status)`. Each leaves the contact subscribed
    // to something, which is what keeps it.
    let cases: Vec<(&str, Value)> = vec![
        (
            "an explicit opt-in stated with the status",
            json!({
                "DefaultSubscriptionStatus": DEFAULT_SUBSCRIPTION_STATUS_OPT_OUT,
                "TopicPreferences": [{"TopicName": TOPIC, "SubscriptionStatus": "OPT_IN"}],
            }),
        ),
        (
            "the topic's own default applying",
            json!({"DefaultSubscriptionStatus": DEFAULT_SUBSCRIPTION_STATUS_INHERIT}),
        ),
    ];
    for (case, body) in cases {
        let ses = with_list().await;
        create_contact(&ses, body).await;
        assert_eq!(
            get_contact(&ses).await.member("ContactExpiryTime"),
            Value::Null,
            "case {case:?}: expected Amazon SES to keep the contact, got {:?}",
            get_contact(&ses).await.member("ContactExpiryTime")
        );
    }

    // And a contact Amazon SES was to delete is kept from the moment it opts in to a topic.
    let ses = with_list().await;
    create_contact(
        &ses,
        json!({"DefaultSubscriptionStatus": DEFAULT_SUBSCRIPTION_STATUS_OPT_OUT}),
    )
    .await;
    let opted_in = ses
        .call(
            "PUT",
            &format!("/v2/email/contact-lists/{LIST}/contacts/{CONTACT}"),
            Some(json!({"TopicPreferences": [{"TopicName": TOPIC, "SubscriptionStatus": "OPT_IN"}]})),
        )
        .await;
    assert_eq!(
        opted_in.status,
        200,
        "case an opt-in after the fact: expected HTTP 200, got {} {:?}",
        opted_in.status,
        opted_in.message()
    );
    assert_eq!(
        get_contact(&ses).await.member("ContactExpiryTime"),
        Value::Null,
        "case an opt-in after the fact: expected Amazon SES to keep the contact, got {:?}",
        get_contact(&ses).await.member("ContactExpiryTime")
    );

    // A status outside the modelled value set is refused and persists nothing.
    let refused = ses
        .call(
            "PUT",
            &format!("/v2/email/contact-lists/{LIST}/contacts/{CONTACT}"),
            Some(json!({"DefaultSubscriptionStatus": "OPT_IN"})),
        )
        .await;
    assert_eq!(
        (refused.status, refused.error_code().as_str()),
        (400, "BadRequestException"),
        "case a status outside the value set: expected the modelled 400, got {} {:?}",
        refused.status,
        refused.message()
    );
    assert_eq!(
        get_contact(&ses).await.member("DefaultSubscriptionStatus"),
        json!(DEFAULT_SUBSCRIPTION_STATUS_OPT_OUT),
        "case a status outside the value set: expected the stored status untouched, got {:?}",
        get_contact(&ses).await.member("DefaultSubscriptionStatus")
    );
}
