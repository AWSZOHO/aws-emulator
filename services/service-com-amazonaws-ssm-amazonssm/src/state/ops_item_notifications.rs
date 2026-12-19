// SPDX-License-Identifier: CC0-1.0

//! The Amazon SNS notifications OpsCenter publishes about an OpsItem, and the rule a write
//! that asks for them is held to.
//!
//! # The rule this module implements
//!
//! An OpsItem names the topics it is notified through: "the Amazon Resource Name (ARN) of an
//! Amazon Simple Notification Service (Amazon SNS) topic where notifications are sent when
//! this OpsItem is edited or changed"
//! (`smithy_query(query="shape", shape="OpsItemNotification",
//! model_path="services/service-com-amazonaws-ssm-amazonssm/smithy-model/com-amazonaws-ssm-amazonssm.json")`).
//! Two things follow, and both hold for EVERY write of an OpsItem — the create that opens one
//! and the edit that changes it, since both carry the same member:
//!
//! * the member names a TOPIC, so a value that is not written as the ARN of an Amazon SNS
//!   topic ([`super::SNS_TOPIC`]) names none at all: the write is refused for that member
//!   ([`notifications_rejection`]) rather than leaving an OpsItem behind whose notifications
//!   could never be delivered to anything — and, since every write publishes one notification
//!   per topic the OpsItem names, the same rule holds the LIST to this emulator's own bound on
//!   how many topics one OpsItem notifies ([`MAX_NOTIFICATIONS`]);
//! * a write that really changed the OpsItem publishes one notification to each topic the
//!   OpsItem names AS THAT WRITE LEFT IT ([`OpsItemNotice::of`]) — so an edit that points the
//!   OpsItem at another topic starts notifying that one and stops notifying the one before
//!   it, with nothing here keeping a second copy of which topics an OpsItem names.
//!
//! The notification is a small JSON document: WHICH change it is about
//! ([`NOTIFICATION_EVENT_TYPE_KEY`], one of [`CREATE_OPS_ITEM_NOTIFICATION`] and
//! [`UPDATE_OPS_ITEM_NOTIFICATION`]) and WHICH OpsItem it happened to
//! ([`OPS_ITEM_ID_KEY`]), read off the very record the write left behind — so a subscriber
//! correlates the notification with the work item and reads that item's own attributes through
//! `GetOpsItem`, and the notification can never state a second, invented copy of them.
//!
//! # How a write becomes a notification
//!
//! Nothing here decides WHAT changed: the operation that changed the store does, and the
//! notification is built from the record that operation left behind — so a call this service
//! REFUSED changed no OpsItem and notifies nothing, and a read notifies nothing at all.
//!
//! Publication is made with NO store lock held, through this workspace's one construction of
//! the in-process Amazon SNS client ([`::service_common::sns_client`]), so this crate names no
//! other service's crate. It is best effort — a topic that is gone, and an emulator with no
//! Amazon SNS mounted, have nowhere to deliver to — so a failure is logged and the
//! operation's own answer stands.

use super::ops_items::{OpsItemRecord, ParameterRejection};
use crate::ops::types::OpsItemNotification;

/// The input member an OpsItem's notification topics are named in, as the model spells it
/// (`CreateOpsItemRequest$Notifications`, `UpdateOpsItemRequest$Notifications`), and so what
/// a refusal of a value it carries reports in `ParameterNames`.
pub const NOTIFICATIONS_MEMBER: &str = "Notifications";

/// What a value entered for that member has to be WRITTEN AS, as the refusal of one that is
/// not names it: the ARN of an Amazon Simple Notification Service topic
/// (`smithy_query(query="shape", shape="OpsItemNotification")`).
///
/// The sentence it is stated in is the per-member wording of this error class
/// ([`super::ops_items::value_not_valid_for_member_message`]) — "The SNS ARN entered for
/// Notifications is not valid." — and NOT the error shape's own documentation text, which says
/// only that some argument was wrong and so would read the same for every member of a write.
///
/// Nothing of the request is interpolated: the value a caller submitted is not echoed back, and
/// the member the request is to correct is reported in `ParameterNames`
/// ([`NOTIFICATIONS_MEMBER`]) beside the sentence that names it.
const NOTIFICATIONS_VALUE_KIND: &str = "SNS ARN";

