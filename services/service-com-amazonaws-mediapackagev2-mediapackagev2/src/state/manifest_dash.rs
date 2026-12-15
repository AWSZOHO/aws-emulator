// SPDX-License-Identifier: CC0-1.0

//! What a submitted DASH manifest configuration is judged against before an origin endpoint
//! is stored with it: the members that only a DVB-DASH manifest carries against the
//! manifest's own profile list, and the fixed `availabilityStartTime` against the
//! granularity and the range that member's own doc states.
//!
//! The sibling of [`super::manifest_filters`] and [`super::manifest_start_tag`], and the
//! same CLASS of rule: each member's own doc states a requirement the request boundary
//! cannot express — one relates the member to ANOTHER member of the same manifest, and the
//! other states a granularity and a range no constraint trait can carry on a timestamp — so
//! both are the handler's to read, and the model names a `ValidationExceptionType` for the
//! first. Both writers of an endpoint's manifest set (`CreateOriginEndpoint` and
//! `UpdateOriginEndpoint`) read this one reading, so the two cannot disagree about which
//! DASH manifests an endpoint can be stored with.

use super::*;

/// One DASH manifest configuration a request's manifest set carries, with its 0-based
/// position in the request's list — which is what a refusal has to name.
#[derive(Debug, Clone, Copy)]
pub struct SubmittedDashManifest<'a> {
    /// The manifest's position in `DashManifests`.
    pub index: usize,
    /// The configuration the request carried there.
    pub manifest: &'a CreateDashManifestConfiguration,
}

impl SubmittedDashManifest<'_> {
    /// The member path one member INSIDE this manifest is at, as a validation message names
    /// it: the DASH family's request member, the manifest's position (spelled the way
    /// [`element_path`] spells every list element of this service), then the member within
    /// the manifest.
    fn member_path(&self, member: &str) -> String {
        format!(
            "{}.{member}",
            element_path(ManifestFamily::Dash.member(), self.index)
        )
    }
}

/// Every DASH manifest configuration a request's manifest set carries, in the order the
/// request listed them — so a refusal below is a function of the request rather than of
/// which manifest the service happens to read first.
///
/// Read off the one family that declares these members: `Profiles`, `BaseUrls` and
/// `DvbSettings` are members of `CreateDashManifestConfiguration` alone, and
/// `AvailabilityStartTimeConfiguration` likewise, so no other family contributes an entry.
/// A request that carries no DASH manifest at all carries none of them.
pub fn submitted_dash_manifests(
    dash_manifests: Option<&[CreateDashManifestConfiguration]>,
) -> Vec<SubmittedDashManifest<'_>> {
    dash_manifests.map_or_else(Vec::new, |manifests| {
        manifests
            .iter()
            .enumerate()
            .map(|(index, manifest)| SubmittedDashManifest { index, manifest })
            .collect()
    })
}

/// The `DashProfile` value a DASH manifest names to be a DVB-DASH manifest — the only
/// value that enum declares (`smithy_query(query="shape", shape="DashProfile")`), and the
/// profile every member below is documented "for use with" only.
const DVB_DASH_PROFILE: &str = "DVB_DASH";

/// The `ValidationExceptionType` a DASH manifest that carries a DVB-DASH-only member
/// without naming that profile is refused with, from the model's
/// `ValidationExceptionType` enum.
pub const VALIDATION_DASH_DVB_ATTRIBUTES_WITHOUT_DVB_DASH_PROFILE: &str =
    "DASH_DVB_ATTRIBUTES_WITHOUT_DVB_DASH_PROFILE";

/// One member a DASH manifest may carry only when it names the DVB-DASH profile: where
/// the member sits inside its structure, what a refusal calls it, and whether a structure
/// carries it.
struct DvbOnlyMember<Carrier> {
    /// The member inside `Carrier`, as a validation message names it (lowerCamel, as on
    /// the wire).
    member: &'static str,
    /// What the member is called in the sentence the refusal states.
    label: &'static str,
    /// Whether a structure carries it.
    present: fn(&Carrier) -> bool,
}

