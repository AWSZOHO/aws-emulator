// SPDX-License-Identifier: CC0-1.0

//! STACK EVENT NOTIFICATIONS: the Amazon SNS message CloudFormation publishes for every
//! `StackEvent` of a stack that carries `NotificationARNs`.
//!
//! ## The rule this module implements
//!
//! "The Amazon SNS topic ARNs to publish stack related events" (`CreateStackInput`,
//! `UpdateStackInput` and `CreateChangeSetInput` all carry the member): a stack whose
//! `NotificationARNs` name topics gets ONE notification per stack event published to EACH of
//! them — the stack's own status changes and every per-resource transition alike — whichever
//! operation caused the event, the execution of a change set included. A stack that carries
//! no topics publishes nothing, so clearing the list stops the stream and naming a topic
//! again resumes it.
//!
//! The message body is the event as `Key='value'` lines, one per line, in the order
//! [`NOTIFICATION_KEYS`] fixes. What a member the event has no value for renders as is stated
//! per member, once: the two members a notification states only where the event HAS them
//! ([`OMITTED_WHEN_ABSENT`]) carry no line at all without one, and every other member states
//! its own absent form ([`absent_value`]) rather than being left out — so a subscriber parses
//! the same line, at the same position, for it on every event.
//!
//! ## When a notification is owed, and to whom
//!
//! The topics an event is published to are the ones in force WHEN THE EVENT WAS RECORDED: an
//! operation that clears the stack's topics does not retroactively silence the events
//! recorded before it, and one that names a topic again does not deliver the backlog of the
//! window in which the stack had none.
//!
//! What travels with the event is not that list but a DIGEST of it
//! ([`crate::state::StoredEvent::owed_notification`], eight bytes, [`topics_digest`]): the
//! stack already holds the one copy of its own `NotificationARNs`, so an event owing a
//! notification is one whose digest still matches that list, and an event recorded under a
//! configuration the stack has since left owes nothing. That is what keeps a caller-sized
//! list — an ARN is caller text, and the model bounds the list's LENGTH at five but not the
//! length of an entry — out of the per-stack event log, which retains up to
//! [`crate::state::MAX_EVENTS_PER_STACK`] events.
//!
//! Publishing is a call to another service, so it cannot be made where the event is recorded
//! (that is under this store's lock, and a stack's events are recorded as the clock reaches
//! them). [`deliver`] is what makes it: it CLAIMS every notification the stacks of a Region
//! owe under one lock, releases it, and publishes each claimed message — the same shape
//! [`crate::state::provisioning::advance_stabilisations`] uses for every other call a stack's
//! own progress owes, and it is driven from there.
//!
//! ## Bounds
//!
//! One claim per recorded event per stack, and an event is claimed exactly once: the digest
//! comes off the event as it is claimed, so nothing is published twice. A claim carries ONE
//! copy of a stack's topics for every message of that stack, so the work and the memory of a
//! claim are the events claimed (at most [`crate::state::MAX_EVENTS_PER_STACK`]) plus the
//! topics the stack holds (at most five, and already held), never their product.
//!
//! ## Where the notification goes
//!
//! Nowhere outside this process. The `TopicArn` is caller-supplied text, and it is never
//! resolved, connected to or used to address anything: what it names is a topic OF THIS
//! EMULATOR, reached through the same signed, in-process callback every other call this crate
//! makes rides ([`crate::state::provisioning::call_query`]), whose endpoint is fixed here from
//! Amazon SNS's own signing name. A topic this emulator does not hold is a refusal from its
//! own SNS, not a dial.

use super::provisioning::call_query;

/// Amazon SNS's signing name and awsQuery API version, from its model (`sigv4Name: sns`,
/// `version: 2010-03-31`) — the call one notification is published with.
const SNS_SIGNING_NAME: &str = "sns";
const SNS_API_VERSION: &str = "2010-03-31";

/// The `Subject` every one of these notifications carries.
const SUBJECT: &str = "AWS CloudFormation Notification";

