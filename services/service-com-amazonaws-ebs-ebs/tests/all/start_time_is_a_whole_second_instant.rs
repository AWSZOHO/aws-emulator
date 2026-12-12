// SPDX-License-Identifier: CC0-1.0

//! The granularity of the creation instant this service stamps and reports.
//!
//! RULE: an instant this service stamps onto a stored snapshot is normalised to the whole
//! second it falls in AT THE WRITE, so the member that reports it is an integral number of
//! epoch seconds on the wire and the same value backs every later read of it. Every instant
//! the EBS direct APIs report travels through a member targeting the bare `timestamp`
//! `TimeStamp` carrying no `@timestampFormat` — `StartSnapshotResponse$StartTime`
//! (`smithy_query(query="operation",operation="StartSnapshot")`) and the two listings'
//! `ExpiryTime`
//! (`smithy_query(query="operation",operation="ListSnapshotBlocks,ListChangedBlocks")`) —
//! and restJson1 puts such a member on the wire as a number of epoch seconds, so the
//! sub-second remainder of whichever clock the handler read is no part of the instant the
//! service tracks.
//!
//! The expiry instant's own granularity and arithmetic belong to
//! [`crate::expiry_time_is_a_whole_second_instant`]; what this suite asserts is the OTHER
//! stamped instant — the snapshot's creation instant, which `StartSnapshot` mints — and that
//! the normalisation happened in the STORED record rather than only in the rendering, by
//! comparing the reported number against the instant the store holds.
//!
//! Rows differ along what the `StartSnapshot` request carries: the smallest volume the model
//! admits and the largest this service accepts, a description and tags, the modelled minimum
//! and maximum `Timeout` and the default a request naming none takes, an encrypted snapshot,
//! a snapshot started from a sealed parent, and a request carrying a `ClientToken` (whose
//! retry must replay the one instant the original answer reported). Nothing here waits, and
//! no assertion is about how fast the host runs.

use std::time::{SystemTime, UNIX_EPOCH};

use service_com_amazonaws_ebs_ebs::state::{service_state, MAX_VOLUME_SIZE_GIB};
use smithy_server_runtime::MultiServiceRouter;

use crate::snapshot_block_loop::{
    block_bytes, checksum, complete_snapshot, member, put_block, router_with_engine,
    start_snapshot, write_snapshot, Reply, BLOCK_SIZE,
};

/// One row of the request table: the `StartSnapshot` body it sends, whether its snapshot is
/// started from a sealed parent, and the `ClientToken` it carries (none for most rows).
struct Row {
    case: &'static str,
    body: fn() -> serde_json::Value,
    from_parent: bool,
    client_token: Option<&'static str>,
}

/// `VolumeSize`'s modelled minimum is 1 (`range` min 1) and the largest size this service
/// accepts is `MAX_VOLUME_SIZE_GIB`, the ceiling its refusal names.
fn smallest_volume() -> serde_json::Value {
    serde_json::json!({ "VolumeSize": 1 })
}

fn largest_volume() -> serde_json::Value {
    serde_json::json!({ "VolumeSize": MAX_VOLUME_SIZE_GIB })
}

fn described_and_tagged() -> serde_json::Value {
    serde_json::json!({
        "VolumeSize": 2,
        "Description": "a snapshot with a description and a tag",
        "Tags": [{ "Key": "owner", "Value": "the-suite" }],
    })
}

/// `Timeout`'s modelled `range` is 10..4320 minutes.
fn minimum_timeout() -> serde_json::Value {
    serde_json::json!({ "VolumeSize": 1, "Timeout": 10 })
}

fn maximum_timeout() -> serde_json::Value {
    serde_json::json!({ "VolumeSize": 1, "Timeout": 4320 })
}

fn encrypted() -> serde_json::Value {
    serde_json::json!({ "VolumeSize": 1, "Encrypted": true })
}

const ROWS: &[Row] = &[
    Row {
        case: "the modelled minimum VolumeSize",
        body: smallest_volume,
        from_parent: false,
        client_token: None,
    },
    Row {
        case: "the largest VolumeSize this service accepts",
        body: largest_volume,
        from_parent: false,
        client_token: None,
    },
    Row {
        case: "a described and tagged snapshot",
        body: described_and_tagged,
        from_parent: false,
        client_token: None,
    },
    Row {
        case: "the modelled minimum Timeout",
        body: minimum_timeout,
        from_parent: false,
        client_token: None,
    },
    Row {
        case: "the modelled maximum Timeout",
        body: maximum_timeout,
        from_parent: false,
        client_token: None,
    },
    Row {
        case: "an encrypted snapshot",
        body: encrypted,
        from_parent: false,
        client_token: None,
    },
    Row {
        case: "a snapshot started from a sealed parent",
        body: smallest_volume,
        from_parent: true,
        client_token: None,
    },
    Row {
        case: "a request carrying a ClientToken",
        body: smallest_volume,
        from_parent: false,
        client_token: Some("a-client-token-for-the-start-instant"),
    },
];

