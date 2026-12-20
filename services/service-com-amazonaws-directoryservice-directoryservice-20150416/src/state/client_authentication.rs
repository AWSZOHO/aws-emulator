// SPDX-License-Identifier: CC0-1.0

//! ONE DIRECTORY'S CLIENT AUTHENTICATION: which alternative sign-in methods a directory
//! SUPPORTS, the on/off status each of them carries and the wording each refusal of a
//! toggle is stated with.
//!
//! `DescribeClientAuthenticationSettings`' own documentation makes the listing a listing of
//! what the directory SUPPORTS rather than of what somebody has already switched on: "If no
//! type is specified, information about all client authentication types that are supported
//! for the specified directory is retrieved. Currently, only `SmartCard` is supported", and
//! `ClientAuthenticationSettingInfo$Status` is "whether the client authentication type is
//! enabled or disabled for the specified directory". A supported method therefore has a
//! status from the moment the directory exists — [`CLIENT_AUTHENTICATION_DISABLED`], since
//! nothing has switched it on — and the toggles move that status rather than bringing the
//! row into existence.
//!
//! So which rows a directory reports follows from its TYPE
//! ([`client_authentication_types`], over the one set of types this service offers client
//! authentication for, [`super::CLIENT_AUTHENTICATION_DIRECTORY_TYPES`]) and the status of
//! each row is read from the toggles' own record ([`super::Directory::
//! client_authentication_settings`]), defaulting to off. A directory of a type that offers
//! none supports nothing, and reports no row at all rather than one that is off.
//!
//! The status a toggle records is SETTLED in the call: nothing is built for it — both
//! toggles report nothing back — so there is no transition for the clock to make due, which
//! is the same shape the LDAP security switch has ([`super::LDAPS_STATUS_ENABLED`]).

use super::*;

use crate::ops::types::ClientAuthenticationSettingInfo;

/// The `SmartCard` value of the modelled `ClientAuthenticationType` enum
/// (`smithy_query(query="shape",shape="ClientAuthenticationType")` answers
/// `["SmartCard", "SmartCardOrPassword"]`), and the only one the operations that take that
/// member serve: "Currently, only `SmartCard` is supported"
/// (`DescribeClientAuthenticationSettings`), "Currently only the value SmartCard is
/// supported" (`EnableClientAuthentication$Type`).
pub const CLIENT_AUTHENTICATION_TYPE_SMART_CARD: &str = "SmartCard";

/// The `Enabled` value of the modelled `ClientAuthenticationStatus` enum
/// (`smithy_query(query="shape",shape="ClientAuthenticationStatus")` answers
/// `["Enabled", "Disabled"]`): the status a type carries once an enable has switched it on.
pub const CLIENT_AUTHENTICATION_ENABLED: &str = "Enabled";

/// The `Disabled` value of that same enum: the status a supported type carries while
/// nothing has switched it on, which is every type of a directory no toggle has named.
pub const CLIENT_AUTHENTICATION_DISABLED: &str = "Disabled";

/// The client authentication types a directory that offers it supports, in the order the
/// listing reports them.
///
/// ONE entry, because the operations that take a `ClientAuthenticationType` say so:
/// "Currently, only `SmartCard` is supported". The modelled enum's other value,
/// `SmartCardOrPassword`, is therefore not a type any directory of this service supports,
/// so it is not a row any listing reports.
pub const SUPPORTED_CLIENT_AUTHENTICATION_TYPES: [&str; 1] = [CLIENT_AUTHENTICATION_TYPE_SMART_CARD];

/// The client authentication types a directory of `directory_type` supports — the rows its
/// listing reports — which is every type in [`SUPPORTED_CLIENT_AUTHENTICATION_TYPES`] for a
/// type client authentication is offered for
/// ([`super::CLIENT_AUTHENTICATION_DIRECTORY_TYPES`]) and NONE for any other.
///
/// THE one place that follows from the directory type, so the listing, the toggles and the
/// certificate registrations that serve them cannot disagree about which directory offers
/// which method.
#[must_use]
pub fn client_authentication_types(directory_type: &str) -> &'static [&'static str] {
    if CLIENT_AUTHENTICATION_DIRECTORY_TYPES.contains(&directory_type) {
        &SUPPORTED_CLIENT_AUTHENTICATION_TYPES
    } else {
        &[]
    }
}

/// The `InvalidClientAuthStatusException` message for a toggle the status the type already
/// carries does not admit.
///
/// The sentence the error shape's own documentation states this class in ("Client
/// authentication is already enabled"), with the status the type already carries as its one
/// variable part — so the enable of a method that is on and the disable of one that is off
/// are refused in the one wording. Nothing of the directory or of the type is quoted into
/// it, the way this service's other toggle refusals
/// ([`invalid_ldaps_status`]) name neither. [`refusal`] appends the request id, once.
#[must_use]
pub fn client_authentication_already(status: &str) -> String {
    format!(
        "Client authentication is already {}.",
        status.to_ascii_lowercase()
    )
}

