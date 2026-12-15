// SPDX-License-Identifier: CC0-1.0

//! WHEN a meeting must name its own `MeetingFeatures.Attendee.MaxCount` — the
//! co-requirement the model documents on the TOP value of each maximum-resolution axis,
//! applied here once for the two operations that create a meeting.
//!
//! `VideoFeatures$MaxResolution` documents "Defaults to `HD`. To use `FHD`, you must also
//! provide a `MeetingFeatures:Attendee:MaxCount` value and override the default size limit
//! of 250 attendees." and `ContentFeatures$MaxResolution` states the same sentence for
//! `UHD` (`smithy_query(query="shape",shape="VideoFeatures")` /
//! `smithy_query(query="shape",shape="ContentFeatures")`). Asking for the top value of
//! either axis is therefore legal only in a request that ALSO names its own attendee
//! count: the two members are a co-requirement, not two independent settings.
//!
//! `VideoResolution` and `ContentResolution` are enums, so the boundary validator admits
//! `FHD`/`UHD` on its own and nothing before a handler relates the two members — exactly as
//! the boundary validator admits any 2..64 byte string for the Region of the same request
//! and [`super::media_region_refusal`] is what applies the documented list. This module is
//! the one place that co-requirement is stated, so neither create can store a meeting the
//! other would refuse.

use super::*;

/// The member a request must name beside a top resolution, written as the documentation
/// writes it: the `MeetingFeatures:Attendee:MaxCount` of both sentences above.
pub const ATTENDEE_MAX_COUNT_MEMBER: &str = "MeetingFeatures:Attendee:MaxCount";

/// Whether these features name `MeetingFeatures.Attendee.MaxCount` at all.
///
/// A request satisfies the co-requirement by SUPPLYING a value — which is all the
/// documentation asks of it; `AttendeeMax` is `@range(1..250)`, so which value it supplied
/// has already been judged by the boundary validator. An `Attendee` structure carrying no
/// `MaxCount` names none, so it does not satisfy it.
fn names_attendee_max_count(features: Option<&MeetingFeaturesConfiguration>) -> bool {
    features
        .and_then(|config| config.attendee.as_ref())
        .is_some_and(|attendee| attendee.max_count.is_some())
}

/// The axis whose TOP resolution these features ask for — as the `MeetingFeatures` member
/// it is asked for on and the value itself — or `None` when neither axis is at its top.
///
/// Read through the effective resolutions ([`super::video_max_resolution`] /
/// [`super::content_max_resolution`]), so one statement of what a meeting's resolution IS
/// serves this rule too; neither documented default is a top value, so a request that
/// names no resolution asks for none. Video is read first, in the order
/// `MeetingFeaturesConfiguration` declares the two axes, so a request at the top of both
/// is answered about one of them rather than about an order of this module's own.
fn top_resolution_asked_for(
    features: Option<&MeetingFeaturesConfiguration>,
) -> Option<(&'static str, &'static str)> {
    if video_max_resolution(features) == VIDEO_RESOLUTION_FHD {
        return Some((VIDEO_FEATURE_MEMBER, VIDEO_RESOLUTION_FHD));
    }
    if content_max_resolution(features) == CONTENT_RESOLUTION_UHD {
        return Some((CONTENT_FEATURE_MEMBER, CONTENT_RESOLUTION_UHD));
    }
    None
}

/// How a request asking for the top resolution of an axis without naming its own attendee
/// count is refused.
///
/// The sentence is FIXED text for this error class apart from the axis it is about — the
/// `Video`/`Content` member and that axis's top value, which is what tells the caller which
/// of the two settings demanded the count — and it names the member that has to be supplied
/// as the documentation spells it. No value of the request is spliced into it, which is how
/// the sibling refusals this crate serves about a meeting's `MeetingFeatures` are worded as
/// well ([`super::capability_problem`]).
pub fn attendee_max_count_problem(feature_member: &str, resolution: &str) -> String {
    format!(
        "{ATTENDEE_MAX_COUNT_MEMBER} must be provided if MeetingFeatures is configured with \
         {feature_member}:MaxResolution:{resolution}"
    )
}

/// `None` when a meeting may be created with these features, or the modelled refusal when
/// they ask for the top resolution of an axis without naming
/// `MeetingFeatures.Attendee.MaxCount`.
///
/// One function for both creates, so neither can mint a meeting at a resolution the other
/// refuses. It is a fact about the REQUEST alone — nothing of the store is read — so each
/// create applies it before anything is resolved, minted or stored.
pub fn attendee_max_count_refusal(
    features: Option<&MeetingFeaturesConfiguration>,
) -> Option<BadRequestException> {
    if names_attendee_max_count(features) {
        return None;
    }
    top_resolution_asked_for(features)
        .map(|(member, resolution)| bad_request(attendee_max_count_problem(member, resolution)))
}