/// The DEFAULT form a member the event carries no value for is rendered as; the two lists
/// below name the members whose absent form differs.
pub const ABSENT_VALUE: &str = "null";

/// The members whose absent form is the EMPTY STRING rather than [`ABSENT_VALUE`]: the
/// success/failure message of the transition and its detailed status are STATUS TEXT, which
/// an event that reports none states as empty rather than as a value.
const EMPTY_WHEN_ABSENT: [&str; 2] = ["ResourceStatusReason", "DetailedStatus"];

/// The members a notification states only for an event that HAS one, and leaves out
/// altogether otherwise: the physical resource an event about a resource nothing has created
/// yet does not name, and the operating principal, which is stated on an event about the
/// STACK itself (`PrincipalId` is an attribute of the stack operation, not of a resource's
/// transition).
const OMITTED_WHEN_ABSENT: [&str; 2] = ["PhysicalResourceId", "PrincipalId"];

/// How one key's value is rendered when the event carries none.
fn absent_value(key: &str) -> &'static str {
    if EMPTY_WHEN_ABSENT.contains(&key) {
        ""
    } else {
        ABSENT_VALUE
    }
}

/// The keys one notification body carries, in the order it carries them.
pub const NOTIFICATION_KEYS: [&str; 14] = [
    "StackId",
    "Timestamp",
    "EventId",
    "LogicalResourceId",
    "Namespace",
    "PhysicalResourceId",
    "PrincipalId",
    "ResourceProperties",
    "ResourceStatus",
    "ResourceStatusReason",
    "DetailedStatus",
    "ResourceType",
    "StackName",
    "ClientRequestToken",
];

/// Every notification ONE stack owes: the topics they go to, held once, and one message per
/// event that owes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwedNotifications {
    /// The Amazon SNS topic ARNs every message below goes to — the stack's own list, cloned
    /// once per claim rather than once per message.
    pub topics: Vec<String>,
    /// The message bodies ([`body_of`]), in the order the events were recorded.
    pub messages: Vec<String>,
}

/// The eight-byte digest of one topic LIST, which is what an event carries instead of the
/// list itself.
///
/// Each entry is length-prefixed, so two different lists cannot digest alike by running
/// their entries together. Taken from the same SHA-256 this crate digests every identifier
/// with.
pub fn topics_digest(topics: &[String]) -> u64 {
    use ::sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();
    for topic in topics {
        hasher.update((topic.len() as u64).to_be_bytes());
        hasher.update(topic.as_bytes());
    }
    let digest = hasher.finalize();
    let mut bytes = [0_u8; 8];
    bytes.copy_from_slice(&digest[..8]);
    u64::from_be_bytes(bytes)
}

/// The digest an event records as the notification it OWES, or `None` for a stack carrying no
/// topics — which owes nothing.
pub fn owed_by(topics: &[String]) -> Option<u64> {
    (!topics.is_empty()).then(|| topics_digest(topics))
}

