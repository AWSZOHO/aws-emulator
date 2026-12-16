// SPDX-License-Identifier: CC0-1.0

//! The continuation token a `GetMedia` session hands back, and the WINDOW it may be
//! presented in.
//!
//! A token names the position one stream's media log resumes at. It is not a value a caller
//! composes: this service mints it and hands it to the client in the chunk framing
//! ("AWS_KINESISVIDEO_CONTINUATION_TOKEN … you can use this continuation token in your next
//! request to get the next chunk where the last request terminated"), and the client presents
//! it back as `StartSelector$ContinuationToken`. So it is a RESUMPTION CREDENTIAL, and the
//! read plane declares the class a credential that is no longer current is refused with:
//! `NotAuthorizedException` (HTTP 401), "The caller is not authorized to perform an operation
//! on the given stream, or the token has expired"
//! (`smithy_query(query="shape", shape="NotAuthorizedException", model_path="services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/smithy-model/com-amazonaws-kinesisvideomedia-awsacuityinletservice.json")`).
//!
//! A credential with an expiry has to state WHEN it was issued, so the token's own text
//! carries the instant it was minted beside the log and the cursor it names
//! ([`continuation_token_text`]). That is what makes the window decidable from the token a
//! client holds, whatever the log's own cursors have done since it was handed out: a token
//! presented inside its window resumes where it was minted, and one presented after it is
//! refused with that class rather than quietly resuming or being read as text this service
//! cannot decode.
//!
//! Because the token is a value the service MINTS, the text also has to be decodable only
//! where this service wrote it: a client composes no token, so text stating a log, a cursor
//! and an instant this service never put together is text it cannot decode, and the two
//! conditions above are reserved for the texts it did hand out. So every token carries a
//! STAMP over the fields it states — the authenticator this workspace's one way of telling a
//! continuation token a service ISSUED from one a caller built takes over them, keyed by a
//! secret the log it belongs to draws and never reveals
//! ([`::service_common::page_tokens::PageTokenKey`]). Recognising a token is verifying that
//! stamp, which holds for a token the log no longer has any record of — one whose media has
//! gone and one whose window has closed — and fails for every other text.
//!
//! Nothing here sleeps or polls, and no window is watched: the token states its own instant,
//! so whether it is still presentable is computed when it is presented
//! ([`MintedCursor::is_live_at`]).

use ::std::time::{Duration, SystemTime};

use ::service_common::page_tokens::{PageTokenKey, AUTHENTICATOR_BYTES};

/// How long after it was minted a continuation token may be presented.
///
/// Kinesis Video Streams publishes no span for a `GetMedia` cursor itself, so this is the one
/// window this family DOES publish for a read it hands a resumption credential out for: the
/// default `Expires` of a streaming session over the same stream's archive — "The default is
/// 300 (5 minutes)" — stated once, there
/// ([`::service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state::DEFAULT_SESSION_EXPIRES_SECS`]).
pub const CONTINUATION_TOKEN_LIFETIME: Duration = Duration::from_secs(
    ::service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state::DEFAULT_SESSION_EXPIRES_SECS
        as u64,
);

/// The fixed head every continuation token this service mints carries.
const CONTINUATION_TOKEN_PREFIX: &str = "kvm";

/// What the stamp of a token of the log `stream_id` is taken over: the fields that token
/// states, in one spelling, so no two of the triples a store mints share a stamp.
fn stamped_fields(stream_id: u64, cursor: &MintedCursor) -> String {
    format!(
        "{stream_id}-{}-{}",
        cursor.cursor_id, cursor.minted_at_millis
    )
}

/// The stamp a token states those fields with: the authenticator `key` takes over them,
/// written in hexadecimal so the text satisfies the modelled `ContinuationToken` pattern.
///
/// Fixed width, so a token's whole text is the three fields plus this: the head, three
/// numbers and three separators leave the token well inside the modelled length of 128 for
/// every log id, cursor id and millisecond instant this store mints.
fn token_stamp(key: &PageTokenKey, stream_id: u64, cursor: &MintedCursor) -> String {
    let minted = key.mint(&stamped_fields(stream_id, cursor));
    ::hex::encode(minted.get(..AUTHENTICATOR_BYTES).unwrap_or(&minted))
}

