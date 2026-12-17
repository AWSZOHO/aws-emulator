// SPDX-License-Identifier: CC0-1.0

//! Whether `DescribeReleaseLabel`'s `AvailableOSReleases` covers the WHOLE history of the
//! Amazon Linux generation the requested Amazon EMR release is built on, end to end over
//! the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.DescribeReleaseLabel` and an `awsJson1_1` body — through
//! the harness `tests/all/supported_instance_types.rs` owns, and reads the answer through
//! the reader `tests/all/release_inventory_lookups.rs` owns, over the releases
//! `tests/all/amazon_linux_release_generations.rs` owns, so this suite keeps no second copy
//! of any of them.
//!
//! THE RULE under test: `AvailableOSReleases` is "the list of available Amazon Linux release
//! versions for an Amazon EMR release"
//! (`DescribeReleaseLabelOutput$AvailableOSReleases` doc), so it carries the releases the
//! generation that Amazon EMR release is built on has published ACROSS that generation's
//! history — not only the ones of its newest and its oldest stretches. A catalog that skips
//! a stretch of the generation names, in every slot below that stretch, a release published
//! much earlier than the one the service reports there, so a client that walks the answer to
//! a fixed offset pins the wrong Amazon Linux release.
//!
//! What this suite does NOT repeat: which releases are offered and which generation each
//! label belongs to (`amazon_linux_release_generations.rs`, whose table carries one row per
//! stretch), the newest-first ordering (`release_inventory_lookups.rs`) and the equality of
//! the answers two releases of one generation get (`release_catalog_reserved_pagination.rs`).
//! What it adds is the COVERAGE of the generation's history, which a membership table cannot
//! state: a hole anywhere between the oldest and the newest offered release.

use crate::amazon_linux_release_generations::AMAZON_LINUX_2_RELEASES;
use crate::release_inventory_lookups::os_releases;
use crate::step_and_cluster_read_projections::release_quarter;
use crate::supported_instance_types::Emr;

/// THE RULE where a skipped stretch shows as a hole: Amazon Linux 2 publishes a release
/// every few weeks, so between the oldest and the newest release the answer offers there is
/// no quarter of the generation's history without one. A catalog missing a block of
/// published releases leaves such a hole, and every slot below the hole then names a release
/// from an earlier stretch than the one the service reports there.
///
/// The claim is asserted for the Amazon Linux 2 generation, the one every Amazon EMR release
/// of the 5.30.0-through-6.x lines is built on, over the releases of it the sibling suite
/// names.
#[tokio::test]
async fn the_amazon_linux_2_catalog_leaves_no_quarter_of_its_history_out() {
    let emr = Emr::new();
    for release in AMAZON_LINUX_2_RELEASES {
        let offered = os_releases(&emr, release).await;
        let quarters: Vec<u32> = offered
            .iter()
            .map(|label| release_quarter(release, label))
            .collect();
        let (Some(newest), Some(oldest)) = (quarters.first(), quarters.last()) else {
            panic!("case {release:?}: expected the generation's releases, got {offered:?}");
        };
        assert!(
            newest > oldest,
            "case {release:?}: expected a catalog spanning several quarters, got {offered:?}"
        );
        for quarter in *oldest..=*newest {
            assert!(
                quarters.contains(&quarter),
                "case {release:?}: expected a release of quarter {} Q{} among the {} offered \
                 releases, got {offered:?}",
                quarter / 4,
                quarter % 4 + 1,
                offered.len()
            );
        }
    }
}
