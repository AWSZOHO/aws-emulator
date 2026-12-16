// SPDX-License-Identifier: CC0-1.0

//! Where a record a destination could not place is written: the error output type is a SEGMENT
//! of the `ErrorOutputPrefix`, whichever prefix the destination configured.
//!
//! The rule under test: a failed record is written under "a prefix that Firehose evaluates and
//! adds to failed records before writing them to S3" (`ErrorOutputPrefix`), and what that
//! evaluation adds is the error output type — the value the `!{firehose:error-output-type}`
//! namespace carries, which is `processing-failed` for a record the destination's own data
//! processing could not place. A prefix that NAMES that namespace carries the type exactly where
//! the prefix puts it; one that does not gets it appended as a further segment, which for a
//! destination configuring no prefix at all is the whole prefix — "with
//! `AmazonOpenSearchService-failed/` appended to the key prefix" is how `S3BackupMode` states
//! the same addition for the one destination family whose documentation spells it out. So the
//! records of each failure class live under their own segment of the prefix, and a consumer
//! reading that segment reads the records that failed that way and nothing else.
//!
//! The rows differ along what the rule generalises over: whether the destination configures an
//! `ErrorOutputPrefix` at all, how deep the one it configures is, whether it names the
//! error-output-type namespace, where in the prefix that namespace sits, and whether the prefix
//! carries a `!{timestamp:...}` expansion beside it.
//!
//! Each row's records fail because its destination enables a `Decompression` processor and the
//! record is not framed in the format that processor inflates, which is a failure this crate
//! reaches without any other service: it is the prefix each failure is written under that is
//! under test, not which processor judged it.

use std::time::{Duration, Instant};

use serde_json::json;

use crate::cloudwatch_logs_pipeline_delivery::{as_cloudwatch_logs, decompression, processing};
use crate::delivery_stream_lifecycle::ROLE_ARN;
use crate::destination_delivery::Emulator;

/// The bucket every row delivers into.
const BUCKET: &str = "error-output-type-segment";

/// The last segment of where a row's successfully delivered objects would go. It carries no
/// expression, so every row's `ErrorOutputPrefix` is free to carry none either
/// (`crate::prefix_expression_rules` tables that constraint).
const DATA_PREFIX: &str = "landed/";

/// What the `firehose:error-output-type` namespace expands to for a record the destination's own
/// data processing could not place.
const PROCESSING_FAILED: &str = "processing-failed";

/// How long the error output is waited for before a row fails: far longer than the emulator's
/// own delivery span, so a loaded host delays a row instead of failing it.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(30);

/// How often the destination is read while waiting.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One row: the `ErrorOutputPrefix` a destination configures and the prefix its failed records
/// are then written under.
struct Row {
    case: &'static str,
    /// The stream this row creates, which is also the first segment of its configured prefix —
    /// so one bucket holds every row's error output without one row reading another's.
    stream: &'static str,
    /// The `ErrorOutputPrefix` as configured, `{leg}` standing for this row's own first
    /// segment, and `None` for a destination that configures none.
    configured: Option<&'static str>,
    /// What that prefix expands to, `{leg}` likewise: the key of this row's error output starts
    /// with it.
    expanded: &'static str,
}

/// The rows under test.
const ROWS: &[Row] = &[
    Row {
        case: "no error output prefix at all, so the output type is the whole prefix",
        stream: "eot-none",
        configured: None,
        expanded: "processing-failed/",
    },
    Row {
        case: "a one-segment prefix naming no output type",
        stream: "eot-plain",
        configured: Some("{leg}"),
        expanded: "{leg}processing-failed/",
    },
    Row {
        case: "a deeper prefix naming no output type",
        stream: "eot-deep",
        configured: Some("{leg}refused/again/"),
        expanded: "{leg}refused/again/processing-failed/",
    },
    Row {
        case: "a prefix naming the output type as its last segment",
        stream: "eot-named",
        configured: Some("{leg}!{firehose:error-output-type}/"),
        expanded: "{leg}processing-failed/",
    },
    Row {
        case: "a prefix naming the output type inside a segment of literal text",
        stream: "eot-inline",
        configured: Some("{leg}why=!{firehose:error-output-type}-x/"),
        expanded: "{leg}why=processing-failed-x/",
    },
    Row {
        case: "a prefix carrying a timestamp expansion and no output type",
        stream: "eot-stamped",
        configured: Some("{leg}y=!{timestamp:yyyy}/"),
        expanded: "{leg}y=",
    },
];

