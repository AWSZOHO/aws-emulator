// SPDX-License-Identifier: CC0-1.0

//! What a read of ONE archived message reports beyond the `Row` a search reports of it: the
//! `Metadata` of how the message reached the archive, and the `Thread` of the conversation it
//! belongs to.
//!
//! A `Row` carries what the DOCUMENT says and the little of the delivery a search reports
//! ([`super::received_message`]); `Metadata` carries the rest of how the copy got there — "the
//! ID of the traffic policy that was in effect when the email was received", "the ID of the rule
//! set that processed the email", and, for mail an SES surface sent through a configuration set
//! that archives, "the name of the API call used", "the identity name used to authorize the
//! sending action", "the name of the dedicated IP pool used" and "the name of the configuration
//! set used". Those facts are known only to the path that archived the message, so they are
//! recorded there ([`ArchivedMessageDelivery`]) and reported from the record here — neither read
//! back out of the `Row` nor recomputed from a store that may have moved on.
//!
//! The THREAD is computed rather than stored: a conversation is what the archived documents
//! themselves state about each other, so it is read off the archive at the instant the message
//! is read. `Message-ID` identifies a document and `In-Reply-To` "contains the contents of the
//! parent's Message-ID" (RFC 5322 section 3.6.4), which is the one parent-child relationship the
//! modelled `ArchiveThreadMessage$LinkState` describes, and the conversation is the set of the
//! archive's messages reachable from the requested one along it. BOUNDED by what one archive
//! holds ([`super::MAX_ARCHIVED_MESSAGES_PER_ARCHIVE`]), so the walk visits each message at most
//! once, and the entries reported are capped at the modelled [`MAX_THREAD_MESSAGES`].

use std::collections::{BTreeMap, BTreeSet};

use super::{timestamp, ArchivedMessageRecord, ComAmazonawsMailmanagerMailmanagersvcState};
use crate::ops::types::{ArchiveMessageThread, ArchiveThreadMessage, Metadata};

/// The most entries `ArchiveMessageThread$Messages` carries: the member is modelled
/// `length(max 100)`, and its documentation states that a longer conversation is reported as
/// "at most 100 consecutive entries around the requested message".
pub const MAX_THREAD_MESSAGES: usize = 100;

/// The `ArchiveThreadStatus` of a thread every archived message of the conversation is reported
/// in; see `crate::ops::types::ARCHIVE_THREAD_STATUS_VALUES`.
pub const ARCHIVE_THREAD_STATUS_COMPLETE: &str = "COMPLETE";
/// See [`ARCHIVE_THREAD_STATUS_COMPLETE`]: the status of a thread with more archived messages
/// than the entries reported.
pub const ARCHIVE_THREAD_STATUS_TRUNCATED: &str = "TRUNCATED";

/// The `ArchiveThreadLinkState` of an entry that states no parent; see
/// `crate::ops::types::ARCHIVE_THREAD_LINK_STATE_VALUES`.
pub const ARCHIVE_THREAD_LINK_STATE_ROOT: &str = "ROOT";
/// See [`ARCHIVE_THREAD_LINK_STATE_ROOT`]: exactly one entry of the thread is the parent.
pub const ARCHIVE_THREAD_LINK_STATE_LINKED: &str = "LINKED";
/// See [`ARCHIVE_THREAD_LINK_STATE_ROOT`]: the entry states a parent no entry of the thread is.
pub const ARCHIVE_THREAD_LINK_STATE_UNLINKED: &str = "UNLINKED";
/// See [`ARCHIVE_THREAD_LINK_STATE_ROOT`]: more than one entry of the thread matches the parent
/// the entry states.
pub const ARCHIVE_THREAD_LINK_STATE_CONFLICT: &str = "CONFLICT";

/// How one archived copy REACHED the archive, as the modelled `Metadata` reports it beside what
/// the stored `Row` already carries.
///
/// Written by the path that archived the message and never afterwards: the rule set of an
/// ingress endpoint that accepted it ([`super::rule_set_execution`]) fills what was in effect on
/// that endpoint, and a send through a configuration set that archives
/// ([`super::configuration_set_archiving`]) fills what the sending API call stated. A member
/// neither path knows is absent, which is a read that reports it absent rather than inventing
/// one.
#[derive(Debug, Clone, Default)]
pub struct ArchivedMessageDelivery {
    /// `Metadata$TrafficPolicyId`: "the ID of the traffic policy that was in effect when the
    /// email was received" — the one attached to the endpoint the message arrived at.
    pub traffic_policy_id: Option<String>,
    /// `Metadata$RuleSetId`: "the ID of the rule set that processed the email".
    pub rule_set_id: Option<String>,
    /// `Metadata$SendingMethod`: "the name of the API call used when sent through a
    /// configuration set with archiving enabled".
    pub sending_method: Option<String>,
    /// `Metadata$SourceIdentity`: "the identity name used to authorize the sending action when
    /// sent through a configuration set with archiving enabled".
    pub source_identity: Option<String>,
    /// `Metadata$SendingPool`: "the name of the dedicated IP pool used when sent through a
    /// configuration set with archiving enabled".
    pub sending_pool: Option<String>,
    /// `Metadata$ConfigurationSet`: "the name of the configuration set used when sent through a
    /// configuration set with archiving enabled".
    pub configuration_set: Option<String>,
}

