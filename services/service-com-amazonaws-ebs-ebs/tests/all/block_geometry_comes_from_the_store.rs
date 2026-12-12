// SPDX-License-Identifier: CC0-1.0

//! A block's reported geometry is the one the store persists for that block.
//!
//! RULE: a snapshot block's length, checksum and checksum algorithm are derived ONCE,
//! where the block is stored, and every operation that reports them answers from the
//! stored block — `PutSnapshotBlockResponse$Checksum` is "The SHA256 checksum generated
//! for the block data" and `GetSnapshotBlockResponse$Checksum` is "The checksum generated
//! for the block, which is Base64 encoded", beside `DataLength` ("The size of the data in
//! the block") and `ChecksumAlgorithm` ("The algorithm used to generate the checksum for
//! the block")
//! (`smithy_query(query="operation",operation="GetSnapshotBlock,PutSnapshotBlock")`), so
//! the three a read reports are the three the write persisted rather than a second
//! derivation made at read time.
//!
//! The first test drives that one path through an operation on each side of it — the write
//! that persists the geometry and the read that returns it — over a table of blocks, and
//! compares every reported value against what the store actually holds. The second pins
//! the direction of the dependency: with the persisted length and checksum of a stored
//! block changed under the handler, the read reports what the store holds and not a
//! recomputation over the bytes.
//!
//! Rows differ along what the rule generalises over: the bytes in the block, its index,
//! how many blocks the snapshot holds, whether a block was written into this snapshot,
//! inherited from the parent it was started from, or inherited and then written over.

use service_com_amazonaws_ebs_ebs::state::service_state;

use crate::snapshot_block_loop::{
    block_bytes, checksum, complete_snapshot, get_block, list_blocks, listed_blocks, member,
    put_block, router_with_engine, start_snapshot, write_snapshot, BLOCK_SIZE,
};

/// One snapshot under test: the blocks it inherits from the parent it is started from, and
/// the writes its own producer makes, in order.
struct Row {
    case: &'static str,
    volume_size: i64,
    /// `(index, byte seed)` blocks written into a sealed PARENT this snapshot is then
    /// started from, so it holds them without having written them.
    inherited: &'static [(i32, u8)],
    /// `(index, byte seed)` writes this snapshot makes, in order.
    writes: &'static [(i32, u8)],
}

const ROWS: &[Row] = &[
    Row {
        case: "one block written at index 0",
        volume_size: 1,
        inherited: &[],
        writes: &[(0, 61)],
    },
    Row {
        case: "two blocks of different bytes at adjacent indexes",
        volume_size: 1,
        inherited: &[],
        writes: &[(0, 62), (1, 63)],
    },
    Row {
        case: "one index written twice, so the geometry is the last write's",
        volume_size: 1,
        inherited: &[],
        writes: &[(2, 64), (2, 65)],
    },
    Row {
        case: "blocks inherited from a parent and nothing written here",
        volume_size: 2,
        inherited: &[(0, 66), (4095, 67)],
        writes: &[],
    },
    Row {
        case: "a block inherited from a parent and then written over here",
        volume_size: 1,
        inherited: &[(0, 68)],
        writes: &[(0, 69)],
    },
];

impl Row {
    /// The number of DISTINCT indexes this snapshot's own producer writes, which is the
    /// `ChangedBlocksCount` its completion must declare to complete it.
    fn changed_blocks_count(&self) -> i32 {
        let mut indexes: Vec<i32> = self.writes.iter().map(|(index, _)| *index).collect();
        indexes.sort_unstable();
        indexes.dedup();
        i32::try_from(indexes.len()).expect("a handful of written indexes")
    }
}

/// The geometry the store persists for one block, read straight off the stored entry.
#[derive(Debug)]
struct StoredGeometry {
    data: Vec<u8>,
    data_length: i32,
    checksum: String,
    checksum_algorithm: String,
}

/// The stored block at `block_index` of `snapshot_id`, as the store holds it.
///
/// The store is reached directly on purpose: the rule is about WHERE the reported values
/// come from, so the comparison has to be against the persisted record rather than against
/// a second computation over the bytes.
fn stored_geometry(
    engine: &engine::InMemoryEngine,
    case: &str,
    snapshot_id: &str,
    block_index: i32,
) -> StoredGeometry {
    let state = service_state(engine)
        .unwrap_or_else(|| panic!("case {case:?}: this service's store must be reachable"));
    let store = state.lock();
    let entry = store
        .snapshots
        .get(snapshot_id)
        .and_then(|snapshot| snapshot.blocks.get(&block_index))
        .unwrap_or_else(|| {
            panic!("case {case:?}: {snapshot_id} must hold a block at index {block_index}")
        });
    StoredGeometry {
        data: entry.data.clone(),
        data_length: entry.data_length,
        checksum: entry.checksum.clone(),
        checksum_algorithm: entry.checksum_algorithm.clone(),
    }
}