/// The notification event OpsCenter publishes to those topics when the OpsItem is OPENED.
pub const CREATE_OPS_ITEM_NOTIFICATION: &str = "CREATE_OPSITEM";

/// The notification event it publishes when the OpsItem is EDITED.
pub const UPDATE_OPS_ITEM_NOTIFICATION: &str = "UPDATE_OPSITEM";

/// The key the notification's document states WHICH change it is about under
/// ([`CREATE_OPS_ITEM_NOTIFICATION`], [`UPDATE_OPS_ITEM_NOTIFICATION`]).
const NOTIFICATION_EVENT_TYPE_KEY: &str = "notificationEventType";

/// The key it states the OpsItem's id under, which is how a subscriber correlates the
/// notification with the work item a read of OpsCenter reports.
const OPS_ITEM_ID_KEY: &str = "opsItemId";

/// How many notification topics ONE OpsItem names at most.
///
/// Emulator resource guard, NOT a published quota: nothing in the model bounds the
/// `OpsItemNotifications` list, and every write of the OpsItem publishes one notification per
/// topic it names, so without this bound one request would fan a caller-chosen number of
/// publications out of a single write. It is enforced by the ONE rule both writes of an OpsItem
/// hold their notification topics against ([`notifications_rejection`]), so it holds however a
/// caller reached the store, and the refusal says the bound is the emulator's own.
pub const MAX_NOTIFICATIONS: usize = 20;

/// Why the `Notifications` a write of an OpsItem carries were refused, or `None` when the list
/// is within [`MAX_NOTIFICATIONS`] and every entry names a topic.
///
/// The model targets `OpsItemNotification$Arn` at a plain `String` with no `@pattern`, so the
/// request boundary admits any text at all and reading the ARN form is this service's job: an
/// entry that is not the ARN of an Amazon SNS topic ([`super::SNS_TOPIC`]) — the empty string
/// and an omitted `Arn` included — names no topic a notification could ever reach, which is
/// what `OpsItemInvalidParameterException` reports, naming the member at fault.
///
/// Whether Amazon SNS still holds a topic under a well-formed ARN is a different fact and
/// not one a write of an OpsItem decides: the notification to a topic that is gone is simply
/// not delivered ([`publish`]).
///
/// The one rule both writes of an OpsItem hold their notification topics against, so a create
/// and an edit admit exactly the same entries.
///
/// The sentence names the kind of value the member takes and the member it was entered under
/// ([`NOTIFICATIONS_VALUE_KIND`]), followed by the frame this service trails a refusal it
/// worded itself with, whose only variable part is the serving response's own request id. The
/// member the caller is to correct is reported in `ParameterNames` as well.
#[must_use]
pub fn notifications_rejection(
    notifications: &[OpsItemNotification],
) -> Option<ParameterRejection> {
    if notifications.len() > MAX_NOTIFICATIONS {
        return Some(ParameterRejection::new(
            NOTIFICATIONS_MEMBER,
            super::ops_items::ops_item_invalid_parameter_message(&format!(
                "This emulator notifies at most {MAX_NOTIFICATIONS} topics per OpsItem, and this \
                 one would notify {}",
                notifications.len()
            )),
        ));
    }
    notifications
        .iter()
        .any(|notification| !names_a_topic(notification))
        .then(|| {
            ParameterRejection::new(
                NOTIFICATIONS_MEMBER,
                super::ops_items::value_not_valid_for_member_message(
                    NOTIFICATIONS_VALUE_KIND,
                    NOTIFICATIONS_MEMBER,
                ),
            )
        })
}

/// Whether one entry of `Notifications` names a topic at all.
fn names_a_topic(notification: &OpsItemNotification) -> bool {
    notification
        .arn
        .as_deref()
        .is_some_and(|arn| super::SNS_TOPIC.admits(arn))
}

/// ONE change to one OpsItem that an operation really carried out, and the topics that
/// OpsItem is notified through, waiting to be published.
#[derive(Debug, Clone)]
pub struct OpsItemNotice {
    /// Which notification event this is — [`CREATE_OPS_ITEM_NOTIFICATION`] or
    /// [`UPDATE_OPS_ITEM_NOTIFICATION`].
    pub notification_event_type: &'static str,
    /// The topics it is published to: the ones the OpsItem names as the write left it.
    pub topics: Vec<String>,
    /// The notification's own document, as the message a subscriber receives.
    pub message: String,
}

