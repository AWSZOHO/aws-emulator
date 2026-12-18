// SPDX-License-Identifier: CC0-1.0

//! How far back the retention period a streaming-session range end is bounded by
//! REACHES, and which refusal an empty window inside it draws.
//!
//! The rule both streaming-session operations follow: the only bound a session
//! range carries beyond its own two timestamps is that a SERVER-stamped end must
//! fall inside the addressed stream's retention period, and that period reaches
//! back over the media the archive still holds as well as over the stream's
//! `DataRetentionInHours` — media a read can still serve is media the stream
//! still retains. So a window older than that retention SPAN is not out of
//! retention while the archive still holds media that old: it is a window the
//! period admits, and when it holds no fragment the answer is the absence the
//! operations model — HTTP 404 `ResourceNotFoundException` with one entirely
//! fixed sentence — rather than the argument refusal that names the end. Only a
//! server-stamped end before BOTH the span and the oldest fragment the archive
//! holds is that argument refusal, and a producer-stamped range carries instants
//! this service never stamped, so the period bounds it nowhere.
//!
//! Each row is driven through both session operations, in both playback modes
//! that carry a range, on both timestamps a selector reads, against streams whose
//! archives sit differently relative to their retention span — older than it,
//! inside it, and absent altogether. Every request walks the real router:
//! routing, restJson1 deserialization, constraint validation and the handler.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader as archived_media;
use smithy_server_runtime::MultiServiceRouter;

use archived_media::state::{service_state, ArchivedStream, StoredFragment};

use crate::archived_media_read_path::{media, register_stream};

/// The region every request in this suite is signed for, which is the region the
/// streams below are registered in.
const REGION: &str = "us-east-1";

/// The endpoint every request addresses: this emulator, on loopback.
const EMULATOR_ENDPOINT: &str = "127.0.0.1:9297";

/// A fragment number shaped like a real one: a long, increasing decimal, as the
/// modelled `FragmentNumberString` (`^[0-9]+$`) admits.
const FRAGMENT_BASE: u64 = 9_134_385_233_318_143_200;

/// One hour, in seconds.
const HOUR_SECS: i64 = 60 * 60;

/// One minute, in seconds.
const MINUTE_SECS: i64 = 60;

/// The sentence a session request over a window the archive holds no fragment in
/// is answered with — entirely fixed text, naming neither the stream, nor the
/// window, nor any timestamp
/// (`smithy_query(query="doc",shape="ResourceNotFoundException")`: the two
/// streaming-session operations "throw this error if a session with a
/// `PlaybackMode` of `ON_DEMAND` or `LIVE_REPLAY` is requested for a stream that
/// has no fragments within the requested time range").
const NO_FRAGMENTS: &str = "No fragments found in the stream for the streaming request.";

/// The error shape the absence above travels as, with HTTP 404
/// (`smithy_query(query="operation",operation="GetDASHStreamingSessionURL")`:
/// `ResourceNotFoundException`, client, httpError 404).
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The error shape a range the stream cannot be asked about travels as, with HTTP
/// 400 (`smithy_query(query="operation",operation="GetDASHStreamingSessionURL")`:
/// `InvalidArgumentException`, client, httpError 400).
const INVALID_ARGUMENT: &str = "InvalidArgumentException";

/// The sentence a session request whose server-stamped `EndTimestamp` lies before
/// the stream's retention period is refused with: fixed text around that end in
/// epoch milliseconds, which is its one variable part, taken from the request.
fn out_of_retention(end_secs: i64) -> String {
    format!(
        "End timestamp {} is outside of the stream retention period.",
        end_secs * 1_000
    )
}

/// One streaming-session operation: its route, the member it carries its fragment
/// selector in, and the member its session URL is reported in.
struct SessionOperation {
    path: &'static str,
    selector_member: &'static str,
    url_member: &'static str,
}

