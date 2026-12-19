// SPDX-License-Identifier: CC0-1.0

//! Which instant a comparison reports as the expiry of its block tokens.
//!
//! RULE: `ExpiryTime` is "The time when the `BlockToken` expires"
//! (`smithy_query(query="doc",shape="com.amazonaws.ebs#ListChangedBlocksResponse",member="ExpiryTime")`),
//! and a block token stops naming a block at the expiry of the ONE snapshot that minted it,
//! so the single instant an answer reports is the earliest over exactly the tokens THAT
//! ANSWER carried — never the expiry of a snapshot it handed out no token of. A
//! `ChangedBlock` carries a `FirstBlockToken` only where the first snapshot holds the block
//! too ("This value is absent if the first snapshot does not have the changed block that is
//! on the second snapshot",
//! `smithy_query(query="shape",shape="com.amazonaws.ebs#ChangedBlock")`), so a page every
//! entry of which is an index the first snapshot does not hold reports the SECOND snapshot's
//! own instant, whichever of the two is earlier; an answer carrying no token at all reports
//! no instant.
//!
//! Rows differ along which sides the page hands out a token of (only the second, both, and
//! none), along which side's window is the shorter one (the `Timeout` of each side, at the
//! modelled bounds 10 and 4320 minutes — `StartSnapshotRequest$Timeout`,
//! `smithy_query(query="operation",operation="StartSnapshot")`), along how the changed
//! indexes arise (indexes only the child wrote, indexes it rewrote over the parent's, and a
//! mix of both) and along where the page starts, so one lineage answers two different
//! instants on two of its pages.
//!
//! Each side's own instant is read back through `ListSnapshotBlocks`, which reports "the
//! time when the `BlockToken` expires" for the one snapshot it lists, rather than computed
//! from the host clock, and the second test shows the relation is real: a token the page
//! handed out still serves its block at a moment past the other side's expiry.

use std::time::Duration;

use smithy_server_runtime::MultiServiceRouter;

use crate::changed_blocks_between_snapshots::{compared, reported};
use crate::snapshot_block_loop::{
    block_bytes, checksum, complete_snapshot, elapse, get_block, list_blocks, listed_blocks, member,
    put_block, router_with_engine, start_snapshot, timestamp_member, BLOCK_SIZE,
};

/// The modelled minimum `Timeout`, in minutes.
const MIN_TIMEOUT_MINUTES: i32 = 10;

/// The modelled maximum `Timeout`, in minutes.
const MAX_TIMEOUT_MINUTES: i32 = 4320;

/// Which snapshot's expiry instant an answer must report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reports {
    /// The second snapshot's own instant: every entry of the page is an index the first
    /// snapshot holds no block at, so the page carries a token of the second side alone.
    SecondOnly,
    /// The earlier of the two instants: the page carries a token of both sides.
    EarlierOfBoth,
    /// No instant: the page carries no token, because it reports no changed block.
    Nothing,
}

/// One comparison under test.
struct Row {
    case: &'static str,
    /// The `Timeout` the FIRST snapshot's `StartSnapshot` carries, in minutes.
    first_timeout: i32,
    /// `(index, byte seed)` blocks written into the first snapshot.
    first_blocks: &'static [(i32, u8)],
    /// The `Timeout` the SECOND snapshot's `StartSnapshot` carries, in minutes. It is
    /// started from the first, so it inherits every block that one holds.
    second_timeout: i32,
    /// `(index, byte seed)` blocks the second snapshot writes over what it inherited.
    second_blocks: &'static [(i32, u8)],
    /// Extra query members the comparison carries, e.g. where the page starts.
    query: &'static str,
    expected: Reports,
}

const ROWS: &[Row] = &[
    Row {
        case: "one index only the child wrote, the parent's window the shorter",
        first_timeout: MIN_TIMEOUT_MINUTES,
        first_blocks: &[(0, 11)],
        second_timeout: MAX_TIMEOUT_MINUTES,
        second_blocks: &[(1, 12)],
        query: "",
        expected: Reports::SecondOnly,
    },
    Row {
        case: "indexes only the child wrote, the child's window the shorter",
        first_timeout: MAX_TIMEOUT_MINUTES,
        first_blocks: &[(0, 13)],
        second_timeout: MIN_TIMEOUT_MINUTES,
        second_blocks: &[(2, 14), (3, 15)],
        query: "",
        expected: Reports::SecondOnly,
    },
    Row {
        case: "every changed index rewritten over the parent's, the parent's window the shorter",
        first_timeout: MIN_TIMEOUT_MINUTES,
        first_blocks: &[(0, 16), (1, 17)],
        second_timeout: MAX_TIMEOUT_MINUTES,
        second_blocks: &[(0, 18), (1, 19)],
        query: "",
        expected: Reports::EarlierOfBoth,
    },
    Row {
        case: "every changed index rewritten over the parent's, the child's window the shorter",
        first_timeout: MAX_TIMEOUT_MINUTES,
        first_blocks: &[(0, 20)],
        second_timeout: MIN_TIMEOUT_MINUTES,
        second_blocks: &[(0, 21)],
        query: "",
        expected: Reports::EarlierOfBoth,
    },
    Row {
        case: "a page mixing one rewritten index with one the parent does not hold",
        first_timeout: MIN_TIMEOUT_MINUTES,
        first_blocks: &[(0, 22)],
        second_timeout: MAX_TIMEOUT_MINUTES,
        second_blocks: &[(0, 23), (4, 24)],
        query: "",
        expected: Reports::EarlierOfBoth,
    },
    Row {
        case: "the same lineage, listed from past the one rewritten index",
        first_timeout: MIN_TIMEOUT_MINUTES,
        first_blocks: &[(0, 22)],
        second_timeout: MAX_TIMEOUT_MINUTES,
        second_blocks: &[(0, 23), (4, 24)],
        query: "startingBlockIndex=1",
        expected: Reports::SecondOnly,
    },
    Row {
        case: "a child that wrote nothing, so the comparison reports no changed block",
        first_timeout: MIN_TIMEOUT_MINUTES,
        first_blocks: &[(0, 25)],
        second_timeout: MAX_TIMEOUT_MINUTES,
        second_blocks: &[],
        query: "",
        expected: Reports::Nothing,
    },
];

