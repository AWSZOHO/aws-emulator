// SPDX-License-Identifier: CC0-1.0

//! The ACCOUNT-level phone number settings: the default outbound calling name
//! `UpdatePhoneNumberSettings` writes and `GetPhoneNumberSettings` reports.
//!
//! The setting belongs to the administrator's ACCOUNT rather than to any resource of this
//! service ("Updates the phone number settings for the administrator's AWS account, such as
//! the default outbound calling name", `smithy_query(query="operation",
//! operation="UpdatePhoneNumberSettings")`), and the legacy Amazon Chime model binds the SAME
//! two routes (`GET` and `PUT /settings/phone-number`) over it. Which of the two endpoints
//! serves a call is decided by the endpoint the request addresses
//! (`service_common::chime_family`), so the record cannot live in THIS service's state
//! struct: a client that wrote the name through one endpoint and read it through the other
//! would be told the account has no calling name.
//!
//! It lives in the family's shared store instead
//! ([`::service_common::chime_phone_number_settings::ChimePhoneNumberSettings`]), reached
//! here exactly as the shared tag directory is ([`super::chime_tags`]) — by the type the
//! engine keys that state under, so both endpoints read and write one record.

/// The SHARED Chime account-level phone number settings in the shared engine: call it with a
/// handler's `&*self.engine`.
///
/// LOCK ORDER: a handler of these routes takes this store ALONE — it reads no Voice
/// Connector — so it cannot invert the order a writer of [`super::service_state`] and
/// [`super::chime_tags`] takes those two in.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn phone_number_settings<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<
    ::engine::ServiceState<::service_common::chime_phone_number_settings::ChimePhoneNumberSettings>,
> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<
            ::service_common::chime_phone_number_settings::ChimePhoneNumberSettings,
        >)
}