/// Both operations that mint a streaming session over a timestamp range. The rule
/// is the stream's, so neither protocol may differ on it.
const SESSION_OPERATIONS: &[SessionOperation] = &[
    SessionOperation {
        path: "/getHLSStreamingSessionURL",
        selector_member: "HLSFragmentSelector",
        url_member: "HLSStreamingSessionURL",
    },
    SessionOperation {
        path: "/getDASHStreamingSessionURL",
        selector_member: "DASHFragmentSelector",
        url_member: "DASHStreamingSessionURL",
    },
];

/// The playback modes whose session carries a timestamp range, which are the modes
/// this rule is stated for
/// (`smithy_query(query="doc",shape="ResourceNotFoundException")`: "a session with
/// a `PlaybackMode` of `ON_DEMAND` or `LIVE_REPLAY`").
const RANGED_PLAYBACK_MODES: [&str; 2] = ["ON_DEMAND", "LIVE_REPLAY"];

/// Which of a fragment's two timestamps a selector may read
/// (`smithy_query(query="shape",shape="FragmentSelectorType")`). Only the one this
/// service stamps itself is bounded by the retention period.
const SERVER_TIMESTAMP: &str = "SERVER_TIMESTAMP";
const PRODUCER_TIMESTAMP: &str = "PRODUCER_TIMESTAMP";

/// How long every stream of this suite has EXISTED for before the instant the
/// rows are placed relative to: longer than the furthest window any row reaches
/// back to, so the bound a row meets is the retention span or the media held
/// rather than the stream's own creation, which no row here is about.
const STREAM_AGE_SECS: i64 = 30 * 24 * HOUR_SECS;

/// One stream this suite reads: its name, the retention the registry holds it
/// with, and where its archived fragments sit relative to the present instant.
struct SeededStream {
    name: &'static str,
    retention_hours: u32,
    /// Each fragment's instant, in seconds BEFORE now, on both of its clocks — so
    /// a window holds the same fragments whichever timestamp a selector reads.
    fragments_ago_secs: &'static [i64],
}

/// A stream whose archive reaches further back than the span its retention names:
/// the period therefore reaches back over that media too.
const ARCHIVE_OLDER_THAN_RETENTION: SeededStream = SeededStream {
    name: "archive-older-than-retention",
    retention_hours: 1,
    fragments_ago_secs: &[5 * HOUR_SECS, 4 * HOUR_SECS, 10 * MINUTE_SECS],
};

/// A stream whose whole archive sits inside the span its retention names, so the
/// span alone is how far back the period reaches.
const ARCHIVE_INSIDE_RETENTION: SeededStream = SeededStream {
    name: "archive-inside-retention",
    retention_hours: 24,
    fragments_ago_secs: &[2 * HOUR_SECS, HOUR_SECS],
};

/// A stream that retains data but has had nothing ingested: the period is the span
/// alone, and every window it admits is empty.
const EMPTY_ARCHIVE: SeededStream = SeededStream {
    name: "retaining-stream-with-an-empty-archive",
    retention_hours: 2,
    fragments_ago_secs: &[],
};

/// Every stream this suite registers.
const SEEDED_STREAMS: &[SeededStream] = &[
    ARCHIVE_OLDER_THAN_RETENTION,
    ARCHIVE_INSIDE_RETENTION,
    EMPTY_ARCHIVE,
];

/// One router over one engine, carrying the archived-media reader; the Kinesis
/// Video Streams registry the reader resolves a stream in is written on the SAME
/// engine, so each stream below is a record that registry really holds.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

/// What one call answered.
#[derive(Debug)]
struct Reply {
    status: u16,
    /// The error shape the answer names, as read off the wire.
    code: String,
    body: serde_json::Value,
}