/// The text of the cursor `cursor_id` of the log `stream_id`, minted at `minted_at` and
/// stamped under that log's `key`: the one spelling of a continuation token, so what is
/// minted and what is read back later cannot drift apart. It satisfies the modelled
/// `ContinuationToken` (`^[a-zA-Z0-9_\.\-]+$`, 1..128).
///
/// `pub` because it is that one spelling: the store mints every token through it, and a suite
/// that needs the token a client would hold for a cursor minted at a stated instant asks for
/// it here rather than writing the text itself.
pub fn continuation_token_text(
    stream_id: u64,
    cursor_id: u64,
    minted_at: SystemTime,
    key: &PageTokenKey,
) -> String {
    MintedCursor::minted_at(cursor_id, minted_at).text(stream_id, key)
}

/// What one token of a given log says about itself: which cursor of that log it names and
/// when that cursor was minted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MintedCursor {
    /// The cursor id the log handed this token out under: one of the ids that log has
    /// minted, which with the mint instant beside it is what the token's stamp is taken
    /// over, so a cursor of the log's own is told from text it never minted.
    pub cursor_id: u64,
    /// When it was minted, in milliseconds since the Unix epoch.
    minted_at_millis: u64,
}

impl MintedCursor {
    /// The cursor `cursor_id` of a log, handed out at `at`: what the token minted for it
    /// states about itself, which is also what a log records for a cursor it holds
    /// ([`super::MediaStream`] keeps this value rather than the text, because the text is
    /// this value, the log's own id and the stamp over them, [`Self::text`]).
    #[must_use]
    pub fn minted_at(cursor_id: u64, at: SystemTime) -> Self {
        Self {
            cursor_id,
            minted_at_millis: token_millis(at),
        }
    }

    /// The text a client holds for this cursor of the log `stream_id`: the one spelling of a
    /// continuation token ([`continuation_token_text`]).
    #[must_use]
    pub fn text(&self, stream_id: u64, key: &PageTokenKey) -> String {
        format!(
            "{CONTINUATION_TOKEN_PREFIX}-{stream_id}-{}-{}-{}",
            self.cursor_id,
            self.minted_at_millis,
            token_stamp(key, stream_id, self)
        )
    }

    /// Whether this token may still be presented at `now`: its window runs from the instant
    /// it was minted and is [`CONTINUATION_TOKEN_LIFETIME`] long, so the last instant it is
    /// live at is the one before that span has passed.
    pub fn is_live_at(&self, now: SystemTime) -> bool {
        let lifetime = u64::try_from(CONTINUATION_TOKEN_LIFETIME.as_millis()).unwrap_or(u64::MAX);
        token_millis(now) < self.minted_at_millis.saturating_add(lifetime)
    }

    /// This same cursor as it reads had it been minted `by` earlier.
    #[must_use]
    pub fn aged_by(&self, by: Duration) -> Self {
        Self {
            cursor_id: self.cursor_id,
            minted_at_millis: self
                .minted_at_millis
                .saturating_sub(u64::try_from(by.as_millis()).unwrap_or(u64::MAX)),
        }
    }

    /// The text this same cursor of the log `stream_id` would read as had it been minted `by`
    /// earlier.
    ///
    /// The window runs from the mint instant and nothing sleeps for it, so this is how the
    /// state a client that paused between two reads would have found is reached without
    /// pausing ([`super::ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::aged_continuation_cursor`]).
    pub fn minted_earlier(&self, stream_id: u64, by: Duration, key: &PageTokenKey) -> String {
        self.aged_by(by).text(stream_id, key)
    }
}

