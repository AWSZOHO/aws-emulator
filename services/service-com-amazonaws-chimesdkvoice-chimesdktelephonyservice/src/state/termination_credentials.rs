// SPDX-License-Identifier: CC0-1.0

//! A Voice Connector's TERMINATION CREDENTIALS: the SIP credential set
//! `PutVoiceConnectorTerminationCredentials` writes,
//! `ListVoiceConnectorTerminationCredentials` reports the user names of, and
//! `DeleteVoiceConnectorTerminationCredentials` removes entries from.
//!
//! The credentials are a SUB-RESOURCE of a Voice Connector ("The SIP credentials used to
//! authenticate requests to an Amazon Chime SDK Voice Connector",
//! `smithy_query(query="shape", shape="Credential")`), reached under that connector's own
//! path (`/voice-connectors/{VoiceConnectorId}/termination/credentials`). They are therefore
//! held ON the connector's record ([`super::VoiceConnectorRecord::termination_credentials`])
//! rather than in a second map keyed by connector id, for the same reason the termination
//! settings beside them are ([`super::TerminationRecord`]): a map beside the connectors would
//! outlive the connector a delete removes, and a later connector minted under a recycled id
//! would inherit credentials nobody wrote for it.
//!
//! A credential is identified by its USER NAME — the only member the API ever reports back
//! (`ListVoiceConnectorTerminationCredentials` answers `Usernames`, and a delete names the
//! user names it removes) — so the set below holds at most one credential per user name, in
//! the order the write that FIRST stored each of them gave: a write upserts the credentials it
//! names into the set rather than replacing it. The password is held beside it because it is
//! half of the credential, and no operation of this model reports it: both members are
//! `@sensitive`.

use std::collections::{HashMap, HashSet};

use crate::ops::types::{BadRequestException, Credential, NotFoundException};

// The three sentences a credential path's not-found refusal is worded with.
//
// A connector id that resolves to nothing is refused by each of the three operations under
// `/voice-connectors/{VoiceConnectorId}/termination/credentials` — the read, the write and the
// delete — and each of them words the sentence ITSELF on the wire: they agree on the status
// (404), the class (`NotFoundException`) and the `Code` ([`super::NOT_FOUND_CODE`]), and differ
// in how they spell the resource that could not be resolved, in the phrase that introduces the
// id and in whether the id is quoted. So the sentence belongs to the OPERATION rather than to
// the path: one constructor per operation below, each the one place that operation's wording
// is written, all three built through [`super::not_found`] so the code they carry still cannot
// drift apart. Two of them spelling one fixed half today is what the wire answered, not a rule
// they share: a recording that re-words one of them changes that one constructor alone.
//
// The fixed halves are the ones the wire answered each of these three operations with, recorded
// in the `chime-sdk-voice-voice-connector-not-found-and-list`,
// `chime-sdk-voice-voice-connector-not-found-errors`,
// `chime-sdk-voice-termination-credentials-lifecycle` and
// `chime-sdk-voice-termination-credentials-put-semantics-and-refusals` traces of the
// `simparity-wire-aws-v1` corpus; the only variable part of each is the id the request's URI
// label carried.

/// `NotFoundException`'s payload for a READ of a connector's termination credentials whose
/// connector id names no stored connector: `ListVoiceConnectorTerminationCredentials`'s own
/// sentence, which names the connector as ONE word and carries the id bare, introduced by
/// `for` — neither the top-level connector read's sentence
/// ([`super::voice_connector_not_found`]) nor the termination settings read's
/// ([`super::voice_connector_termination_not_found`]).
pub fn list_voice_connector_termination_credentials_not_found(
    voice_connector_id: &str,
) -> NotFoundException {
    super::not_found(format!("Could not find VoiceConnector for {voice_connector_id}"))
}

