// SPDX-License-Identifier: CC0-1.0

//! The portal ICON of an application-provider catalog entry: the address a read publishes it
//! at, and the image this emulator answers there.
//!
//! `DisplayData$IconUrl` is "a URL that points to an icon that represents the application
//! provider" — not a label, but an absolute address the client that read the entry fetches
//! NEXT, to render the provider's portal tile. The published catalog is a catalog of
//! applications a portal SHOWS, so every entry of it publishes an icon, each under an asset
//! id of its own ([`crate::state::BuiltInApplicationProvider::icon_asset_id`]): the asset
//! segment is the only part of one address that differs from another's.
//!
//! WHERE that address points is the rule this module exists for. An address a read hands out
//! is only usable if it leads back to the endpoint the client is already talking to, so it is
//! composed on the endpoint THIS emulator answers requests at ([`provider_icon_url`]) and this
//! service serves the fetch itself (`crate::service::provider_icon`, over
//! [`provider_icon_image`]): every address published is an address answered, and the same
//! address on every read, because it names the entry's asset and nothing of the request. An
//! address on the service's own static asset host would name a host this emulator neither owns
//! nor is reached on — a client that followed it would leave the emulator entirely, which in an
//! isolated environment fails and in a connected one silently depends on a third party.
//!
//! It is an UNSIGNED address of this emulator — the endpoint it answers on, followed by the
//! resource's own path — so a client sends a normally signed request to it, exactly as it does
//! to every other surface of this service: the fetch is resolved as an operation of this
//! service (`crate::service::provider_icon`) and the framework verifies its caller before that
//! route runs, so nothing about an icon is served ahead of the emulator's own front door. No
//! absolute address is stored for an entry at all: the authority is the one this emulator is
//! reached at when the read happens, and the path is the entry's asset.
//!
//! The path is addressed under the reserved namespace every plane this emulator serves at its
//! own front door is addressed under
//! (`service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE`), so it collides with no
//! modelled route of any service, and it carries the published layout inside it: the asset
//! segment, then the one icon that asset publishes. [`provider_icon_path`] mints it and
//! [`provider_icon_asset_in_path`] reads it back, so the address handed out and the address
//! served cannot drift apart.

use ::service_common::data_plane_addressing::{first_segment, EMULATOR_PATH_NAMESPACE};

use super::BuiltInApplicationProvider;
use super::BUILT_IN_APPLICATION_PROVIDERS;

/// The segment that names this service's provider-icon plane, behind the reserved namespace
/// segment: `/_aws/sso-application-provider-icon/app-{assetId}/icons/default.png`.
///
/// Shared by the address a read publishes and by the route that answers there, so the address
/// this service publishes is the address it serves.
pub const PROVIDER_ICON_PLANE_SEGMENT: &str = "sso-application-provider-icon";

/// The first part of the asset segment of an icon address: this prefix followed by the
/// catalog entry's own asset id, which is the only part of the address that differs between
/// two entries.
const PROVIDER_ICON_ASSET_PREFIX: &str = "app-";

/// The collection segment under an asset: the icons that asset publishes.
const PROVIDER_ICON_DIRECTORY: &str = "icons";

/// WHICH icon of the asset is served: the asset publishes one icon, so it is the default
/// image OF that asset rather than a file named per provider.
const PROVIDER_ICON_FILE_NAME: &str = "default.png";

/// The media type an icon is served as, and the format the shared renderer writes: the PNG
/// the `.png` address names
/// (`service_common::record_identicon::IDENTICON_MEDIA_TYPE`).
pub const PROVIDER_ICON_MEDIA_TYPE: &str = ::service_common::record_identicon::IDENTICON_MEDIA_TYPE;

/// The method an icon is fetched with: a client that renders a portal tile READS it, and this
/// plane serves one document and no path space.
pub const PROVIDER_ICON_METHOD: &str = "GET";

