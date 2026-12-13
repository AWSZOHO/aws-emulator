// SPDX-License-Identifier: CC0-1.0

//! A destination that states NO buffering of its own: the delivered object becomes listable in
//! the destination bucket once the interval the SERVICE applies in its place has passed.
//!
//! The rule under test: `BufferingHints` is "the buffering option. If no value is specified,
//! BufferingHints object default values are used", and those values are the member's own
//! documented defaults ("The default value is 5", "The default value is 300") — the same five
//! minutes `CreateDeliveryStream` documents. So a configuration that states nothing, exactly
//! like one that states those defaults, holds its records for that interval and delivers them
//! when it passes. A configuration that states a value of its OWN is honoured as stated,
//! whichever of the two parameters carries it. Neither reading is changed by
//! `TagDeliveryStream` / `UntagDeliveryStream`, which carry no delivery semantics.
//!
//! This is the rule a producer verifies the only way it can: by reading the destination bucket
//! back with `ListObjectsV2` and finding the object its put was accepted for — one entry under
//! the automatic `YYYY/MM/DD/HH` prefix, counted by `KeyCount`, sized at the bytes the buffer
//! delivered. What the sibling suites add is the other end of the same rule: that a window a
//! configuration DOES state is the whole wait its records get ([`super::hint_ceiling`],
//! [`super::long_interval_is_the_whole_wait`]), and what else the listing entry carries
//! ([`super::delivered_listing_entry`]).
//!
//! No case here sleeps a window out or reads the wall clock: a destination that asked for a
//! window of its own is read right after its own put, where it must hold nothing; the rows
//! that wait on the service's own interval have that clock DRIVEN
//! ([`Emulator::bring_buffer_due`]) and are then polled until their listing describes their
//! object, on a deadline many times any window a row asks for.

use std::time::{Duration, Instant};

use serde_json::json;

use super::hint_ceiling::{change_and_remove_tags, Tagging};
use super::{await_active, destination, Member};
use crate::destination_delivery::{carries_time_prefix, Emulator};

/// `BufferingHints$SizeInMBs` at its documented default: "The default value is 5."
const DEFAULT_SIZE: i64 = 5;

/// `BufferingHints$IntervalInSeconds` at its documented default: "The default value is 300."
const DEFAULT_INTERVAL: i64 = 300;

/// A `SizeInMBs` of the caller's own, inside the published range 1..128
/// (`smithy_query(query="shape", shape="SizeInMBs")`) and far above what one small record
/// holds: a configuration stating it asks for the interval beside it.
const STATED_SIZE: i64 = 64;

/// An `IntervalInSeconds` of the caller's own, inside the published range 0..900
/// (`smithy_query(query="shape", shape="IntervalInSeconds")`) and minutes away, so a row
/// stating it is still buffering while the case runs.
const STATED_INTERVAL: i64 = 120;

/// How long a row that states no buffering is polled for its object before the case fails:
/// many times the span a flush whose interval has already passed takes, so a loaded machine
/// does not fail a delivery the clock would have made. It bounds nothing the case measures.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(120);

/// How often the destination's listing is read while waiting.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The element names of the `ListBucketResult` body this suite reads.
const KEY: &str = "Key";
const KEY_COUNT: &str = "KeyCount";
const SIZE: &str = "Size";

/// What a row's configuration asks for, and so when its destination may hold an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asks {
    /// Nothing: no `BufferingHints`, or the two parameters at the values the service applies
    /// anyway — so the buffer is held for the interval the SERVICE applies, which the case
    /// drives rather than waits out, and the object becomes listable.
    NoWindowOfItsOwn,
    /// A window of its own, minutes away: its records are held for the whole case.
    AWindowOfItsOwn,
}

/// One case: which destination member carries the location, how the hints are spelled, what
/// happens to the stream's tags, and what the configuration asks for.
struct Row {
    case: &'static str,
    member: Member,
    /// `BufferingHints` as `(SizeInMBs, IntervalInSeconds)`; `None` leaves the member out.
    hints: Option<(i64, i64)>,
    tagging: Tagging,
    /// The records put, one `PutRecord` each, in arrival order.
    records: &'static [&'static str],
    asks: Asks,
}