impl Row {
    /// This row's own first segment, which every key it writes sits under.
    fn leg(&self) -> String {
        format!("{}/", self.stream)
    }

    /// The configured prefix, with `{leg}` resolved.
    fn configured_prefix(&self) -> Option<String> {
        self.configured
            .map(|configured| configured.replace("{leg}", &self.leg()))
    }

    /// What the key of this row's error output starts with.
    fn expected_prefix(&self) -> String {
        self.expanded.replace("{leg}", &self.leg())
    }

    /// Where this row's error output is looked for: its own leg, or the output type itself for
    /// the row that configures no prefix at all.
    fn search_prefix(&self) -> String {
        match self.configured {
            Some(_) => self.leg(),
            None => format!("{PROCESSING_FAILED}/"),
        }
    }

    /// Where this row's successfully delivered objects would go.
    fn data_prefix(&self) -> String {
        format!("{}{DATA_PREFIX}", self.leg())
    }
}

/// The destination of `row`: a plain `Prefix`, the row's own `ErrorOutputPrefix`, and a
/// `Decompression` processor whose format the record below is not framed in.
fn destination(row: &Row) -> serde_json::Value {
    let mut config = json!({
        "RoleARN": ROLE_ARN,
        "BucketARN": format!("arn:aws:s3:::{BUCKET}"),
        "Prefix": row.data_prefix(),
        "CompressionFormat": "UNCOMPRESSED",
        // The shortest buffering the hints admit, so one put is one object.
        "BufferingHints": { "SizeInMBs": 1, "IntervalInSeconds": 0 },
        "ProcessingConfiguration": processing(true, vec![decompression()]),
    });
    if let Some(prefix) = row.configured_prefix() {
        config["ErrorOutputPrefix"] = json!(prefix);
    }
    config
}

#[tokio::test]
async fn the_error_output_type_is_a_segment_of_every_error_output_prefix() {
    let emulator = Emulator::new();
    emulator.create_bucket(BUCKET).await;

    // Every stream is created before any of them is awaited, so the suite spends ONE
    // `CREATING` -> `ACTIVE` span rather than one per row.
    for row in ROWS {
        emulator
            .firehose_ok(
                "CreateDeliveryStream",
                json!({
                    "DeliveryStreamName": row.stream,
                    "DeliveryStreamType": "DirectPut",
                    "ExtendedS3DestinationConfiguration": destination(row),
                }),
            )
            .await;
    }
    for row in ROWS {
        emulator.await_active(row.stream).await;
    }

    // A record no `Decompression` processor can inflate: the destination's own data processing
    // cannot place it, so it is the error output that receives it.
    for row in ROWS {
        let _caller = as_cloudwatch_logs(&emulator);
        let (status, answered) = emulator
            .put_record(row.stream, b"not a gzip frame at all")
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: the put must be accepted, got {status} {answered}",
            row.case
        );
    }
    for row in ROWS {
        emulator.bring_buffer_due(row.stream);
    }

    for row in ROWS {
        let expected = row.expected_prefix();
        let search = row.search_prefix();
        let deadline = Instant::now() + DELIVERY_DEADLINE;
        let keys = loop {
            let keys = emulator.keys_under(BUCKET, &search).await;
            if !keys.is_empty() {
                break keys;
            }
            assert!(
                Instant::now() < deadline,
                "case {:?}: the error output must be written under {expected:?}; the bucket \
                 holds {:?}",
                row.case,
                emulator.keys_under(BUCKET, "").await
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        };
        for key in &keys {
            assert!(
                key.starts_with(&expected),
                "case {:?}: expected the error output under {expected:?}, got {key:?}",
                row.case
            );
            assert!(
                key.contains(PROCESSING_FAILED),
                "case {:?}: the key names why the record is in the error output, got {key:?}",
                row.case
            );
        }
        // And nothing of this row reached the data prefix: a record the processing could not
        // place is not delivered as if it had been.
        let delivered = emulator.keys_under(BUCKET, &row.data_prefix()).await;
        assert!(
            delivered.is_empty(),
            "case {:?}: a failed record reaches no data prefix, got {delivered:?}",
            row.case
        );
    }
}
