// SPDX-License-Identifier: CC0-1.0

//! How many READS the serverless cache snapshot lifecycle costs a client before each of
//! its stages has converged, and what the flow it carries reaches at the end.
//!
//! The rule under test: a change to a serverless cache SNAPSHOT is carried out inside the
//! call that asks for it — the data set is captured, copied or written out, and the removal
//! is begun, before that call answers — and it holds no other resource up, because
//! `ServerlessCache$Status` has no snapshotting value and the source cache keeps its own
//! status throughout. Such a change is therefore owed its settled state from the call that
//! answered it ([`state::SNAPSHOT_CHANGE_DONE_IN_CALL`], the span this crate already gives
//! the copy and the removal of a cache cluster's snapshot): that call still answers with the
//! transient status it put the record in, and the NEXT call — a client's FIRST poll, at
//! whatever cadence that client polls — reports the record as it then stands, rather than
//! costing that client a whole polling interval per stage for work this service has nothing
//! left to do about. A serverless CACHE is different and is not asserted here: its create
//! provisions a cache, so its `creating` phase is held past the call that started it
//! ([`state::SERVERLESS_CACHE_TRANSITION`]) and the gates that phase carries — a snapshot of
//! a cache that is not `available` is refused — stay reachable; this suite waits that one
//! stage out by polling for the CONDITION.
//!
//! The rows span what the rule generalises over: WHICH change to a snapshot was asked for
//! (one taken of a cache, one exported to a bucket, one copied under a second name, one
//! deleted), WHICH transient status that call answers with (`creating`, `exporting`,
//! `deleting`) and whether the settled state is a STATUS or the record's ABSENCE.
//!
//! Nothing here sleeps for a span and nothing releases an owed change through the store: a
//! stage's starting call is followed by reads that are COUNTED, so what this suite asserts
//! is the emulator's cost and not the host's speed. Its companions are
//! [`crate::snapshot_round_trip_convergence_bound`], which bounds the other snapshot's round
//! trip the same way once its owed changes are made due, and
//! [`crate::report_converges_without_a_poll_interval`], which pins that a report waits for
//! nothing.
//!
//! The second test drives the whole recorded backup flow — a serverless cache, a snapshot of
//! it, an export of that snapshot into an Amazon S3 bucket, a copy of it under a second name
//! and the deletion of the original — and then the contract that flow is the positive
//! control for: for a `ServerlessCacheSnapshotName` the account never held, each of the four
//! operations that resolve a snapshot by name answers the modelled
//! `ServerlessCacheSnapshotNotFoundFault` (HTTP 404) worded the way that surface words it.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::harness::{params, poll_until, Emulator, Reply, REGION};

/// The cache every stage below is driven against, and the snapshots taken of it.
const CACHE: &str = "converging-serverless-cache";
const SNAPSHOT: &str = "converging-serverless-snapshot";
const COPY: &str = "converging-serverless-copy";
/// The destination bucket the export stage writes into.
const BUCKET: &str = "converging-serverless-exports";

/// How many reads a stage is given before this suite calls it unconverged.
///
/// One is what a change owed from the call that answered it needs. The slack is here so a
/// path that needs a later call fails on the count below, with what each read answered,
/// rather than on a single read's assertion.
const MAX_READS: usize = 4;

/// The `awsQueryError` code every not-found below carries
/// (`smithy_query(query="operation",operation="DescribeServerlessCacheSnapshots")`:
/// `ServerlessCacheSnapshotNotFoundFault`, `httpResponseCode` 404).
const SNAPSHOT_NOT_FOUND_CODE: &str = "ServerlessCacheSnapshotNotFoundFault";

