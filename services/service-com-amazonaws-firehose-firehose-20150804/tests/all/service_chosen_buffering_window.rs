// SPDX-License-Identifier: CC0-1.0

//! A destination that asked for NO buffering window of its own delivers on the emulator's own
//! clock: the record a put accepted becomes a listable object in the destination bucket with
//! no further call from the producer, and nothing driving that clock for it.
//!
//! The rule under test: `BufferingHints` is "the buffering option. If no value is specified,
//! BufferingHints object default values are used", so a configuration that states no hints, one
//! that states neither parameter, and one that states nothing but the values the service applies
//! anyway ("The default value is 5", "The default value is 300") are ONE configuration — none of
//! them asks for a window of its own, so the window in force is the SERVICE's, and which value
//! the service holds such a buffer for is its own ("These options are treated as hints, and
//! therefore Firehose might choose to use different values when it is optimal"). This emulator
//! chooses a span a producer can observe: the records such a put accepted are written to the
//! destination, and listable there, within it. A configuration that states a value of its OWN —
//! an interval of the caller's own, or the service's default interval beside a `SizeInMBs` of the
//! caller's own — has configured its buffering, and that interval is the whole wait its records
//! get. `TagDeliveryStream` / `UntagDeliveryStream` carry no delivery semantics, so a stream
//! whose tags were changed and whose last tag was removed delivers exactly as one never tagged.
//!
//! What this suite adds to the `buffering_hints` family: those suites DRIVE the service's window
//! (`Emulator::bring_buffer_due`) rather than letting it pass, so none of them reads what a
//! producer reads. A producer makes no Firehose call after its put and has no clock to drive: it
//! puts a record and then polls `ListObjectsV2` on the destination bucket. That is what every row
//! here does, which is the one reading that distinguishes a delivery from a buffer nobody will
//! ever flush.
//!
//! No case sleeps a window out or reads the wall clock: each destination is read right after its
//! own put, where nothing may have been delivered yet, the rows that are owed a delivery are
//! POLLED until their listing describes their object on a deadline many times the span the
//! service holds such a buffer for, and the rows asking for a window of their own are read again
//! once those have been written — an event, not an instant.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::delivery_stream_lifecycle::ROLE_ARN;
use crate::destination_delivery::{carries_time_prefix, Emulator};

/// `BufferingHints$SizeInMBs` at its documented default: "The default value is 5."
const DEFAULT_SIZE: i64 = 5;

/// `BufferingHints$IntervalInSeconds` at its documented default: "The default value is 300."
const DEFAULT_INTERVAL: i64 = 300;

/// A `SizeInMBs` of the caller's own, inside the published range 1..128
/// (`smithy_query(query="shape", shape="SizeInMBs")`) and far above anything a row here puts.
const STATED_SIZE: i64 = 64;

/// An `IntervalInSeconds` of the caller's own, inside the published range 0..900
/// (`smithy_query(query="shape", shape="IntervalInSeconds")`) and minutes away, so a row stating
/// it is still buffering for the whole case.
const STATED_INTERVAL: i64 = 120;

/// How long a row that is owed a delivery is polled before the case fails: many times the span
/// the service holds such a buffer for, so a loaded machine never fails a delivery the clock
/// would have made. It bounds nothing the case measures.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(60);

/// How often the destination's listing is read while waiting.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The element names of the `ListBucketResult` body this suite reads.
const KEY: &str = "Key";
const KEY_COUNT: &str = "KeyCount";
const SIZE: &str = "Size";

/// Which destination member of `CreateDeliveryStreamInput` carries the Amazon S3 location whose
/// buffering is under test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Member {
    /// `S3DestinationConfiguration`, the plain Amazon S3 destination.
    PlainS3,
    /// `ExtendedS3DestinationConfiguration`.
    ExtendedS3,
}

impl Member {
    /// The `CreateDeliveryStreamInput` member this destination is sent as.
    fn wire(self) -> &'static str {
        match self {
            Member::PlainS3 => "S3DestinationConfiguration",
            Member::ExtendedS3 => "ExtendedS3DestinationConfiguration",
        }
    }
}