impl OpsItemNotice {
    /// The `notification_event_type` notification `record` owes the topics it names, or `None`
    /// when there is none to publish.
    ///
    /// `None` for an OpsItem that names no topic — most of them — so an operation that changed
    /// an OpsItem nobody asked to hear about makes no publication at all. An entry that names
    /// no topic is left out rather than published to: a write carrying one is refused
    /// ([`notifications_rejection`]), and an OpsItem stored before that rule was applied is not
    /// a reason to attempt a delivery that cannot arrive.
    #[must_use]
    pub fn of(notification_event_type: &'static str, record: &OpsItemRecord) -> Option<Self> {
        let topics: Vec<String> = record
            .notifications
            .iter()
            .filter(|notification| names_a_topic(notification))
            .filter_map(|notification| notification.arn.clone())
            .collect();
        if topics.is_empty() {
            return None;
        }
        // Which change this is, and the OpsItem it is about: a notification identifies the work
        // item and says what happened to it, and a subscriber that needs the OpsItem's own
        // attributes reads them through `GetOpsItem` rather than out of the message. The id is
        // read off the record the store now holds, so the notification is about the OpsItem a
        // read of the same instant reports and never a second, invented copy of it.
        let mut document = ::serde_json::Map::new();
        document.insert(
            NOTIFICATION_EVENT_TYPE_KEY.to_string(),
            ::serde_json::Value::String(notification_event_type.to_string()),
        );
        document.insert(
            OPS_ITEM_ID_KEY.to_string(),
            ::serde_json::Value::String(record.ops_item_id.clone()),
        );
        Some(Self {
            notification_event_type,
            topics,
            message: ::serde_json::Value::Object(document).to_string(),
        })
    }
}