/// The body one event is published as: `Key='value'` lines in [`NOTIFICATION_KEYS`] order.
pub fn body_of(event: &super::StoredEvent) -> String {
    let timestamp = notification_timestamp(event.timestamp);
    let mut body = String::new();
    for key in NOTIFICATION_KEYS {
        let value = match key {
            "StackId" => Some(event.stack_id.as_str()),
            "Timestamp" => Some(timestamp.as_str()),
            "EventId" => Some(event.event_id.as_str()),
            "LogicalResourceId" => Some(event.logical_resource_id.as_str()),
            // "Namespace" is the account the stack belongs to.
            "Namespace" => Some(ACCOUNT_NAMESPACE.get_or_init(account_namespace).as_str()),
            "PhysicalResourceId" => event.physical_resource_id.as_deref(),
            // The IAM principal the stack operation was made by ([`caller_principal_id`]),
            // which the notification of an event about the STACK itself carries.
            "PrincipalId" => (event.resource_type == super::STACK_RESOURCE_TYPE)
                .then(|| CALLER_PRINCIPAL_ID.get_or_init(caller_principal_id).as_str()),
            "ResourceProperties" => event.resource_properties.as_deref(),
            "ResourceStatus" => Some(event.resource_status.as_str()),
            "ResourceStatusReason" => event.resource_status_reason.as_deref(),
            // `StackEvent$DetailedStatus`, "an optional field that contains information
            // about the detailed status of the stack event": the event's own value, stated
            // once for every reader of an event ([`super::detailed_status_of`]), with the
            // member's empty absent form for an event that reports none.
            "DetailedStatus" => super::detailed_status_of(event),
            "ResourceType" => Some(event.resource_type.as_str()),
            "StackName" => Some(event.stack_name.as_str()),
            "ClientRequestToken" => event.client_request_token.as_deref(),
            // Every key of the list above is answered; `NOTIFICATION_KEYS` is this
            // module's own constant, so there is no other key to answer.
            _ => None,
        };
        let rendered = match value.filter(|value| !value.is_empty()) {
            Some(value) => value,
            // A member the body states only where the event HAS it carries no line at all
            // without one ([`OMITTED_WHEN_ABSENT`]); every other member states its own
            // absent form, so a subscriber parses the same line for it on every event.
            None if OMITTED_WHEN_ABSENT.contains(&key) => continue,
            None => absent_value(key),
        };
        body.push_str(key);
        body.push_str("='");
        body.push_str(rendered);
        body.push_str("'\n");
    }
    body
}

/// The account every stack of this emulator belongs to, computed once: the same value for
/// every event, so it is not rebuilt per line.
static ACCOUNT_NAMESPACE: ::std::sync::OnceLock<String> = ::std::sync::OnceLock::new();

/// The account id that namespace is.
fn account_namespace() -> String {
    ::emulator_server::emulator_account_id().to_string()
}

/// The IAM principal a notification states as the one that operated the stack, computed once
/// for the same reason the namespace above is.
static CALLER_PRINCIPAL_ID: ::std::sync::OnceLock<String> = ::std::sync::OnceLock::new();

/// The unique id of the IAM entity whose credential operates this account's stacks.
///
/// The emulator publishes ONE long-term credential, and the principal it speaks for — the
/// account's single IAM user — is stated once for the whole tree
/// (`service_common::caller_principal`): the `UserId` STS reports for a caller presenting
/// that credential, and the id IAM holds for that user. So the principal a notification
/// names is the one a subscriber that asks for its own identity reads back, rather than an
/// id nothing resolves.
fn caller_principal_id() -> String {
    ::service_common::caller_principal::ambient_user_id()
}

/// One event's `Timestamp`, as a notification states it: the instant in the
/// millisecond-precision `date-time` form, which is the precision a stack event's
/// notification carries.
///
/// The re-rendering itself is the one this crate writes once
/// ([`super::provisioning::published_instant`]), shared with the instants a provisioned
/// resource's return values carry, so the two cannot drift apart.
fn notification_timestamp(at: ::std::time::SystemTime) -> String {
    super::provisioning::published_instant(
        &super::timestamp(at)
            .fmt(::aws_smithy_types::date_time::Format::DateTime)
            .unwrap_or_default(),
    )
}

/// Claim every notification the stacks of `region` owe, and publish each one.
///
/// Claimed under one lock and published with it released, exactly as every other call a
/// stack's own progress owes is made ([`super::provisioning::advance_stabilisations`], which
/// drives this). A publish the topic's own service refuses is not retried: the notification
/// was owed when the event was recorded, and a topic that is gone is not a reason to keep the
/// message — the refusal is logged instead of being dropped silently.
pub async fn deliver(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    state: &::engine::ServiceState<super::ComAmazonawsCloudformationCloudformationState>,
    region: &str,
) {
    let owed: Vec<OwedNotifications> = {
        let mut store = state.lock();
        // Every event the clock has made due is recorded first, so the notifications this
        // call publishes are every one owed AS OF NOW rather than as of the last caller.
        store.settle(::std::time::SystemTime::now());
        store.claim_owed_notifications(region)
    };
    for notification in owed {
        for topic_arn in &notification.topics {
            for message in &notification.messages {
                let parameters = vec![
                    ("TopicArn".to_string(), topic_arn.clone()),
                    ("Subject".to_string(), SUBJECT.to_string()),
                    ("Message".to_string(), message.clone()),
                ];
                if let Err(refusal) = call_query(
                    ctx,
                    SNS_SIGNING_NAME,
                    region,
                    SNS_API_VERSION,
                    "Publish",
                    &parameters,
                )
                .await
                {
                    ::tracing::warn!(
                        code = refusal.code,
                        "a stack event notification was not published to its topic"
                    );
                }
            }
        }
    }
}

