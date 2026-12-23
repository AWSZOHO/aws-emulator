// SPDX-License-Identifier: CC0-1.0

//! The OTHER way mail reaches one of this account's archives: a message an Amazon SES
//! surface sent through a configuration set whose archiving options name the archive.
//!
//! `Row$SenderIpAddress` names both ways in the one member — "Mail archived with Mail
//! Manager: the IP address of the client that connects to the ingress endpoint" and "Mail
//! sent through a configuration set with the archiving option enabled: the IP address of the
//! client that makes the SendEmail API call" — so an archive holds the mail an ingress
//! endpoint's rule set archived ([`super::rule_set_execution`]) AND the mail a send through
//! such a configuration set deposited. The SES surface owns the configuration set and this
//! service owns the archive, so the deposit is made HERE, against this store, and the SES
//! surface hands over the message it accepted exactly as it hands one to the account's
//! receive path.
//!
//! Both paths write through the one writer below ([`deposit`]), so an archived copy is the
//! same record — read once with the one reader of a mail document
//! ([`super::received_message::ReadMessage`]), bounded the same way and evicted under the
//! same per-archive window — whichever path produced it.

use super::archived_message::ArchivedMessageDelivery;
use super::received_message::{retained_document, ArchivedMessageContent, ReadMessage};
use super::{
    ArchiveRecord, ArchivedMessageRecord, ComAmazonawsMailmanagerMailmanagersvcState,
    ARCHIVE_STATE_ACTIVE, MAX_ARCHIVED_MESSAGES_PER_ARCHIVE,
};

use crate::ops::types::{Envelope, Row};

/// One message an Amazon SES surface ACCEPTED through a configuration set that archives, as
/// this service reads it.
#[derive(Debug, Clone, Copy)]
pub struct SentThroughConfigurationSet<'a> {
    /// The archive the configuration set names, as the write that configured it supplied the
    /// ARN.
    pub archive_arn: &'a str,
    /// The ARN of the configuration set the message was sent through, which is what the copy
    /// reports as `Row$SourceArn` and `Metadata$SourceArn`: "specifies the archived email
    /// source, identified by either a Rule Set's ARN with an Archive action, or a Configuration
    /// Set's Archive ARN" — on this path the source is the SET whose archiving options
    /// deposited the copy, which is what AWS answers a read of such a copy with, exactly as the
    /// receive path names the rule set whose `ArchiveAction` archived it
    /// ([`super::rule_set_execution`]).
    ///
    /// `None` where the sending surface named no set at all, which reports no source rather
    /// than one it would have to invent.
    pub source_arn: Option<&'a str>,
    /// The sending identity's address, which is the envelope sender of a message the SES API
    /// assembled or relayed.
    pub sender: &'a str,
    /// Every recipient the message was addressed to, which `Envelope$To` reports.
    pub recipients: &'a [String],
    /// The message's RFC 5322 bytes, as the sending surface accepted them.
    pub message: &'a [u8],
    /// The instant the message was accepted, in epoch milliseconds.
    pub sent_at_millis: i64,
    /// The name of the API call that sent it, which `Metadata$SendingMethod` reports.
    pub sending_method: &'a str,
    /// The name of the configuration set it was sent through, which
    /// `Metadata$ConfigurationSet` reports.
    pub configuration_set: Option<&'a str>,
    /// The identity name the send was authorized under, which `Metadata$SourceIdentity`
    /// reports, or `None` where the sending surface resolved the message to no identity of its
    /// own.
    pub source_identity: Option<&'a str>,
    /// The dedicated IP pool the set sends through, which `Metadata$SendingPool` reports, or
    /// `None` for a set that names none.
    pub sending_pool: Option<&'a str>,
}

/// Whether this store holds an archive under `archive_arn` that TAKES mail.
///
/// What a surface binding an archive before it deposits into one asks — the SES configuration
/// set's archiving options is the one that does — so a bound ARN and the archive a later
/// deposit lands in are resolved the same way. An archive that is not [`ARCHIVE_STATE_ACTIVE`]
/// takes none: it is "marked for deletion … No further modifications can be made in this
/// state".
pub fn archive_takes_mail(
    store: &ComAmazonawsMailmanagerMailmanagersvcState,
    archive_arn: &str,
) -> bool {
    archive_by_arn(store, archive_arn)
        .is_some_and(|archive| archive.archive_state == ARCHIVE_STATE_ACTIVE)
}

/// The archive `archive_arn` names, whatever state it is in, or `None` where this account
/// holds no archive under that ARN.
///
/// The one resolution of an archive BY ITS ARN, which both the binding above and the deposit
/// below go through.
fn archive_by_arn<'store>(
    store: &'store ComAmazonawsMailmanagerMailmanagersvcState,
    archive_arn: &str,
) -> Option<&'store ArchiveRecord> {
    store
        .archives
        .values()
        .find(|archive| archive.archive_arn == archive_arn)
}

