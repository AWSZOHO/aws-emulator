// SPDX-License-Identifier: CC0-1.0

//! The ACCOUNT-level phone number settings the Amazon Chime family shares: the default
//! outbound calling name of the administrator's account.
//!
//! TWO of the six Chime services bind the same two routes over this one setting — the legacy
//! Amazon Chime endpoint and the Chime SDK Voice endpoint, which was carved out of it keeping
//! its telephony URIs (`GET /settings/phone-number` and `PUT /settings/phone-number`,
//! `GetPhoneNumberSettings` and `UpdatePhoneNumberSettings` on both sides). Which of the two
//! serves a request is decided by the ENDPOINT it addresses
//! ([`crate::chime_family::claims_chime_family_request`]), not by anything about the setting:
//! a request that names no family endpoint host is the legacy endpoint's, and one that
//! addresses `voice-chime` is the Voice endpoint's.
//!
//! The setting itself belongs to neither: it is the ACCOUNT's, and a client that writes it
//! through one endpoint reads it back through the other. So it lives HERE, in the state the
//! engine keys by TYPE and every member can therefore reach, rather than inside one service's
//! own state struct — a copy in one of them would be invisible to the other, which would then
//! report "no calling name" for an account that has one, or report a stale one.
//!
//! Nothing here names a wire shape: the record holds the name and the instant it was written
//! as plain values, and each reader projects them onto the `GetPhoneNumberSettingsResponse`
//! ITS model declares. The instant is projected with
//! `aws_smithy_types::DateTime::from(record.updated_at)` — the exact instant, at the
//! resolution it was recorded — by every reader, so the two endpoints report one record as one
//! text rather than at two resolutions.
//!
//! The record is an `Option`, because an account HAS no calling name until something sets
//! one: that is distinct from an account whose calling name was set to the EMPTY name, which
//! both models' `CallingName` pattern admits.

use std::time::SystemTime;

/// The account's default outbound calling name, and when it was last written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallingNameRecord {
    /// The name the last write set, exactly as it was submitted.
    pub calling_name: String,
    /// The instant of that write — what a read reports as the updated-name timestamp.
    pub updated_at: SystemTime,
}

/// The account-level phone number settings themselves.
#[derive(Debug, Default)]
pub struct ChimePhoneNumberSettings {
    calling_name: Option<CallingNameRecord>,
}

impl ChimePhoneNumberSettings {
    /// Record `calling_name` as the account's default outbound calling name, written at `at`.
    ///
    /// A second write replaces both halves together, so the name a read reports and the
    /// instant beside it always come from the same write.
    pub fn set_calling_name(&mut self, calling_name: impl Into<String>, at: SystemTime) {
        self.calling_name = Some(CallingNameRecord {
            calling_name: calling_name.into(),
            updated_at: at,
        });
    }

    /// The account's stored calling name, or `None` when no write has ever set one.
    #[must_use]
    pub fn calling_name(&self) -> Option<&CallingNameRecord> {
        self.calling_name.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// An account with no write behind it has no setting; a write stores exactly what it was
    /// given — the empty name included — and a later write replaces the pair.
    #[test]
    fn the_setting_is_absent_until_written_and_then_reports_the_last_write() {
        let mut settings = ChimePhoneNumberSettings::default();
        assert!(
            settings.calling_name().is_none(),
            "case {:?}: expected no calling name before any write, got {:?}",
            "never written",
            settings.calling_name()
        );

        let first = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        // Rows: a plain name, the empty name both models' pattern admits, and a name with
        // the inner spaces it allows.
        for (case, name) in [
            ("a plain name", "AcmeSupport"),
            ("the empty name", ""),
            ("inner spaces", "Acme Support 1"),
        ] {
            settings.set_calling_name(name, first);
            let stored = settings
                .calling_name()
                .unwrap_or_else(|| panic!("case {case:?}: expected a stored calling name"));
            assert_eq!(
                stored,
                &CallingNameRecord {
                    calling_name: name.to_string(),
                    updated_at: first,
                },
                "case {case:?}: expected the submitted name stamped with the write's instant, \
                 got {stored:?}"
            );
        }

        let second = first + Duration::from_secs(60);
        settings.set_calling_name("Later", second);
        assert_eq!(
            settings.calling_name().map(|stored| stored.updated_at),
            Some(second),
            "case {:?}: expected the second write's instant, got {:?}",
            "rewritten",
            settings.calling_name()
        );
    }
}
