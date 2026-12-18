// SPDX-License-Identifier: CC0-1.0

//! The Region scope of a named AMI: the ONE reading of "is this image one of the Region this
//! request was signed for".
//!
//! Split out of the [`crate::state`] module root so this one concern is a file of its own,
//! and re-exported from it, so a handler and the image-id resolvers beside it reach it as
//! `crate::state::image_in_region` like every other primitive there — the arrangement
//! [`super::instance_region_scope`] has for an instance.

use crate::ops::types::Image;

use super::ComAmazonawsEc2Amazonec2State;

/// The stored AMI `image_id` names IN `region`, or `None` when this store holds no image of
/// that id there.
///
/// EC2 is a regional service reached through a regional endpoint, and an AMI is a resource of
/// ONE Region: an image created in another Region is invisible through this endpoint, and an
/// id naming one names no image at all — as absent as an id no image ever carried, so a
/// resolver answers it with the sentence that operation words an ABSENT image with. Copying or
/// distributing an AMI into another Region produces a SEPARATE image with an id of its own, so
/// the two ids resolve one Region each.
///
/// The Region an image belongs to is the one the request that created it was signed for, kept
/// beside the image under its own id
/// ([`ComAmazonawsEc2Amazonec2State::image_regions`]). An image with no entry there is one
/// AMAZON publishes rather than one a request created: "the images available to you include
/// public images" (`DescribeImages`) is a catalog Amazon publishes in every Region, so this
/// store's copy of it resolves through every Region's endpoint.
///
/// The ONE place that scope is applied to a named image: every resolver of an AMI id in this
/// crate goes through it, so no operation can resolve an AMI id without stating the Region it
/// was asked in, and none re-spells the scope.
///
/// A LOOKUP and a comparison, and nothing else: the id is a key the maps are asked for, never
/// indexed, sliced or unwrapped, so no request value can panic this reading.
pub fn image_in_region<'store>(
    store: &'store ComAmazonawsEc2Amazonec2State,
    region: &str,
    image_id: &str,
) -> Option<&'store Image> {
    store
        .images
        .get(image_id)
        .filter(|_| image_id_is_held_by_region(store, region, image_id))
}

/// Whether the Region `region` holds the AMI `image_id` names — the comparison
/// [`image_in_region`] makes, asked on its own by a reader that already has the image.
///
/// Says nothing about whether an image is STORED under that id: an id this store holds no
/// image for is held by no Region, and the readers answer that case themselves.
pub fn image_id_is_held_by_region(
    store: &ComAmazonawsEc2Amazonec2State,
    region: &str,
    image_id: &str,
) -> bool {
    match store.image_regions.get(image_id) {
        Some(held_by) => held_by == region,
        // The published catalog, which Amazon publishes in every Region (see
        // [`image_in_region`]).
        None => true,
    }
}

/// Refuse an `ImageId` a call means to LAUNCH from that this store holds an image for in
/// ANOTHER Region: HTTP 400 `InvalidAMIID.NotFound`, in the sentence every reader of one AMI
/// id in this crate words that code with ([`super::invalid_ami_id_not_found`]).
///
/// An AMI is a resource of ONE Region, so an id another Region's image carries names no image
/// a launch in this Region could run — "the image id '[<id>]' does not exist" is what an
/// endpoint answers for it, and a client that cannot tell a Region mix-up from a started launch
/// goes on polling for an instance that can never come up.
///
/// Only an id this store KNOWS belongs elsewhere: an id it holds no image for at all is
/// something else — an AMI of another account, which this emulator holds no record of and
/// which a launch is served from (see the module docs of `super::launched_root_volumes`) —
/// so nothing about that case changes here.
pub fn require_image_not_of_another_region<E>(
    store: &ComAmazonawsEc2Amazonec2State,
    region: &str,
    image_id: &str,
) -> Result<(), crate::scaffolded::Scaffolded<E>> {
    if store.images.contains_key(image_id) && !image_id_is_held_by_region(store, region, image_id) {
        return Err(super::invalid_ami_id_not_found(image_id));
    }
    Ok(())
}