/// The cases.
///
/// The rows differ along what the rule generalises over: HOW the buffering is spelled (both
/// documented defaults stated explicitly, the member left out altogether, a size of the
/// caller's own beside the default interval, and an interval of the caller's own), WHICH
/// destination member carries the location (the extended Amazon S3 member, the plain one, and
/// the `S3Configuration` every record of an Amazon Redshift destination passes through),
/// whether the stream's tags are changed and then removed between the create and the put, and
/// how many records of what lengths one buffer holds — which is what the listed entry's `Size`
/// is read against. The published ranges are `SizeInMBs` 1..128 and `IntervalInSeconds` 0..900
/// and the defaults are `BufferingHints`' own (`smithy_query(query="shape",
/// shape="BufferingHints,SizeInMBs,IntervalInSeconds")`).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the documented defaults stated explicitly, with the tags changed and then \
                   removed",
            member: Member::ExtendedS3,
            hints: Some((DEFAULT_SIZE, DEFAULT_INTERVAL)),
            tagging: Tagging::ChangedAndRemoved,
            records: &["one record a producer put into a defaulted stream"],
            asks: Asks::NoWindowOfItsOwn,
        },
        Row {
            case: "no BufferingHints member at all, never tagged, two records of different \
                   lengths",
            member: Member::ExtendedS3,
            hints: None,
            tagging: Tagging::Untouched,
            records: &["short", "a considerably longer record than the first"],
            asks: Asks::NoWindowOfItsOwn,
        },
        Row {
            case: "the same defaults stated explicitly on the plain Amazon S3 member",
            member: Member::PlainS3,
            hints: Some((DEFAULT_SIZE, DEFAULT_INTERVAL)),
            tagging: Tagging::Untouched,
            records: &["a record through the deprecated destination member"],
            asks: Asks::NoWindowOfItsOwn,
        },
        Row {
            case: "the same defaults on the S3 location of an Amazon Redshift destination",
            member: Member::RedshiftS3,
            hints: Some((DEFAULT_SIZE, DEFAULT_INTERVAL)),
            tagging: Tagging::ChangedAndRemoved,
            records: &["a", "bb", "ccc"],
            asks: Asks::NoWindowOfItsOwn,
        },
        Row {
            case: "the default interval stated beside a size of the caller's own",
            member: Member::ExtendedS3,
            hints: Some((STATED_SIZE, DEFAULT_INTERVAL)),
            tagging: Tagging::ChangedAndRemoved,
            records: &["a record held for the interval its configuration asked for"],
            asks: Asks::AWindowOfItsOwn,
        },
        Row {
            case: "an interval of the caller's own under the documented default size",
            member: Member::ExtendedS3,
            hints: Some((DEFAULT_SIZE, STATED_INTERVAL)),
            tagging: Tagging::Untouched,
            records: &["another record held for the interval it asked for"],
            asks: Asks::AWindowOfItsOwn,
        },
    ]
}

/// One row under test: its stream, the bucket it delivers into, and what its producer put.
struct Leg {
    case: &'static str,
    stream: String,
    /// The bucket the row delivers into, its own so the whole-bucket listing is per case.
    bucket: String,
    /// The `Prefix` its destination is configured with, which every key it delivers carries.
    prefix: String,
    /// The records put, in arrival order.
    records: Vec<Vec<u8>>,
    tagging: Tagging,
    asks: Asks,
}

impl Leg {
    /// The bytes the delivered object carries: the buffer's records in arrival order, which is
    /// what an `UNCOMPRESSED` destination with no processing writes.
    fn delivered(&self) -> Vec<u8> {
        self.records.concat()
    }
}

