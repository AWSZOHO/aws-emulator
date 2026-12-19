// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION of the bound a requested range end carries, and the members
//! that address the stream it is read against.
//!
//! The rule `tests/all/retention_period_end_bound.rs` states over whole seconds —
//! the end of a range read on SERVER timestamps must fall inside the addressed
//! stream's retention period, so an end before that period is
//! `InvalidArgumentException` (400) naming that end in epoch milliseconds, while
//! every end the period admits is answered from the archive instead (the minted
//! session or clip, or the no-fragments `ResourceNotFoundException`, 404) — holds
//! at the finest resolution the timestamps carry and whichever member names the
//! stream. This suite pins those two dimensions: the bound is compared in
//! MILLISECONDS, not rounded to a second either way, and it is the same bound
//! whether the request addresses the stream by `StreamName` or by `StreamARN`.
//!
//! The two outcomes stay DISTINCT per read: the argument refusal is decided from
//! the requested end and the stream the control plane holds, and the absence is
//! what the archive answers inside the period — so one millisecond of the
//! requested end is the whole difference between the two.
//!
//! Each stream is registered in the Kinesis Video Streams registry with the
//! creation instant and the retention the case needs, and every request walks the
//! real router: routing, restJson1 deserialization, constraint validation and the
//! handler.

use bytes::Bytes;
use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as control_plane;
use service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader as archived_media;
use smithy_server_runtime::MultiServiceRouter;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use archived_media::state::{from_epoch_millis, service_state, ArchivedStream, StoredFragment};

use crate::archived_media_read_path::media;

/// The region every request in this suite is signed for.
const REGION: &str = "us-east-1";

/// The endpoint every request addresses: this emulator, on loopback.
const EMULATOR_ENDPOINT: &str = "127.0.0.1:9297";

/// One hour in milliseconds.
const HOUR_MILLIS: i64 = 60 * 60 * 1_000;

/// One day in milliseconds.
const DAY_MILLIS: i64 = 24 * HOUR_MILLIS;

/// A fragment number shaped like a real one: a long, increasing decimal, as the
/// modelled `FragmentNumberString` (`^[0-9]+$`) admits.
const FRAGMENT_BASE: u64 = 9_134_385_233_318_143_200;

/// The sentence a session request over a window the archive holds no fragment in
/// is answered with.
const NO_SESSION_FRAGMENTS: &str = "No fragments found in the stream for the streaming request.";

/// The same answer from the clip plane, which names the read it was asked for.
const NO_CLIP_FRAGMENTS: &str = "No fragments found in the stream for the clip request.";

/// The sentence a range whose server-stamped end lies before the stream's
/// retention period is refused with: fixed text around that end in epoch
/// milliseconds, which is its one variable part.
fn out_of_retention(end_millis: i64) -> String {
    format!("End timestamp {end_millis} is outside of the stream retention period.")
}

/// Epoch milliseconds now, the instant every stream and window is placed
/// relative to.
fn now_millis() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is after the Unix epoch")
            .as_millis(),
    )
    .expect("an epoch millisecond this archive can hold")
}

/// One read whose range end carries the documented clause: its route, the member
/// it carries its fragment selector in, the `PlaybackMode` its request states
/// (none for the read that has no mode), and the sentence it answers an empty
/// window with.
struct BoundedRead {
    path: &'static str,
    selector_member: &'static str,
    playback_mode: Option<&'static str>,
    no_fragments: &'static str,
}

/// Every read of this service whose range end carries the clause, in each
/// playback mode that admits a bounded range.
const BOUNDED_READS: &[BoundedRead] = &[
    BoundedRead {
        path: "/getHLSStreamingSessionURL",
        selector_member: "HLSFragmentSelector",
        playback_mode: Some("ON_DEMAND"),
        no_fragments: NO_SESSION_FRAGMENTS,
    },
    BoundedRead {
        path: "/getHLSStreamingSessionURL",
        selector_member: "HLSFragmentSelector",
        playback_mode: Some("LIVE_REPLAY"),
        no_fragments: NO_SESSION_FRAGMENTS,
    },
    BoundedRead {
        path: "/getDASHStreamingSessionURL",
        selector_member: "DASHFragmentSelector",
        playback_mode: Some("ON_DEMAND"),
        no_fragments: NO_SESSION_FRAGMENTS,
    },
    BoundedRead {
        path: "/getClip",
        selector_member: "ClipFragmentSelector",
        playback_mode: None,
        no_fragments: NO_CLIP_FRAGMENTS,
    },
];