impl Row {
    /// The body this row sends, with the parent it starts from and the token it carries
    /// added to it.
    fn request(&self, parent: Option<&str>) -> serde_json::Value {
        let mut body = (self.body)();
        if let Some(parent_snapshot_id) = parent {
            body["ParentSnapshotId"] = serde_json::json!(parent_snapshot_id);
        }
        if let Some(token) = self.client_token {
            body["ClientToken"] = serde_json::json!(token);
        }
        body
    }
}

/// The instant `name` reports, in whole epoch seconds.
///
/// The member must be an INTEGRAL JSON number: that is the wire form of an `epoch-seconds`
/// timestamp whose value is a whole second, and the form a number carrying a sub-second
/// remainder is not — `serde_json` parses the latter as a float, which `as_i64` answers
/// `None` for, so a fractional value fails here with the value it reported.
fn whole_second_instant(case: &str, reply: &Reply, name: &str) -> i64 {
    let reported = reply
        .json()
        .get(name)
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    reported.as_i64().unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected {name} to be a whole number of epoch seconds, got \
             {reported} (in body {})",
            reply.json()
        )
    })
}

/// The whole epoch seconds `instant` falls on, asserted to carry no sub-second remainder.
fn stored_whole_seconds(case: &str, what: &str, instant: SystemTime) -> i64 {
    let since_epoch = instant
        .duration_since(UNIX_EPOCH)
        .unwrap_or_else(|_| panic!("case {case:?}: the stored {what} must be after the epoch"));
    assert_eq!(
        since_epoch.subsec_nanos(),
        0,
        "case {case:?}: expected the stored {what} to carry no sub-second remainder, got \
         {}.{:09} in epoch seconds",
        since_epoch.as_secs(),
        since_epoch.subsec_nanos()
    );
    i64::try_from(since_epoch.as_secs()).expect("an epoch second fits an i64")
}

/// A sealed parent holding one block, so a row that starts from one has a parent to name.
async fn sealed_parent(router: &MultiServiceRouter, case: &str) -> String {
    write_snapshot(router, case, 1, &[(0, 23)]).await
}

/// RULE: `StartSnapshot` reports a `StartTime` that is a whole number of epoch seconds, and
/// it is the instant the STORE holds for that snapshot — so the normalisation happened where
/// the record was written, not in the rendering of one response.
#[tokio::test]
async fn start_snapshot_reports_the_whole_second_instant_it_stored() {
    for row in ROWS {
        let (router, engine) = router_with_engine();
        let parent = if row.from_parent {
            Some(sealed_parent(&router, row.case).await)
        } else {
            None
        };

        let started = start_snapshot(&router, &row.request(parent.as_deref())).await;
        assert_eq!(
            started.status, 201,
            "case {:?}: StartSnapshot must answer 201, got {} with body {}",
            row.case,
            started.status,
            String::from_utf8_lossy(&started.body)
        );
        let snapshot_id = member(&started, "SnapshotId");
        let reported = whole_second_instant(row.case, &started, "StartTime");

        let stored = {
            let state = service_state(&*engine).unwrap_or_else(|| {
                panic!("case {:?}: this service's store must be reachable", row.case)
            });
            let store = state.lock();
            let snapshot = store
                .snapshots
                .get(&snapshot_id)
                .unwrap_or_else(|| panic!("case {:?}: {snapshot_id} must be stored", row.case));
            snapshot.start_time
        };
        assert_eq!(
            stored_whole_seconds(row.case, "StartTime", stored),
            reported,
            "case {:?}: expected the reported StartTime to be the instant the store holds \
             for {snapshot_id}, got {reported}",
            row.case
        );
    }
}