/// The members of ONE base URL that only a DVB-DASH manifest carries, in the order the
/// model declares them.
///
/// Both state the restriction in their own doc: `DashBaseUrl$DvbPriority` is "For use with
/// DVB-DASH profiles only. The priority of this location for servings segments" and
/// `DashBaseUrl$DvbWeight` "For use with DVB-DASH profiles only. The weighting for source
/// locations that have the same priority"
/// (`smithy_query(query="shape", shape="DashBaseUrl")`).
const DVB_ONLY_BASE_URL_MEMBERS: &[DvbOnlyMember<DashBaseUrl>] = &[
    DvbOnlyMember {
        member: "dvbPriority",
        label: "DvbPriority",
        present: |base_url| base_url.dvb_priority.is_some(),
    },
    DvbOnlyMember {
        member: "dvbWeight",
        label: "DvbWeight",
        present: |base_url| base_url.dvb_weight.is_some(),
    },
];

/// The members of the DASH manifest configuration ITSELF that only a DVB-DASH manifest
/// carries, in the order the model declares them.
///
/// `CreateDashManifestConfiguration$DvbSettings` states the restriction in its own doc —
/// "For endpoints that use the DVB-DASH profile only. The font download and error
/// reporting information that you want MediaPackage to pass through to the manifest" — as
/// does the shape it targets ("For endpoints that use the DVB-DASH profile only")
/// (`smithy_query(query="shape", shape="CreateDashManifestConfiguration")`).
const DVB_ONLY_MANIFEST_MEMBERS: &[DvbOnlyMember<CreateDashManifestConfiguration>] =
    &[DvbOnlyMember {
        member: "dvbSettings",
        label: "DvbSettings",
        present: |manifest| manifest.dvb_settings.is_some(),
    }];

/// Whether a DASH manifest configuration names the DVB-DASH profile.
fn names_dvb_dash_profile(manifest: &CreateDashManifestConfiguration) -> bool {
    manifest.profiles.as_ref().is_some_and(|profiles| {
        profiles
            .iter()
            .any(|profile| profile == DVB_DASH_PROFILE)
    })
}

/// The first DVB-DASH-only member one manifest configuration carries, as `(member path
/// inside the manifest, label)`, or `None` when it carries none.
///
/// Walked in the order the model declares the members, so the first one a manifest carries
/// is the one its refusal names: the base URLs' own members (each base URL in list order)
/// before the manifest's own, exactly as `CreateDashManifestConfiguration` declares
/// `BaseUrls` before `DvbSettings`.
fn dvb_only_member(manifest: &CreateDashManifestConfiguration) -> Option<(String, &'static str)> {
    let base_urls = manifest.base_urls.as_deref().unwrap_or_default();
    let in_base_urls = base_urls.iter().enumerate().find_map(|(index, base_url)| {
        let carried = DVB_ONLY_BASE_URL_MEMBERS
            .iter()
            .find(|member| (member.present)(base_url))?;
        Some((
            format!("{}.{}", element_path("baseUrls", index), carried.member),
            carried.label,
        ))
    });
    in_base_urls.or_else(|| {
        DVB_ONLY_MANIFEST_MEMBERS
            .iter()
            .find(|member| (member.present)(manifest))
            .map(|carried| (carried.member.to_string(), carried.label))
    })
}

