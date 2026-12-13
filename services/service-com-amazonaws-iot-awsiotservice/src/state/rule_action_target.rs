// SPDX-License-Identifier: CC0-1.0

//! Whether the TARGET a topic-rule action names is one that action can deliver to at all.
//!
//! A rule's action is configured once and performed for every message its statement selects, so
//! a target the action could never deliver to is a rule that drops every one of them. AWS IoT
//! therefore reads the target of an action BEFORE the rule is stored — beside the role the
//! action is performed as ([`super::rule_action_role`]) — and refuses the write naming one
//! instead of accepting a rule nothing will ever come out of.
//!
//! The one such target today is an Amazon SQS FIFO queue named by an `sqs` action: a FIFO queue
//! takes a message only with the `MessageGroupId` that orders it, which the action has no member
//! to carry ([`crate::ops::types::SqsAction`] models `roleArn`, `queueUrl` and `useBase64`
//! alone), so the action cannot send to one at all. The refusal is the write's
//! ([`SQS_FIFO_QUEUE_MESSAGE`]).
//!
//! A queue is read from the URL the action was CONFIGURED with, not from a record: a FIFO
//! queue's name carries the FIFO suffix — Amazon SQS requires it of every FIFO queue and admits
//! it on no other — so the URL alone names the queue's type, and the reading does not depend on
//! whether this emulator holds that queue (it may belong to another account) or on the order the
//! queue and the rule were created in.

use crate::ops::types::TopicRulePayload;

/// The suffix the NAME of an Amazon SQS FIFO queue carries, which is what distinguishes one from
/// a standard queue wherever only its name or its URL is in hand.
pub const FIFO_QUEUE_NAME_SUFFIX: &str = ".fifo";

/// What AWS IoT answers a write whose `sqs` action names a FIFO queue with.
///
/// Entirely fixed text: the sentence names neither the queue nor the rule, so nothing of the
/// request is interpolated into it.
pub const SQS_FIFO_QUEUE_MESSAGE: &str = "Sqs action does not support Sqs FIFO Queues.";

/// Whether `payload` carries an `sqs` action naming a FIFO queue, so the write that would store
/// it is refused with [`SQS_FIFO_QUEUE_MESSAGE`].
///
/// Every `sqs` action the payload carries is read — each action of the rule, and the one its
/// `errorAction` names, since the error action is an action of the rule like any other — because
/// one unusable target is enough to make the rule one that drops messages.
#[must_use]
pub fn names_a_fifo_queue(payload: &TopicRulePayload) -> bool {
    payload
        .actions
        .iter()
        .chain(payload.error_action.as_ref())
        .filter_map(|action| action.sqs.as_ref())
        .any(|sqs| addresses_a_fifo_queue(&sqs.queue_url))
}

