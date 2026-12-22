// SPDX-License-Identifier: CC0-1.0

//! What a browser session SAVES into a browser profile.
//!
//! A browser profile is NOT this data plane's resource: it is created, reported and
//! deleted through the AgentCore control plane (`CreateBrowserProfile` /
//! `GetBrowserProfile` / `DeleteBrowserProfile`), whose record already carries what a
//! session saved into it — the instant of that save and the session and browser it came
//! from. So a save performed here writes into the component that OWNS profiles, and the
//! control plane's own read is what reports it back: the two cannot disagree about which
//! session a profile last holds the state of.
//!
//! The resolution a save goes through (does the profile exist, is it being deleted) and
//! the sentence each refusal carries live here, beside the write, so no operation that
//! addresses a profile can word the same condition differently.

use std::time::SystemTime;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control_plane;

/// The `InternalServerException` message a save gets when the component that owns browser
/// profiles could not be reached, worded as this service words an unreachable owner
/// ([`super::BROWSER_STORE_UNAVAILABLE`]).
pub const BROWSER_PROFILE_STORE_UNAVAILABLE: &str = "the browser profile store is unavailable";

/// How this service words the `ConflictException` a save gets when the profile it names
/// has an accepted deletion outstanding: a profile reporting `DELETING` is a resource
/// already being changed by another request, which is the condition the modelled conflict
/// states, and the profile the request named is the sentence's only variable part.
pub fn browser_profile_being_deleted(profile_id: &str) -> String {
    format!("Browser profile {profile_id} is being deleted")
}

/// Why a call that saves a browser session's state into a profile cannot be served, with
/// the sentence it is refused with: the ONE home of all three messages. Which modelled
/// error carries the sentence is the operation's own choice, because each one's error
/// channel names its own variants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserProfileUnavailable {
    /// The identifier names no browser profile: the modelled
    /// `ResourceNotFoundException`, worded as this service words a lookup that missed
    /// ([`super::resource_not_found_message`]).
    NotFound(String),
    /// The profile exists but a deletion has been accepted for it, so nothing may be
    /// saved into it: the modelled `ConflictException`
    /// ([`browser_profile_being_deleted`]).
    BeingDeleted(String),
    /// The component that owns browser profiles could not be reached: a modelled
    /// `InternalServerException`, which is this emulator's fault and not the request's.
    StoreUnavailable(String),
}

/// The stored profile a save may write into, resolved in the store that OWNS profiles, or
/// why it may not.
///
/// A profile whose accepted deletion the clock has already made due is gone before this
/// looks for it: the removal was owed at `now` whether or not anybody called, exactly as
/// every read of that store materialises it.
fn save_target<'store>(
    store: &'store mut control_plane::state::ComAmazonawsBedrockagentcorecontrolAmazonbedrockagentcorecontrolState,
    profile_id: &str,
    now: SystemTime,
) -> Result<&'store mut control_plane::state::BrowserProfileRecord, BrowserProfileUnavailable> {
    store.expire_deleted_browser_profiles(now);
    let profile = store.browser_profiles.get_mut(profile_id).ok_or_else(|| {
        BrowserProfileUnavailable::NotFound(super::resource_not_found_message(
            super::NotFoundResource::BrowserProfile,
            profile_id,
        ))
    })?;
    if profile.is_deleting() {
        return Err(BrowserProfileUnavailable::BeingDeleted(
            browser_profile_being_deleted(profile_id),
        ));
    }
    Ok(profile)
}

/// `Ok(())` when `profile_id` names a browser profile a session may be saved into, or why
/// it does not and the sentence that refusal carries.
///
/// Read SEPARATELY from the write below so a save that is refused for its session — a
/// session that no longer exists, or one that is no longer running — leaves the profile
/// untouched, while the profile the request addresses is still the first thing resolved.
pub fn resolve_browser_profile<Eng: Send + Sync + 'static>(
    engine: &Eng,
    profile_id: &str,
    now: SystemTime,
) -> Result<(), BrowserProfileUnavailable> {
    let Some(control) = control_plane::state::service_state(engine) else {
        return Err(BrowserProfileUnavailable::StoreUnavailable(
            BROWSER_PROFILE_STORE_UNAVAILABLE.to_string(),
        ));
    };
    let mut store = control.lock();
    save_target(&mut store, profile_id, now).map(|_| ())
}

/// Record on the browser profile `profile_id` that the session `session_id` of
/// `browser_identifier` saved its browser state into it at `now`, and report the instant
/// the profile was last updated — which that save IS, because it changed what the profile
/// holds.
///
/// The write lands in the store that owns profiles, so the control plane's own read of the
/// profile reports this save; nothing of it is kept in this plane.
pub fn record_browser_session_save<Eng: Send + Sync + 'static>(
    engine: &Eng,
    profile_id: &str,
    browser_identifier: &str,
    session_id: &str,
    now: SystemTime,
) -> Result<SystemTime, BrowserProfileUnavailable> {
    let Some(control) = control_plane::state::service_state(engine) else {
        return Err(BrowserProfileUnavailable::StoreUnavailable(
            BROWSER_PROFILE_STORE_UNAVAILABLE.to_string(),
        ));
    };
    let mut store = control.lock();
    let profile = save_target(&mut store, profile_id, now)?;
    profile.last_saved_at = Some(now);
    profile.last_saved_browser_id = Some(browser_identifier.to_string());
    profile.last_saved_browser_session_id = Some(session_id.to_string());
    profile.updated_at = now;
    Ok(profile.updated_at)
}
