// SPDX-License-Identifier: CC0-1.0

//! How the members that configure an EMR Studio's LOGIN have to hold together.
//!
//! One concern of this service's state, reached from the [`crate::state`] root like every
//! other primitive there. A Studio authenticates its users one of two ways — "specifies
//! whether the Studio authenticates users using IAM or IAM Identity Center"
//! (`CreateStudio$AuthMode` doc) — and the members that configure the IAM way are a PAIR:
//! the identity provider's authentication endpoint and the name that provider uses for its
//! RelayState parameter are one setting written in two members, so a Studio carries both or
//! neither. The model leaves both optional — it cannot express a requirement conditional on
//! another member — so the pairing is enforced here, exactly as the `UserRole` an Identity
//! Center Studio needs is ([`super::USER_ROLE_REQUIRED_FOR_SSO_MESSAGE`]).

use super::*;

/// Whether the two members that configure a federated IAM login name a COMPLETE login:
/// both present, or neither.
///
/// "Specify this value when you use IAM authentication and want to let federated users log
/// in to a Studio with the Studio URL and credentials from your IdP"
/// (`CreateStudio$IdpAuthUrl` doc) and "specify this value when you use IAM authentication
/// and want to let federated users log in to a Studio using the Studio URL"
/// (`CreateStudio$IdpRelayStateParameterName` doc): one federated login, configured by the
/// two of them, so one without the other configures nothing a user could log in through.
/// A member present and EMPTY names no endpoint and no parameter — both target string
/// shapes whose length bound admits the empty string — so it counts as absent.
pub fn idp_login_members_pair(
    idp_auth_url: Option<&str>,
    idp_relay_state_parameter_name: Option<&str>,
) -> bool {
    let named = |value: Option<&str>| value.is_some_and(|value| !value.trim().is_empty());
    named(idp_auth_url) == named(idp_relay_state_parameter_name)
}

/// How the Studio backend refuses a create that names one of the two without the other.
///
/// Recorded behavior for the text: the backend states that the request is invalid and then
/// the rule, naming the two members in the casing it writes them in, inside the service
/// detail every refusal it raises carries ([`editors_refusal_message`]). The sentence is
/// FIXED for the class — it echoes neither value — and its one per-run part is the request
/// id of the response carrying it ([`REQUEST_ID_PLACEHOLDER`]).
pub fn unpaired_idp_login_members_message() -> String {
    editors_refusal_message(
        "The request is invalid. When using IAM AuthMode, you must either specify both \
         IdPAuthUrl and IdPRelayStateParameterName or none of these two parameters.",
    )
}