/// What a row's configuration asks for, which is what its destination owes its producer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asks {
    /// No window of its own, so the records are delivered on the window the SERVICE applies —
    /// which the row waits for exactly as a producer does.
    NoWindowOfItsOwn,
    /// A window of its own, minutes away: its records are held for the whole case.
    AWindowOfItsOwn,
}

/// What the stream's tags are made to do between the create and the put.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tagging {
    /// Nothing: the stream is never tagged.
    Untouched,
    /// Tagged, re-tagged with another value, and then stripped of its last tag.
    ChangedAndRemoved,
}

/// How a row's create spells the `BufferingHints` member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hints {
    /// The member is left out altogether.
    Absent,
    /// The member is present, stating the parameters named here and leaving out the rest —
    /// both left out being the empty structure, which states nothing either.
    Stated {
        size: Option<i64>,
        interval: Option<i64>,
    },
}

/// One case: how the destination's buffering is spelled, which member carries it, what happens
/// to the stream's tags, what its producer puts, and what the configuration asks for.
struct Row {
    case: &'static str,
    member: Member,
    hints: Hints,
    tagging: Tagging,
    /// The records put, one `PutRecord` each, in arrival order.
    records: &'static [&'static str],
    asks: Asks,
}

/// The cases.
///
/// The rows differ along what the rule generalises over: HOW the buffering is spelled (both
/// documented defaults stated explicitly, an empty `BufferingHints` structure, each default
/// stated on its own, the member left out altogether, a size of the caller's own beside the
/// default interval, and an interval of the caller's own), WHICH member carries the Amazon S3
/// location, whether the stream's tags are changed and the last one removed between the create
/// and the put, and how many records of what lengths one buffer holds — which is what the listed
/// entry's `Size` is read against. The published ranges are `SizeInMBs` 1..128 and
/// `IntervalInSeconds` 0..900 and the defaults are `BufferingHints`' own
/// (`smithy_query(query="shape", shape="BufferingHints,SizeInMBs,IntervalInSeconds")`).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the documented defaults stated explicitly, with the tags changed and then \
                   removed",
            member: Member::ExtendedS3,
            hints: Hints::Stated {
                size: Some(DEFAULT_SIZE),
                interval: Some(DEFAULT_INTERVAL),
            },
            tagging: Tagging::ChangedAndRemoved,
            records: &["one record a producer put into a defaulted stream"],
            asks: Asks::NoWindowOfItsOwn,
        },
        Row {
            case: "no BufferingHints member at all, with two records of different lengths",
            member: Member::ExtendedS3,
            hints: Hints::Absent,
            tagging: Tagging::Untouched,
            records: &["short", "a considerably longer record than the first"],
            asks: Asks::NoWindowOfItsOwn,
        },
        Row {
            case: "an empty BufferingHints structure, which states neither parameter",
            member: Member::ExtendedS3,
            hints: Hints::Stated {
                size: None,
                interval: None,
            },
            tagging: Tagging::ChangedAndRemoved,
            records: &["a record under hints that state nothing"],
            asks: Asks::NoWindowOfItsOwn,
        },
        Row {
            case: "the documented default interval alone, on the plain Amazon S3 member",
            member: Member::PlainS3,
            hints: Hints::Stated {
                size: None,
                interval: Some(DEFAULT_INTERVAL),
            },
            tagging: Tagging::Untouched,
            records: &["a record through the deprecated destination member"],
            asks: Asks::NoWindowOfItsOwn,
        },
        Row {
            case: "the documented default size alone, with three records",
            member: Member::ExtendedS3,
            hints: Hints::Stated {
                size: Some(DEFAULT_SIZE),
                interval: None,
            },
            tagging: Tagging::ChangedAndRemoved,
            records: &["a", "bb", "ccc"],
            asks: Asks::NoWindowOfItsOwn,
        },
        Row {
            case: "the default interval stated beside a size of the caller's own",
            member: Member::ExtendedS3,
            hints: Hints::Stated {
                size: Some(STATED_SIZE),
                interval: Some(DEFAULT_INTERVAL),
            },
            tagging: Tagging::ChangedAndRemoved,
            records: &["a record held for the interval its configuration asked for"],
            asks: Asks::AWindowOfItsOwn,
        },
        Row {
            case: "an interval of the caller's own under the documented default size",
            member: Member::PlainS3,
            hints: Hints::Stated {
                size: Some(DEFAULT_SIZE),
                interval: Some(STATED_INTERVAL),
            },
            tagging: Tagging::Untouched,
            records: &["another record held for the interval it asked for"],
            asks: Asks::AWindowOfItsOwn,
        },
    ]
}

