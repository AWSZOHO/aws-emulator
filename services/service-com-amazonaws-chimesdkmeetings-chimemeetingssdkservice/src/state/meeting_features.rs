// SPDX-License-Identifier: CC0-1.0

//! WHICH `MeetingFeatures` a created meeting carries, given what the create's request
//! supplied — stated here once for the two operations that create a meeting.
//!
//! A feature configuration is a tree of OPTIONAL structures: `Meeting$MeetingFeatures`
//! targets `MeetingFeaturesConfiguration`, whose `Audio`/`Video`/`Content`/`Attendee`
//! members are all optional, and each of those targets a structure whose own single setting
//! — `AudioFeatures$EchoReduction`, `VideoFeatures$MaxResolution`,
//! `ContentFeatures$MaxResolution`, `AttendeeFeatures$MaxCount` — is optional too, with no
//! `@required` and no `@default` anywhere in it
//! (`smithy_query(query="shape",shape="MeetingFeaturesConfiguration")`). A structure
//! carrying none of its settings therefore states NOTHING about the meeting: what an absent
//! member means is exactly what it means, and the resolutions and the ceiling such a
//! meeting runs at are the documented defaults of an absent member
//! ([`super::video_max_resolution`], [`super::content_max_resolution`],
//! [`super::attendee_ceiling`]).
//!
//! So a meeting holds the settings its create NAMED and nothing else: every structure of
//! the configuration that names no setting is no configuration, down to the whole member
//! when the request named no setting on any axis. Normalizing once, where the record is
//! minted, is what makes the create's own answer and every later read of that meeting agree
//! — the projection reports the stored record ([`super::StoredMeeting::announced_meeting`])
//! — and what keeps a client that branches on the PRESENCE of the optional member, or
//! round-trips a returned `Meeting` into a later request, reading the same configuration
//! this service resolves the meeting's behaviour from.

use super::*;

/// The `MeetingFeatures` a meeting created with `requested` CARRIES: the settings the
/// request named, with every structure that names none of its settings dropped — which
/// leaves no configuration at all for a request that named no setting on any axis.
///
/// Every route that mints a meeting normalizes through here, so neither create can store a
/// configuration the other would drop.
pub fn configured_meeting_features(
    requested: Option<MeetingFeaturesConfiguration>,
) -> Option<MeetingFeaturesConfiguration> {
    let requested = requested?;
    let configured = MeetingFeaturesConfiguration {
        audio: requested
            .audio
            .filter(|audio| audio.echo_reduction.is_some()),
        video: requested
            .video
            .filter(|video| video.max_resolution.is_some()),
        content: requested
            .content
            .filter(|content| content.max_resolution.is_some()),
        attendee: requested
            .attendee
            .filter(|attendee| attendee.max_count.is_some()),
    };
    names_a_setting(&configured).then_some(configured)
}

/// Whether this configuration names a setting on any of the four axes
/// `MeetingFeaturesConfiguration` declares.
fn names_a_setting(configured: &MeetingFeaturesConfiguration) -> bool {
    configured.audio.is_some()
        || configured.video.is_some()
        || configured.content.is_some()
        || configured.attendee.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        AttendeeFeatures, AudioFeatures, ContentFeatures, VideoFeatures,
    };

    /// A configuration naming exactly the settings the arguments carry.
    fn configuration(
        echo_reduction: Option<&str>,
        video: Option<&str>,
        content: Option<&str>,
        max_count: Option<i32>,
        empty_axes: bool,
    ) -> MeetingFeaturesConfiguration {
        MeetingFeaturesConfiguration {
            audio: (echo_reduction.is_some() || empty_axes).then(|| AudioFeatures {
                echo_reduction: echo_reduction.map(str::to_string),
            }),
            video: (video.is_some() || empty_axes).then(|| VideoFeatures {
                max_resolution: video.map(str::to_string),
            }),
            content: (content.is_some() || empty_axes).then(|| ContentFeatures {
                max_resolution: content.map(str::to_string),
            }),
            attendee: (max_count.is_some() || empty_axes)
                .then_some(AttendeeFeatures { max_count }),
        }
    }

    /// RULE: a configuration that names no setting on any axis — however many empty axis
    /// structures it carries — is no configuration at all.
    #[test]
    fn a_configuration_naming_no_setting_is_no_configuration() {
        let cases = [
            ("no member at all", None),
            (
                "an empty configuration",
                Some(MeetingFeaturesConfiguration::default()),
            ),
            (
                "four axes, none of them naming a setting",
                Some(configuration(None, None, None, None, true)),
            ),
        ];
        for (case, requested) in cases {
            let configured = configured_meeting_features(requested);
            assert!(
                configured.is_none(),
                "case {case:?}: expected no configuration, got {configured:?}"
            );
        }
    }

    /// RULE: a configuration that names a setting keeps exactly that setting, and the axes
    /// beside it that name none are dropped.
    #[test]
    fn only_the_axes_that_name_a_setting_are_kept() {
        let requested = configuration(None, Some("HD"), None, None, true);
        let configured = configured_meeting_features(Some(requested))
            .expect("a configuration naming a resolution is a configuration");
        assert_eq!(
            (
                configured.audio.is_some(),
                configured
                    .video
                    .as_ref()
                    .and_then(|video| video.max_resolution.as_deref()),
                configured.content.is_some(),
                configured.attendee.is_some(),
            ),
            (false, Some("HD"), false, false),
            "case \"one named video resolution beside three empty axes\": expected only the \
             video axis, got {configured:?}"
        );
    }
}
