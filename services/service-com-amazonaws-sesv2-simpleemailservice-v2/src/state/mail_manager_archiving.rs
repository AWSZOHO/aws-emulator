// SPDX-License-Identifier: CC0-1.0

//! The Mail Manager ARCHIVE a configuration set's archiving options name, resolved against
//! the service that HOLDS it.
//!
//! `ArchivingOptions$ArchiveArn` is "the Amazon Resource Name (ARN) of the MailManager
//! archive where the Amazon SES API v2 will archive sent emails", and the member's
//! `@pattern` can say only that the value is SHAPED like an archive ARN — not that an
//! archive exists under it, nor that it is one this Region can archive into. Both are facts
//! about the archive, which lives in Mail Manager's own store rather than in this one, so
//! they are read from that store in this one shared engine rather than from a copy here: the
//! engine keys state by TYPE, so a copy of its own here would be invisible to the holder and
//! an archive the holder has would address nothing.
//!
//! LOCK ORDER: take [`super::service_state`] first and this one second, which is the order
//! every other reader of another service's store takes.
//!
//! The same binding is what makes a SEND through the set archive: Amazon SES "will archive"
//! the mail sent through a set that names an archive, so each accepted message is handed to
//! the holder's own deposit
//! ([`::service_com_amazonaws_mailmanager_mailmanagersvc::state::configuration_set_archiving`])
//! — exactly as a message the account also receives is handed to the classic surface's
//! receive path ([`super::account_receiving`]) — rather than a second copy of the archive
//! being kept here.

use super::*;

/// Mail Manager's OWN record of this account's archives, in the shared engine: call it with a
/// handler's `&*self.engine`.
///
/// `None` means the engine is not the shared in-memory engine, so there is no holder to ask.
pub fn mail_manager_archives<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<
    ::engine::ServiceState<
        ::service_com_amazonaws_mailmanager_mailmanagersvc::state::ComAmazonawsMailmanagerMailmanagersvcState,
    >,
> {
    ::service_com_amazonaws_mailmanager_mailmanagersvc::state::service_state(engine)
}

/// Why an `ArchivingOptions$ArchiveArn` a write of a configuration set carries cannot be
/// archived into — the sentence the write is refused with, or `None` for an ARN this account
/// can archive into.
///
/// Two conditions, in the order a write reads them, because only the first can be answered
/// without the holder:
///
/// * the ARN's Region field is the Region the call executes in. An archive is a REGIONAL
///   resource and the set it would be bound to lives in the Region this call was signed for,
///   so a set in one Region can never deposit into an archive in another; the refusal names
///   the Region the destination has to be in rather than the one the value named, which is
///   what tells the caller where to make the archive.
/// * an archive that TAKES mail exists under the ARN, which the holder answers from its own
///   store
///   ([`::service_com_amazonaws_mailmanager_mailmanagersvc::state::configuration_set_archiving::archive_takes_mail`]).
///   A value shaped like an archive ARN that resolves to nothing names no destination at all,
///   and neither does one naming an archive on its way out — it is marked for deletion and
///   takes no further mail — so both are refused in the one sentence.
///
/// A value the module cannot read as an ARN at all is refused for the same reason as one
/// whose Region does not match: it names no archive in this Region. An engine that carries no
/// Mail Manager store has no holder to ask, so nothing is refused on the holder's behalf —
/// the same reading every other cross-service resolution of this service takes.
pub fn archive_destination_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    archive_arn: &str,
) -> Option<String> {
    if ::service_common::arn::parse(archive_arn).is_none_or(|arn| arn.region != region) {
        return Some(archive_destination_out_of_region(region));
    }
    let archives = mail_manager_archives(engine)?;
    let held = archives.lock();
    use ::service_com_amazonaws_mailmanager_mailmanagersvc::state::configuration_set_archiving;
    (!configuration_set_archiving::archive_takes_mail(&held, archive_arn))
        .then(|| archive_does_not_exist(archive_arn))
}

/// How this service words the refusal of an `ArchiveArn` that resolves to no archive.
///
/// One wording for every write of a set's archiving options, so a client sees the same
/// sentence whichever call first tells it the archive is not there. The ARN from the request
/// is the only variable part, delimited with angle brackets exactly as every refusal of this
/// service that names the resource a request pointed at delimits it (see
/// [`super::configuration_set_not_found`]).
pub fn archive_does_not_exist(archive_arn: &str) -> String {
    format!("Archive <{archive_arn}> does not exists")
}