/// How a request names the stream it reads. Both members address the same
/// record, so both carry the same bound.
#[derive(Debug, Clone, Copy)]
enum Addressed {
    Name,
    Arn,
}

/// The router under test, over one engine carrying both stores.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(archived_media::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// POST one restJson1 call and answer its status, its error code and its
    /// message.
    async fn call(&self, path: &str, body: &serde_json::Value) -> (u16, String, String) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{EMULATOR_ENDPOINT}{path}"))
            .header("host", EMULATOR_ENDPOINT)
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/kinesisvideo/\
                     aws4_request, SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .body(Bytes::from(body.to_string()))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed: serde_json::Value =
            serde_json::from_slice(response.body()).unwrap_or(serde_json::Value::Null);
        let code = parsed
            .get("__type")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string();
        let message = parsed
            .get("Message")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        (status, code, message)
    }

    /// Register `name` as an `ACTIVE` stream created at `created_millis` with
    /// `retention_hours` of retention, holding one archived fragment at each
    /// instant of `fragment_millis` (on both clocks at once, so the archive's
    /// oldest instant is the same whichever timestamp a selector reads), and
    /// answer the ARN the registry holds it under.
    fn stream(
        &self,
        name: &str,
        created_millis: i64,
        retention_hours: u32,
        fragment_millis: &[i64],
    ) -> String {
        let archived = ArchivedStream::new(
            name,
            REGION,
            from_epoch_millis(created_millis),
            retention_hours,
        );
        let arn = archived.arn.clone();
        let registry =
            control_plane::state::service_state(&*self.engine).expect("the control-plane store");
        {
            let mut registry = registry.lock();
            let version = registry.mint_version();
            registry
                .region_mut(REGION)
                .insert_stream(control_plane::state::Stream {
                    stream_name: archived.name.clone(),
                    stream_arn: archived.arn.clone(),
                    device_name: None,
                    media_type: Some(archived.media_type.clone()),
                    kms_key_id: control_plane::state::default_kms_key_id(REGION),
                    version,
                    status: control_plane::state::STATUS_ACTIVE.to_string(),
                    creation_time_millis: created_millis,
                    data_retention_in_hours: i32::try_from(retention_hours).unwrap_or(i32::MAX),
                    tags: BTreeMap::new(),
                    default_storage_tier: None,
                    activates_at: None,
                    deletes_at: None,
                    notification_configuration: None,
                    image_generation_configuration: None,
                    edge: None,
                });
        }
        let state = service_state(&*self.engine).expect("the archived-media store");
        let mut state = state.lock();
        state.put_stream(archived);
        for (index, at_millis) in fragment_millis.iter().enumerate() {
            let index = u64::try_from(index).expect("a small index");
            let at = from_epoch_millis(*at_millis);
            assert!(
                state.append_fragment(
                    name,
                    StoredFragment::new(
                        (FRAGMENT_BASE + index).to_string(),
                        at,
                        at,
                        2_000,
                        media(index),
                    ),
                ),
                "case seed {name:?} fragment {index}: the archive must accept it"
            );
        }
        arn
    }
}

/// What a row expects the read to answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// The end lies before the stream's retention period: HTTP 400
    /// `InvalidArgumentException` with that end in the sentence.
    OutOfRetention,
    /// The period admits the end and the archive holds no fragment in the
    /// window: HTTP 404 `ResourceNotFoundException`.
    NoFragments,
    /// The period admits the end and the archive answers over the window.
    Served,
}

/// One window asked of the stream, in milliseconds from the first instant its
/// retention period reaches.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// The requested `EndTimestamp`, in milliseconds from that first instant.
    end_offset_millis: i64,
    expected: Answer,
}

/// The stream every case reads: created ten minutes ago retaining one hour, and
/// holding media from three days ago, so the first instant its retention period
/// reaches is the instant of the oldest fragment it still holds — a fixed
/// instant with a sub-second part, which is what lets the bound be asked about
/// one millisecond at a time.
const SUB_SECOND_ARCHIVE: &str = "sub-second-archive-stream";

/// The sub-second part of every instant the archive is seeded at, so no bound in
/// this suite falls on a whole second.
const SUB_SECOND_MILLIS: i64 = 457;

/// How wide every requested window is: a minute, well inside the published
/// 24-hour maximum, so the only bound a row can break is the period's start.
const WINDOW_WIDTH_MILLIS: i64 = 60 * 1_000;