/// The path this emulator serves the icon of the asset `asset_id` at.
#[must_use]
pub fn provider_icon_path(asset_id: &str) -> String {
    format!(
        "/{EMULATOR_PATH_NAMESPACE}/{PROVIDER_ICON_PLANE_SEGMENT}/\
         {PROVIDER_ICON_ASSET_PREFIX}{asset_id}/{PROVIDER_ICON_DIRECTORY}/\
         {PROVIDER_ICON_FILE_NAME}"
    )
}

/// `DisplayData$IconUrl` for the catalog entry whose icon asset id is `asset_id`:
/// [`provider_icon_path`] on `endpoint_base`, the address THIS emulator answers requests at.
///
/// Everything but the asset segment is fixed text, so two entries differ in that segment
/// alone; the authority is the one this emulator is reached at when the read happens, which is
/// why no absolute address is stored for an entry at all.
#[must_use]
pub fn provider_icon_url(endpoint_base: &str, asset_id: &str) -> String {
    format!(
        "{}{}",
        endpoint_base.trim_end_matches('/'),
        provider_icon_path(asset_id)
    )
}

/// The asset id whose icon the request path `path` addresses, for a path of the form
/// [`provider_icon_path`] mints, and `None` for every other path.
///
/// The inverse of that minting, read segment by segment through the shared addressing module.
/// Nothing below the icon's own segment is this route: an icon is one document, not a path
/// space.
#[must_use]
pub fn provider_icon_asset_in_path(path: &str) -> Option<&str> {
    let (namespace, rest) = first_segment(path)?;
    if namespace != EMULATOR_PATH_NAMESPACE {
        return None;
    }
    let (plane, rest) = first_segment(rest)?;
    if plane != PROVIDER_ICON_PLANE_SEGMENT {
        return None;
    }
    let (asset, rest) = first_segment(rest)?;
    let asset_id = asset.strip_prefix(PROVIDER_ICON_ASSET_PREFIX)?;
    let (directory, rest) = first_segment(rest)?;
    let (file, below) = first_segment(rest)?;
    (!asset_id.is_empty()
        && directory == PROVIDER_ICON_DIRECTORY
        && file == PROVIDER_ICON_FILE_NAME
        && below == "/")
        .then_some(asset_id)
}

/// The catalog entry published under the asset `asset_id`, or `None` when no entry of the
/// published catalog is — so only an address this service actually published resolves to
/// anything.
#[must_use]
pub fn provider_published_under_asset(
    asset_id: &str,
) -> Option<&'static BuiltInApplicationProvider> {
    BUILT_IN_APPLICATION_PROVIDERS
        .iter()
        .find(|provider| provider.icon_asset_id() == asset_id)
}

/// The image served at the icon address of the asset `asset_id`, or `None` when no entry of
/// the published catalog publishes that asset, which is what the serving route answers
/// "nothing here" for.
///
/// The image itself is the one every service of this workspace that publishes a picture of a
/// record it holds no uploaded bytes for serves (`service_common::record_identicon`), derived
/// from the catalog entry's own id: the catalog needs no artwork file beside it, two entries
/// cannot share a picture, and nothing about the image depends on the request or the clock, so
/// an entry's address always serves that entry's image.
#[must_use]
pub fn provider_icon_image(asset_id: &str) -> Option<Vec<u8>> {
    let provider = provider_published_under_asset(asset_id)?;
    ::service_common::record_identicon::identicon_png(provider.id)
}