/// The first DVB-DASH-only member a request carries on a DASH manifest that does not name
/// the DVB-DASH profile, as the modeled `ValidationException` to answer it with, or `None`
/// when every such member sits on a manifest whose `Profiles` name it.
///
/// Each of these members configures something only the DVB-DASH profile puts in the MPD —
/// the subtitle font download and the playback-device error reporting
/// ([`DVB_ONLY_MANIFEST_MEMBERS`]), and a base URL's DVB priority and weighting
/// ([`DVB_ONLY_BASE_URL_MEMBERS`]) — so each is documented for that profile only, and a
/// manifest whose own `Profiles` list does not name it could never emit the value. The
/// model names `DASH_DVB_ATTRIBUTES_WITHOUT_DVB_DASH_PROFILE` for exactly that
/// combination, so it is refused rather than stored and echoed by every later read. About
/// two members of the SAME request, so both writers of an endpoint's manifest set settle it
/// before the store is consulted.
pub fn dash_dvb_profile_violation(
    submitted: &[SubmittedDashManifest<'_>],
) -> Option<ValidationException> {
    submitted.iter().find_map(|entry| {
        if names_dvb_dash_profile(entry.manifest) {
            return None;
        }
        let (member, label) = dvb_only_member(entry.manifest)?;
        Some(validation_failed(
            &entry.member_path(&member),
            &format!(
                "{label} can only be configured on a DASH manifest whose Profiles include \
                 {DVB_DASH_PROFILE}. To use {label}, add the {DVB_DASH_PROFILE} profile to \
                 the manifest"
            ),
            VALIDATION_DASH_DVB_ATTRIBUTES_WITHOUT_DVB_DASH_PROFILE,
        ))
    })
}

/// The granularity `DashAvailabilityStartTimeConfiguration$FixedAvailabilityStartTime` is
/// required to be on, in seconds: its doc requires an hourly value, "meaning that the
/// minutes, seconds, and fractional seconds must be zero".
const AVAILABILITY_START_TIME_GRANULARITY_SECS: i64 = 3_600;

/// How far in the past the same member is required to be, in seconds: its doc requires a
/// value "at least 14 days before the current time".
const AVAILABILITY_START_TIME_MIN_AGE_SECS: i64 = 14 * 24 * 60 * 60;

/// The member path, relative to its manifest, the union's single member is at.
const FIXED_AVAILABILITY_START_TIME_MEMBER: &str =
    "availabilityStartTimeConfiguration.fixedAvailabilityStartTime";

/// The first fixed availability start time a request carries that the member's own doc
/// does not admit, as the modeled `ValidationException` to answer it with, or `None` when
/// every submitted instant satisfies all three requirements.
///
/// `FixedAvailabilityStartTime` is the instant the DASH MPD's `availabilityStartTime`
/// attribute anchors the presentation timeline to, and its own doc states three
/// requirements no constraint trait can carry on a timestamp: the value "must have hourly
/// granularity, meaning that the minutes, seconds, and fractional seconds must be zero",
/// "must be on or after `2024-01-01T00:00:00Z`" — the same instant the service applies to
/// a manifest that names no block at all
/// ([`DEFAULT_DASH_AVAILABILITY_START_TIME_SECS`]) — and "must be at least 14 days before
/// the current time". A value outside any of them would anchor a timeline the packager
/// could not publish, so it is refused rather than stored and echoed by every later read.
/// Judged against `now`, the instant the write is being made at, exactly as the stored
/// record's own timestamps are.
pub fn dash_availability_start_time_violation(
    now: ::aws_smithy_types::DateTime,
    submitted: &[SubmittedDashManifest<'_>],
) -> Option<ValidationException> {
    submitted.iter().find_map(|entry| {
        let DashAvailabilityStartTimeConfiguration::FixedAvailabilityStartTime(start) = entry
            .manifest
            .availability_start_time_configuration
            .as_ref()?;
        let secs = start.secs();
        let requirement = if secs % AVAILABILITY_START_TIME_GRANULARITY_SECS != 0
            || start.subsec_nanos() != 0
        {
            "Member must have hourly granularity, with zero minutes, seconds and \
             fractional seconds"
        } else if secs < DEFAULT_DASH_AVAILABILITY_START_TIME_SECS {
            "Member must have a value on or after 2024-01-01T00:00:00Z"
        } else if now.secs().saturating_sub(secs) < AVAILABILITY_START_TIME_MIN_AGE_SECS {
            "Member must have a value at least 14 days before the current time"
        } else {
            return None;
        };
        Some(validation_failed(
            &entry.member_path(FIXED_AVAILABILITY_START_TIME_MEMBER),
            &format!("{requirement}. {CHECK_THE_VALUE}"),
            // The model's `ValidationExceptionType` enum names no value for this member,
            // so the refusal carries the value it names for a member that is wrong in a way
            // none of its other values describes — the same one the request boundary
            // reports for a constraint class the enum does not name (see
            // `refusals::validation_exception_type`).
            "MEMBER_INVALID",
        ))
    })
}
