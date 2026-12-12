// SPDX-License-Identifier: CC0-1.0

//! Tests that the base-image pedigree a build REPORTS is a pin a later build can reuse,
//! driven over the same router the emulator boots.
//!
//! RULE: `baseImageVersion` is "The specific version of the base MicroVM image to use"
//! (`smithy_query(query="operation",operation="CreateMicrovmImage")`), optional on the
//! request, so a build that pins none records the release the base image it NAMED
//! publishes when its version record is written — for an AWS-managed base image, the
//! release shipped by the newest generation that base image's catalogue entry had
//! published by then (`state::resolve_base_image_version`) — and a build that pins one
//! records exactly what it pinned. Both halves together are what makes a rebuild
//! reproducible: the label a client reads off a build names a release of the base image
//! that build sits on, so feeding it straight back as the pin of a later build places that
//! build on the same base-image line, and feeding back the release of an OLDER generation
//! places it on that older line instead.
//!
//! The releases this suite expects are derived from the generations a client DISCOVERS over
//! the wire (`ListManagedMicrovmImageVersions`) through the counter rule
//! `managed_base_image_release_label` states, never read back off the label the create
//! answered with or off the catalogue table the resolution reads, and the rows span every
//! release the catalogue publishes for each base image rather than one. The wire harness
//! (`emulator`, `call`, `image_body`, …) is the one `microvm_lifecycle` owns, the
//! version-record readers are `base_image_release_as_of`'s and the catalogue reader, the
//! release rule and the create are `managed_base_image_release_label`'s, so none of them is
//! written twice.

use serde_json::json;
use service_com_amazonaws_lambdamicrovms_lambdamicrovms::state::{
    managed_base_image_arn, FIRST_IMAGE_VERSION, MANAGED_BASE_IMAGE_IDS,
};

use crate::base_image_release_as_of::{get_version, listed_pedigrees};
use crate::managed_base_image_release_label::{
    create_image, discovered_generations, release_of_generation,
};
use crate::microvm_lifecycle::{emulator, REGION};

/// RULE: the release an unpinned build records is the one the newest generation the
/// catalogue publishes for the base image NAMED ships, and a build that pins a release
/// records that release — so the label a client reads off one build, pinned on the next,
/// reproduces the same base-image line, and the release of an older generation reproduces
/// that older line, each reported identically by the create, the single-version read and
/// the version listing.
#[tokio::test]
async fn the_release_a_build_reports_pins_the_same_base_image_line_on_a_rebuild() {
    let router = emulator();

    for image_id in MANAGED_BASE_IMAGE_IDS {
        let base_image_arn = managed_base_image_arn(REGION, image_id);
        let discovered = discovered_generations(&router, image_id, image_id).await;
        assert!(
            !discovered.is_empty(),
            "case {image_id:?}: the catalogue listing serves a generation of this base image"
        );
        // The release every discovered generation ships, newest first: the rows this suite
        // pins a rebuild with.
        let published: Vec<String> = discovered
            .iter()
            .map(|generation| release_of_generation(generation))
            .collect();

        // A build that pins nothing is placed on the release the newest DISCOVERED
        // generation ships, which is the label a client takes away to pin a rebuild with.
        let unpinned = create_image(
            &router,
            &format!("rebuild-pin-{image_id}-unpinned"),
            json!({"baseImageArn": base_image_arn}),
        )
        .await;
        let reported = unpinned["baseImageVersion"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {image_id:?}: the unpinned create records a pedigree, got {unpinned}")
            })
            .to_string();
        assert_eq!(
            reported,
            published[0],
            "case {image_id:?}: expected the unpinned build on the release generation {:?} \
             ships, {:?}, got {reported:?}",
            discovered[0],
            published[0]
        );

        // Rows: every release the catalogue publishes for this base image, fed back as the
        // pin of a rebuild — newest first, so the first row is the reproducible rebuild of
        // the unpinned build above and each later row reproduces an older base-image line.
        for (index, release) in published.iter().enumerate() {
            let case = format!("{image_id}: a rebuild pinning the published release {release}");
            let rebuilt = create_image(
                &router,
                &format!("rebuild-pin-{image_id}-{index}"),
                json!({"baseImageArn": base_image_arn, "baseImageVersion": release}),
            )
            .await;
            let recorded = rebuilt["baseImageVersion"].as_str();
            assert_eq!(
                recorded,
                Some(release.as_str()),
                "case {case:?}: expected the rebuild to record the release it pinned, got \
                 {recorded:?}"
            );
            let image_arn = rebuilt["imageArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: the create answers an ARN, got {rebuilt}"))
                .to_string();

            let (status, read) = get_version(&router, &image_arn, FIRST_IMAGE_VERSION).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the single-version read got {status} {read}"
            );
            assert_eq!(
                read["baseImageVersion"].as_str(),
                Some(release.as_str()),
                "case {case:?}: expected the version read to report {release:?}, got {read}"
            );

            let listed = listed_pedigrees(&router, &image_arn, &case).await;
            assert_eq!(
                listed,
                vec![(FIRST_IMAGE_VERSION.to_string(), release.clone())],
                "case {case:?}: expected the version listing to report {release:?} on the one \
                 version this image holds, got {listed:?}"
            );

            // The newest release is exactly what the unpinned build reported, so a client
            // that pins what it read reproduces that build's base-image line; an older
            // generation's release is a DIFFERENT line, so the member names the base image's
            // release rather than one value every build gets.
            match index {
                0 => assert_eq!(
                    release, &reported,
                    "case {case:?}: expected the newest release to be the one the unpinned \
                     build reported, {reported:?}"
                ),
                _ => assert_ne!(
                    release, &reported,
                    "case {case:?}: expected an older generation's release to differ from the \
                     unpinned build's {reported:?}"
                ),
            }
        }
    }
}