#[tokio::test]
async fn a_destination_that_states_no_buffering_delivers_a_listable_object() {
    let emulator = Emulator::new();

    // Every stream is created before any of them is awaited, so the suite spends ONE clock-owed
    // CREATING -> ACTIVE span rather than one per row.
    let mut legs: Vec<Leg> = Vec::new();
    for (ordinal, row) in rows().into_iter().enumerate() {
        let bucket = format!("unstated-window-bucket-{ordinal}");
        let stream = format!("unstated-window-stream-{ordinal}");
        let prefix = format!("row-{ordinal}/");
        emulator.create_bucket(&bucket).await;
        let mut request = json!({
            "DeliveryStreamName": &stream,
            "DeliveryStreamType": "DirectPut",
        });
        request[row.member.wire()] = destination(row.member, &bucket, &prefix, row.hints);
        emulator.firehose_ok("CreateDeliveryStream", request).await;
        legs.push(Leg {
            case: row.case,
            stream,
            bucket,
            prefix,
            records: row
                .records
                .iter()
                .map(|record| record.as_bytes().to_vec())
                .collect(),
            tagging: row.tagging,
            asks: row.asks,
        });
    }
    for leg in &legs {
        await_active(&emulator, leg.case, &leg.stream).await;
    }

    // The tag mutations, before anything is put: a stream whose tags were changed and then
    // removed is the same stream as far as its destination is concerned.
    for leg in legs
        .iter()
        .filter(|leg| leg.tagging == Tagging::ChangedAndRemoved)
    {
        change_and_remove_tags(&emulator, leg.case, &leg.stream).await;
    }

    // The puts. A put is the only Firehose call a producer makes, so what follows is what the
    // delivery clock did with the records these accepted. A destination that asked for a window
    // of its own is read right after its own put, where that window is still running.
    for leg in &legs {
        for record in &leg.records {
            let (status, answered) = emulator.put_record(&leg.stream, record).await;
            assert_eq!(
                status, 200,
                "case {:?}: the put must be accepted, got {answered:?}",
                leg.case
            );
        }
        if leg.asks == Asks::AWindowOfItsOwn {
            let keys = emulator.keys_under(&leg.bucket, &leg.prefix).await;
            assert!(
                keys.is_empty(),
                "case {:?}: the window this destination asked for is not collapsed into the \
                 put that opened its buffer, got {keys:?}",
                leg.case
            );
        }
    }

    // Every row that asked for no window of its own is listable once the interval the service
    // applies has passed: the case drives that clock and then reads the destination bucket
    // back, which is the producer's own reading of the delivery its put was accepted for.
    for leg in legs
        .iter()
        .filter(|leg| leg.asks == Asks::NoWindowOfItsOwn)
    {
        emulator.bring_buffer_due(&leg.stream);
    }
    for leg in legs
        .iter()
        .filter(|leg| leg.asks == Asks::NoWindowOfItsOwn)
    {
        assert_listed(&emulator, leg).await;
    }

    // And every row that asked for a window of minutes is still holding its records now that
    // those have been delivered and read: an interval a configuration states is not traded for
    // the seconds a reader of the destination happens to wait.
    for leg in legs
        .iter()
        .filter(|leg| leg.asks == Asks::AWindowOfItsOwn)
    {
        let keys = emulator.keys_under(&leg.bucket, &leg.prefix).await;
        assert!(
            keys.is_empty(),
            "case {:?}: the interval this destination asked for is still running once the \
             defaulted rows of the case have been written, got {keys:?}",
            leg.case
        );
    }
}

/// Poll `leg`'s destination bucket until its `ListObjectsV2` describes the one object its
/// buffer became — counted by `KeyCount`, keyed under the configured prefix and the automatic
/// `YYYY/MM/DD/HH` segments, and sized at the bytes delivered — or fail naming the case once
/// [`DELIVERY_DEADLINE`] has passed.
async fn assert_listed(emulator: &Emulator, leg: &Leg) {
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    let listed = loop {
        let listed = emulator.listing_elements(&leg.bucket).await;
        if !values(&listed, KEY).is_empty() {
            break listed;
        }
        assert!(
            Instant::now() < deadline,
            "case {:?}: expected the record(s) put to be listable in {}, its listing holds \
             nothing",
            leg.case,
            leg.bucket
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };

    let keys = values(&listed, KEY);
    assert_eq!(
        keys.len(),
        1,
        "case {:?}: one flushed buffer is one object, got {keys:?}",
        leg.case
    );
    assert_eq!(
        values(&listed, KEY_COUNT),
        vec!["1".to_string()],
        "case {:?}: the page counts the key it lists, got {listed:?}",
        leg.case
    );
    let key = &keys[0];
    assert!(
        carries_time_prefix(key, &leg.prefix),
        "case {:?}: expected a key under {:?} and the automatic YYYY/MM/DD/HH prefix, got \
         {key:?}",
        leg.case,
        leg.prefix
    );
    let delivered = leg.delivered();
    assert_eq!(
        values(&listed, SIZE),
        vec![delivered.len().to_string()],
        "case {:?}: the entry sizes the {} record(s) delivered, got {listed:?}",
        leg.case,
        leg.records.len()
    );
    let stored = emulator.object(&leg.bucket, key).await;
    assert!(
        stored == delivered,
        "case {:?}: the listed object holds the buffer's {} record(s) in arrival order ({} \
         bytes), got {} bytes",
        leg.case,
        leg.records.len(),
        delivered.len(),
        stored.len()
    );
}

/// The text of every `name` element of a listing, in document order.
fn values(listed: &[(String, String)], name: &str) -> Vec<String> {
    listed
        .iter()
        .filter(|(element, _)| element == name)
        .map(|(_, text)| text.clone())
        .collect()
}