/// What `token` says about itself, when it is one [`continuation_token_text`] DID mint for
/// the log `stream_id` under that log's `key`; `None` for any other text, including a token
/// minted for another log of this store, a number written in another way than this service
/// writes one, and text stating a cursor or a mint instant this log never handed a token out
/// for.
///
/// The whole text is what decides it: the stamp authenticates every field the token states,
/// so a text differing from a minted one in any of them — the mint instant above all, the
/// only field a client can alter while still naming a cursor this log has handed out — is
/// text this service never issued and names nothing here. The verification is the shared
/// one, which compares in constant time, so a refusal says nothing about how near the text
/// came ([`::service_common::page_tokens::PageTokenKey::cursor_of`]).
pub fn minted_cursor(token: &str, stream_id: u64, key: &PageTokenKey) -> Option<MintedCursor> {
    let stated = token.strip_prefix(&format!("{CONTINUATION_TOKEN_PREFIX}-{stream_id}-"))?;
    let (cursor_id, stated) = stated.split_once('-')?;
    let (minted_at_millis, stamp) = stated.split_once('-')?;
    let cursor = MintedCursor {
        cursor_id: decimal(cursor_id)?,
        minted_at_millis: decimal(minted_at_millis)?,
    };
    // The stamp and the fields it is taken over, in the form the shared key authenticates:
    // the authenticator first, then the text it was taken over. A stamp of any other width
    // than an authenticator's is no stamp this service wrote.
    let mut presented = ::hex::decode(stamp).ok()?;
    if presented.len() != AUTHENTICATOR_BYTES {
        return None;
    }
    let fields = stamped_fields(stream_id, &cursor);
    presented.extend_from_slice(fields.as_bytes());
    (key.cursor_of(&presented)? == fields).then_some(cursor)
}

/// The number `stated` spells, when it is written the one way this service writes a number
/// into a token: decimal digits, no sign and no leading zero, so one cursor has one spelling.
fn decimal(stated: &str) -> Option<u64> {
    let value: u64 = stated.parse().ok()?;
    (value.to_string() == stated).then_some(value)
}