/// How this service words the refusal of an `ArchiveArn` that names another Region.
///
/// The Region the CALL executes in is the only variable part: the sentence states where the
/// archive has to be, not what the request said.
pub fn archive_destination_out_of_region(region: &str) -> String {
    format!("Invalid Archive destination, must be in region <{region}>.")
}

/// Deposit `message` into the archive `archive_arn` names, as a send through a configuration
/// set that archives does.
///
/// Called once the accepting request has decided everything it answers with, and with no lock
/// of this service held: a message is archived BEHIND its acceptance, and nothing a caller is
/// told depends on it. Nothing happens for an engine that carries no Mail Manager store, and
/// nothing happens where the archive has gone away since the set was bound to it — the
/// archive is the holder's resource, so what it does with the deposit is the holder's answer.
pub fn archive_sent_message<Eng: Send + Sync + 'static>(
    engine: &Eng,
    archive_arn: &str,
    sent: &ArchivedSend<'_>,
) {
    use ::service_com_amazonaws_mailmanager_mailmanagersvc::state::configuration_set_archiving;

    let Some(archives) = mail_manager_archives(engine) else {
        return;
    };
    let archived = {
        let mut held = archives.lock();
        configuration_set_archiving::archive_sent_message(
            &mut held,
            &configuration_set_archiving::SentThroughConfigurationSet {
                archive_arn,
                source_arn: sent.source_arn,
                sender: sent.sender,
                recipients: sent.recipients,
                message: sent.message,
                sent_at_millis: millis_since_epoch(sent.accepted_at),
                sending_method: sent.sending_method,
                configuration_set: sent.configuration_set,
                source_identity: sent.source_identity,
                sending_pool: sent.sending_pool,
            },
        )
    };
    if archived.is_none() {
        ::tracing::warn!(
            %archive_arn,
            "the archive this configuration set names is not one Mail Manager still holds as \
             active: the message was not archived"
        );
    }
}

/// One message a send has accepted through a configuration set that archives.
#[derive(Debug, Clone, Copy)]
pub struct ArchivedSend<'a> {
    /// The sending identity's address, which the archived copy reports as its envelope
    /// sender.
    pub sender: &'a str,
    /// Every recipient the message was accepted for, which the archived copy reports as its
    /// envelope recipients.
    pub recipients: &'a [String],
    /// The message's RFC 5322 bytes — the document the account's receive path is handed too,
    /// so an archived copy and a received one are the same message.
    pub message: &'a [u8],
    /// The instant the message was accepted.
    pub accepted_at: SystemTime,
    /// The name of the API call that accepted it — what the archived copy reports as
    /// `Metadata$SendingMethod`, "the name of the API call used when sent through a
    /// configuration set with archiving enabled". Each send path states its OWN operation name,
    /// so a copy reports the call that made it.
    pub sending_method: &'a str,
    /// The configuration set the message was sent through, which archives it: what the copy
    /// reports as `Metadata$ConfigurationSet`.
    pub configuration_set: Option<&'a str>,
    /// The ARN of that same configuration set, which is what the archived copy reports as its
    /// SOURCE (`Row$SourceArn`, `Metadata$SourceArn`) — the set whose archiving options
    /// deposited it.
    pub source_arn: Option<&'a str>,
    /// The identity the send was authorized under, as this surface resolves it
    /// ([`super::sending_identity_name`]): what the copy reports as `Metadata$SourceIdentity`.
    pub source_identity: Option<&'a str>,
    /// The dedicated IP pool the set sends through (`DeliveryOptions$SendingPoolName`): what
    /// the copy reports as `Metadata$SendingPool`.
    pub sending_pool: Option<&'a str>,
}

/// `instant` as the epoch MILLISECONDS the holder's store keeps an archived message's receipt
/// instant in.
///
/// An instant before the epoch counts as the epoch: the holder orders and ranges its mail by
/// this value and nothing this service accepts is sent before 1970.
fn millis_since_epoch(instant: SystemTime) -> i64 {
    instant
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}