/// The asset id this emulator publishes the icon of the catalog entry `provider_id` under,
/// for an entry whose published asset id the recorded catalog does not name.
///
/// Derived from the entry's own id through the workspace's one mixing of a value a service
/// derives and then puts on the wire (`service_common::stable_hex_id`), so it is stable across
/// reads, restarts and builds, one asset per entry, and in the FORM a published asset id has
/// (16 hex digits). It is an OPAQUE id and nothing authenticates on it: WHO may fetch an icon
/// address is decided by the framework's own verification of the caller, ahead of the route
/// that answers there (`crate::service::provider_icon`).
#[must_use]
pub fn derived_icon_asset_id(provider_id: &str) -> String {
    ::service_common::stable_hex_id(&[provider_id])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bounds the model puts on the member the address is reported in:
    /// `DisplayData$IconUrl` is 1..768 characters matching `^(http|https)://.*$`
    /// (`smithy_query(query="shape",shape="IconUrl")`).
    const ICON_URL_MAX_CHARS: usize = 768;

    /// How many hex digits a published asset id carries.
    ///
    /// SOURCE: recorded behavior — every icon address the recorded catalog publishes carries a
    /// 16 hex-digit asset id (`app-d77638588eff9057`), whatever the entry.
    const ICON_ASSET_ID_HEX_DIGITS: usize = 16;

    /// A base of the form this emulator reports for itself, and one reached through a
    /// forwarding front end on another port: the authority is not this module's to choose, so
    /// the rows span the forms it is handed.
    const ENDPOINT_BASES: &[&str] = &[
        "https://emulator.invalid",
        "https://127.0.0.1:9297",
        "https://localhost:9297/",
    ];

    /// RULE: every entry of the published catalog publishes an icon, at the address this
    /// emulator answers it on, under an asset of the entry's own — and that address reads back
    /// as the asset it names and serves that entry's image.
    ///
    /// The rows are EVERY entry of the catalog, so the rule holds over the whole published set
    /// and not over one row of it: both id forms (`catalog/<Name>` and a service slug), entries
    /// whose published asset id the recorded catalog names and entries it does not.
    #[test]
    fn every_entry_publishes_an_icon_this_emulator_serves_at_its_own_address() {
        let mut asset_ids: Vec<String> = Vec::new();
        for provider in BUILT_IN_APPLICATION_PROVIDERS {
            let case = provider.id;
            let asset_id = provider.icon_asset_id();
            assert_eq!(
                asset_id.chars().count(),
                ICON_ASSET_ID_HEX_DIGITS,
                "case {case:?}: an asset id is {ICON_ASSET_ID_HEX_DIGITS} hex digits, got \
                 {asset_id:?}"
            );
            assert!(
                !asset_ids.contains(&asset_id),
                "case {case:?}: every entry is published under an asset of its own, got \
                 {asset_id:?} twice"
            );
            for base in ENDPOINT_BASES {
                let url = provider.icon_url(base);
                assert_eq!(
                    url,
                    format!(
                        "{}/_aws/sso-application-provider-icon/app-{asset_id}/icons/default.png",
                        base.trim_end_matches('/')
                    ),
                    "case {case:?} at {base:?}: expected the icon address on this emulator's \
                     own endpoint, got {url:?}"
                );
                assert!(
                    url.starts_with("https://")
                        && (1..=ICON_URL_MAX_CHARS).contains(&url.chars().count()),
                    "case {case:?} at {base:?}: an IconUrl is 1..{ICON_URL_MAX_CHARS} \
                     characters matching ^(http|https)://.*$, got {url:?}"
                );
                assert_eq!(
                    url,
                    provider.icon_url(base),
                    "case {case:?} at {base:?}: an entry's address is the same on every read"
                );
            }
            assert_eq!(
                provider_icon_asset_in_path(&provider_icon_path(&asset_id)),
                Some(asset_id.as_str()),
                "case {case:?}: the published path must read back as the asset it names"
            );
            assert_eq!(
                provider_published_under_asset(&asset_id).map(|entry| entry.id),
                Some(provider.id),
                "case {case:?}: the asset {asset_id:?} must resolve to the entry that \
                 publishes it"
            );
            assert!(
                provider_icon_image(&asset_id).is_some(),
                "case {case:?}: the address of asset {asset_id:?} must serve an image"
            );
            asset_ids.push(asset_id);
        }
        assert!(
            asset_ids.len() > 1,
            "the catalog must publish more than one icon for this rule to be observable, got {}",
            asset_ids.len()
        );
    }

    /// RULE: only a path of the published form, naming an asset the catalog publishes,
    /// addresses an icon at all.
    ///
    /// The rows differ along the part of the path that is wrong: the namespace, the plane, the
    /// asset prefix, the directory, the file, a path below the icon, an empty asset, and an
    /// asset id of the right form the catalog publishes no icon under.
    #[test]
    fn only_a_published_asset_address_resolves_to_an_icon() {
        let published = BUILT_IN_APPLICATION_PROVIDERS
            .first()
            .expect("the catalog holds entries")
            .icon_asset_id();
        let served = provider_icon_path(&published);
        for (case, path) in [
            ("another namespace", served.replacen("/_aws/", "/aws/", 1)),
            (
                "another plane",
                served.replacen(PROVIDER_ICON_PLANE_SEGMENT, "other-plane", 1),
            ),
            ("no asset prefix", served.replacen("app-", "", 1)),
            ("another directory", served.replacen("/icons/", "/images/", 1)),
            ("another file", served.replacen("default.png", "other.png", 1)),
            ("a path below the icon", format!("{served}/more")),
            ("an empty asset", provider_icon_path("")),
        ] {
            assert_eq!(
                provider_icon_asset_in_path(&path),
                None,
                "case {case:?}: {path:?} is not an address this service published"
            );
        }
        // A path of the right FORM whose asset the catalog publishes no icon under addresses
        // that asset, and that asset serves nothing.
        let unpublished = derived_icon_asset_id("no entry of the catalog has this id");
        let path = provider_icon_path(&unpublished);
        assert_eq!(
            provider_icon_asset_in_path(&path),
            Some(unpublished.as_str()),
            "case \"an unpublished asset\": the path names its asset, got {path:?}"
        );
        assert_eq!(
            provider_published_under_asset(&unpublished).map(|entry| entry.id),
            None,
            "case \"an unpublished asset\": no entry of the catalog publishes {unpublished:?}"
        );
        assert_eq!(
            provider_icon_image(&unpublished),
            None,
            "case \"an unpublished asset\": no entry publishes {unpublished:?}, so nothing is \
             served there"
        );
    }

    /// RULE: the asset id of an entry whose published id the recorded catalog does not name is
    /// derived from that entry's own id — the same one on every call, a different one per
    /// entry, in the form a published asset id has.
    ///
    /// The rows differ along the form of the entry id: both catalog id forms, two ids differing
    /// in one character, and the empty id (which no entry has, so the derivation must still be
    /// total).
    #[test]
    fn a_derived_asset_id_is_the_entrys_own_and_has_the_published_form() {
        let mut derived: Vec<String> = Vec::new();
        for provider_id in [
            "catalog/DuoNetworkGateway",
            "catalog/DuoNetworkGatewaz",
            "glue",
            "custom",
            "",
        ] {
            let asset_id = derived_icon_asset_id(provider_id);
            assert_eq!(
                asset_id.chars().count(),
                ICON_ASSET_ID_HEX_DIGITS,
                "case {provider_id:?}: expected {ICON_ASSET_ID_HEX_DIGITS} hex digits, got \
                 {asset_id:?}"
            );
            assert!(
                asset_id
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
                "case {provider_id:?}: a published asset id is lowercase hex, got {asset_id:?}"
            );
            assert_eq!(
                asset_id,
                derived_icon_asset_id(provider_id),
                "case {provider_id:?}: the same entry derives the same asset id"
            );
            assert!(
                !derived.contains(&asset_id),
                "case {provider_id:?}: every entry derives an asset id of its own, got \
                 {asset_id:?} twice"
            );
            derived.push(asset_id);
        }
    }
}
