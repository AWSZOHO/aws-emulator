// SPDX-License-Identifier: CC0-1.0

//! The refusal `StartSnapshot` answers a `VolumeSize` that UNDERCUTS ITS PARENT'S with,
//! driven over the same wire the sibling suites use (the shared harness in
//! [`super::snapshot_block_loop`]).
//!
//! RULE: a `VolumeSize` the service rejects is refused with the modelled
//! `ValidationException` (HTTP 400) carrying the `INVALID_VOLUME_SIZE` reason
//! (`smithy_query(query="operation",operation="StartSnapshot")` and
//! `smithy_query(query="shape",shape="com.amazonaws.ebs#ValidationExceptionReason")`), and the
//! SENTENCE it carries states WHICH condition the size failed, because the two conditions are
//! answered differently by a caller:
//!
//! * a size that is no admissible volume at all — past the documented maximum, which
//!   `StartSnapshotRequest$VolumeSize` states as "The maximum size is 65536 GiB (64 TiB)"
//!   (`smithy_query(query="shape",shape="com.amazonaws.ebs#StartSnapshotRequest")`) — is
//!   refused with the sentence that names only the rejected value;
//! * a size that is admissible on its own and only addresses less than the volume of the
//!   `ParentSnapshotId` the new snapshot starts from (`ParentSnapshotId` is "the ID of the
//!   parent snapshot", whose blocks the child begins life holding) is refused with the
//!   sentence that states it is smaller than the parent snapshot's volume — the only variable
//!   part being the `VolumeSize` the request carried.
//!
//! A client that matches on the sentence can therefore tell a size it must change outright
//! from one it can re-request at the parent's size, and the two sentences are asserted to
//! differ for the same rejected value.
//!
//! The rows differ along the parent's volume, what the parent holds (a block at its last
//! addressable index, several blocks, nothing at all), how far the child's requested volume
//! falls below the parent's, and along sizes that are accepted (at and above the parent's) —
//! so no row is the specification.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::declared_block_inputs::{
    assert_validation, invalid_volume_size_message, volume_size_below_parent_message,
};
use crate::snapshot_block_loop::{member, router, start_snapshot, write_snapshot};

/// The reason every refused `VolumeSize` carries.
const INVALID_VOLUME_SIZE: &str = "INVALID_VOLUME_SIZE";

/// The largest volume `StartSnapshotRequest$VolumeSize` documents: "The maximum size is
/// `65536` GiB (64 TiB)".
const MAX_VOLUME_SIZE_GIB: i64 = 65_536;

/// One row of the lineage table: the case, the parent's volume in GiB, the `(block index, byte
/// seed)` pairs the parent holds, the child volumes that undercut it and the child volumes it
/// accepts.
type Lineage = (
    &'static str,
    i64,
    &'static [(i32, u8)],
    &'static [i64],
    &'static [i64],
);

/// `StartSnapshot` of a child of `parent` asking for `volume_size` GiB.
async fn start_child(
    router: &MultiServiceRouter,
    parent: &str,
    volume_size: i64,
) -> crate::snapshot_block_loop::Reply {
    start_snapshot(
        router,
        &json!({ "VolumeSize": volume_size, "ParentSnapshotId": parent }),
    )
    .await
}