/// RULE, on the stability a whole-second instant buys: the one creation instant is what every
/// answer about that snapshot carries, so a `ClientToken` retry replays exactly the number the
/// original answer reported.
#[tokio::test]
async fn an_idempotent_retry_replays_the_same_whole_second_start_time() {
    let token = "a-client-token-replayed-for-its-start-instant";
    for row in ROWS {
        let (router, _engine) = router_with_engine();
        let parent = if row.from_parent {
            Some(sealed_parent(&router, row.case).await)
        } else {
            None
        };
        let mut body = row.request(parent.as_deref());
        body["ClientToken"] = serde_json::json!(token);

        let first = start_snapshot(&router, &body).await;
        assert_eq!(
            first.status, 201,
            "case {:?}: StartSnapshot must answer 201, got {} with body {}",
            row.case,
            first.status,
            String::from_utf8_lossy(&first.body)
        );
        let original = whole_second_instant(row.case, &first, "StartTime");

        let retry = start_snapshot(&router, &body).await;
        assert_eq!(
            retry.status, 201,
            "case {:?}: the retry must answer 201, got {} with body {}",
            row.case,
            retry.status,
            String::from_utf8_lossy(&retry.body)
        );
        let replayed = whole_second_instant(row.case, &retry, "StartTime");
        assert_eq!(
            replayed, original,
            "case {:?}: expected the retry to replay the original StartTime ({original}), got \
             {replayed}",
            row.case
        );
    }
}

/// One row of the completion table: how many blocks are written into the snapshot, the count
/// its `CompleteSnapshot` declares, and whether that completion seals it.
struct Completion {
    case: &'static str,
    written: &'static [(i32, u8)],
    declared: i32,
    sealed: bool,
}

const COMPLETIONS: &[Completion] = &[
    Completion {
        case: "a completion declaring the one block written",
        written: &[(0, 31)],
        declared: 1,
        sealed: true,
    },
    Completion {
        case: "a completion declaring both blocks written",
        written: &[(0, 32), (1, 33)],
        declared: 2,
        sealed: true,
    },
    Completion {
        case: "a completion declaring a count no write backs",
        written: &[(0, 34)],
        declared: 2,
        sealed: false,
    },
];

/// RULE, over the OTHER instant this service stamps: the instant a `CompleteSnapshot` seals a
/// snapshot at is stored at the same whole-second granularity, so the one rule holds wherever
/// a record is stamped and not only where `StartSnapshot` stamps it. A completion the written
/// blocks do not back seals nothing, so it stamps no instant at all.
#[tokio::test]
async fn a_completion_stamps_a_whole_second_instant_only_when_it_seals() {
    for completion in COMPLETIONS {
        let (router, engine) = router_with_engine();
        let started = start_snapshot(&router, &serde_json::json!({ "VolumeSize": 1 })).await;
        assert_eq!(
            started.status, 201,
            "case {:?}: StartSnapshot must answer 201, got {} with body {}",
            completion.case,
            started.status,
            String::from_utf8_lossy(&started.body)
        );
        let snapshot_id = member(&started, "SnapshotId");

        for (block_index, seed) in completion.written {
            let data = block_bytes(*seed);
            let expected = checksum(&data);
            let written =
                put_block(&router, &snapshot_id, *block_index, data, BLOCK_SIZE, &expected).await;
            assert_eq!(
                written.status, 201,
                "case {:?}: PutSnapshotBlock at index {block_index} must answer 201, got {} \
                 with body {}",
                completion.case,
                written.status,
                String::from_utf8_lossy(&written.body)
            );
        }

        let sealed = complete_snapshot(&router, &snapshot_id, completion.declared).await;
        assert_eq!(
            sealed.status, 202,
            "case {:?}: CompleteSnapshot must answer 202, got {} with body {}",
            completion.case,
            sealed.status,
            String::from_utf8_lossy(&sealed.body)
        );

        let (start_time, completed_at) = {
            let state = service_state(&*engine).unwrap_or_else(|| {
                panic!(
                    "case {:?}: this service's store must be reachable",
                    completion.case
                )
            });
            let store = state.lock();
            let snapshot = store.snapshots.get(&snapshot_id).unwrap_or_else(|| {
                panic!("case {:?}: {snapshot_id} must be stored", completion.case)
            });
            (snapshot.start_time, snapshot.completed_at)
        };

        match (completion.sealed, completed_at) {
            (true, Some(instant)) => {
                let stamped = stored_whole_seconds(completion.case, "completion instant", instant);
                let started_at = stored_whole_seconds(completion.case, "StartTime", start_time);
                assert!(
                    stamped >= started_at,
                    "case {:?}: expected the completion instant to be at or after the start \
                     instant ({started_at} in epoch seconds), got {stamped}",
                    completion.case
                );
            }
            (true, None) => panic!(
                "case {:?}: a completion that seals the snapshot must stamp the instant it \
                 sealed it",
                completion.case
            ),
            (false, stamped) => assert!(
                stamped.is_none(),
                "case {:?}: a completion that seals nothing must stamp no instant, got \
                 {stamped:?}",
                completion.case
            ),
        }
    }
}
