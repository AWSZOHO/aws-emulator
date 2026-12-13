// SPDX-License-Identifier: CC0-1.0

//! The operating system inside a managed node's GUEST, as the node reports it:
//! `InstanceInformation$PlatformName` ("the name of the operating system platform running on
//! your managed node") and `$PlatformVersion` ("the version of the OS platform running on
//! your managed node").
//!
//! # Where the pair comes from
//!
//! The agent reads both from inside the guest, out of the operating system's OWN release
//! metadata — the `NAME` and `VERSION_ID` of the os-release file on a Linux node, the edition
//! and NT version on a Windows one. That file is published into the guest by the service that
//! owns the machine, off the one catalog of it this workspace holds
//! ([`::service_common::guest_os_release`]), so what a program inside the guest reads and what
//! this service reports for the node cannot disagree: this module only chooses WHICH of the
//! two forms a node is on and names the two members the model carries.
//!
//! An image whose name names no family has NEITHER member, and a family whose release the name
//! does not spell reports the name alone: a member nothing can be read for is left unset rather
//! than invented, which is how a node that has reported nothing for a member is served
//! ([`super::ManagedNodeRecord::to_instance_information`]).

use ::service_common::guest_os_release::{linux_os_release, windows_release};

/// What the guest of a node runs, as the node reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestPlatform {
    /// `InstanceInformation$PlatformName`: the `NAME` the operating system's own release
    /// metadata carries.
    pub name: String,
    /// `InstanceInformation$PlatformVersion`: the release that metadata carries, or `None`
    /// for an image whose name spells no release of its family.
    pub version: Option<String>,
}

/// What the guest of a node launched from the image named `image_name` runs, on a node whose
/// `PlatformType` is `platform_type` — or `None` for an image whose name names no family the
/// shared catalog holds, which includes every image published under no name at all.
///
/// A Windows node's platform is read off the Windows Server release its image names and every
/// other node's off its Linux family, because the two name their releases in their own forms;
/// which of the two a node is on is Amazon EC2's own `Image$Platform` as this service already
/// reads it ([`super::node_registration`]).
#[must_use]
pub fn guest_platform(platform_type: &str, image_name: Option<&str>) -> Option<GuestPlatform> {
    let image_name = image_name?;
    let release = if platform_type == super::node_registration::PLATFORM_TYPE_WINDOWS {
        windows_release(image_name)
    } else {
        linux_os_release(image_name)
    }?;
    Some(GuestPlatform {
        name: release.name,
        version: release.version_id,
    })
}