/// The modelled `Metadata` a read of `record` reports: "the metadata about the email".
///
/// The instant and the ingress facts are the ones the record is keyed and was written with, so a
/// reader of the metadata and a reader of the same message's `Row` can never disagree about them.
/// `TlsCipherSuite` and `TlsProtocol` are absent because the core owns the handshake of this
/// emulator's ingress socket and presents the handler neither, exactly as `SenderIpAddress` is
/// absent because a native handler is handed the connection and not the address it came from.
pub fn metadata(record: &ArchivedMessageRecord) -> Metadata {
    Metadata {
        timestamp: Some(timestamp(record.received_at_millis)),
        ingress_point_id: record.metadata.ingress_point_id.clone(),
        traffic_policy_id: record.delivery.traffic_policy_id.clone(),
        rule_set_id: record.delivery.rule_set_id.clone(),
        sender_hostname: record.metadata.sender_hostname.clone(),
        sender_ip_address: record.metadata.sender_ip_address.clone(),
        tls_cipher_suite: None,
        tls_protocol: None,
        sending_method: record.delivery.sending_method.clone(),
        source_identity: record.delivery.source_identity.clone(),
        sending_pool: record.delivery.sending_pool.clone(),
        configuration_set: record.delivery.configuration_set.clone(),
        source_arn: record.metadata.source_arn.clone(),
    }
}

/// The modelled `ArchiveMessageThread` of the conversation `record` belongs to, as the archive
/// holding it stands at this instant.
///
/// The conversation is every archived message of the SAME archive reachable from `record` along
/// the parent-child relationship the documents state — a message whose `In-Reply-To` names
/// another's `Message-ID`, in either direction — so a reply, its parent, and the other replies to
/// that parent are one thread, and the requested message is always an entry of its own.
/// Entries are "ordered by `ReceivedTimestamp` and then by `ArchivedMessageId`"; a conversation
/// longer than [`MAX_THREAD_MESSAGES`] is reported `TRUNCATED`, holding that many consecutive
/// entries centred on the requested message.
pub fn thread<'store>(
    store: &'store ComAmazonawsMailmanagerMailmanagersvcState,
    record: &'store ArchivedMessageRecord,
) -> ArchiveMessageThread {
    let conversation = conversation(store, record);
    let (status, reported) = window(&conversation, &record.archived_message_id);
    let messages = reported
        .iter()
        .map(|entry| ArchiveThreadMessage {
            archived_message_id: entry.archived_message_id.clone(),
            parent_archived_message_id: parent_of(entry, &conversation),
            received_timestamp: timestamp(entry.received_at_millis),
            link_state: link_state(entry, &conversation).to_string(),
        })
        .collect();
    ArchiveMessageThread {
        status: status.to_string(),
        messages,
    }
}

/// Every archived message of the conversation `record` belongs to, ordered as
/// `ArchiveMessageThread$Messages` orders its entries: by `ReceivedTimestamp`, then by
/// `ArchivedMessageId`.
///
/// Reached from `record` by walking the parent-child relationship in both directions, so the
/// whole conversation is found from any message of it. Each message of the archive is visited at
/// most once, and an archive holds at most
/// [`super::MAX_ARCHIVED_MESSAGES_PER_ARCHIVE`] of them, so the walk is bounded however the
/// documents reference each other — a cycle of replies included.
fn conversation<'store>(
    store: &'store ComAmazonawsMailmanagerMailmanagersvcState,
    record: &'store ArchivedMessageRecord,
) -> Vec<&'store ArchivedMessageRecord> {
    let held: Vec<&ArchivedMessageRecord> = store
        .archived_messages
        .values()
        .filter(|message| message.archive_id == record.archive_id)
        .collect();
    // The two indexes the walk steps through: which messages carry one `Message-ID`, and which
    // reply to it. Both are built once per read rather than per step.
    let mut by_message_id: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    let mut by_parent_id: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, message) in held.iter().copied().enumerate() {
        if let Some(id) = message_id_of(message) {
            by_message_id.entry(id).or_default().push(index);
        }
        if let Some(parent) = parent_id_of(message) {
            by_parent_id.entry(parent).or_default().push(index);
        }
    }
    let Some(start) = held
        .iter()
        .position(|message| message.archived_message_id == record.archived_message_id)
    else {
        // The record is not among the archive's messages, which happens only where it belongs to
        // no archive this store holds: the conversation is then the message itself.
        return vec![record];
    };
    let mut reached: BTreeSet<usize> = BTreeSet::from([start]);
    let mut pending: Vec<usize> = vec![start];
    while let Some(index) = pending.pop() {
        let message = held[index];
        let neighbours = parent_id_of(message)
            .and_then(|parent| by_message_id.get(parent))
            .into_iter()
            .chain(message_id_of(message).and_then(|id| by_parent_id.get(id)))
            .flatten()
            .copied();
        for neighbour in neighbours {
            if reached.insert(neighbour) {
                pending.push(neighbour);
            }
        }
    }
    let mut conversation: Vec<&ArchivedMessageRecord> =
        reached.into_iter().map(|index| held[index]).collect();
    conversation.sort_by(|left, right| {
        (left.received_at_millis, &left.archived_message_id)
            .cmp(&(right.received_at_millis, &right.archived_message_id))
    });
    conversation
}