/// Replace the length and the checksum the store persists for one block, leaving its bytes
/// and its token alone.
///
/// Nothing a request can do produces this state — a write stores the three together — so
/// it is made here to pin which of the two possible derivations the read uses. It reads the
/// stored entry's own fields, so it is what has to be revisited if a block stops being
/// stored with its length and checksum beside its bytes.
fn overwrite_stored_geometry(
    engine: &engine::InMemoryEngine,
    case: &str,
    snapshot_id: &str,
    block_index: i32,
    data_length: i32,
    checksum_value: &str,
) {
    let state = service_state(engine)
        .unwrap_or_else(|| panic!("case {case:?}: this service's store must be reachable"));
    let mut store = state.lock();
    let entry = store
        .snapshots
        .get_mut(snapshot_id)
        .and_then(|snapshot| snapshot.blocks.get_mut(&block_index))
        .unwrap_or_else(|| {
            panic!("case {case:?}: {snapshot_id} must hold a block at index {block_index}")
        });
    entry.data_length = data_length;
    entry.checksum = checksum_value.to_string();
}

/// Start the row's snapshot — from a sealed parent holding its inherited blocks, where it
/// has any — write its writes, asserting each write reports the geometry the store ended up
/// holding, seal it, and answer `(its id, the (index, token) pairs the listing handed
/// out)`.
async fn completed_snapshot(
    router: &smithy_server_runtime::MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    row: &Row,
) -> (String, Vec<(i32, String)>) {
    let mut body = serde_json::json!({ "VolumeSize": row.volume_size });
    if !row.inherited.is_empty() {
        let parent = write_snapshot(router, row.case, row.volume_size, row.inherited).await;
        body["ParentSnapshotId"] = serde_json::json!(parent);
    }
    let started = start_snapshot(router, &body).await;
    assert_eq!(
        started.status, 201,
        "case {:?}: StartSnapshot must answer 201, got {} with body {}",
        row.case,
        started.status,
        String::from_utf8_lossy(&started.body)
    );
    let snapshot_id = member(&started, "SnapshotId");

    for (block_index, seed) in row.writes {
        let data = block_bytes(*seed);
        let written = put_block(
            router,
            &snapshot_id,
            *block_index,
            data,
            BLOCK_SIZE,
            &checksum(&block_bytes(*seed)),
        )
        .await;
        assert_eq!(
            written.status, 201,
            "case {:?}: PutSnapshotBlock at index {block_index} must answer 201, got {} with \
             body {}",
            row.case,
            written.status,
            String::from_utf8_lossy(&written.body)
        );

        // The write side of the one path: the two values it reports are the two the store
        // now holds for the block it just stored.
        let stored = stored_geometry(engine, row.case, &snapshot_id, *block_index);
        assert_eq!(
            written.header("x-amz-Checksum"),
            stored.checksum,
            "case {:?}: PutSnapshotBlock at index {block_index} must report the checksum the \
             store persists, got {:?}",
            row.case,
            written.header("x-amz-Checksum")
        );
        assert_eq!(
            written.header("x-amz-Checksum-Algorithm"),
            stored.checksum_algorithm,
            "case {:?}: PutSnapshotBlock at index {block_index} must report the algorithm the \
             store persists, got {:?}",
            row.case,
            written.header("x-amz-Checksum-Algorithm")
        );
    }

    let sealed = complete_snapshot(router, &snapshot_id, row.changed_blocks_count()).await;
    assert_eq!(
        sealed.status, 202,
        "case {:?}: CompleteSnapshot must answer 202, got {} with body {}",
        row.case,
        sealed.status,
        String::from_utf8_lossy(&sealed.body)
    );

    let listing = list_blocks(router, &snapshot_id, "").await;
    assert_eq!(
        listing.status, 200,
        "case {:?}: ListSnapshotBlocks must answer 200, got {} with body {}",
        row.case,
        listing.status,
        String::from_utf8_lossy(&listing.body)
    );
    let handed_out = listed_blocks(&listing);
    assert!(
        !handed_out.is_empty(),
        "case {:?}: the listing must hand out a token for every block the snapshot holds, \
         got {}",
        row.case,
        listing.json()
    );

    (snapshot_id, handed_out)
}