/// Whether the URL `queue_url` addresses a FIFO queue: its queue NAME — the last segment of its
/// path, which is how a queue is addressed ([`::service_common::sqs_client::queue_arn_of_url`]
/// reads the same segment) — carries [`FIFO_QUEUE_NAME_SUFFIX`].
///
/// A value carrying no queue name at all addresses no FIFO queue: it is not this reading's place
/// to refuse a URL that addresses nothing.
#[must_use]
pub fn addresses_a_fifo_queue(queue_url: &str) -> bool {
    ::service_common::request_path(queue_url)
        .trim_matches('/')
        .rsplit('/')
        .next()
        .is_some_and(|name| {
            name.len() > FIFO_QUEUE_NAME_SUFFIX.len() && name.ends_with(FIFO_QUEUE_NAME_SUFFIX)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{Action, SqsAction};

    /// A payload whose single `sqs` action names the queue at `queue_url`.
    fn payload_with_sqs_action(queue_url: &str) -> TopicRulePayload {
        TopicRulePayload {
            sql: "SELECT * FROM 'queues/+'".to_string(),
            actions: vec![Action {
                sqs: Some(SqsAction {
                    role_arn: "arn:aws:iam::000000000000:role/rule".to_string(),
                    queue_url: queue_url.to_string(),
                    use_base64: Some(false),
                }),
                ..Action::default()
            }],
            ..TopicRulePayload::default()
        }
    }

    /// RULE: the type of the queue an `sqs` action names is read off the URL that addresses it —
    /// its queue name is the last segment of the URL's path, and a FIFO queue's name carries the
    /// FIFO suffix — so the reading holds whatever form the URL arrives in and whether or not
    /// this emulator holds the queue.
    ///
    /// The rows differ along the form the URL arrives in: the absolute form `CreateQueue` hands
    /// a client, a queue of another account, the origin form, one carrying a trailing slash, one
    /// carrying a query string, a standard queue whose name merely CONTAINS the suffix, a name
    /// that is the bare suffix, and a value naming no queue at all.
    #[test]
    fn a_queue_urls_last_path_segment_is_what_names_a_fifo_queue() {
        let rows: &[(&str, &str, bool)] = &[
            (
                "the absolute form CreateQueue hands a client",
                "https://sqs.us-east-1.amazonaws.com/000000000000/orders.fifo",
                true,
            ),
            (
                "a FIFO queue of another account",
                "https://sqs.eu-west-2.amazonaws.com/111111111111/orders.fifo",
                true,
            ),
            ("the origin form", "/000000000000/orders.fifo", true),
            (
                "one carrying a trailing slash",
                "https://sqs.us-east-1.amazonaws.com/000000000000/orders.fifo/",
                true,
            ),
            (
                "one carrying a query string",
                "https://sqs.us-east-1.amazonaws.com/000000000000/orders.fifo?x=1",
                true,
            ),
            (
                "a standard queue",
                "https://sqs.us-east-1.amazonaws.com/000000000000/orders",
                false,
            ),
            (
                "a standard queue whose name merely contains the suffix",
                "https://sqs.us-east-1.amazonaws.com/000000000000/orders.fifo-archive",
                false,
            ),
            (
                "a standard queue whose ACCOUNT segment carries the suffix",
                "https://sqs.us-east-1.amazonaws.com/orders.fifo/standard",
                false,
            ),
            (
                "a name that is the bare suffix, which names no queue Amazon SQS would create",
                "https://sqs.us-east-1.amazonaws.com/000000000000/.fifo",
                false,
            ),
            ("a value naming no queue at all", "", false),
        ];
        for (case, queue_url, expected) in rows {
            let actual = addresses_a_fifo_queue(queue_url);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {queue_url:?} to address a FIFO queue = {expected}, got \
                 {actual}"
            );
            let in_payload = names_a_fifo_queue(&payload_with_sqs_action(queue_url));
            assert_eq!(
                in_payload, *expected,
                "case {case:?}: expected a payload whose sqs action names {queue_url:?} to name a \
                 FIFO queue = {expected}, got {in_payload}"
            );
        }
    }

    /// RULE: every `sqs` action of a payload is read, the rule's own and the one its
    /// `errorAction` names, so one FIFO target anywhere in the payload is what the write is
    /// refused on.
    #[test]
    fn every_sqs_action_of_a_payload_is_read_for_its_queues_type() {
        let standard = "https://sqs.us-east-1.amazonaws.com/000000000000/orders";
        let fifo = "https://sqs.us-east-1.amazonaws.com/000000000000/orders.fifo";
        let sqs_action = |queue_url: &str| Action {
            sqs: Some(SqsAction {
                role_arn: "arn:aws:iam::000000000000:role/rule".to_string(),
                queue_url: queue_url.to_string(),
                use_base64: None,
            }),
            ..Action::default()
        };
        let rows: &[(&str, Vec<&str>, Option<&str>, bool)] = &[
            ("no sqs action at all", vec![], None, false),
            ("one standard queue", vec![standard], None, false),
            ("two standard queues", vec![standard, standard], None, false),
            ("the FIRST of two actions", vec![fifo, standard], None, true),
            ("the SECOND of two actions", vec![standard, fifo], None, true),
            (
                "a standard action beside a FIFO errorAction",
                vec![standard],
                Some(fifo),
                true,
            ),
            (
                "a standard action beside a standard errorAction",
                vec![standard],
                Some(standard),
                false,
            ),
        ];
        for (case, actions, error_action, expected) in rows {
            let payload = TopicRulePayload {
                sql: "SELECT * FROM 'queues/+'".to_string(),
                actions: actions.iter().map(|url| sqs_action(url)).collect(),
                error_action: error_action.map(sqs_action),
                ..TopicRulePayload::default()
            };
            let actual = names_a_fifo_queue(&payload);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the payload to name a FIFO queue = {expected}, got \
                 {actual}"
            );
        }
    }
}