impl super::ComAmazonawsCloudformationCloudformationState {
    /// Take every notification the stacks of `region` owe, one entry per stack that owes any,
    /// with its messages in the order the events were recorded.
    ///
    /// Claiming is TAKING: the digest comes off each event, so each message is built once and
    /// published once however many callers drive [`deliver`]. An event that owes nothing — the
    /// stack carried no topics when it was recorded — and one recorded under a topic list the
    /// stack has since LEFT are both passed over: the window they belong to is over, and its
    /// backlog is not delivered to whatever the stack names now.
    pub fn claim_owed_notifications(&mut self, region: &str) -> Vec<OwedNotifications> {
        let mut owed = Vec::new();
        for stack in self.stacks.iter_mut().filter(|stack| stack.region == region) {
            // The stack's own list, read once: the digest every event is matched against, and
            // the topics the messages below go to.
            let topics = stack.notification_arns.clone();
            let in_force = owed_by(&topics);
            let mut messages = Vec::new();
            for event in &mut stack.events {
                let Some(digest) = event.owed_notification.take() else {
                    continue;
                };
                if Some(digest) == in_force {
                    messages.push(body_of(event));
                }
            }
            if !messages.is_empty() {
                owed.push(OwedNotifications { topics, messages });
            }
        }
        owed
    }
}

#[cfg(test)]
mod tests {
    use ::std::time::{Duration, SystemTime};

    use super::super::{
        resource_status, status, ComAmazonawsCloudformationCloudformationState, StoredStack,
        CONFIGURATION_COMPLETE, DEFAULT_REGION, STACK_RESOURCE_TYPE,
    };
    use super::{body_of, owed_by, topics_digest, NOTIFICATION_KEYS};

    /// The Region the stacks below belong to, and so the Region a claim is made for.
    const REGION: &str = DEFAULT_REGION;

    /// The type of the resource every per-resource event below is about.
    const RESOURCE_TYPE: &str = "AWS::SQS::Queue";

    /// The logical id those events name.
    const PROBE: &str = "Probe";

    /// The topics one row gives a stack: `count` distinct ARNs.
    ///
    /// The most a row asks for is the most the member admits — `NotificationARNs` is a list of
    /// length 0..5 (`smithy_query(query="shape",shape="NotificationARNs")`).
    fn topics(count: usize) -> Vec<String> {
        (0..count)
            .map(|index| format!("arn:aws:sns:{REGION}:000000000000:stack-events-{index}"))
            .collect()
    }

    /// A stack of [`REGION`] carrying `named` topics, with nothing recorded on it yet.
    fn stack(name: &str, named: Vec<String>) -> StoredStack {
        let mut stack = StoredStack::new(
            format!("arn:aws:cloudformation:{REGION}:000000000000:stack/{name}/0001"),
            name.to_string(),
            None,
            SystemTime::UNIX_EPOCH,
        );
        stack.region = REGION.to_string();
        stack.notification_arns = named;
        stack
    }

    /// The store a claim is made against, holding `stacks`.
    fn store(stacks: Vec<StoredStack>) -> ComAmazonawsCloudformationCloudformationState {
        ComAmazonawsCloudformationCloudformationState {
            stacks,
            ..Default::default()
        }
    }