/// `NotFoundException`'s payload for a WRITE of a connector's termination credentials whose
/// connector id names no stored connector: `PutVoiceConnectorTerminationCredentials`'s own
/// sentence, which names the connector as ONE word and carries the id bare, introduced by
/// `for`.
pub fn put_voice_connector_termination_credentials_not_found(
    voice_connector_id: &str,
) -> NotFoundException {
    super::not_found(format!("Could not find VoiceConnector for {voice_connector_id}"))
}

/// `NotFoundException`'s payload for a DELETE of a connector's termination credentials whose
/// connector id names no stored connector: `DeleteVoiceConnectorTerminationCredentials`'s own
/// sentence, which names the resource as TWO words, introduces the id with a colon and quotes
/// it.
pub fn delete_voice_connector_termination_credentials_not_found(
    voice_connector_id: &str,
) -> NotFoundException {
    super::not_found(format!(
        "Could not find Voice Connector: '{voice_connector_id}'"
    ))
}

/// `BadRequestException`'s payload for a credential WRITE against a connector whose TERMINATION
/// configuration has never been written.
///
/// The credentials are a sub-resource of the connector's termination configuration, so a write
/// that reaches a connector holding none is refused rather than served: the fixed half is the
/// sentence the wire answers that write with, recorded in the
/// `chime-sdk-voice-termination-credentials-put-semantics-and-refusals` trace of the
/// `simparity-wire-aws-v1` corpus, and the only variable part is the connector id the request's
/// URI label carried, which the sentence quotes. The `Code` is the generic
/// [`super::BAD_REQUEST_CODE`], like every other `BadRequestException` of this service.
pub fn put_voice_connector_termination_credentials_without_termination(
    voice_connector_id: &str,
) -> BadRequestException {
    super::bad_request(format!(
        "Could not put termination credentials for non-existing termination. Request voice \
         connector id is '{voice_connector_id}'"
    ))
}

/// `BadRequestException`'s payload for a credential DELETE whose `Usernames` list is present but
/// EMPTY.
///
/// The delete names the credentials it wants gone, so a list naming none identifies no credential
/// and is refused rather than served as a no-op. The fixed half is the sentence the wire answers
/// that delete with, recorded in the same trace as the write's refusal above; the only variable
/// part is the connector id the request's URI label carried, which this sentence carries BARE
/// after a colon rather than quoted.
pub fn delete_voice_connector_termination_credentials_empty_list(
    voice_connector_id: &str,
) -> BadRequestException {
    super::bad_request(format!(
        "Given credential list is empty, voiceConnectorId: {voice_connector_id}"
    ))
}

/// `BadRequestException`'s payload for a credential WRITE that names a credential carrying only
/// HALF of itself.
///
/// A SIP credential IS a user name together with the password that authenticates with it
/// (`smithy_query(query="shape", shape="Credential")`), and the model marks neither member
/// `@required`, so a request can name one without the other — an item that authenticates nobody.
/// The fixed half is the sentence the wire answers such a write with, recorded in the same trace
/// as the refusals above; the only variable part is the connector id the request's URI label
/// carried, which this sentence carries BARE after a colon.
pub fn put_voice_connector_termination_credentials_incomplete_credential(
    voice_connector_id: &str,
) -> BadRequestException {
    super::bad_request(format!(
        "Credential item should have both username & password for voiceConnectorId: \
         {voice_connector_id}"
    ))
}

/// Whether the request names a credential carrying only half of itself — a user name without a
/// password, a password without a user name, or an item naming neither.
///
/// The ONE place that judgement is made, so the write's refusal and the rule it refuses on
/// cannot drift apart.
#[must_use]
pub fn names_an_incomplete_credential(requested: &[Credential]) -> bool {
    requested
        .iter()
        .any(|credential| credential.username.is_none() || credential.password.is_none())
}