/// The entries of `conversation` one read reports, and the `ArchiveThreadStatus` that says
/// whether they are all of it.
///
/// A conversation that fits is reported whole and `COMPLETE`. A longer one is `TRUNCATED` and
/// reported as [`MAX_THREAD_MESSAGES`] CONSECUTIVE entries "around the requested message":
/// centred on it, and slid back inside the conversation at either end so a message near the
/// start or the end of a long thread is still reported with that many entries.
fn window<'a>(
    conversation: &'a [&'a ArchivedMessageRecord],
    archived_message_id: &str,
) -> (&'static str, &'a [&'a ArchivedMessageRecord]) {
    if conversation.len() <= MAX_THREAD_MESSAGES {
        return (ARCHIVE_THREAD_STATUS_COMPLETE, conversation);
    }
    let requested = conversation
        .iter()
        .position(|entry| entry.archived_message_id == archived_message_id)
        .unwrap_or_default();
    let last_start = conversation.len() - MAX_THREAD_MESSAGES;
    let start = requested
        .saturating_sub(MAX_THREAD_MESSAGES / 2)
        .min(last_start);
    (
        ARCHIVE_THREAD_STATUS_TRUNCATED,
        &conversation[start..start + MAX_THREAD_MESSAGES],
    )
}

/// How `entry` relates to its parent entry in `conversation`, as
/// `ArchiveThreadMessage$LinkState` reports it: `ROOT` for an entry that states no parent,
/// `LINKED` where exactly one entry of the thread carries the `Message-ID` it replies to,
/// `UNLINKED` where none does, and `CONFLICT` where more than one does.
fn link_state(entry: &ArchivedMessageRecord, conversation: &[&ArchivedMessageRecord]) -> &'static str {
    let Some(parent) = parent_id_of(entry) else {
        return ARCHIVE_THREAD_LINK_STATE_ROOT;
    };
    match parents(entry, parent, conversation).count() {
        0 => ARCHIVE_THREAD_LINK_STATE_UNLINKED,
        1 => ARCHIVE_THREAD_LINK_STATE_LINKED,
        _ => ARCHIVE_THREAD_LINK_STATE_CONFLICT,
    }
}

/// The `ArchivedMessageId` of `entry`'s parent entry, "present only when `LinkState` is
/// `LINKED`" — so exactly where one entry of the thread carries the `Message-ID` `entry` replies
/// to. That entry may be outside the entries a truncated thread reports, which is why the
/// relationship is read over the whole conversation.
fn parent_of(entry: &ArchivedMessageRecord, conversation: &[&ArchivedMessageRecord]) -> Option<String> {
    let parent = parent_id_of(entry)?;
    let mut matching = parents(entry, parent, conversation);
    let first = matching.next()?;
    matching
        .next()
        .is_none()
        .then(|| first.archived_message_id.clone())
}

/// Every entry of `conversation` that carries the `Message-ID` `parent` names, other than `entry`
/// itself: a document that replies to its own id is no entry's parent.
fn parents<'a>(
    entry: &'a ArchivedMessageRecord,
    parent: &'a str,
    conversation: &'a [&'a ArchivedMessageRecord],
) -> impl Iterator<Item = &'a ArchivedMessageRecord> + 'a {
    conversation
        .iter()
        .copied()
        .filter(move |candidate| candidate.archived_message_id != entry.archived_message_id)
        .filter(move |candidate| message_id_of(candidate) == Some(parent))
}

/// The `Message-ID` the archived document states, as the field spells it, or `None` for a
/// document that states none: a message no other can name is the parent of none.
fn message_id_of(record: &ArchivedMessageRecord) -> Option<&str> {
    non_empty(record.metadata.message_id.as_deref()?)
}

/// The `Message-ID` of the PARENT the archived document states, or `None` for a document that
/// states no `In-Reply-To` at all.
///
/// "The 'In-Reply-To:' field will contain the contents of the 'Message-ID:' field of the message
/// to which this one is a reply" (RFC 5322 section 3.6.4); where a document states several ids
/// there, the parent is the FIRST — the same whitespace-delimited reading of a msg-id list the
/// `References` field is read with ([`super::received_message`]).
fn parent_id_of(record: &ArchivedMessageRecord) -> Option<&str> {
    non_empty(record.metadata.in_reply_to.as_deref()?.split_whitespace().next()?)
}

/// `value` with the surrounding white space of a folded header field removed, or `None` where
/// nothing is left: a field stated empty names no message.
fn non_empty(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}