/// The `NoAvailableCertificateException` message for an enable asked for on a directory
/// that holds no certificate the method could authenticate a client against.
///
/// FIXED text, the sentence the error shape's own documentation states this class in:
/// Directory Service states the condition and names neither the directory nor the
/// certificate type, so one sentence serves every such refusal — the same shape the LDAPS
/// half of this family is worded in ([`NO_VALID_CERTIFICATE_AVAILABLE`]). [`refusal`]
/// appends the request id, once.
pub const CLIENT_AUTHENTICATION_NEEDS_A_CERTIFICATE: &str =
    "Client authentication setup could not be completed because at least one valid \
     certificate must be registered in the system.";

impl Directory {
    /// Whether client authentication can be asked for on this directory at all: whether its
    /// type is one of [`CLIENT_AUTHENTICATION_DIRECTORY_TYPES`].
    #[must_use]
    pub fn supports_client_authentication(&self) -> bool {
        !self.client_authentication_types().is_empty()
    }

    /// The client authentication types THIS directory supports, from its own type.
    #[must_use]
    pub fn client_authentication_types(&self) -> &'static [&'static str] {
        client_authentication_types(&self.directory_type)
    }

    /// The status `authentication_type` carries for this directory — the one a toggle
    /// recorded, or [`CLIENT_AUTHENTICATION_DISABLED`] while none has — or `None` when this
    /// directory does not support that type at all, which is what tells "supported and off"
    /// apart from "not supported".
    #[must_use]
    pub fn client_authentication_status(&self, authentication_type: &str) -> Option<&str> {
        if !self
            .client_authentication_types()
            .contains(&authentication_type)
        {
            return None;
        }
        Some(
            self.client_authentication_settings
                .get(authentication_type)
                .map_or(CLIENT_AUTHENTICATION_DISABLED, |setting| {
                    setting.status.as_str()
                }),
        )
    }

    /// Every client authentication type this directory reports a setting for, keyed by type
    /// in the order the listing pages over them: every type the directory SUPPORTS, read
    /// from the toggles' record or defaulted to off where no toggle has named it, together
    /// with every type that record holds a setting for.
    ///
    /// The one projection `DescribeClientAuthenticationSettings` reports, so an untyped
    /// listing and one narrowed to a type report the same row.
    #[must_use]
    pub fn reported_client_authentication_settings(
        &self,
    ) -> Vec<(String, ClientAuthenticationSettingInfo)> {
        // The supported types first, each at the off status it has carried since the
        // directory was created, then the status every toggle actually recorded over the
        // top: a directory reports what it offers, and the toggles say where each of those
        // offers stands.
        let mut settings: BTreeMap<String, ClientAuthenticationSetting> = self
            .client_authentication_types()
            .iter()
            .map(|authentication_type| {
                (
                    (*authentication_type).to_string(),
                    ClientAuthenticationSetting {
                        status: CLIENT_AUTHENTICATION_DISABLED.to_string(),
                        // Nothing has moved this status, so it has carried the value it was
                        // created with since the directory was: the create's own instant.
                        last_updated: self.launch_time,
                    },
                )
            })
            .collect();
        settings.extend(
            self.client_authentication_settings
                .iter()
                .map(|(authentication_type, setting)| {
                    (authentication_type.clone(), setting.clone())
                }),
        );
        settings
            .into_iter()
            .map(|(authentication_type, setting)| {
                let info = setting.to_info(&authentication_type);
                (authentication_type, info)
            })
            .collect()
    }

    /// Record `status` for `authentication_type` as of `now` — what each toggle writes.
    ///
    /// One place, so an enable and a disable cannot record a row two different ways: the
    /// status is settled in the call (nothing is built for it) and `now` is the instant
    /// `LastUpdatedDateTime` reports from then on.
    pub fn record_client_authentication(
        &mut self,
        authentication_type: &str,
        status: &str,
        now: SystemTime,
    ) {
        self.client_authentication_settings.insert(
            authentication_type.to_string(),
            ClientAuthenticationSetting {
                status: status.to_string(),
                last_updated: now,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: which client authentication rows a directory reports follows from its TYPE, and
    /// a supported type nothing has switched on is reported OFF rather than left out.
    #[test]
    fn only_the_types_a_directory_supports_are_reported_and_they_default_to_off() {
        // (case, directory type, the types the listing reports) — the type client
        // authentication is offered for, and one of each other type this service creates.
        for (case, directory_type, expected) in [
            (
                "an AD Connector",
                TYPE_AD_CONNECTOR,
                &SUPPORTED_CLIENT_AUTHENTICATION_TYPES[..],
            ),
            ("a Managed Microsoft AD", TYPE_MICROSOFT_AD, &[][..]),
            ("a Simple AD", TYPE_SIMPLE_AD, &[][..]),
        ] {
            let actual = client_authentication_types(directory_type);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the types {expected:?} to be supported, got {actual:?}"
            );
        }
    }

    /// RULE: the refusal of a toggle names the status the type already carries, in the
    /// sentence this error class is stated in.
    #[test]
    fn a_toggle_refusal_names_the_status_the_type_already_carries() {
        for (case, status, expected) in [
            (
                "an enable of a method that is on",
                CLIENT_AUTHENTICATION_ENABLED,
                "Client authentication is already enabled.",
            ),
            (
                "a disable of a method that is off",
                CLIENT_AUTHENTICATION_DISABLED,
                "Client authentication is already disabled.",
            ),
        ] {
            let actual = client_authentication_already(status);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the sentence {expected:?}, got {actual:?}"
            );
        }
    }
}