/// The most SIP credentials ONE Voice Connector's termination credential set holds.
///
/// A write ACCUMULATES into the set (`upsert_from_shapes`), so a connector's set grows with
/// every write that names a user name it does not yet hold and shrinks only when a delete names
/// one: without a ceiling, one connector would hold as many credentials as a caller cared to
/// write, each of them a pair of strings the member's shape puts no length on. The set is
/// therefore bounded, the way this crate bounds every other per-request store it accumulates
/// into ([`super::MAX_VOICE_CONNECTOR_ITEMS_PER_GROUP`],
/// [`super::MAX_VOICE_TONE_ANALYSIS_TASKS`]).
///
/// Neither the model (`CredentialList` declares no `@length`) nor the API reference states a
/// ceiling and no recording of this service shows one, so this value is the EMULATOR's own,
/// chosen well above the handful of SIP peers a Voice Connector authenticates. A recording or a
/// published quota that shows AWS's number replaces it.
pub const MAX_TERMINATION_CREDENTIALS_PER_CONNECTOR: usize = 100;

/// `BadRequestException`'s payload for a write that would leave one connector holding more than
/// [`MAX_TERMINATION_CREDENTIALS_PER_CONNECTOR`] credentials; `requested` is how many the set
/// would have held.
///
/// The CLASS is the one the write's model declares for a rule the service enforces
/// (`smithy_query(query="operation",
/// operation="PutVoiceConnectorTerminationCredentials")` lists no limit error), and the
/// SENTENCE is this emulator's own, worded like the per-group ceiling's
/// ([`super::voice_connector_items_limit_rejected`]), because nothing states AWS's wording for
/// this refusal.
pub fn termination_credentials_limit_rejected(
    voice_connector_id: &str,
    requested: usize,
) -> BadRequestException {
    super::bad_request(format!(
        "{requested} termination credentials were requested for Voice Connector \
         '{voice_connector_id}', which is more than the maximum of \
         {MAX_TERMINATION_CREDENTIALS_PER_CONNECTOR} per Voice Connector"
    ))
}

/// One persisted SIP credential: the user name that identifies it, and the password that
/// authenticates with it.
///
/// From the model: `Credential$Username` is "The RFC2617 compliant user name associated with
/// the SIP credentials, in US-ASCII format" and `Credential$Password` "The RFC2617 compliant
/// password associated with the SIP credentials, in US-ASCII format"
/// (`smithy_query(query="shape", shape="Credential")`). The user name is non-optional here
/// because it is what a stored credential is keyed and reported by; the password stays
/// optional because a request may name a user name without one.
#[derive(Clone, Default)]
pub struct TerminationCredentialRecord {
    pub username: String,
    pub password: Option<String>,
}

/// A stored credential renders as the user name it is keyed by and never as the password it
/// holds, so no formatting of this service's state — a log line, a trace field, a panic
/// message — can put a password anywhere. The user name is the half the API itself reports
/// (`ListVoiceConnectorTerminationCredentials` answers `Usernames`); the password is reported
/// by nothing.
impl ::std::fmt::Debug for TerminationCredentialRecord {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("TerminationCredentialRecord")
            .field("username", &self.username)
            .finish_non_exhaustive()
    }
}

/// One Voice Connector's whole SIP credential set.
///
/// Ordered as the write that FIRST stored each credential gave it, so the user names a read
/// reports are reported in one stable order rather than a hash order that changes between reads.
#[derive(Debug, Clone, Default)]
pub struct TerminationCredentialSet {
    entries: Vec<TerminationCredentialRecord>,
}