/// One row under test: its stream, where it delivers, and what its producer put.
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
async fn a_destination_that_asked_for_no_window_delivers_on_the_services_own_clock() {
    let emulator = Emulator::new();

    // Every stream is created before any of them is awaited, so the suite spends ONE clock-owed
    // CREATING -> ACTIVE span rather than one per row.
    let mut legs: Vec<Leg> = Vec::new();
    for (ordinal, row) in rows().into_iter().enumerate() {
        let bucket = format!("service-window-bucket-{ordinal}");
        let stream = format!("service-window-stream-{ordinal}");
        let prefix = format!("row-{ordinal}/");
        emulator.create_bucket(&bucket).await;
        let mut request = json!({
            "DeliveryStreamName": &stream,
            "DeliveryStreamType": "DirectPut",
        });
        request[row.member.wire()] = destination(&bucket, &prefix, row.hints);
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
        emulator.await_active(&leg.stream).await;
    }

    // The tag mutations, before anything is put: a stream whose tags were changed and whose last
    // tag was removed is the same stream as far as its destination is concerned.
    for leg in legs
        .iter()
        .filter(|leg| leg.tagging == Tagging::ChangedAndRemoved)
    {
        change_and_remove_tags(&emulator, leg.case, &leg.stream).await;
    }

    // The puts, which are the last Firehose call any of these producers makes.
    for leg in &legs {
        for record in &leg.records {
            let (status, answered) = emulator.put_record(&leg.stream, record).await;
            assert_eq!(
                status, 200,
                "case {:?}: the put must be accepted, got {answered:?}",
                leg.case
            );
        }
        let keys = emulator.keys_under(&leg.bucket, &leg.prefix).await;
        assert!(
            keys.is_empty(),
            "case {:?}: no window is collapsed into the put that opened the buffer, got \
             {keys:?}",
            leg.case
        );
    }

    // Every row that asked for no window of its own is listable once the window the service
    // applies has passed — read the way a producer reads it, with nothing driving that clock.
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

/// The Amazon S3 destination configuration one row is created with: a location in `bucket` under
/// `prefix`, carrying the `BufferingHints` member the row spells, where it spells one.
fn destination(bucket: &str, prefix: &str, hints: Hints) -> Value {
    let mut config = json!({
        "RoleARN": ROLE_ARN,
        "BucketARN": format!("arn:aws:s3:::{bucket}"),
        "Prefix": prefix,
        "CompressionFormat": "UNCOMPRESSED",
    });
    if let Hints::Stated { size, interval } = hints {
        let mut stated = serde_json::Map::new();
        if let Some(size) = size {
            stated.insert("SizeInMBs".to_string(), json!(size));
        }
        if let Some(interval) = interval {
            stated.insert("IntervalInSeconds".to_string(), json!(interval));
        }
        config["BufferingHints"] = Value::Object(stated);
    }
    config
}

/// Tag `stream`, change that tag's value, and then remove the last tag it carries.
async fn change_and_remove_tags(emulator: &Emulator, case: &str, stream: &str) {
    for value in ["first", "second"] {
        emulator
            .firehose_ok(
                "TagDeliveryStream",
                json!({
                    "DeliveryStreamName": stream,
                    "Tags": [{ "Key": "stage", "Value": value }],
                }),
            )
            .await;
    }
    emulator
        .firehose_ok(
            "UntagDeliveryStream",
            json!({ "DeliveryStreamName": stream, "TagKeys": ["stage"] }),
        )
        .await;
    let listed = emulator
        .firehose_ok(
            "ListTagsForDeliveryStream",
            json!({ "DeliveryStreamName": stream }),
        )
        .await;
    let tags = listed["Tags"].as_array().cloned().unwrap_or_default();
    assert!(
        tags.is_empty(),
        "case {case:?}: the last tag was removed, so none is left, got {tags:?}"
    );
}

/// Poll `leg`'s destination bucket until its `ListObjectsV2` describes the one object its buffer
/// became — counted by `KeyCount`, keyed under the configured prefix and the automatic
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