/// What the read taken after a stage's starting call must come to answer.
#[derive(Debug, Clone, Copy)]
enum Settled {
    /// The snapshot reports `value` under `path`.
    Reports {
        path: &'static str,
        value: &'static str,
    },
    /// The snapshot is gone: the reader that answers a name it holds nothing for with a
    /// fault answers this HTTP status and `awsQuery` code.
    Gone { status: u16, code: &'static str },
}

impl Settled {
    /// Whether `reply` shows this settled state.
    fn reached(self, reply: &Reply) -> bool {
        match self {
            Settled::Reports { path, value } => {
                reply.status == 200 && reply.text(path) == Some(value)
            }
            Settled::Gone { status, code } => reply.status == status && reply.error_code() == code,
        }
    }
}

/// One stage: the call that asks for a change to a snapshot, the transient status its own
/// answer carries, and what the reads that follow must report.
struct Stage {
    case: &'static str,
    start: &'static str,
    start_request: Vec<(String, String)>,
    /// The transient status the starting call's own answer must carry.
    transient: &'static str,
    /// The read issued after it, and the request it is made with.
    read_request: Vec<(String, String)>,
    settled: Settled,
}

/// Drive one stage and answer with how many READS it took to observe the settled state.
///
/// No owed change is made due through the store and nothing waits: what this counts is what
/// a client pays for a change this service has already carried out.
async fn reads_to_converge(emulator: &Emulator, stage: &Stage) -> usize {
    let started = emulator.call(stage.start, &stage.start_request).await;
    assert_eq!(
        started.status, 200,
        "case {:?}: {} must answer 200, got {} {}",
        stage.case, stage.start, started.status, started.body
    );
    assert_eq!(
        started.text("ServerlessCacheSnapshot/Status"),
        Some(stage.transient),
        "case {:?}: {} must answer with the transient status {:?}, got {:?} in {}",
        stage.case,
        stage.start,
        stage.transient,
        started.text("ServerlessCacheSnapshot/Status"),
        started.body
    );

    let mut answers: Vec<String> = Vec::new();
    for read_count in 1..=MAX_READS {
        let read = emulator
            .call("DescribeServerlessCacheSnapshots", &stage.read_request)
            .await;
        if stage.settled.reached(&read) {
            return read_count;
        }
        answers.push(format!("{} {}", read.status, read.body));
    }
    panic!(
        "case {:?}: DescribeServerlessCacheSnapshots never reported {:?} in {MAX_READS} reads \
         after {}; the reads answered {answers:?}",
        stage.case, stage.settled, stage.start
    );
}

/// A serverless cache of this account, read back until the create has settled it.
///
/// The one stage of the flow whose phase IS held past the call that started it, so the suite
/// waits for the CONDITION rather than for a fixed time.
async fn available_cache(emulator: &Emulator, name: &str) {
    let created = emulator
        .call(
            "CreateServerlessCache",
            &params(&[("ServerlessCacheName", name), ("Engine", "valkey")]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the serverless cache {name} must be created, got {} {}",
        created.status, created.body
    );
    poll_until(
        emulator,
        REGION,
        name,
        "DescribeServerlessCaches reporting the cache available",
        "DescribeServerlessCaches",
        &params(&[("ServerlessCacheName", name)]),
        |reply| reply.text("Status") == Some(state::SERVERLESS_STATUS_AVAILABLE),
    )
    .await;
}

/// The bucket an export stage writes into, created through Amazon S3's own `CreateBucket`:
/// the destination an export resolves is a bucket that service really holds.
async fn create_bucket(emulator: &Emulator, bucket: &str) {
    emulator
        .s3(REGION)
        .create_bucket()
        .bucket(bucket)
        .send()
        .await
        .unwrap_or_else(|error| panic!("Amazon S3 creates the bucket {bucket}: {error}"));
}

/// The stages of the flow, in the order a client drives them.
fn stages() -> [Stage; 4] {
    [
        Stage {
            case: "a snapshot taken of a serverless cache",
            start: "CreateServerlessCacheSnapshot",
            start_request: params(&[
                ("ServerlessCacheSnapshotName", SNAPSHOT),
                ("ServerlessCacheName", CACHE),
            ]),
            transient: state::STATUS_CREATING,
            read_request: params(&[("ServerlessCacheSnapshotName", SNAPSHOT)]),
            settled: Settled::Reports {
                path: "Status",
                value: state::STATUS_AVAILABLE,
            },
        },
        Stage {
            case: "that snapshot exported into a bucket",
            start: "ExportServerlessCacheSnapshot",
            start_request: params(&[
                ("ServerlessCacheSnapshotName", SNAPSHOT),
                ("S3BucketName", BUCKET),
            ]),
            transient: state::SERVERLESS_SNAPSHOT_STATUS_EXPORTING,
            read_request: params(&[("ServerlessCacheSnapshotName", SNAPSHOT)]),
            settled: Settled::Reports {
                path: "Status",
                value: state::STATUS_AVAILABLE,
            },
        },
        Stage {
            case: "that snapshot copied under a second name",
            start: "CopyServerlessCacheSnapshot",
            start_request: params(&[
                ("SourceServerlessCacheSnapshotName", SNAPSHOT),
                ("TargetServerlessCacheSnapshotName", COPY),
            ]),
            transient: state::STATUS_CREATING,
            read_request: params(&[("ServerlessCacheSnapshotName", COPY)]),
            settled: Settled::Reports {
                path: "Status",
                value: state::STATUS_AVAILABLE,
            },
        },
        Stage {
            case: "the source snapshot deleted",
            start: "DeleteServerlessCacheSnapshot",
            start_request: params(&[("ServerlessCacheSnapshotName", SNAPSHOT)]),
            transient: state::STATUS_DELETING,
            read_request: params(&[("ServerlessCacheSnapshotName", SNAPSHOT)]),
            settled: Settled::Gone {
                status: 404,
                code: SNAPSHOT_NOT_FOUND_CODE,
            },
        },
    ]
}

#[tokio::test]
async fn every_serverless_snapshot_stage_converges_for_the_read_that_follows_its_call() {
    let emulator = Emulator::with_s3();
    create_bucket(&emulator, BUCKET).await;
    available_cache(&emulator, CACHE).await;

    // Each stage's starting call depends on the previous stage having converged, so the
    // total below is the cost of the WHOLE walk and not of one leg.
    let stages = stages();
    let mut reads = 0;
    for stage in &stages {
        reads += reads_to_converge(&emulator, stage).await;
    }
    assert_eq!(
        reads,
        stages.len(),
        "case the serverless backup flow: every stage must converge in the ONE read that \
         follows its call, so its {} stages cost {} reads, got {reads}",
        stages.len(),
        stages.len()
    );

    // The copy outlives the snapshot it was taken from: deleting the source takes nothing
    // away from the copy, which is still there and still settled.
    let survivor = emulator
        .call(
            "DescribeServerlessCacheSnapshots",
            &params(&[("ServerlessCacheSnapshotName", COPY)]),
        )
        .await;
    assert_eq!(
        (survivor.status, survivor.text("Status")),
        (200, Some(state::STATUS_AVAILABLE)),
        "case {COPY:?}: the copy must outlive the deletion of its source, still available, got \
         {} {}",
        survivor.status,
        survivor.body
    );
}

/// One refusal row: the operation that resolves a snapshot by name, and the sentence that
/// operation words the modelled not-found fault with.
struct Refusal {
    operation: &'static str,
    /// The request, built from the name the account holds no snapshot under.
    request: fn(&str) -> Vec<(String, String)>,
    /// The sentence that operation answers for `name`.
    message: fn(&str) -> String,
}

/// The four operations that resolve a `ServerlessCacheSnapshotName`, each with the sentence
/// it words the fault with: the READ names the snapshot it was asked for, a COPY states that
/// its SOURCE does not exist, and the two that ACT on a named snapshot state only that none
/// is held under the specified name. Each sentence is spelled out here, as ElastiCache words
/// it, rather than read off the constant the handler answers with.
fn refusals() -> [Refusal; 4] {
    [
        Refusal {
            operation: "DescribeServerlessCacheSnapshots",
            request: |name| params(&[("ServerlessCacheSnapshotName", name)]),
            message: |name| format!("Serverless Cache Snapshot with name {name} not found"),
        },
        Refusal {
            operation: "CopyServerlessCacheSnapshot",
            request: |name| {
                params(&[
                    ("SourceServerlessCacheSnapshotName", name),
                    ("TargetServerlessCacheSnapshotName", "never-held-copy"),
                ])
            },
            message: |_| "Source serverless cache snapshot does not exist.".to_string(),
        },
        Refusal {
            operation: "ExportServerlessCacheSnapshot",
            request: |name| {
                params(&[
                    ("ServerlessCacheSnapshotName", name),
                    ("S3BucketName", BUCKET),
                ])
            },
            message: |_| {
                "Serverless cache snapshot with specified name does not exists.".to_string()
            },
        },
        Refusal {
            operation: "DeleteServerlessCacheSnapshot",
            request: |name| params(&[("ServerlessCacheSnapshotName", name)]),
            message: |_| {
                "Serverless cache snapshot with specified name does not exists.".to_string()
            },
        },
    ]
}

/// Assert one reply is the not-found fault worded as `expected` words it.
fn assert_not_found(case: &str, operation: &str, reply: &Reply, expected: &str) {
    assert_eq!(
        (reply.status, reply.error_code()),
        (404, SNAPSHOT_NOT_FOUND_CODE),
        "case {case:?} / {operation}: expected 404 {SNAPSHOT_NOT_FOUND_CODE}, got {} {}",
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.error_message(),
        expected,
        "case {case:?} / {operation}: expected {expected:?}, got {:?}",
        reply.error_message()
    );
}

#[tokio::test]
async fn the_backup_flow_is_drivable_and_ends_at_the_not_found_contract() {
    let emulator = Emulator::with_s3();
    create_bucket(&emulator, BUCKET).await;
    available_cache(&emulator, CACHE).await;
    for stage in &stages() {
        reads_to_converge(&emulator, stage).await;
    }

    // The axis: the name a request resolves. Each is a name the account never held — one
    // plain, one in mixed case (a snapshot name "is stored as a lowercase string", so the
    // fold cannot turn an unheld name into a held one), one a single character and one at
    // the long end of what the member accepts — and, as the last row, the name the flow
    // above really did hold and deleted, which no longer resolves either.
    let names = [
        "a-snapshot-this-account-never-held".to_string(),
        "A-Snapshot-This-Account-Never-Held".to_string(),
        "z".to_string(),
        "n".repeat(255),
        SNAPSHOT.to_string(),
    ];
    for name in &names {
        for refusal in &refusals() {
            let reply = emulator
                .call(refusal.operation, &(refusal.request)(name))
                .await;
            assert_not_found(name, refusal.operation, &reply, &(refusal.message)(name));
        }
    }

    // And the refusals above are the rule's, not a blanket refusal: the copy the flow made
    // is still described under the name the account DOES hold it under.
    let described = emulator
        .call(
            "DescribeServerlessCacheSnapshots",
            &params(&[("ServerlessCacheSnapshotName", COPY)]),
        )
        .await;
    assert_eq!(
        (
            described.status,
            described.text("ServerlessCacheSnapshotName")
        ),
        (200, Some(COPY)),
        "case {COPY:?}: the snapshot the account DOES hold must still be described, got {} {}",
        described.status,
        described.body
    );
}
