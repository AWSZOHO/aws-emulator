// SPDX-License-Identifier: CC0-1.0

//! `ListChangedBlocks` over two snapshots whose volumes DIFFER, in both directions, driven
//! over the same wire the sibling suites use (the shared harness in
//! [`super::snapshot_block_loop`]).
//!
//! RULE 1 — THE DIFF IS SYMMETRIC IN ITS TWO SIDES: the reported set is every index at which
//! the two snapshots do not hold the same bytes, and each `ChangedBlock` carries a side's
//! token exactly where that side holds the index — `FirstBlockToken` "is absent if the first
//! snapshot does not have the changed block that is on the second snapshot"
//! (`smithy_query(query="doc",shape="com.amazonaws.ebs#ChangedBlock",member="FirstBlockToken")`),
//! so either token may be absent. Swapping `FirstSnapshotId` and `SecondSnapshotId` therefore
//! reports the SAME indexes with the two tokens swapped, which is what lets a caller enumerate
//! what a rollback to the older snapshot would discard.
//!
//! RULE 2 — THE GEOMETRY REPORTED IS THE FIRST SIDE'S: `VolumeSize` ("The size of the volume
//! in GB") and `BlockSize` ("The size of the blocks in the snapshot, in bytes")
//! (`smithy_query(query="shape",shape="com.amazonaws.ebs#ListChangedBlocksResponse")`) are
//! read off the snapshot `FirstSnapshotId` names — the base the comparison is taken against —
//! so a comparison of a larger child against a smaller parent reports the PARENT's volume, and
//! the same pair reversed reports the child's. A client sizing a restore target or bounding a
//! block-index walk from the answer is told the base's extent, not the other side's.
//!
//! The rows differ along the two volumes (equal, the child one GiB larger, several times
//! larger, the documented maximum against a small base), along what each side holds (a block
//! past the base's own extent, a rewritten block, several rewritten blocks) and along the
//! block indexes involved — and every row is compared in BOTH directions, so neither direction
//! is the specification.

use smithy_server_runtime::MultiServiceRouter;

use crate::changed_blocks_between_snapshots::{compared, reported, sealed_snapshot};
use crate::snapshot_block_loop::{block_bytes, checksum, get_block, router, BLOCK_SIZE};

/// One row of the table: the case, the parent's volume in GiB and the `(block index, byte
/// seed)` pairs it holds, the child's volume in GiB and the pairs the child WRITES of its own,
/// and the indexes the comparison must report in either direction.
type Row = (
    &'static str,
    i64,
    Vec<(i32, u8)>,
    i64,
    Vec<(i32, u8)>,
    Vec<i32>,
);

/// The byte seed a side holds at `block_index`, or `None` when it holds no block there.
fn seed_at(blocks: &[(i32, u8)], block_index: i32) -> Option<u8> {
    blocks
        .iter()
        .find(|(index, _)| *index == block_index)
        .map(|(_, seed)| *seed)
}

/// What a child HOLDS: the parent's blocks, with the child's own writes replacing them at the
/// indexes it wrote.
fn held_by_child(parent_blocks: &[(i32, u8)], child_writes: &[(i32, u8)]) -> Vec<(i32, u8)> {
    let mut held: Vec<(i32, u8)> = parent_blocks
        .iter()
        .filter(|(index, _)| seed_at(child_writes, *index).is_none())
        .copied()
        .chain(child_writes.iter().copied())
        .collect();
    held.sort_unstable();
    held
}

/// One side of a comparison: the snapshot's id, the volume it was declared with and the
/// `(block index, byte seed)` pairs it holds.
struct Side<'a> {
    snapshot_id: &'a str,
    volume_size: i64,
    blocks: &'a [(i32, u8)],
}