/// `at` as whole milliseconds since the Unix epoch, through this service's one epoch
/// conversion ([`super::epoch_millis`]). An instant before the epoch — which no clock this
/// service reads reports — states as `0`, the earliest a token can say it was minted at.
fn token_millis(at: SystemTime) -> u64 {
    u64::try_from(super::epoch_millis(at)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The instant the cases are built around: a fixed point on the epoch clock, so no case
    /// depends on when it ran.
    const MINTED_AT_MILLIS: u64 = 1_700_000_000_000;

    fn at(millis: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_millis(millis)
    }

    /// The key one log of these cases stamps its tokens under.
    fn token_key() -> PageTokenKey {
        PageTokenKey::new()
    }

    /// RULE: a token states the log, the cursor and the mint instant it was minted with, and
    /// reads back as exactly those for that log and as nothing at all for any other.
    #[test]
    fn a_minted_token_reads_back_as_the_cursor_of_the_log_it_was_minted_for() {
        // Rows differ along the log id, the cursor id and the mint instant, and span the
        // ends of each: the first log and cursor a store hands out, far larger ones, and the
        // epoch itself.
        let cases: &[(u64, u64, u64)] = &[
            (1, 1, MINTED_AT_MILLIS),
            (1, 2, 0),
            (7, 4_096, MINTED_AT_MILLIS + 999),
            (64, u64::from(u32::MAX), MINTED_AT_MILLIS),
        ];
        for (stream_id, cursor_id, minted_at_millis) in cases.iter().copied() {
            let case = format!("log {stream_id} cursor {cursor_id} at {minted_at_millis}");
            // Another log's key: a text one log minted is not one another log did.
            let elsewhere = token_key();
            let key = token_key();
            let token = continuation_token_text(stream_id, cursor_id, at(minted_at_millis), &key);
            let read = minted_cursor(&token, stream_id, &key).unwrap_or_else(|| {
                panic!("case {case:?}: {token:?} must read back as a cursor of log {stream_id}")
            });
            assert_eq!(
                read.cursor_id, cursor_id,
                "case {case:?}: expected cursor {cursor_id}, got {}",
                read.cursor_id
            );
            assert_eq!(
                read.minted_at_millis, minted_at_millis,
                "case {case:?}: expected the mint instant {minted_at_millis}, got {}",
                read.minted_at_millis
            );
            assert_eq!(
                minted_cursor(&token, stream_id.saturating_add(1), &key),
                None,
                "case {case:?}: {token:?} must name nothing in another log"
            );
            assert_eq!(
                minted_cursor(&token, stream_id, &elsewhere),
                None,
                "case {case:?}: {token:?} must name nothing under another log's key"
            );
        }
    }

    /// RULE: a token is presentable from the instant it was minted until its lifetime has
    /// passed, and not at or after that instant.
    #[test]
    fn a_token_is_live_until_its_lifetime_has_passed() {
        let lifetime = u64::try_from(CONTINUATION_TOKEN_LIFETIME.as_millis()).unwrap_or(u64::MAX);
        let key = token_key();
        let token = continuation_token_text(3, 5, at(MINTED_AT_MILLIS), &key);
        let read = minted_cursor(&token, 3, &key).expect("a token this log minted");
        // Rows differ along how long after the mint instant the token is presented: the
        // instant itself, inside the window, the last millisecond of it, the first instant
        // past it, and far past it.
        let cases: &[(&str, u64, bool)] = &[
            ("at the mint instant", 0, true),
            ("half the window later", lifetime / 2, true),
            ("the last millisecond of the window", lifetime - 1, true),
            ("exactly one window later", lifetime, false),
            ("two windows later", lifetime.saturating_mul(2), false),
        ];
        for (case, after, live) in cases.iter().copied() {
            let now = at(MINTED_AT_MILLIS + after);
            assert_eq!(
                read.is_live_at(now),
                live,
                "case {case:?}: {after} ms after it was minted the token must be {}",
                if live { "live" } else { "expired" }
            );
        }
    }

    /// RULE: ageing a token moves only the instant it says it was minted at — the log and the
    /// cursor it names are the ones it was minted for — so a token aged by its whole lifetime
    /// is one that has just expired.
    #[test]
    fn ageing_a_token_moves_only_its_mint_instant() {
        let now = at(MINTED_AT_MILLIS);
        let key = token_key();
        let token = continuation_token_text(2, 9, now, &key);
        let read = minted_cursor(&token, 2, &key).expect("a token this log minted");
        // Rows differ along how far back the mint instant is moved, across the window's
        // boundary.
        for by in [
            Duration::ZERO,
            CONTINUATION_TOKEN_LIFETIME / 2,
            CONTINUATION_TOKEN_LIFETIME - Duration::from_millis(1),
            CONTINUATION_TOKEN_LIFETIME,
            CONTINUATION_TOKEN_LIFETIME * 2,
        ] {
            let case = format!("aged by {by:?}");
            let aged = read.minted_earlier(2, by, &key);
            let aged_cursor = minted_cursor(&aged, 2, &key)
                .unwrap_or_else(|| panic!("case {case:?}: {aged:?} must still name this cursor"));
            assert_eq!(
                aged_cursor.cursor_id, read.cursor_id,
                "case {case:?}: expected cursor {}, got {}",
                read.cursor_id, aged_cursor.cursor_id
            );
            assert_eq!(
                aged_cursor.is_live_at(now),
                by < CONTINUATION_TOKEN_LIFETIME,
                "case {case:?}: a token minted {by:?} ago must be {}",
                if by < CONTINUATION_TOKEN_LIFETIME {
                    "live"
                } else {
                    "expired"
                }
            );
        }
    }

    /// RULE: text this service did not mint names no cursor, whatever it carries.
    #[test]
    fn text_this_service_did_not_mint_names_no_cursor() {
        // Rows span the ways a presented value can fail to be a token of log 1: another
        // log's, a text carrying no stamp at all, a signed or zero-padded number, an empty
        // field, and arbitrary text.
        let cases: &[(&str, &str)] = &[
            ("another log's token", "kvm-2-1-1700000000000"),
            ("no mint instant", "kvm-1-1"),
            ("a negative mint instant", "kvm-1-1--1"),
            ("a zero-padded cursor id", "kvm-1-01-1700000000000"),
            ("a zero-padded mint instant", "kvm-1-1-01700000000000"),
            ("an empty cursor id", "kvm-1--1700000000000"),
            ("a further field", "kvm-1-1-1700000000000-1"),
            ("another service's prefix", "kvs-1-1-1700000000000"),
            ("arbitrary text", "bogus-token-000"),
            ("nothing at all", ""),
        ];
        for (case, token) in cases.iter().copied() {
            assert_eq!(
                minted_cursor(token, 1, &token_key()),
                None,
                "case {case:?}: {token:?} must name no cursor of log 1"
            );
        }
    }

    /// RULE: a text differing in ANY field from one this log minted is text this service did
    /// not issue, so it names no cursor — the mint instant included, which is the one field a
    /// client can alter while still stating a cursor id the log has handed out.
    #[test]
    fn a_minted_token_with_any_field_altered_names_no_cursor() {
        const STREAM_ID: u64 = 4;
        const CURSOR_ID: u64 = 6;
        let key = token_key();
        let token = continuation_token_text(STREAM_ID, CURSOR_ID, at(MINTED_AT_MILLIS), &key);
        let minted: Vec<&str> = token.split('-').collect();
        let stamp = minted.last().copied().unwrap_or_default();
        // Each row rewrites ONE field of a token this log really minted, spanning what a
        // client can alter: the mint instant by a millisecond either way, to the epoch, to an
        // instant beyond any window, to the instant another cursor of this log was minted at;
        // the cursor id to another id this log has handed out; and the stamp itself.
        let rows: Vec<(&str, String)> = vec![
            (
                "the mint instant one millisecond later",
                format!("kvm-{STREAM_ID}-{CURSOR_ID}-{}-{stamp}", MINTED_AT_MILLIS + 1),
            ),
            (
                "the mint instant one millisecond earlier",
                format!("kvm-{STREAM_ID}-{CURSOR_ID}-{}-{stamp}", MINTED_AT_MILLIS - 1),
            ),
            (
                "the mint instant at the epoch",
                format!("kvm-{STREAM_ID}-{CURSOR_ID}-0-{stamp}"),
            ),
            (
                "the mint instant far in the future",
                format!(
                    "kvm-{STREAM_ID}-{CURSOR_ID}-{}-{stamp}",
                    MINTED_AT_MILLIS * 2
                ),
            ),
            (
                "another cursor id of this log",
                format!(
                    "kvm-{STREAM_ID}-{}-{MINTED_AT_MILLIS}-{stamp}",
                    CURSOR_ID - 1
                ),
            ),
            (
                "the stamp of another cursor of this log",
                format!(
                    "kvm-{STREAM_ID}-{CURSOR_ID}-{MINTED_AT_MILLIS}-{}",
                    MintedCursor::minted_at(CURSOR_ID - 1, at(MINTED_AT_MILLIS))
                        .text(STREAM_ID, &key)
                        .split('-')
                        .next_back()
                        .unwrap_or_default()
                ),
            ),
            (
                "a stamp of nothing",
                format!("kvm-{STREAM_ID}-{CURSOR_ID}-{MINTED_AT_MILLIS}-{}", "0".repeat(stamp.len())),
            ),
        ];
        for (case, altered) in &rows {
            assert_ne!(
                *altered, token,
                "case {case:?}: the row must differ from the minted token {token:?}"
            );
            assert_eq!(
                minted_cursor(altered, STREAM_ID, &key),
                None,
                "case {case:?}: {altered:?} is text this log never minted, so it must name no \
                 cursor of it"
            );
        }
        // The positive control: the text as it was minted still names its cursor, so the rows
        // above refuse an altered token rather than every token.
        assert_eq!(
            minted_cursor(&token, STREAM_ID, &key).map(|cursor| cursor.cursor_id),
            Some(CURSOR_ID),
            "case \"the minted text\": {token:?} must still name cursor {CURSOR_ID}"
        );
    }
}
