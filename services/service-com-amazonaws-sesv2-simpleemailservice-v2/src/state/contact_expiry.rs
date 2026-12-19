// SPDX-License-Identifier: CC0-1.0

//! What a contact's DEFAULT SUBSCRIPTION STATUS settles: whether the list's own topic
//! defaults reach the contact, and whether Amazon SES keeps the contact at all.
//!
//! `DefaultContactSubscriptionStatus` states the rule: `INHERIT` means "the
//! `DefaultSubscriptionStatus` of the topic applies", and `OPT_OUT` means "only explicit
//! opt-ins count. A topic for which the contact has no explicit preference is treated as
//! `OPT_OUT` … and `TopicDefaultPreferences` is empty". `Contact$ContactExpiryTime` states
//! the other half: it is "the time at or after which Amazon SES deletes the contact, unless
//! the contact opts in to a topic or you set `DefaultSubscriptionStatus` to `INHERIT`".
//!
//! Both halves are decided here, once, so every operation that reports a contact and every
//! write that changes one agree about what the status means.
//!
//! Split out of the state module root so this one concern lives in its own file; every
//! item is re-exported from [`crate::state`], so a caller still reaches it as
//! `crate::state::…`.

use super::*;

/// `DefaultContactSubscriptionStatus$INHERIT`: the topic's own default applies, and an
/// email that names no topic reaches the contact.
pub const DEFAULT_SUBSCRIPTION_STATUS_INHERIT: &str = "INHERIT";

/// `DefaultContactSubscriptionStatus$OPT_OUT`: only explicit opt-ins count, so no topic
/// default reaches the contact and Amazon SES keeps the contact only until its
/// `ContactExpiryTime`.
pub const DEFAULT_SUBSCRIPTION_STATUS_OPT_OUT: &str = "OPT_OUT";

/// How long after a contact is left with no subscription of any kind Amazon SES deletes
/// it.
///
/// `Contact$ContactExpiryTime` says only that the contact is deleted "at or after" that
/// instant and names no span, so the span is CHOSEN, not documented, and it is the span
/// every other transition this service's clock owes falls due after
/// ([`VERIFICATION_SETTLE`]). It is never zero, so a caller that creates such a contact
/// and reads straight back still sees it. The due instant is stored on the record;
/// nothing ever sleeps for it.
pub const CONTACT_EXPIRY_SETTLE: Duration = Duration::from_secs(3);

/// `SubscriptionStatus$OPT_IN` stated for a topic, which is the "explicit opt-in" that
/// keeps a contact Amazon SES would otherwise delete.
///
/// The same value [`SUBSCRIBED`] names, read here under the name the expiry rule uses it
/// by, so the two cannot drift apart.
pub const EXPLICIT_OPT_IN: &str = SUBSCRIBED;

/// When Amazon SES deletes the contact `record`, for a contact whose status was last
/// written at `now` — or `None` when it keeps the contact.
///
/// A contact is kept unless BOTH of the conditions the member names are met: its
/// `DefaultSubscriptionStatus` is `OPT_OUT`, so no default subscribes it to anything, and
/// it has opted in to no topic of its own. A contact that states no default subscription
/// status at all has none of this applied to it — nothing has decided that only explicit
/// opt-ins count for it — so it is kept as every contact of this service always has been.
pub fn contact_expiry_at(record: &ContactRecord, now: SystemTime) -> Option<SystemTime> {
    if record.default_subscription_status.as_deref() != Some(DEFAULT_SUBSCRIPTION_STATUS_OPT_OUT) {
        return None;
    }
    if record
        .topic_preferences
        .iter()
        .any(|preference| preference.subscription_status == EXPLICIT_OPT_IN)
    {
        return None;
    }
    Some(now.checked_add(CONTACT_EXPIRY_SETTLE).unwrap_or(now))
}