/// Publish `notice` to each topic the OpsItem it is about names.
///
/// Called with NO store lock held, after the operation has recorded what it did: a publication
/// reaches Amazon SNS's own handler, which fans the message out to that topic's subscriptions
/// — and a subscriber may call back into this service, so holding this store's lock across it
/// would deadlock the very call the notification set off.
///
/// Each topic is published to at ITS OWN Region, the one its ARN names, falling back to the
/// Region of the endpoint the write reached for an ARN that names none; a delivery failure is
/// logged rather than raised, as the module header says.
pub async fn publish(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    notice: &OpsItemNotice,
) {
    for topic in &notice.topics {
        let topic_region =
            ::service_common::arn::region_of(topic, super::SNS_TOPIC.vendor).unwrap_or(region);
        let published = ::service_common::sns_client::sns_client(callback, topic_region)
            .publish()
            .topic_arn(topic)
            .message(&notice.message)
            .send()
            .await;
        if let Err(error) = published {
            ::tracing::warn!(
                topic = %topic,
                notification = %notice.notification_event_type,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "an OpsItem notification could not be published to a topic the OpsItem names"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sentence a refusal of this member reads, written out here from the recorded answer
    /// rather than imported from the implementation, so a different wording in the code cannot
    /// make this test pass.
    const EXPECTED_SENTENCE: &str = "The SNS ARN entered for Notifications is not valid.";

    /// The error shape's own documentation text
    /// (`smithy_query(query="shape", shape="OpsItemInvalidParameterException")`), which says
    /// only that SOME argument was wrong and so is not the wording of any one member's refusal.
    const SHAPE_DOCUMENTATION: &str =
        "A specified parameter argument isn't valid. Verify the available arguments and try \
         again.";

    /// A notification entry naming `arn`, and one naming nothing at all for `None`.
    fn notification(arn: Option<&str>) -> OpsItemNotification {
        OpsItemNotification {
            arn: arn.map(str::to_string),
        }
    }

    /// RULE: an entry of `Notifications` is admitted exactly when it is written as the ARN of
    /// an Amazon SNS topic, whichever partition, Region, account or topic name it names.
    #[test]
    fn a_notification_entry_is_admitted_only_when_it_names_an_sns_topic() {
        // (case, the value the entry carries, whether the write is served)
        let rows: Vec<(&str, Option<&str>, bool)> = vec![
            (
                "a topic of the account this emulator serves",
                Some("arn:aws:sns:us-west-2:000000000000:ops-alerts"),
                true,
            ),
            (
                "a topic of another account",
                Some("arn:aws:sns:eu-west-1:111122223333:page-the-oncall"),
                true,
            ),
            (
                "a FIFO topic in another partition",
                Some("arn:aws-cn:sns:cn-north-1:000000000000:ops-alerts.fifo"),
                true,
            ),
            (
                "a queue rather than a topic",
                Some("arn:aws:sqs:us-west-2:000000000000:ops-alerts"),
                false,
            ),
            (
                "the topic NAME alone",
                Some("ops-alerts"),
                false,
            ),
            (
                "an ARN missing its resource field",
                Some("arn:aws:sns:us-west-2:000000000000"),
                false,
            ),
            (
                "text that only opens like an ARN",
                Some("arn:not-an-arn"),
                false,
            ),
            ("the empty string", Some(""), false),
            ("no Arn at all", None, false),
        ];
        for (case, arn, served) in rows {
            let entries = vec![notification(arn)];
            let rejection = notifications_rejection(&entries);
            assert_eq!(
                rejection.is_none(),
                served,
                "case {case:?}: expected the write to be {}, got {rejection:?}",
                if served { "served" } else { "refused" }
            );
            if let Some(rejection) = rejection {
                assert_eq!(
                    rejection.parameter, NOTIFICATIONS_MEMBER,
                    "case {case:?}: expected the refusal to name {NOTIFICATIONS_MEMBER}, got \
                     {:?}",
                    rejection.parameter
                );
                // And it reads as THIS member's sentence, whatever form the refused value
                // took, rather than as the error shape's documentation text.
                assert!(
                    rejection.message.starts_with(EXPECTED_SENTENCE),
                    "case {case:?}: expected the refusal to open {EXPECTED_SENTENCE:?}, got {:?}",
                    rejection.message
                );
                assert!(
                    !rejection.message.contains(SHAPE_DOCUMENTATION),
                    "case {case:?}: expected no fallback to the shape's documentation text, got \
                     {:?}",
                    rejection.message
                );
            }
        }
    }

    /// RULE: one bad entry refuses the whole write, however many good ones stand beside it.
    #[test]
    fn one_entry_that_names_no_topic_refuses_the_write() {
        let good = "arn:aws:sns:us-west-2:000000000000:ops-alerts";
        let bad = "ops-alerts";
        // (case, the entries the write carries, whether it is served)
        let rows: Vec<(&str, Vec<Option<&str>>, bool)> = vec![
            ("no entry at all", vec![], true),
            ("two topics", vec![Some(good), Some(good)], true),
            ("a topic then text", vec![Some(good), Some(bad)], false),
            ("text then a topic", vec![Some(bad), Some(good)], false),
        ];
        for (case, arns, served) in rows {
            let entries: Vec<OpsItemNotification> =
                arns.into_iter().map(notification).collect();
            assert_eq!(
                notifications_rejection(&entries).is_none(),
                served,
                "case {case:?}: expected the write to be {}, got {entries:?}",
                if served { "served" } else { "refused" }
            );
        }
    }

    /// RULE: a write naming more topics than this emulator notifies per OpsItem is refused for
    /// the same member — at the bound it is served, one past it it is not.
    #[test]
    fn more_topics_than_the_bound_refuses_the_write() {
        let topic = "arn:aws:sns:us-west-2:000000000000:ops-alerts";
        // (case, how many topics the write names, whether it is served)
        let rows = [
            ("one below the bound", MAX_NOTIFICATIONS - 1, true),
            ("exactly the bound", MAX_NOTIFICATIONS, true),
            ("one past the bound", MAX_NOTIFICATIONS + 1, false),
        ];
        for (case, count, served) in rows {
            let entries: Vec<OpsItemNotification> =
                (0..count).map(|_| notification(Some(topic))).collect();
            let rejection = notifications_rejection(&entries);
            assert_eq!(
                rejection.is_none(),
                served,
                "case {case:?}: {count} topics must be {}, got {rejection:?}",
                if served { "served" } else { "refused" }
            );
            if let Some(rejection) = rejection {
                assert!(
                    rejection.message.contains(&MAX_NOTIFICATIONS.to_string())
                        && rejection.message.contains(&count.to_string()),
                    "case {case:?}: expected the refusal to state the bound and what the write \
                     would notify, got {:?}",
                    rejection.message
                );
            }
        }
    }
}
