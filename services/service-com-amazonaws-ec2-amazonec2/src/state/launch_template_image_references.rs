// SPDX-License-Identifier: CC0-1.0

//! The IMAGE an `ImageId` a LAUNCH TEMPLATE WRITE stores may name.
//!
//! "The ID of the AMI. Alternatively, you can specify a Systems Manager parameter, using one
//! of the following formats. The Systems Manager parameter will resolve to an AMI ID on
//! launch" (`RequestLaunchTemplateData$ImageId`): the member carries EITHER an AMI id or a
//! reference to a parameter that holds one, so a value that is neither names no image any
//! launch from the template could ever run, and the write is refused rather than stored.
//!
//! The refusal is EC2's own for a value it cannot read as an AMI id — HTTP 400
//! `InvalidAMIID.Malformed` — in the sentence a launch-template write was recorded answering
//! it with, which states the two forms an AMI id is printed in
//! ([`invalid_launch_template_image_id`]). What "cannot read" means is the reading every reader
//! of ONE image in this service takes ([`image_id_is_readable`]): the printed form PLUS the
//! decode EC2 makes of a long-form id, so a long-form value whose identifier this service never
//! issued is no AMI id at all — the same answer `CreateStoreImageTask`, `DeregisterImage` and
//! `GetImageAncestry` are each recorded giving such a value. Whether an AMI of a READABLE id
//! EXISTS is not asked: that is resolved at launch, where "the Systems Manager parameter will
//! resolve to an AMI ID on launch" puts every other reading of this member, so a template may
//! be built before the image it names is registered.
//!
//! Both writers read it — `CreateLaunchTemplate` and `CreateLaunchTemplateVersion` — so the
//! two cannot judge one launch parameter differently, the same way the findings they report
//! and the `resolve:ssm:` reference they resolve are read once
//! ([`super::launch_template_warnings`], [`super::ssm_image_aliases`]).
//!
//! And the READERS of those stored references ask one question of a stored template — WHICH
//! images its versions name, and how far back from its newest version each one first appears
//! ([`launch_template_image_distances`]) — so the describes that report a template as
//! referencing an image cannot drift on what a version DEPTH means.

use std::collections::BTreeMap;

use crate::scaffolded::Scaffolded;

use super::{
    echoed_resource_id, image_id_is_readable, ssm_image_alias_parameter,
    ComAmazonawsEc2Amazonec2State, LaunchTemplateRecord, INVALID_AMI_ID_MALFORMED,
};

/// For one stored launch template, how far back from its NEWEST version each image id its
/// versions name first appears: `0` for the newest version, `1` for the version before it, and
/// so on.
///
/// The ONE reading of "which images does this template reference, and how deep", so every
/// reader that asks it over a DEPTH — "the number of launch template versions to check,
/// starting from the most recent version" (`ResourceTypeOption$OptionName`, and the
/// `version-depth` option of an AMI usage report's scope) — compares against the same
/// distance: a template references an image within a depth when the image first appears inside
/// it. Two versions within that depth naming one image are ONE reference of that template,
/// which is what the FIRST appearance answers. The store keys versions by their number, so the
/// reverse iteration order IS newest first.
pub fn launch_template_image_distances(record: &LaunchTemplateRecord) -> BTreeMap<&str, usize> {
    let mut nearest: BTreeMap<&str, usize> = BTreeMap::new();
    for (distance, version) in record.versions.values().rev().enumerate() {
        if let Some(image_id) = version.data.image_id.as_deref() {
            nearest.entry(image_id).or_insert(distance);
        }
    }
    nearest
}

/// Refuse an `ImageId` a launch-template write cannot read as an AMI id: HTTP 400
/// `InvalidAMIID.Malformed`, `The image ID '<the value sent>' is not valid. The expected
/// format is ami-xxxxxxxx or ami-xxxxxxxxxxxxxxxxx.`
///
/// The fixed text is the recorded sentence of this refusal, which names the two printed forms
/// of an AMI id; the one variable part is the value the REQUEST sent, bounded the way every
/// echoed id of this crate is ([`echoed_resource_id`]). Kept beside the other
/// `InvalidAMIID.Malformed` wordings this crate answers
/// ([`super::invalid_ami_id_malformed`] for the readers of one stored image,
/// [`super::invalid_ami_id_malformed_expecting_ami`] for the launch path) rather than
/// replacing one of them, because which sentence a validator answers is a fact of that
/// validator's own recorded refusal.
pub fn invalid_launch_template_image_id<E>(image_id: &str) -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_AMI_ID_MALFORMED,
        400,
        format!(
            "The image ID '{}' is not valid. The expected format is ami-xxxxxxxx or \
             ami-xxxxxxxxxxxxxxxxx.",
            echoed_resource_id(image_id)
        ),
    )
}

/// Screen the `ImageId` the launch parameters of a launch-template write carry.
///
/// A value carrying TEXT has to be something this service can READ as an image reference:
/// either an AMI id ([`image_id_is_readable`] — the two published printed forms the refusal's
/// sentence names, plus the decode of the long form, so a long-form value whose identifier this
/// service never issued is refused the way every reader of one image refuses it) or a Systems
/// Manager parameter reference ([`ssm_image_alias_parameter`], whose forms the service that OWNS
/// parameters reads); anything else is refused ([`invalid_launch_template_image_id`]) and
/// nothing is stored.
///
/// A value with NO text, and an absent member, name no image at all: that is a set of launch
/// parameters which says nothing about an image rather than one naming an image that cannot
/// exist, which is the reading every other resolution of these parameters takes of a field
/// carrying no text ([`super::launch_template_parameters`]).
pub fn screen_launch_template_image_id<E>(
    store: &ComAmazonawsEc2Amazonec2State,
    image_id: Option<&str>,
) -> Result<(), Scaffolded<E>> {
    let Some(image_id) = image_id.filter(|value| !value.is_empty()) else {
        return Ok(());
    };
    if ssm_image_alias_parameter(image_id).is_some() || image_id_is_readable(store, image_id) {
        return Ok(());
    }
    Err(invalid_launch_template_image_id(image_id))
}