/// RULE: the bound on a server-stamped range end is the first instant the
/// addressed stream's retention period reaches, compared in MILLISECONDS — an end
/// one millisecond before it is the argument refusal (HTTP 400
/// `InvalidArgumentException`, [`out_of_retention`] naming that end in epoch
/// milliseconds) and an end at that instant is admitted and answered from the
/// archive — and it is the same bound whichever member addresses the stream.
///
/// The rows differ along what the resolution of the rule generalises over: how
/// far the requested end lies from the bound (a day, a second, a millisecond
/// before it; exactly at it; a millisecond, a minute after it) and which of the
/// three answers the end therefore carries; each is driven through every read
/// whose range end carries the documented clause, in every playback mode that
/// admits a bounded range, addressed both by name and by ARN.
#[tokio::test]
async fn the_retention_period_bound_on_a_range_end_is_decided_to_the_millisecond() {
    let harness = Harness::new();
    // The oldest media the archive holds, at a sub-second instant three days
    // back: the stream retains an hour and was created ten minutes ago, so this
    // instant — not the span and not the creation — is where its period starts.
    let period_start = now_millis() - 3 * DAY_MILLIS + SUB_SECOND_MILLIS;
    let arn = harness.stream(
        SUB_SECOND_ARCHIVE,
        now_millis() - 10 * 60 * 1_000,
        1,
        &[
            period_start,
            period_start + 10_000,
            period_start + 20_000,
        ],
    );

    let rows: &[Row] = &[
        Row {
            case: "a day before the period starts",
            end_offset_millis: -DAY_MILLIS,
            expected: Answer::OutOfRetention,
        },
        Row {
            case: "a second before the period starts",
            end_offset_millis: -1_000,
            expected: Answer::OutOfRetention,
        },
        Row {
            // The millisecond that decides it: rounding this end to its second
            // would place it inside the period.
            case: "one millisecond before the period starts",
            end_offset_millis: -1,
            expected: Answer::OutOfRetention,
        },
        Row {
            // The first instant the period reaches, which it admits: the
            // fragment stamped there is the one the read serves.
            case: "exactly at the instant the period starts",
            end_offset_millis: 0,
            expected: Answer::Served,
        },
        Row {
            case: "one millisecond after the period starts",
            end_offset_millis: 1,
            expected: Answer::Served,
        },
        Row {
            // Inside the period, past the media the archive holds: the absence
            // the read's own 404 documents rather than an argument error.
            case: "a minute and a half after the period starts, past the media held",
            end_offset_millis: 90_000,
            expected: Answer::NoFragments,
        },
    ];

    for row in rows {
        let end_millis = period_start + row.end_offset_millis;
        for read in BOUNDED_READS {
            for addressed in [Addressed::Name, Addressed::Arn] {
                let mode = read.playback_mode.unwrap_or("no playback mode");
                let case = format!(
                    "{} over {} in {mode} addressed by {addressed:?}",
                    row.case, read.path
                );
                let mut body = match addressed {
                    Addressed::Name => serde_json::json!({ "StreamName": SUB_SECOND_ARCHIVE }),
                    Addressed::Arn => serde_json::json!({ "StreamARN": arn }),
                };
                if let Some(playback_mode) = read.playback_mode {
                    body["PlaybackMode"] = serde_json::json!(playback_mode);
                }
                body[read.selector_member] = serde_json::json!({
                    "FragmentSelectorType": "SERVER_TIMESTAMP",
                    "TimestampRange": {
                        "StartTimestamp": (end_millis - WINDOW_WIDTH_MILLIS) as f64 / 1_000.0,
                        "EndTimestamp": end_millis as f64 / 1_000.0,
                    },
                });
                let (status, code, message) = harness.call(read.path, &body).await;
                match row.expected {
                    Answer::OutOfRetention => {
                        let expected = out_of_retention(end_millis);
                        assert_eq!(
                            (status, code.as_str(), message.as_str()),
                            (400, "InvalidArgumentException", expected.as_str()),
                            "case {case}: expected (400, \"InvalidArgumentException\", \
                             {expected:?}), got ({status}, {code:?}, {message:?})"
                        );
                    }
                    Answer::NoFragments => {
                        assert_eq!(
                            (status, code.as_str(), message.as_str()),
                            (404, "ResourceNotFoundException", read.no_fragments),
                            "case {case}: expected (404, \"ResourceNotFoundException\", {:?}), \
                             got ({status}, {code:?}, {message:?})",
                            read.no_fragments
                        );
                    }
                    Answer::Served => {
                        assert_eq!(
                            status, 200,
                            "case {case}: expected HTTP 200, got {status} / {code:?} with \
                             {message:?}"
                        );
                    }
                }
            }
        }
    }
}