impl TerminationCredentialSet {
    /// Write the credentials a `PutVoiceConnectorTerminationCredentials` request names INTO the
    /// set, leaving every credential it does not name where it is.
    ///
    /// The write UPSERTS by user name rather than replacing the set: a user name the set
    /// already holds a credential for keeps its place in the order and takes the request's
    /// password, a user name the set does not hold is appended after the credentials stored
    /// before it, and a user name the request does not name at all stays stored. A request
    /// naming no credentials therefore leaves the set exactly as it was.
    ///
    /// Two more rules follow from a credential being identified by its user name: a request
    /// naming the same user name twice stores the LAST credential given for it (one user name,
    /// one credential), and an entry naming no user name identifies no credential and so stores
    /// nothing — which the write refuses before reaching here
    /// ([`names_an_incomplete_credential`]), so the skip below is what keeps this type's own
    /// invariant (one credential per user name) rather than a second statement of that rule.
    /// Every user name the member's shape admits is stored as given: `SensitiveString`
    /// declares no `@length` and no `@pattern`
    /// (`smithy_query(query="shape", shape="SensitiveString")`).
    ///
    /// One pass over the request against a hash index of the user names already stored, so a
    /// write costs time proportional to the credentials held plus the credentials the request
    /// carries rather than to their product: no cost here is the product of two things the
    /// request chose.
    ///
    /// The set a connector holds is BOUNDED by
    /// [`MAX_TERMINATION_CREDENTIALS_PER_CONNECTOR`]: a write that would leave it holding more
    /// is refused here, with the size it would have reached, and stores NOTHING — neither the
    /// credentials past the ceiling nor the ones before them — so an accumulating set cannot
    /// grow past the ceiling however many writes reach it. The ceiling is checked before any
    /// entry is touched, which is why the error carries no half-applied write.
    pub fn upsert_from_shapes(&mut self, requested: &[Credential]) -> Result<(), usize> {
        let size_after_write = self.size_after_write(requested);
        if size_after_write > MAX_TERMINATION_CREDENTIALS_PER_CONNECTOR {
            return Err(size_after_write);
        }
        let mut stored_at: HashMap<String, usize> = self
            .entries
            .iter()
            .enumerate()
            .map(|(at, entry)| (entry.username.clone(), at))
            .collect();
        for credential in requested {
            let Some(username) = credential.username.as_deref() else {
                continue;
            };
            let stored = TerminationCredentialRecord {
                username: username.to_string(),
                password: credential.password.clone(),
            };
            match stored_at
                .get(username)
                .and_then(|at| self.entries.get_mut(*at))
            {
                Some(existing) => *existing = stored,
                None => {
                    stored_at.insert(username.to_string(), self.entries.len());
                    self.entries.push(stored);
                }
            }
        }
        Ok(())
    }

    /// How many credentials the set would hold once the request's credentials were written into
    /// it: the credentials held now plus the user names the request names that it does not hold
    /// yet, each counted once however often the request repeats it.
    fn size_after_write(&self, requested: &[Credential]) -> usize {
        let mut named: HashSet<&str> = self
            .entries
            .iter()
            .map(|entry| entry.username.as_str())
            .collect();
        let held = named.len();
        let added = requested
            .iter()
            .filter_map(|credential| credential.username.as_deref())
            .filter(|username| named.insert(username))
            .count();
        held + added
    }

    /// The user names of the stored credentials, in the order the write gave them — what
    /// `ListVoiceConnectorTerminationCredentials` reports.
    #[must_use]
    pub fn usernames(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(|entry| entry.username.clone())
            .collect()
    }

    /// Remove the credentials the named user names identify, leaving every other credential of
    /// the set where it is — what `DeleteVoiceConnectorTerminationCredentials` does.
    ///
    /// A user name the set does not hold removes nothing: the delete names the credentials it
    /// wants gone, and a set that already holds none of them is already in the asked-for state.
    ///
    /// The user names are taken as a set the caller built from its request before locking the
    /// store, so each stored credential is judged by one hash lookup and this costs time
    /// proportional to the credentials held plus the user names named, never their product.
    pub fn forget(&mut self, usernames: &HashSet<String>) {
        self.entries
            .retain(|entry| !usernames.contains(&entry.username));
    }

    /// The password stored for one user name, or `None` when the set holds no credential for
    /// it. No operation of this model reports a password; this is what lets the service's own
    /// tests see that a write stored the whole credential rather than its user name alone.
    #[must_use]
    pub fn password_of(&self, username: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|entry| entry.username == username)
            .and_then(|entry| entry.password.as_deref())
    }
}