/// THE RULE: a child below its parent's volume is refused in the sentence that names the
/// parent's volume as what it undercuts, while a size past the documented maximum keeps the
/// sentence that names only the rejected value — and a child at or above the parent's volume
/// is created.
#[tokio::test]
async fn a_child_below_its_parents_volume_is_refused_in_its_own_words() {
    let router = router();

    let lineages: &[Lineage] = &[
        (
            "a 2 GiB parent holding its first block",
            2,
            &[(0, 1)],
            &[1],
            &[2, 3],
        ),
        (
            "a 4 GiB parent holding the last block its volume addresses",
            4,
            &[(8191, 2)],
            &[1, 2, 3],
            &[4, 5, 64],
        ),
        (
            "a 9 GiB parent holding several blocks",
            9,
            &[(0, 3), (2048, 4), (18431, 5)],
            &[1, 8],
            &[9, 10],
        ),
        (
            "a 3 GiB parent holding no block at all",
            3,
            &[],
            &[1, 2],
            &[3, 4],
        ),
    ];

    for (case, parent_volume_size, parent_blocks, refused, accepted) in lineages {
        let parent = write_snapshot(&router, case, *parent_volume_size, parent_blocks).await;

        for child_volume_size in *refused {
            let case = format!("{case}, a child asking for {child_volume_size} GiB");
            let reply = start_child(&router, &parent, *child_volume_size).await;
            assert_validation(
                &case,
                &reply,
                INVALID_VOLUME_SIZE,
                &volume_size_below_parent_message(*child_volume_size),
            );
            // The two conditions are told apart by the sentence, so the one a parent-undercut
            // earns is NOT the sentence a size the service rejects outright earns.
            assert_ne!(
                member(&reply, "Message"),
                invalid_volume_size_message(*child_volume_size),
                "case {case:?}: a size that only undercuts its parent must not be refused in \
                 the words of a size that is no admissible volume at all, got {}",
                reply.json()
            );
            assert!(
                reply.json().get("SnapshotId").is_none(),
                "case {case:?}: a refused StartSnapshot must mint no snapshot, got {}",
                reply.json()
            );
        }

        for child_volume_size in *accepted {
            let case = format!("{case}, a child asking for {child_volume_size} GiB");
            let reply = start_child(&router, &parent, *child_volume_size).await;
            assert_eq!(
                reply.status,
                201,
                "case {case:?}: a child at least as large as its parent must answer 201, got {} \
                 with body {}",
                reply.status,
                String::from_utf8_lossy(&reply.body)
            );
            assert_eq!(
                reply.json().get("VolumeSize").and_then(serde_json::Value::as_i64),
                Some(*child_volume_size),
                "case {case:?}: the child must report the volume it was started with, got {}",
                reply.json()
            );
        }
    }
}

/// THE OTHER HALF of the rule: a size that is no admissible volume at all keeps the sentence
/// that names only the rejected value, whether or not the request names a parent — the
/// absolute bound is judged before any parent is resolved, so naming a parent does not turn
/// that refusal into the parent-undercut one.
///
/// The rows differ along how far past the documented maximum the size is and along whether the
/// request carries a `ParentSnapshotId` at all.
#[tokio::test]
async fn a_volume_past_the_documented_maximum_keeps_the_outright_refusal() {
    let router = router();
    let parent = write_snapshot(&router, "the parent fixture", 2, &[(0, 9)]).await;

    // One past the documented maximum, far past it, and the largest value the wire carries.
    let refused: &[i64] = &[
        MAX_VOLUME_SIZE_GIB + 1,
        MAX_VOLUME_SIZE_GIB * 4,
        i64::from(i32::MAX),
    ];

    for volume_size in refused {
        for names_parent in [false, true] {
            let case = format!(
                "VolumeSize {volume_size}{}",
                if names_parent {
                    " beside a ParentSnapshotId"
                } else {
                    " with no parent"
                }
            );
            let reply = if names_parent {
                start_child(&router, &parent, *volume_size).await
            } else {
                start_snapshot(&router, &json!({ "VolumeSize": volume_size })).await
            };
            assert_validation(
                &case,
                &reply,
                INVALID_VOLUME_SIZE,
                &invalid_volume_size_message(*volume_size),
            );
            assert_ne!(
                member(&reply, "Message"),
                volume_size_below_parent_message(*volume_size),
                "case {case:?}: a size that is no admissible volume at all must not be refused \
                 in the words of one that merely undercuts its parent, got {}",
                reply.json()
            );
        }
    }

    // The documented maximum itself is accepted, so the refusal is about being past it — and
    // it is at least as large as the parent, so it is no parent-undercut either.
    let accepted = start_child(&router, &parent, MAX_VOLUME_SIZE_GIB).await;
    assert_eq!(
        accepted.status,
        201,
        "case \"the documented maximum as a child\": StartSnapshot must answer 201, got {} with \
         body {}",
        accepted.status,
        String::from_utf8_lossy(&accepted.body)
    );
}
