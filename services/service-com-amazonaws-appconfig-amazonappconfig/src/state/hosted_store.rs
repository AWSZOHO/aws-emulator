// SPDX-License-Identifier: CC0-1.0

//! The rules AppConfig's OWN hosted configuration store holds a write to, and how each of
//! them is refused.
//!
//! One concern, in one file: which store a configuration profile's `LocationUri` selects
//! ([`invalid_location_uri`]), and which of the two handles a hosted version answers to —
//! its number or its label — with the uniqueness that makes a label a handle at all
//! ([`duplicate_version_label`], [`names_a_version_number`]). A version label that resolved
//! to two versions would not be a handle, and a refusal that named the wrong handle would
//! misdirect the caller to the other one, so both sides of that question live together.

use super::*;

/// `Message` for a hosted configuration version written against a configuration profile
/// whose configuration does NOT live in AppConfig's hosted store.
///
/// The service's own clause: it states the URI the profile holds and the one value this
/// store is selected by ([`HOSTED_LOCATION_URI`]), and names nothing else of the request —
/// not the profile, not the application and not the content.
pub fn invalid_location_uri(location_uri: &str) -> String {
    format!("Invalid location URI (must be '{HOSTED_LOCATION_URI}'): {location_uri}")
}

/// Which of the two spellings of a hosted configuration version `configuration_version` is
/// written in: a VERSION NUMBER when every character is a digit, and a VERSION LABEL
/// otherwise.
///
/// A label can never be mistaken for a number: `VersionLabel` is `pattern [^0-9]`
/// (`smithy_query(query="shape",shape="VersionLabel")`), so every label carries at least
/// one character a number cannot. What this decides is how a refusal of an identifier
/// nothing resolved NAMES it ([`configuration_version_not_found`]) — a caller that deployed
/// by label is told the LABEL could not be found rather than being sent to look for a
/// version number.
pub fn names_a_version_number(configuration_version: &str) -> bool {
    !configuration_version.is_empty()
        && configuration_version
            .chars()
            .all(|character| character.is_ascii_digit())
}

/// Why `label` is not a version label this profile's next hosted version may carry, or
/// `None` when no version of it holds that label yet.
///
/// A version label is a HANDLE on one version: `StartDeployment`'s `ConfigurationVersion`
/// takes "either the version number or version label" of a hosted version
/// (`smithy_query(query="doc",shape="StartDeploymentRequest",member="ConfigurationVersion")`),
/// and `ListHostedConfigurationVersions` selects by it, so a label two versions of one
/// profile carried would resolve to either of them. The write that would duplicate it is
/// refused instead, and the refusal names the label and the version already holding it so
/// the caller can read that version back.
///
/// `content` is what the write would STORE, because a write whose bytes are those of the
/// profile's newest version is answered with THAT version and creates none: a label the
/// reused version itself carries is not a duplicate of anything, so re-posting a version
/// exactly as it stands stays the idempotent answer it is.
pub fn duplicate_version_label(
    profile: &ConfigurationProfile,
    label: &str,
    content: &[u8],
) -> Option<String> {
    let reused = profile
        .latest_hosted_version()
        .filter(|latest| latest.content == content)
        .map(|latest| latest.version_number);
    profile
        .hosted_versions
        .values()
        .find(|version| {
            version.version_label.as_deref() == Some(label) && Some(version.version_number) != reused
        })
        .map(|version| {
            format!(
                "Version label {label} is already used by hosted configuration version {}",
                version.version_number
            )
        })
}