impl Reply {
    /// The `Message` the answer states.
    fn message(&self) -> String {
        self.body
            .get("Message")
            .or_else(|| self.body.get("message"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The error SHAPE a wire value names: restJson1 carries the shape in
/// `x-amzn-errortype` and in the body's `__type`, either of which may carry the
/// shape's namespace — ahead of it as `<namespace>#<Shape>`, or behind it as the
/// `<Shape>:<documentation namespace>` AWS's own front door answers with — so the
/// shape is the segment between the two.
fn shape_of(value: &str) -> String {
    value
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_string()
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(archived_media::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// POST one restJson1 call and report what it answered.
    async fn call(&self, path: &str, body: serde_json::Value) -> Reply {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{EMULATOR_ENDPOINT}{path}"))
            .header("host", EMULATOR_ENDPOINT)
            .header("content-type", "application/json")
            // The SigV4 credential scope routes the request and names its region;
            // the signature itself is not checked here.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/kinesisvideo/\
                     aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let header = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body: serde_json::Value =
            serde_json::from_slice(&response.into_body()).unwrap_or(serde_json::Value::Null);
        let code = body
            .get("__type")
            .and_then(serde_json::Value::as_str)
            .map_or_else(|| shape_of(&header), shape_of);
        Reply {
            status,
            code,
            body,
        }
    }

    /// Register `stream` in the Kinesis Video Streams registry with its retention
    /// and seed its archive, the way `CreateStream` plus the ingest plane leave the
    /// two stores.
    ///
    /// The record is created [`STREAM_AGE_SECS`] before `now`: every window these
    /// rows ask for sits inside a stream that had already EXISTED then, so what
    /// bounds a row is the retention span and the media held rather than the
    /// stream's own creation, which no row here is about.
    fn seed(&self, stream: &SeededStream, now: SystemTime) {
        let state = service_state(&*self.engine).expect("the archived-media store");
        let mut state = state.lock();
        let created_at = now
            - Duration::from_secs(u64::try_from(STREAM_AGE_SECS).expect("a positive age"));
        let archived = ArchivedStream::new(stream.name, REGION, created_at, stream.retention_hours);
        register_stream(&self.engine, &archived);
        state.put_stream(archived);
        for (index, ago_secs) in stream.fragments_ago_secs.iter().rev().enumerate() {
            let at = now
                - Duration::from_secs(u64::try_from(*ago_secs).expect("a positive age in seconds"));
            let index = u64::try_from(index).expect("a small index");
            assert!(
                state.append_fragment(
                    stream.name,
                    StoredFragment::new(
                        (FRAGMENT_BASE + index).to_string(),
                        at,
                        at,
                        2_000,
                        media(index),
                    ),
                ),
                "case seed {}: the archive must accept fragment {index}",
                stream.name
            );
        }
    }

    /// How many streaming sessions this service holds.
    fn recorded_sessions(&self) -> usize {
        let state = service_state(&*self.engine).expect("the archived-media store");
        let held = state.lock().sessions.len();
        held
    }
}

/// Epoch seconds now, the instant every window is placed relative to.
fn now_secs(now: SystemTime) -> i64 {
    i64::try_from(
        now.duration_since(UNIX_EPOCH)
            .expect("the clock is after the Unix epoch")
            .as_secs(),
    )
    .expect("an epoch second this archive can hold")
}

/// One window a session is asked for: where it sits, and whether its end lies
/// before everything the addressed stream's retention period reaches.
struct Window {
    case: &'static str,
    stream: &'static str,
    /// The window's start and end, in seconds before the present instant.
    start_ago_secs: i64,
    end_ago_secs: i64,
    /// Whether the end lies before the period — before both the retention span and
    /// the oldest fragment the archive still holds — which is the one case a
    /// server-stamped range is refused for.
    before_the_period: bool,
}

/// RULE: the retention period that bounds a server-stamped session range reaches
/// back over the media the archive still holds as well as over the stream's
/// retention span, so a window older than that span is still a window the period
/// admits while the archive holds media that old — and an admitted window holding
/// no fragment is HTTP 404 [`NOT_FOUND`] with the fixed sentence [`NO_FRAGMENTS`],
/// never the argument refusal. A server-stamped end before everything the period
/// reaches is [`INVALID_ARGUMENT`] (400) naming that end, and a producer-stamped
/// range is bounded by the period nowhere.
///
/// The rows differ along how the stream's archive sits relative to its retention
/// span (older than it, inside it, absent), how long that span is (one hour, two,
/// twenty-four), and where the empty window sits (inside the span, in a gap in the
/// media older than the span, just before the oldest fragment held, far before
/// everything) — each driven through both session operations, in both playback
/// modes that carry a range, on both timestamps a selector reads.
#[tokio::test]
async fn the_retention_period_reaches_back_over_the_media_the_archive_holds() {
    let windows: &[Window] = &[
        Window {
            case: "a gap in media older than the retention span",
            stream: ARCHIVE_OLDER_THAN_RETENTION.name,
            start_ago_secs: 4 * HOUR_SECS + 31 * MINUTE_SECS,
            end_ago_secs: 4 * HOUR_SECS + 29 * MINUTE_SECS,
            before_the_period: false,
        },
        Window {
            case: "just before the oldest fragment the archive holds",
            stream: ARCHIVE_OLDER_THAN_RETENTION.name,
            start_ago_secs: 5 * HOUR_SECS + 20 * MINUTE_SECS,
            end_ago_secs: 5 * HOUR_SECS + 10 * MINUTE_SECS,
            before_the_period: true,
        },
        Window {
            case: "inside the retention span, after the newest fragment held",
            stream: ARCHIVE_OLDER_THAN_RETENTION.name,
            start_ago_secs: 5 * MINUTE_SECS,
            end_ago_secs: MINUTE_SECS,
            before_the_period: false,
        },
        Window {
            case: "a day before everything a one-hour retention reaches",
            stream: ARCHIVE_OLDER_THAN_RETENTION.name,
            start_ago_secs: 24 * HOUR_SECS + 2 * HOUR_SECS,
            end_ago_secs: 24 * HOUR_SECS + HOUR_SECS,
            before_the_period: true,
        },
        Window {
            case: "between the two fragments of an archive inside its retention span",
            stream: ARCHIVE_INSIDE_RETENTION.name,
            start_ago_secs: HOUR_SECS + 50 * MINUTE_SECS,
            end_ago_secs: HOUR_SECS + 40 * MINUTE_SECS,
            before_the_period: false,
        },
        Window {
            case: "before a twenty-four-hour retention span and before the archive",
            stream: ARCHIVE_INSIDE_RETENTION.name,
            start_ago_secs: 26 * HOUR_SECS,
            end_ago_secs: 25 * HOUR_SECS,
            before_the_period: true,
        },
        Window {
            case: "inside the retention span of a stream whose archive is empty",
            stream: EMPTY_ARCHIVE.name,
            start_ago_secs: HOUR_SECS,
            end_ago_secs: HOUR_SECS - MINUTE_SECS,
            before_the_period: false,
        },
        Window {
            case: "before the retention span of a stream whose archive is empty",
            stream: EMPTY_ARCHIVE.name,
            start_ago_secs: 3 * HOUR_SECS,
            end_ago_secs: 2 * HOUR_SECS + 55 * MINUTE_SECS,
            before_the_period: true,
        },
    ];

    let harness = Harness::new();
    let seeded_at = SystemTime::now();
    for stream in SEEDED_STREAMS {
        harness.seed(stream, seeded_at);
    }

    for window in windows {
        let now = now_secs(SystemTime::now());
        let start_secs = now - window.start_ago_secs;
        let end_secs = now - window.end_ago_secs;

        for operation in SESSION_OPERATIONS {
            for mode in RANGED_PLAYBACK_MODES {
                for selector_type in [PRODUCER_TIMESTAMP, SERVER_TIMESTAMP] {
                    let case = format!(
                        "{} over {} in {mode} on {selector_type}",
                        window.case, operation.path
                    );
                    let reply = harness
                        .call(
                            operation.path,
                            serde_json::json!({
                                "StreamName": window.stream,
                                "PlaybackMode": mode,
                                operation.selector_member: {
                                    "FragmentSelectorType": selector_type,
                                    "TimestampRange": {
                                        "StartTimestamp": start_secs,
                                        "EndTimestamp": end_secs,
                                    },
                                },
                            }),
                        )
                        .await;

                    // Only a SERVER-stamped end before everything the period
                    // reaches is the argument refusal; every other empty window is
                    // the absence.
                    let expected = if window.before_the_period && selector_type == SERVER_TIMESTAMP {
                        (400, INVALID_ARGUMENT, out_of_retention(end_secs))
                    } else {
                        (404, NOT_FOUND, NO_FRAGMENTS.to_string())
                    };
                    let message = reply.message();
                    assert_eq!(
                        (reply.status, reply.code.as_str(), message.as_str()),
                        (expected.0, expected.1, expected.2.as_str()),
                        "case {case}: expected {expected:?}, got ({}, {:?}, {message:?})",
                        reply.status,
                        reply.code
                    );
                    assert!(
                        reply.body[operation.url_member].is_null(),
                        "case {case}: a refused request reports no session URL, got {:?}",
                        reply.body
                    );
                }
            }
        }
    }

    // Nothing was minted: every window above was refused.
    let sessions = harness.recorded_sessions();
    assert_eq!(
        sessions, 0,
        "expected no recorded streaming session over a refused window, held {sessions}"
    );
}

/// RULE (the same rule, from the other side): a window the archive DOES hold a
/// fragment in is served, however far outside the retention SPAN that media sits —
/// media the archive still holds is media the period reaches — so the refusals
/// above turn on the fragment set and the period's reach, not on the span alone.
///
/// The rows differ along which held media the window covers: the fragment five
/// hours behind a one-hour retention span, the one four hours behind it, the recent
/// one, and the whole archive of a stream whose media sits inside its span.
#[tokio::test]
async fn a_window_over_media_the_archive_still_holds_is_served() {
    // (case, stream, the window's start and end in seconds before now)
    let rows: &[(&str, &str, i64, i64)] = &[
        (
            "the fragment five hours behind a one-hour retention span",
            ARCHIVE_OLDER_THAN_RETENTION.name,
            5 * HOUR_SECS + MINUTE_SECS,
            5 * HOUR_SECS - MINUTE_SECS,
        ),
        (
            "the fragment four hours behind a one-hour retention span",
            ARCHIVE_OLDER_THAN_RETENTION.name,
            4 * HOUR_SECS + MINUTE_SECS,
            4 * HOUR_SECS - MINUTE_SECS,
        ),
        (
            "the fragment inside a one-hour retention span",
            ARCHIVE_OLDER_THAN_RETENTION.name,
            11 * MINUTE_SECS,
            9 * MINUTE_SECS,
        ),
        (
            "the whole archive of a stream whose media sits inside its span",
            ARCHIVE_INSIDE_RETENTION.name,
            2 * HOUR_SECS + MINUTE_SECS,
            MINUTE_SECS,
        ),
    ];

    let harness = Harness::new();
    let seeded_at = SystemTime::now();
    for stream in SEEDED_STREAMS {
        harness.seed(stream, seeded_at);
    }

    for (case, stream, start_ago_secs, end_ago_secs) in rows {
        let now = now_secs(SystemTime::now());
        for operation in SESSION_OPERATIONS {
            for selector_type in [PRODUCER_TIMESTAMP, SERVER_TIMESTAMP] {
                let case = format!("{case} over {} on {selector_type}", operation.path);
                let reply = harness
                    .call(
                        operation.path,
                        serde_json::json!({
                            "StreamName": stream,
                            "PlaybackMode": "ON_DEMAND",
                            operation.selector_member: {
                                "FragmentSelectorType": selector_type,
                                "TimestampRange": {
                                    "StartTimestamp": now - start_ago_secs,
                                    "EndTimestamp": now - end_ago_secs,
                                },
                            },
                        }),
                    )
                    .await;
                assert_eq!(
                    reply.status, 200,
                    "case {case}: expected HTTP 200, got {} / {:?} with {:?}",
                    reply.status, reply.code, reply.body
                );
                let url = reply.body[operation.url_member]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    url.contains(EMULATOR_ENDPOINT),
                    "case {case}: expected a session URL served by this emulator, got {url:?}"
                );
            }
        }
    }
}