/// Write `sent` into the archive its configuration set names, answering the
/// `ArchivedMessageId` of the copy that was written.
///
/// `None` — nothing archived — where the ARN names no archive this store holds or where the
/// archive it names takes no mail ([`archive_takes_mail`]), which is the state an archive on
/// its way out is in.
pub fn archive_sent_message(
    store: &mut ComAmazonawsMailmanagerMailmanagersvcState,
    sent: &SentThroughConfigurationSet<'_>,
) -> Option<String> {
    if !archive_takes_mail(store, sent.archive_arn) {
        return None;
    }
    let archive_id = archive_by_arn(store, sent.archive_arn)?.archive_id.clone();
    let read = ReadMessage::read(sent.message);
    let metadata = Row {
        // The envelope of a send is the sending identity and the recipients the API
        // accepted it for; no SMTP client greeted this service, so there is no `Helo` name
        // and no sending host to report, and no ingress endpoint received it.
        envelope: Some(Envelope {
            helo: None,
            from: Some(sent.sender.to_string()),
            to: Some(sent.recipients.to_vec()),
        }),
        // `Row$SourceArn` "specifies the archived email source, identified by either a Rule
        // Set's ARN with an Archive action, or a Configuration Set's Archive ARN": this is
        // the second of the two, so the source reported is the configuration set the message
        // was sent through ([`SentThroughConfigurationSet::source_arn`]).
        source_arn: sent.source_arn.map(str::to_string),
        ..read.header_fields_row()
    };
    Some(deposit(
        store,
        &archive_id,
        &ArchivedCopy {
            metadata,
            content: read.content(),
            // "The name of the API call used", "the identity name used to authorize the sending
            // action", "the name of the dedicated IP pool used" and "the name of the
            // configuration set used" are each documented as what a message SENT THROUGH A
            // CONFIGURATION SET with archiving enabled reports, which is this path, so each is
            // recorded exactly as the sending surface stated it.
            delivery: ArchivedMessageDelivery {
                sending_method: Some(sent.sending_method.to_string()),
                source_identity: sent.source_identity.map(str::to_string),
                sending_pool: sent.sending_pool.map(str::to_string),
                configuration_set: sent.configuration_set.map(str::to_string),
                ..ArchivedMessageDelivery::default()
            },
            document: sent.message,
            now_millis: sent.sent_at_millis,
        },
    ))
}

/// One copy about to be written into an archive: what the read of its document produced, how it
/// reached the archive, the document itself, and the instant it got there.
pub(super) struct ArchivedCopy<'a> {
    /// The `Row` a search reports of this copy.
    pub metadata: Row,
    /// The textual body `GetArchiveMessageContent` reports for it.
    pub content: ArchivedMessageContent,
    /// How it reached the archive, which the `Metadata` of a read reports.
    pub delivery: ArchivedMessageDelivery,
    /// The document as it arrived; what the copy RETAINS of it is bounded here
    /// ([`retained_document`]).
    pub document: &'a [u8],
    /// The instant it reached the archive, in epoch milliseconds.
    pub now_millis: i64,
}

/// Store one archived copy of a message in `archive_id` and answer its `ArchivedMessageId`.
///
/// The ONE writer of [`ComAmazonawsMailmanagerMailmanagersvcState::archived_messages`]: mail
/// enters an archive either by ARRIVING at an ingress endpoint whose rule set has an
/// `ArchiveAction` ([`super::rule_set_execution`]) or by being SENT through a configuration
/// set that archives ([`archive_sent_message`]), and both land here — so the identifier a
/// copy is minted under and the per-archive window it is kept in
/// ([`evict_past_the_archive_bound`]) cannot differ between them.
pub(super) fn deposit(
    store: &mut ComAmazonawsMailmanagerMailmanagersvcState,
    archive_id: &str,
    copy: &ArchivedCopy<'_>,
) -> String {
    let archived_message_id = store.mint_archived_message_id(copy.now_millis);
    let record = ArchivedMessageRecord {
        archived_message_id: archived_message_id.clone(),
        archive_id: archive_id.to_string(),
        received_at_millis: copy.now_millis,
        metadata: copy.metadata.clone(),
        content: Some(copy.content.clone()),
        document: retained_document(copy.document),
        delivery: copy.delivery.clone(),
    };
    store
        .archived_messages
        .insert(archived_message_id.clone(), record);
    evict_past_the_archive_bound(store, archive_id);
    archived_message_id
}

/// Drop the oldest messages of `archive_id` while it holds more than
/// [`MAX_ARCHIVED_MESSAGES_PER_ARCHIVE`].
///
/// The live window this store keeps per archive: the message that has just arrived is the one
/// kept, and the oldest is the one dropped, so an archive a sender keeps delivering to holds
/// the most recent mail rather than growing without limit.
fn evict_past_the_archive_bound(
    store: &mut ComAmazonawsMailmanagerMailmanagersvcState,
    archive_id: &str,
) {
    let mut held: Vec<(i64, String)> = store
        .archived_messages
        .values()
        .filter(|message| message.archive_id == archive_id)
        .map(|message| {
            (
                message.received_at_millis,
                message.archived_message_id.clone(),
            )
        })
        .collect();
    if held.len() <= MAX_ARCHIVED_MESSAGES_PER_ARCHIVE {
        return;
    }
    // Oldest first, and two messages received in the same millisecond are ordered by their id,
    // so the window drops one stable sequence of messages.
    held.sort();
    let over = held.len() - MAX_ARCHIVED_MESSAGES_PER_ARCHIVE;
    for (_received_at, archived_message_id) in held.into_iter().take(over) {
        store.archived_messages.remove(&archived_message_id);
    }
}