/// RULES 1 and 2 on ONE direction of one row: the comparison of `first` against `second`
/// reports `expected`, carries each side's token exactly where that side holds the index, and
/// reports the geometry of the FIRST side.
async fn assert_one_direction(
    router: &MultiServiceRouter,
    case: &str,
    first: &Side<'_>,
    second: &Side<'_>,
    expected: &[i32],
) {
    let reply = compared(router, case, first.snapshot_id, second.snapshot_id, "maxResults=10000")
        .await;
    let blocks = reported(&reply);
    let indexes: Vec<i32> = blocks.iter().map(|block| block.block_index).collect();
    assert_eq!(
        indexes, expected,
        "case {case:?}: expected the changed indexes {expected:?}, got {}",
        reply.json()
    );

    assert_eq!(
        reply.json().get("VolumeSize").and_then(serde_json::Value::as_i64),
        Some(first.volume_size),
        "case {case:?}: the comparison must report the volume of its first side, got {}",
        reply.json()
    );
    assert_eq!(
        reply.json().get("BlockSize").and_then(serde_json::Value::as_i64),
        Some(i64::from(BLOCK_SIZE)),
        "case {case:?}: the comparison must report the block size of its first side, got {}",
        reply.json()
    );

    for block in &blocks {
        let index = block.block_index;
        for (side, snapshot_id, token, held) in [
            (
                "first",
                first.snapshot_id,
                block.first_block_token.as_deref(),
                seed_at(first.blocks, index),
            ),
            (
                "second",
                second.snapshot_id,
                block.second_block_token.as_deref(),
                seed_at(second.blocks, index),
            ),
        ] {
            assert_eq!(
                token.is_some(),
                held.is_some(),
                "case {case:?}: block {index} must carry a {side} token exactly when the {side} \
                 snapshot holds that block, got {block:?}"
            );
            let (Some(token), Some(seed)) = (token, held) else {
                continue;
            };
            // A reported token is a token OF that side: it reads exactly the bytes that side
            // holds at the index back.
            let fetched = get_block(router, snapshot_id, index, token).await;
            assert_eq!(
                fetched.status,
                200,
                "case {case:?}: the {side} token of block {index} must read that block of \
                 {snapshot_id} back, got {} with body {}",
                fetched.status,
                String::from_utf8_lossy(&fetched.body)
            );
            assert!(
                fetched.body == block_bytes(seed),
                "case {case:?}: the {side} token of block {index} must read the bytes that side \
                 holds, got {} bytes with checksum {:?}",
                fetched.body.len(),
                checksum(&fetched.body)
            );
        }
    }
}

/// THE RULES over a lineage whose two sides declare different volumes, compared in both
/// directions.
#[tokio::test]
async fn a_comparison_reports_the_same_indexes_and_the_first_sides_geometry_either_way() {
    let router = router();
    let case = "the lineage under comparison";

    let rows: Vec<Row> = vec![
        (
            // The child addresses twice the parent's extent and writes a block past the
            // parent's last addressable index, so the index is held by the child alone.
            "a 2 GiB child of a 1 GiB parent, with a block past the parent's extent",
            1,
            vec![(0, 1)],
            2,
            vec![(2052, 2)],
            vec![2052],
        ),
        (
            "two snapshots of one volume, the child rewriting a block and adding one",
            2,
            vec![(0, 11), (5, 12)],
            2,
            vec![(5, 13), (9, 14)],
            vec![5, 9],
        ),
        (
            "an 8 GiB child of a 2 GiB parent holding the parent's last index",
            2,
            vec![(4095, 21)],
            8,
            vec![(16383, 22)],
            vec![16_383],
        ),
        (
            "a 64 GiB child of a 4 GiB parent, rewriting what it inherited",
            4,
            vec![(0, 31), (8191, 32)],
            64,
            vec![(8191, 33), (100_000, 34)],
            vec![8191, 100_000],
        ),
        (
            "a child of the same volume rewriting every block it inherited",
            1,
            vec![(0, 41), (1, 42)],
            1,
            vec![(0, 43), (1, 44)],
            vec![0, 1],
        ),
    ];

    for (case_row, parent_volume_size, parent_blocks, child_volume_size, child_writes, expected) in
        rows
    {
        let mut expected = expected;
        expected.sort_unstable();
        let child_blocks = held_by_child(&parent_blocks, &child_writes);

        let parent = sealed_snapshot(&router, case, parent_volume_size, None, &parent_blocks).await;
        let child = sealed_snapshot(
            &router,
            case,
            child_volume_size,
            Some(&parent),
            &child_writes,
        )
        .await;

        let base = Side {
            snapshot_id: &parent,
            volume_size: parent_volume_size,
            blocks: &parent_blocks,
        };
        let newer = Side {
            snapshot_id: &child,
            volume_size: child_volume_size,
            blocks: &child_blocks,
        };

        assert_one_direction(
            &router,
            &format!("{case_row}, the base as the first side"),
            &base,
            &newer,
            &expected,
        )
        .await;
        assert_one_direction(
            &router,
            &format!("{case_row}, the newer snapshot as the first side"),
            &newer,
            &base,
            &expected,
        )
        .await;
    }
}