    /// The instant the events of one row are recorded at.
    fn recorded_at() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1)
    }

    /// One message body parsed back into the `Key='value'` pairs it states, in the order it
    /// states them.
    ///
    /// A line that is not one such pair is kept as a key of its own with no value, so a
    /// malformed line fails the row it belongs to rather than being passed over.
    fn pairs(body: &str) -> Vec<(String, String)> {
        body.lines()
            .map(|line| match line.split_once("='") {
                Some((key, rest)) => (
                    key.to_string(),
                    rest.strip_suffix('\'').unwrap_or(rest).to_string(),
                ),
                None => (line.to_string(), String::new()),
            })
            .collect()
    }

    /// What one body states for `key`, or `None` where it states no line for it.
    fn value_of(body: &str, key: &str) -> Option<String> {
        pairs(body)
            .into_iter()
            .find(|(stated, _)| stated == key)
            .map(|(_, value)| value)
    }

    /// Every event a stack records owes ONE message per event, published to EACH topic the
    /// stack names — and a stack naming no topic owes nothing at all.
    #[test]
    fn every_recorded_event_owes_one_message_to_each_topic() {
        struct Row {
            case: &'static str,
            /// How many topics the stack names.
            topics: usize,
            /// How many per-resource transitions are recorded beside the stack's own event.
            resource_events: usize,
        }
        let rows = [
            Row {
                case: "a stack naming no topic",
                topics: 0,
                resource_events: 2,
            },
            Row {
                case: "one topic and one resource transition",
                topics: 1,
                resource_events: 1,
            },
            Row {
                case: "two topics and three resource transitions",
                topics: 2,
                resource_events: 3,
            },
            Row {
                case: "the five topics the member admits, and no resource at all",
                topics: 5,
                resource_events: 0,
            },
        ];

        for row in rows {
            let named = topics(row.topics);
            let mut recorded = stack("notified", named.clone());
            let at = recorded_at();
            recorded.record_event(at, status::CREATE_IN_PROGRESS, None, None, None);
            for index in 0..row.resource_events {
                recorded.record_resource_event(
                    at,
                    &format!("{PROBE}{index}"),
                    None,
                    RESOURCE_TYPE,
                    resource_status::CREATE_IN_PROGRESS,
                    None,
                    None,
                    None,
                    None,
                    None,
                );
            }
            let mut store = store(vec![recorded]);

            let claimed = store.claim_owed_notifications(REGION);
            if row.topics == 0 {
                assert!(
                    claimed.is_empty(),
                    "case {:?}: a stack naming no topic owes nothing, got {claimed:?}",
                    row.case
                );
            } else {
                assert_eq!(
                    claimed.len(),
                    1,
                    "case {:?}: expected the one stack's notifications, got {claimed:?}",
                    row.case
                );
                assert_eq!(
                    claimed[0].topics, named,
                    "case {:?}: expected the messages to go to {named:?}, got {:?}",
                    row.case, claimed[0].topics
                );
                assert_eq!(
                    claimed[0].messages.len(),
                    row.resource_events + 1,
                    "case {:?}: expected one message per recorded event, got {:?}",
                    row.case,
                    claimed[0].messages
                );
            }

            // Claiming is TAKING: nothing recorded is owed twice, however many callers claim.
            let again = store.claim_owed_notifications(REGION);
            assert!(
                again.is_empty(),
                "case {:?}: a claimed notification is not owed a second time, got {again:?}",
                row.case
            );
        }
    }

    /// One message states the event as `Key='value'` lines, in the fixed order, with each
    /// member's own form for an event that carries no value for it.
    #[test]
    fn each_message_states_its_event_as_quoted_lines() {
        struct Row {
            case: &'static str,
            /// Whether the event is the STACK's own transition or one of a resource.
            stack_level: bool,
            /// The physical resource the event names, for a resource-level row.
            physical: Option<&'static str>,
            reason: Option<&'static str>,
            detailed: Option<&'static str>,
            properties: Option<&'static str>,
            token: Option<&'static str>,
        }
        let rows = [
            Row {
                case: "the stack's own transition, with a reason and a client request token",
                stack_level: true,
                physical: None,
                reason: Some("User Initiated"),
                detailed: None,
                properties: None,
                token: Some("token-1"),
            },
            Row {
                case: "a resource nothing has created yet, under no token",
                stack_level: false,
                physical: None,
                reason: None,
                detailed: None,
                properties: None,
                token: None,
            },
            Row {
                case: "a created resource whose configuration has been applied",
                stack_level: false,
                physical: Some("probe-queue"),
                reason: Some("Resource creation Initiated"),
                detailed: Some(CONFIGURATION_COMPLETE),
                properties: Some(r#"{"QueueName":"probe-queue"}"#),
                token: Some("token-2"),
            },
            Row {
                case: "a failure whose reason carries punctuation and a multi-byte character",
                stack_level: false,
                physical: Some("probe-queue"),
                reason: Some("Resource handler returned message: \"Queue 'probé' exists\""),
                detailed: None,
                properties: None,
                token: None,
            },
        ];

        let named = topics(1);
        for row in rows {
            let name = "stated";
            let mut recorded = stack(name, named.clone());
            let stack_id = recorded.stack_id.clone();
            let at = recorded_at();
            let reported_status = match row.stack_level {
                true => status::CREATE_IN_PROGRESS,
                false => resource_status::CREATE_IN_PROGRESS,
            };
            if row.stack_level {
                recorded.record_event(
                    at,
                    reported_status,
                    row.reason.map(ToString::to_string),
                    None,
                    row.token.map(ToString::to_string),
                );
            } else {
                recorded.record_resource_event(
                    at,
                    PROBE,
                    row.physical.map(ToString::to_string),
                    RESOURCE_TYPE,
                    reported_status,
                    row.reason.map(ToString::to_string),
                    row.detailed,
                    row.properties.map(ToString::to_string),
                    None,
                    row.token.map(ToString::to_string),
                );
            }
            let event = recorded
                .events
                .back()
                .expect("the event just recorded is the last one")
                .clone();
            let body = body_of(&event);

            // The keys, in the order the body fixes: every one of them, less the two a body
            // states only for an event that HAS them — the physical resource an event about a
            // resource nothing has created yet does not name, and the principal, which only
            // the stack's own event carries.
            //
            // The order is written out here rather than read off the module's own constant, so
            // a reordering of that constant is caught by this row. Thirteen of these keys are
            // the recorded line set of a stack-event notification, in the order it carries
            // them; `DetailedStatus` is the one line beside them that is not claimed as
            // recorded — it is `StackEvent$DetailedStatus`, which this service reports to every
            // reader of an event through one reading ([`super::super::detailed_status_of`]), and
            // it is stated here so this row pins WHERE in the order it lands.
            const STATED_ORDER: [&str; 14] = [
                "StackId",
                "Timestamp",
                "EventId",
                "LogicalResourceId",
                "Namespace",
                "PhysicalResourceId",
                "PrincipalId",
                "ResourceProperties",
                "ResourceStatus",
                "ResourceStatusReason",
                "DetailedStatus",
                "ResourceType",
                "StackName",
                "ClientRequestToken",
            ];
            assert_eq!(
                NOTIFICATION_KEYS, STATED_ORDER,
                "the keys a notification carries are {STATED_ORDER:?}, got {NOTIFICATION_KEYS:?}"
            );
            // The form a member the event carries no value for is published as, written out for
            // the same reason the order above is.
            const ABSENT: &str = "null";
            assert_eq!(
                super::ABSENT_VALUE, ABSENT,
                "a member the event carries nothing for is published as {ABSENT:?}, got {:?}",
                super::ABSENT_VALUE
            );
            let physical = match row.stack_level {
                true => Some(stack_id.clone()),
                false => row.physical.map(ToString::to_string),
            };
            let expected_keys: Vec<&str> = STATED_ORDER
                .iter()
                .copied()
                .filter(|key| match *key {
                    "PhysicalResourceId" => physical.is_some(),
                    "PrincipalId" => row.stack_level,
                    _ => true,
                })
                .collect();
            let stated_keys: Vec<String> =
                pairs(&body).into_iter().map(|(key, _)| key).collect();
            assert_eq!(
                stated_keys, expected_keys,
                "case {:?}: expected the body to state {expected_keys:?} in that order, got \
                 {stated_keys:?} from {body:?}",
                row.case
            );

            // ...and the value of each member whose value the event itself fixes, with the
            // absent form of each member the event carries nothing for.
            let expected: Vec<(&str, String)> = vec![
                ("StackId", stack_id.clone()),
                (
                    "LogicalResourceId",
                    match row.stack_level {
                        true => name.to_string(),
                        false => PROBE.to_string(),
                    },
                ),
                (
                    "ResourceProperties",
                    match row.stack_level {
                        true => ABSENT.to_string(),
                        false => row
                            .properties
                            .unwrap_or(ABSENT)
                            .to_string(),
                    },
                ),
                ("ResourceStatus", reported_status.to_string()),
                (
                    "ResourceStatusReason",
                    row.reason.unwrap_or_default().to_string(),
                ),
                (
                    "DetailedStatus",
                    match row.stack_level {
                        true => String::new(),
                        false => row.detailed.unwrap_or_default().to_string(),
                    },
                ),
                (
                    "ResourceType",
                    match row.stack_level {
                        true => STACK_RESOURCE_TYPE.to_string(),
                        false => RESOURCE_TYPE.to_string(),
                    },
                ),
                ("StackName", name.to_string()),
                ("ClientRequestToken", row.token.unwrap_or(ABSENT).to_string()),
            ];
            for (key, want) in expected {
                let stated = value_of(&body, key);
                assert_eq!(
                    stated.as_deref(),
                    Some(want.as_str()),
                    "case {:?}: expected {key}='{want}', got {stated:?} from {body:?}",
                    row.case
                );
            }
            if let Some(physical) = &physical {
                assert_eq!(
                    value_of(&body, "PhysicalResourceId").as_deref(),
                    Some(physical.as_str()),
                    "case {:?}: expected the physical resource the event names, got {body:?}",
                    row.case
                );
            }

            // The three members this service itself fills: the event's own id, the account the
            // stack belongs to and — on the stack's own event — the principal that operated
            // it. Each is stated, and none of them empty.
            for key in ["EventId", "Namespace"] {
                let stated = value_of(&body, key).unwrap_or_default();
                assert!(
                    !stated.is_empty(),
                    "case {:?}: expected {key} to be stated, got {body:?}",
                    row.case
                );
            }
            if row.stack_level {
                let principal = value_of(&body, "PrincipalId").unwrap_or_default();
                assert!(
                    !principal.is_empty(),
                    "case {:?}: expected the operating principal to be stated, got {body:?}",
                    row.case
                );
            }

            // The instant, to the millisecond, which is the precision a notification carries.
            let timestamp = value_of(&body, "Timestamp").unwrap_or_default();
            let fraction = timestamp
                .strip_suffix('Z')
                .and_then(|instant| instant.split_once('.'))
                .map(|(_, fraction)| fraction.to_string())
                .unwrap_or_default();
            assert!(
                timestamp.contains('T')
                    && fraction.len() == 3
                    && fraction.chars().all(|digit| digit.is_ascii_digit()),
                "case {:?}: expected a UTC instant with three fractional digits, got \
                 {timestamp:?}",
                row.case
            );
        }
    }

    /// An event is published to the topics in force WHEN IT WAS RECORDED: clearing the list
    /// stops the stream, and naming a topic again resumes it from the events recorded after.
    #[test]
    fn an_event_owes_only_the_topics_in_force_when_it_was_recorded() {
        let named = topics(1);
        let other = vec![format!("arn:aws:sns:{REGION}:000000000000:stack-events-other")];
        let at = recorded_at();

        let mut recorded = stack("switched", named.clone());
        recorded.record_event(at, status::UPDATE_IN_PROGRESS, None, None, None);
        let mut store = store(vec![recorded]);

        let claimed = store.claim_owed_notifications(REGION);
        assert_eq!(
            claimed.len(),
            1,
            "a stack naming a topic owes its recorded event, got {claimed:?}"
        );
        assert_eq!(
            claimed[0].topics, named,
            "expected the message to go to {named:?}, got {:?}",
            claimed[0].topics
        );

        // Cleared: what is recorded under no topic owes nothing, so the stream stops.
        let held = &mut store.stacks[0];
        held.notification_arns.clear();
        held.record_event(at, status::UPDATE_COMPLETE, None, None, None);
        let silent = store.claim_owed_notifications(REGION);
        assert!(
            silent.is_empty(),
            "an explicitly cleared list stops the stream, got {silent:?}"
        );

        // Named again: the stream resumes with the events recorded from then on, and the
        // window in which the stack named nothing is not delivered as a backlog.
        let held = &mut store.stacks[0];
        held.notification_arns = other.clone();
        held.record_event(at, status::DELETE_IN_PROGRESS, None, None, None);
        let resumed = store.claim_owed_notifications(REGION);
        assert_eq!(
            resumed.len(),
            1,
            "naming a topic again resumes the stream, got {resumed:?}"
        );
        assert_eq!(
            resumed[0].topics, other,
            "expected the resumed stream to go to {other:?}, got {:?}",
            resumed[0].topics
        );
        assert_eq!(
            resumed[0].messages.len(),
            1,
            "expected only the event recorded under the list in force, got {:?}",
            resumed[0].messages
        );
        assert_eq!(
            value_of(&resumed[0].messages[0], "ResourceStatus").as_deref(),
            Some(status::DELETE_IN_PROGRESS),
            "expected the event recorded after the topic was named again, got {:?}",
            resumed[0].messages
        );
    }

    /// A claim takes the notifications of the stacks of the Region it is made for, and of no
    /// other Region's.
    #[test]
    fn a_claim_takes_only_the_stacks_of_its_own_region() {
        let elsewhere = "us-west-2";
        let named = topics(1);
        let mut recorded = stack("elsewhere", named.clone());
        recorded.region = elsewhere.to_string();
        recorded.record_event(recorded_at(), status::CREATE_COMPLETE, None, None, None);
        let mut store = store(vec![recorded]);

        let claimed = store.claim_owed_notifications(REGION);
        assert!(
            claimed.is_empty(),
            "case {REGION:?}: a stack of another Region owes this one nothing, got {claimed:?}"
        );
        let claimed = store.claim_owed_notifications(elsewhere);
        assert_eq!(
            claimed.len(),
            1,
            "case {elsewhere:?}: expected the stack of that Region to owe its event, got \
             {claimed:?}"
        );
    }

    /// The digest an event carries tells its topic list apart from every other list, and a
    /// stack naming none owes nothing to digest.
    #[test]
    fn a_topic_lists_digest_tells_it_apart_from_every_other_list() {
        assert!(
            owed_by(&[]).is_none(),
            "a stack naming no topic owes no notification"
        );
        assert!(
            owed_by(&topics(1)).is_some(),
            "a stack naming a topic owes a notification for what it records"
        );

        let entry = |text: &str| text.to_string();
        for (case, left, right) in [
            (
                "the same characters split differently",
                vec![entry("ab"), entry("c")],
                vec![entry("a"), entry("bc")],
            ),
            (
                "the same entries in the other order",
                vec![entry("a"), entry("b")],
                vec![entry("b"), entry("a")],
            ),
            (
                "one entry more",
                vec![entry("a")],
                vec![entry("a"), entry("b")],
            ),
            ("an entry renamed", topics(2), {
                let mut renamed = topics(2);
                renamed[1].push('x');
                renamed
            }),
        ] {
            assert_ne!(
                topics_digest(&left),
                topics_digest(&right),
                "case {case:?}: {left:?} and {right:?} must not digest alike"
            );
        }
    }
}
