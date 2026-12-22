// SPDX-License-Identifier: CC0-1.0

//! The portal ICON of an application-provider catalog entry: the address the published catalog
//! reports it at.
//!
//! `DisplayData$IconUrl` is "a URL that points to an icon that represents the application
//! provider" — not a label, but the absolute address of a published ASSET of the catalog, which a
//! portal fetches to render the provider's tile. The published catalog is a catalog of
//! applications a portal SHOWS, so every entry of it publishes an icon, each under an asset id of
//! its own ([`crate::state::BuiltInApplicationProvider::icon_asset_id`]): the asset segment is the
//! only part of one address that differs from another's.
//!
//! WHERE that address points is the rule this module exists for. The icons of the catalog are
//! assets of the CATALOG, published by the service that owns it on its own static asset host, so
//! the address is composed from that host and the entry's own asset and from NOTHING of the
//! request that read the entry ([`provider_icon_url`]). Two consequences, and they are the reason
//! the composition lives here rather than in a handler:
//!
//! * one catalog entry publishes ONE address — the same one to every caller, in every Region, on
//!   every read and on every run — so a client that stores, renders, de-duplicates or diffs the
//!   provider catalog by its display data compares two reads of it and finds them equal;
//! * the address names the asset the catalog publishes, so it is a property OF the catalog entry
//!   rather than of whatever endpoint, listener or front end a read happened to arrive at.
//!
//! No absolute address is stored per entry: everything but the asset segment is fixed text, and
//! the asset is the entry's own ([`crate::state::BuiltInApplicationProvider::icon_asset_id`]), so
//! the two provider reads compose one address for one entry through this one function.

/// The host the published catalog serves its entries' portal icons from — the fixed authority of
/// every icon address the catalog publishes.
///
/// SOURCE: recorded behavior — the model constrains only the member's syntax (`IconUrl` is
/// `@length 1..768` matching `^(http|https)://.*$`:
/// `smithy_query(query="shape",shape="IconUrl")`), so WHERE the icons live is the service's own
/// published data: every recorded catalog entry's icon address carries this host.
const PROVIDER_ICON_ASSET_HOST: &str = "static.global.sso.amazonaws.com";

/// The first part of the asset segment of an icon address: this prefix followed by the
/// catalog entry's own asset id, which is the only part of the address that differs between
/// two entries.
const PROVIDER_ICON_ASSET_PREFIX: &str = "app-";

/// The collection segment under an asset: the icons that asset publishes.
const PROVIDER_ICON_DIRECTORY: &str = "icons";

/// WHICH icon of the asset is published: the asset publishes one icon, so it is the default
/// image OF that asset rather than a file named per provider.
const PROVIDER_ICON_FILE_NAME: &str = "default.png";

/// `DisplayData$IconUrl` for the catalog entry whose icon asset id is `asset_id`: the address the
/// published catalog serves that asset's icon at.
///
/// Everything but the asset segment is fixed text, so two entries differ in that segment alone and
/// one entry publishes the same address on every read — nothing of the request reaches it.
#[must_use]
pub fn provider_icon_url(asset_id: &str) -> String {
    format!(
        "https://{PROVIDER_ICON_ASSET_HOST}/{PROVIDER_ICON_ASSET_PREFIX}{asset_id}/\
         {PROVIDER_ICON_DIRECTORY}/{PROVIDER_ICON_FILE_NAME}"
    )
}

/// The asset id this emulator publishes the icon of the catalog entry `provider_id` under,
/// for an entry whose published asset id the recorded catalog does not name.
///
/// Derived from the entry's own id through the workspace's one mixing of a value a service
/// derives and then puts on the wire (`service_common::stable_hex_id`), so it is stable across
/// reads, restarts and builds, one asset per entry, and in the FORM a published asset id has
/// (16 hex digits). It is an OPAQUE id: nothing authenticates on it and no byte of this emulator
/// is served under it.
#[must_use]
pub fn derived_icon_asset_id(provider_id: &str) -> String {
    ::service_common::stable_hex_id(&[provider_id])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::BUILT_IN_APPLICATION_PROVIDERS;

    /// The bounds the model puts on the member the address is reported in:
    /// `DisplayData$IconUrl` is 1..768 characters matching `^(http|https)://.*$`
    /// (`smithy_query(query="shape",shape="IconUrl")`).
    const ICON_URL_MAX_CHARS: usize = 768;

    /// How many hex digits a published asset id carries.
    ///
    /// SOURCE: recorded behavior — every icon address the recorded catalog publishes carries a
    /// 16 hex-digit asset id (`app-d77638588eff9057`), whatever the entry.
    const ICON_ASSET_ID_HEX_DIGITS: usize = 16;

    /// RULE: every entry of the published catalog publishes an icon, at the address the catalog
    /// publishes that entry's own asset's icon at — fixed text around the entry's asset, and
    /// nothing of any request.
    ///
    /// The rows are EVERY entry of the catalog, so the rule holds over the whole published set
    /// and not over one row of it: both id forms (`catalog/<Name>` and a service slug), entries
    /// whose published asset id the recorded catalog names and entries it does not.
    #[test]
    fn every_entry_publishes_the_icon_of_its_own_catalog_asset() {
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
            let url = provider.icon_url();
            assert_eq!(
                url,
                format!("https://static.global.sso.amazonaws.com/app-{asset_id}/icons/default.png"),
                "case {case:?}: expected the catalog's published address of the entry's own \
                 asset, got {url:?}"
            );
            assert!(
                url.starts_with("https://")
                    && (1..=ICON_URL_MAX_CHARS).contains(&url.chars().count()),
                "case {case:?}: an IconUrl is 1..{ICON_URL_MAX_CHARS} characters matching \
                 ^(http|https)://.*$, got {url:?}"
            );
            assert_eq!(
                url,
                provider.icon_url(),
                "case {case:?}: an entry's address is the same on every read"
            );
            asset_ids.push(asset_id);
        }
        assert!(
            asset_ids.len() > 1,
            "the catalog must publish more than one icon for this rule to be observable, got {}",
            asset_ids.len()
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