/// Start a snapshot with `timeout` minutes of window (from `parent`, where it has one), write
/// `blocks` into it, seal it and answer its id.
///
/// Beside `changed_blocks_between_snapshots`'s `sealed_snapshot`, which seals a lineage the
/// same way, because this rule needs the one thing that one neither takes nor could take: the
/// `Timeout` each side's request carries, which is what gives the two snapshots DIFFERENT
/// expiry instants and so is the whole of what these rows vary. Widening that helper's
/// signature would rewrite each of its three dozen call sites, none of which is about the
/// window a snapshot's tokens get.
async fn sealed_snapshot(
    router: &MultiServiceRouter,
    case: &str,
    stage: &str,
    timeout: i32,
    parent: Option<&str>,
    blocks: &[(i32, u8)],
) -> String {
    let mut body = serde_json::json!({ "VolumeSize": 1, "Timeout": timeout });
    if let Some(parent_snapshot_id) = parent {
        body["ParentSnapshotId"] = serde_json::json!(parent_snapshot_id);
    }
    let started = start_snapshot(router, &body).await;
    assert_eq!(
        started.status, 201,
        "case {case:?} ({stage}): StartSnapshot must answer 201, got {} with body {}",
        started.status,
        String::from_utf8_lossy(&started.body)
    );
    let snapshot_id = member(&started, "SnapshotId");

    for (block_index, seed) in blocks {
        let data = block_bytes(*seed);
        let expected = checksum(&data);
        let written = put_block(
            router,
            &snapshot_id,
            *block_index,
            data,
            BLOCK_SIZE,
            &expected,
        )
        .await;
        assert_eq!(
            written.status, 201,
            "case {case:?} ({stage}): PutSnapshotBlock at index {block_index} must answer 201, \
             got {} with body {}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );
    }

    let count = i32::try_from(blocks.len()).expect("a small block count");
    let sealed = complete_snapshot(router, &snapshot_id, count).await;
    assert_eq!(
        sealed.status, 202,
        "case {case:?} ({stage}): CompleteSnapshot must answer 202, got {} with body {}",
        sealed.status,
        String::from_utf8_lossy(&sealed.body)
    );
    snapshot_id
}

/// The instant `ListSnapshotBlocks` reports for `snapshot_id`'s own block tokens, in epoch
/// seconds.
async fn own_expiry(router: &MultiServiceRouter, case: &str, snapshot_id: &str) -> f64 {
    let listing = list_blocks(router, snapshot_id, "").await;
    assert_eq!(
        listing.status, 200,
        "case {case:?}: ListSnapshotBlocks of {snapshot_id} must answer 200, got {} with body {}",
        listing.status,
        String::from_utf8_lossy(&listing.body)
    );
    timestamp_member(&listing, "ExpiryTime").unwrap_or_else(|| {
        panic!(
            "case {case:?}: ListSnapshotBlocks of {snapshot_id} must report an ExpiryTime, got {}",
            listing.json()
        )
    })
}

/// RULE: the instant a comparison reports is the earliest expiry among the SIDES it handed
/// out a token of.
#[tokio::test]
async fn a_comparison_reports_the_expiry_of_the_tokens_it_handed_out() {
    for row in ROWS {
        let (router, _engine) = router_with_engine();
        let first = sealed_snapshot(
            &router,
            row.case,
            "the first side",
            row.first_timeout,
            None,
            row.first_blocks,
        )
        .await;
        let second = sealed_snapshot(
            &router,
            row.case,
            "the second side",
            row.second_timeout,
            Some(&first),
            row.second_blocks,
        )
        .await;

        let first_expiry = own_expiry(&router, row.case, &first).await;
        let second_expiry = own_expiry(&router, row.case, &second).await;
        assert!(
            first_expiry != second_expiry,
            "case {:?}: the two sides must carry different expiry instants for this row to say \
             anything, got {first_expiry} for both",
            row.case
        );

        let comparison = compared(&router, row.case, &first, &second, row.query).await;
        let changed = reported(&comparison);
        let hands_out_first_tokens = changed
            .iter()
            .any(|block| block.first_block_token.is_some());
        let hands_out_second_tokens = changed
            .iter()
            .any(|block| block.second_block_token.is_some());
        let reported_expiry = timestamp_member(&comparison, "ExpiryTime");

        // The page the row describes is the page the service answered: a row that claims the
        // first side handed out no token would say nothing if the page carried one.
        match row.expected {
            Reports::SecondOnly => {
                assert!(
                    hands_out_second_tokens && !hands_out_first_tokens,
                    "case {:?}: expected a page carrying a token of the second side alone, got \
                     {changed:?}",
                    row.case
                );
                assert_eq!(
                    reported_expiry,
                    Some(second_expiry),
                    "case {:?}: a page that handed out no token of the first side must report \
                     the second side's own instant ({second_expiry}), not the first side's \
                     ({first_expiry}), got {reported_expiry:?}",
                    row.case
                );
            }
            Reports::EarlierOfBoth => {
                assert!(
                    hands_out_second_tokens && hands_out_first_tokens,
                    "case {:?}: expected a page carrying a token of both sides, got {changed:?}",
                    row.case
                );
                assert_eq!(
                    reported_expiry,
                    Some(first_expiry.min(second_expiry)),
                    "case {:?}: a page that handed out a token of both sides must report the \
                     earlier instant (first {first_expiry}, second {second_expiry}), got \
                     {reported_expiry:?}",
                    row.case
                );
            }
            Reports::Nothing => {
                assert!(
                    changed.is_empty(),
                    "case {:?}: expected a page carrying no changed block, got {changed:?}",
                    row.case
                );
                assert_eq!(
                    reported_expiry, None,
                    "case {:?}: a page that handed out no token must report no instant, got {}",
                    row.case,
                    comparison.json()
                );
            }
        }
    }
}

/// The other half of the same rule: the deadline a comparison reports is the one its tokens
/// really keep to. A page that handed out no token of the first side reports the second
/// side's instant, and at a moment past the first side's expiry — but short of the reported
/// one — the token that page handed out still serves its block, while a token of the first
/// side no longer names anything.
#[tokio::test]
async fn a_token_a_comparison_handed_out_outlives_the_other_sides_expiry() {
    let case = "the child wrote an index the parent does not hold";
    let (router, engine) = router_with_engine();
    let first = sealed_snapshot(
        &router,
        case,
        "the first side",
        MIN_TIMEOUT_MINUTES,
        None,
        &[(0, 31)],
    )
    .await;
    let second = sealed_snapshot(
        &router,
        case,
        "the second side",
        MAX_TIMEOUT_MINUTES,
        Some(&first),
        &[(1, 32)],
    )
    .await;

    let first_expiry = own_expiry(&router, case, &first).await;
    let second_expiry = own_expiry(&router, case, &second).await;
    let comparison = compared(&router, case, &first, &second, "").await;
    let changed = reported(&comparison);
    assert_eq!(
        timestamp_member(&comparison, "ExpiryTime"),
        Some(second_expiry),
        "case {case:?}: the comparison handed out a token of the second side alone, so it must \
         report that side's instant ({second_expiry}), not the first side's ({first_expiry}), \
         got {}",
        comparison.json()
    );
    let handed_out = changed
        .iter()
        .find(|block| block.block_index == 1)
        .unwrap_or_else(|| panic!("case {case:?}: index 1 must be reported, got {changed:?}"))
        .second_block_token
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: index 1 must carry a SecondBlockToken"));
    assert!(
        changed
            .iter()
            .all(|block| block.first_block_token.is_none()),
        "case {case:?}: no entry may carry a token of the first side, got {changed:?}"
    );
    let first_side_token = listed_blocks(&list_blocks(&router, &first, "").await)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the first side must list a block"))
        .1;

    // A moment well past the shorter window and well short of the longer one, reached by
    // rewinding the stored instants: `Timeout` is in minutes, so no test may wait one out.
    let elapsed = Duration::from_secs(60 * 60);
    elapse(&engine, case, &first, elapsed);
    elapse(&engine, case, &second, elapsed);

    let fetched = get_block(&router, &second, 1, &handed_out).await;
    assert_eq!(
        fetched.status, 200,
        "case {case:?}: the token the comparison handed out must still serve its block before \
         the instant the comparison reported, got {} with body {}",
        fetched.status,
        String::from_utf8_lossy(&fetched.body)
    );
    assert!(
        fetched.body == block_bytes(32),
        "case {case:?}: the token must serve the bytes written at index 1, got {} byte(s)",
        fetched.body.len()
    );

    let stale = get_block(&router, &first, 0, &first_side_token).await;
    assert_eq!(
        stale.status, 400,
        "case {case:?}: a token of the first side is past its own expiry by now, so it must be \
         refused 400, got {} with body {}",
        stale.status,
        String::from_utf8_lossy(&stale.body)
    );
    assert_eq!(
        member(&stale, "Reason"),
        "INVALID_BLOCK_TOKEN",
        "case {case:?}: an expired token is a rejected token, got {}",
        stale.json()
    );
}