/// RULE: every value a read reports for a block is the one the store persists for it, and
/// the write that stored it reported those same persisted values.
#[tokio::test]
async fn a_read_reports_the_geometry_the_store_persists_for_the_block() {
    for row in ROWS {
        let (router, engine) = router_with_engine();
        let (snapshot_id, handed_out) = completed_snapshot(&router, &engine, row).await;

        for (block_index, token) in &handed_out {
            let stored = stored_geometry(&engine, row.case, &snapshot_id, *block_index);
            let fetched = get_block(&router, &snapshot_id, *block_index, token).await;
            assert_eq!(
                fetched.status, 200,
                "case {:?}: GetSnapshotBlock at index {block_index} must answer 200, got {} \
                 with body {}",
                row.case,
                fetched.status,
                String::from_utf8_lossy(&fetched.body)
            );
            assert!(
                fetched.body == stored.data,
                "case {:?}: GetSnapshotBlock at index {block_index} must return the persisted \
                 bytes; got {} bytes with checksum {:?}",
                row.case,
                fetched.body.len(),
                checksum(&fetched.body)
            );
            assert_eq!(
                fetched.header("x-amz-Data-Length"),
                stored.data_length.to_string(),
                "case {:?}: GetSnapshotBlock at index {block_index} must report the persisted \
                 length {}, got {:?}",
                row.case,
                stored.data_length,
                fetched.header("x-amz-Data-Length")
            );
            assert_eq!(
                fetched.header("x-amz-Checksum"),
                stored.checksum,
                "case {:?}: GetSnapshotBlock at index {block_index} must report the persisted \
                 checksum {:?}, got {:?}",
                row.case,
                stored.checksum,
                fetched.header("x-amz-Checksum")
            );
            assert_eq!(
                fetched.header("x-amz-Checksum-Algorithm"),
                stored.checksum_algorithm,
                "case {:?}: GetSnapshotBlock at index {block_index} must report the persisted \
                 algorithm {:?}, got {:?}",
                row.case,
                stored.checksum_algorithm,
                fetched.header("x-amz-Checksum-Algorithm")
            );
        }
    }
}

/// RULE, in the other direction: the reported length and checksum FOLLOW the store, so a
/// stored block whose persisted geometry says something the bytes do not reads back with
/// the persisted values.
#[tokio::test]
async fn a_read_follows_the_stored_geometry_rather_than_recomputing_it() {
    // Rows differ along the persisted length (shorter than the bytes held, longer, and
    // zero) and along which other block's bytes the persisted checksum was taken over.
    let cases: &[(&str, i32, u8)] = &[
        ("a persisted length shorter than the bytes held", 1_024, 70),
        ("a persisted length longer than the bytes held", BLOCK_SIZE * 2, 71),
        ("a persisted length of zero", 0, 72),
    ];

    for (case, persisted_length, other_seed) in cases {
        let (router, engine) = router_with_engine();
        let snapshot_id = write_snapshot(&router, case, 1, &[(0, 7)]).await;
        let listing = list_blocks(&router, &snapshot_id, "").await;
        let handed_out = listed_blocks(&listing);
        let (block_index, token) = handed_out
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: the listing must hand out one token"));

        // A checksum of OTHER bytes: well-formed for the modelled `Checksum`
        // (`^[A-Za-z0-9+/=]+$`, at most 64 characters) and not the one the stored bytes
        // produce, so the two candidate derivations cannot agree.
        let persisted_checksum = checksum(&block_bytes(*other_seed));
        let stored_bytes = block_bytes(7);
        assert_ne!(
            persisted_checksum,
            checksum(&stored_bytes),
            "case {case:?}: the fixture must persist a checksum the stored bytes do not produce"
        );
        overwrite_stored_geometry(
            &engine,
            case,
            &snapshot_id,
            *block_index,
            *persisted_length,
            &persisted_checksum,
        );

        let fetched = get_block(&router, &snapshot_id, *block_index, token).await;
        assert_eq!(
            fetched.status, 200,
            "case {case:?}: GetSnapshotBlock must answer 200, got {} with body {}",
            fetched.status,
            String::from_utf8_lossy(&fetched.body)
        );
        assert_eq!(
            fetched.header("x-amz-Data-Length"),
            persisted_length.to_string(),
            "case {case:?}: GetSnapshotBlock must report the persisted length \
             {persisted_length}, got {:?}",
            fetched.header("x-amz-Data-Length")
        );
        assert_eq!(
            fetched.header("x-amz-Checksum"),
            persisted_checksum,
            "case {case:?}: GetSnapshotBlock must report the persisted checksum \
             {persisted_checksum:?}, got {:?}",
            fetched.header("x-amz-Checksum")
        );
        assert!(
            fetched.body == stored_bytes,
            "case {case:?}: GetSnapshotBlock must still return the persisted bytes; got {} \
             bytes with checksum {:?}",
            fetched.body.len(),
            checksum(&fetched.body)
        );
    }
}
