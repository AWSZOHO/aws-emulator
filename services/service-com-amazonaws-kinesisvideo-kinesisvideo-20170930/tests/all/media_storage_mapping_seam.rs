// SPDX-License-Identifier: CC0-1.0

//! The channel↔stream media-storage mapping is held — and read — in ONE place.
//!
//! `SignalingChannel::mapped_stream_arn` is the crate's statement of that read: the
//! stream a channel's media is stored in, `Some` only while the channel's configuration
//! is `ENABLED`. Three readers answer from it — the listing
//! `DescribeMappedResourceConfiguration` is built from, the update that refuses to
//! re-point an already-mapped resource, and `state::media_storage_stream_of`, the
//! cross-crate read seam the WebRTC storage plane resolves "which stream does this
//! channel record into" through.
//!
//! This suite drives one mapping surface (`UpdateMediaStorageConfiguration`) and then
//! asks EVERY one of those readers about the same store, so a reader that answered from a
//! second copy of the rule would disagree with the others here.

use std::sync::Arc;
use std::time::Duration;

use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as kvs;
use smithy_server_runtime::MultiServiceRouter;

/// The emulator endpoint every case addresses.
const ENDPOINT_HOST: &str = "kinesisvideo.us-east-1.amazonaws.com";

/// The `Content-Type` `restJson1` answers with, success or failure.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The `Status` a stream and a channel have to be in before a mapping write is served,
/// from `smithy_query(query="shape", shape="Status")` / `ChannelStatus`.
const ACTIVE: &str = "ACTIVE";

/// How often [`poll_until_active`] looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// How long [`poll_until_active`] keeps looking before it gives up. Generous on purpose:
/// it is not a span under test, only a bound a hung store trips.
const ACTIVATION_DEADLINE: Duration = Duration::from_secs(60);

/// A router carrying only this service, together with the shared engine it was built over
/// — the cross-crate seam is a function OF that engine, so a case needs both.
fn harness() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(kvs::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// One answer from the router: HTTP status and the parsed JSON body.
struct Answer {
    status: u16,
    body: serde_json::Value,
}

impl Answer {
    /// The wire error code of a failure body (`__type`), with any Smithy namespace
    /// stripped.
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .rsplit('#')
            .next()
            .unwrap_or("")
            .to_string()
    }
}

/// POST one restJson1 call to `path`.
async fn call(router: &MultiServiceRouter, path: &str, body: serde_json::Value) -> Answer {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{ENDPOINT_HOST}{path}"))
        .header("host", ENDPOINT_HOST)
        .header("content-type", JSON_CONTENT_TYPE)
        // The SigV4 credential scope is what routes the request to this service and names
        // its region; the signature itself is not checked here.
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/kinesisvideo/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    };
    Answer { status, body }
}

/// Create a retaining stream named `name` and return its `StreamARN`.
async fn create_stream(router: &MultiServiceRouter, name: &str) -> String {
    let answer = call(
        router,
        "/createStream",
        serde_json::json!({ "StreamName": name, "DataRetentionInHours": 24 }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {name:?}: CreateStream failed with {:?}",
        answer.body
    );
    answer
        .body
        .get("StreamARN")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: CreateStream returned no StreamARN"))
        .to_string()
}

/// Create a signaling channel named `name` and return its `ChannelARN`.
async fn create_channel(router: &MultiServiceRouter, name: &str) -> String {
    let answer = call(
        router,
        "/createSignalingChannel",
        serde_json::json!({ "ChannelName": name }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {name:?}: CreateSignalingChannel failed with {:?}",
        answer.body
    );
    answer
        .body
        .get("ChannelARN")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: CreateSignalingChannel returned no ChannelARN"))
        .to_string()
}

/// Look at `path` until the record `request` names reports [`ACTIVE`] under `envelope`.
///
/// The CONDITION is what a case waits on, not a stretch of the clock, so a loaded host
/// only takes longer rather than failing; the deadline is a hung-store bound, not a
/// timing assertion.
async fn poll_until_active(
    router: &MultiServiceRouter,
    path: &str,
    envelope: &str,
    status_member: &str,
    request: serde_json::Value,
) {
    let deadline = std::time::Instant::now() + ACTIVATION_DEADLINE;
    loop {
        let answer = call(router, path, request.clone()).await;
        let status = answer
            .body
            .get(envelope)
            .and_then(|info| info.get(status_member))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        if status == ACTIVE {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {request:?}: never reached {ACTIVE}: last status {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the stream a signaling channel's media is stored in is the one its media-storage
/// configuration names while that configuration is `ENABLED`, and that one answer is what
/// every reader of the mapping reports — the stream's listing
/// (`DescribeMappedResourceConfiguration`), the channel's own
/// (`DescribeMediaStorageConfiguration`), the update that refuses to re-point an
/// already-mapped resource, and the cross-crate read seam a plane recording a channel's
/// media resolves the stream through (`state::media_storage_stream_of`) — so disabling the
/// configuration drops the mapping for all of them at once and no reader ever reports a
/// stream another one does not.
///
/// The rows differ along which channel the call addresses, whether it enables or disables,
/// which stream it names, how many mappings the store holds at the time, and whether the
/// mapping it writes is a first one, a dropped one or one re-established after a drop.
#[tokio::test]
async fn every_reader_of_the_media_storage_mapping_reports_the_one_mapping() {
    /// One call on the mapping surface, and the mapping every reader must report after it.
    struct Row {
        case: &'static str,
        /// Index into the channels: the `ChannelARN` the call addresses.
        channel: usize,
        /// Index into the streams for an `ENABLED` configuration; `None` sends the
        /// `DISABLED` form, which needs no `StreamARN`.
        stream: Option<usize>,
        status: u16,
        /// The wire error code, or `""` when the row is served.
        code: &'static str,
        /// Per channel, the stream its media is stored in once this row is answered.
        mapped_after: [Option<usize>; 2],
    }

    let (router, engine) = harness();

    let stream_names = ["seam-stream-a", "seam-stream-b"];
    let mut stream_arns = Vec::new();
    for name in stream_names {
        stream_arns.push(create_stream(&router, name).await);
    }
    let channel_names = ["seam-channel-one", "seam-channel-two"];
    let mut channel_arns = Vec::new();
    for name in channel_names {
        channel_arns.push(create_channel(&router, name).await);
    }
    for name in stream_names {
        poll_until_active(
            &router,
            "/describeStream",
            "StreamInfo",
            "Status",
            serde_json::json!({ "StreamName": name }),
        )
        .await;
    }
    for name in channel_names {
        poll_until_active(
            &router,
            "/describeSignalingChannel",
            "ChannelInfo",
            "ChannelStatus",
            serde_json::json!({ "ChannelName": name }),
        )
        .await;
    }

    let rows = [
        Row {
            case: "map the first channel onto the first stream",
            channel: 0,
            stream: Some(0),
            status: 200,
            code: "",
            mapped_after: [Some(0), None],
        },
        Row {
            case: "map the second channel onto the second stream",
            channel: 1,
            stream: Some(1),
            status: 200,
            code: "",
            mapped_after: [Some(0), Some(1)],
        },
        Row {
            case: "re-point a mapped channel onto the other stream",
            channel: 0,
            stream: Some(1),
            status: 400,
            code: "ResourceInUseException",
            mapped_after: [Some(0), Some(1)],
        },
        Row {
            case: "re-state a mapped channel's own current mapping",
            channel: 0,
            stream: Some(0),
            status: 200,
            code: "",
            mapped_after: [Some(0), Some(1)],
        },
        Row {
            case: "disable the first channel's configuration",
            channel: 0,
            stream: None,
            status: 200,
            code: "",
            mapped_after: [None, Some(1)],
        },
        Row {
            case: "map the second channel onto the stream the first just freed",
            channel: 1,
            stream: Some(0),
            status: 400,
            code: "ResourceInUseException",
            mapped_after: [None, Some(1)],
        },
        Row {
            case: "disable the second channel's configuration",
            channel: 1,
            stream: None,
            status: 200,
            code: "",
            mapped_after: [None, None],
        },
        Row {
            case: "re-establish a mapping a disable dropped",
            channel: 1,
            stream: Some(0),
            status: 200,
            code: "",
            mapped_after: [None, Some(0)],
        },
    ];

    for row in rows {
        let configuration = match row.stream {
            Some(stream) => serde_json::json!({
                "Status": "ENABLED",
                "StreamARN": stream_arns[stream],
            }),
            None => serde_json::json!({ "Status": "DISABLED" }),
        };
        let answer = call(
            &router,
            "/updateMediaStorageConfiguration",
            serde_json::json!({
                "ChannelARN": channel_arns[row.channel],
                "MediaStorageConfiguration": configuration,
            }),
        )
        .await;
        let case = row.case;
        assert_eq!(
            answer.status, row.status,
            "case {case:?}: expected HTTP {}, got {} {:?}",
            row.status, answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            row.code,
            "case {case:?}: expected error code {:?}, got {:?}",
            row.code,
            answer.body
        );

        // The cross-crate READ seam: the stream this channel's media is recorded into.
        for (index, channel_arn) in channel_arns.iter().enumerate() {
            let expected = row.mapped_after[index].map(|stream| stream_arns[stream].clone());
            let seam = kvs::state::media_storage_stream_of(&*engine, channel_arn);
            assert_eq!(
                seam, expected,
                "case {case:?}: the read seam for channel {index} expected {expected:?}, \
                 got {seam:?}"
            );

            // The channel's own side of the mapping, as the control plane reports it.
            let answer = call(
                &router,
                "/describeMediaStorageConfiguration",
                serde_json::json!({ "ChannelARN": channel_arn }),
            )
            .await;
            let configuration = answer.body.get("MediaStorageConfiguration");
            let reported = (
                configuration
                    .and_then(|value| value.get("Status"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default(),
                configuration
                    .and_then(|value| value.get("StreamARN"))
                    .and_then(serde_json::Value::as_str),
            );
            let expected_report = match &expected {
                Some(stream_arn) => ("ENABLED", Some(stream_arn.as_str())),
                None => ("DISABLED", None),
            };
            assert_eq!(
                reported, expected_report,
                "case {case:?}: DescribeMediaStorageConfiguration for channel {index} \
                 expected {expected_report:?}, got {:?}",
                answer.body
            );
        }

        // The stream's side of the same mapping: the channels whose enabled configuration
        // points at it.
        for (index, stream_name) in stream_names.iter().enumerate() {
            let expected: Vec<serde_json::Value> = channel_arns
                .iter()
                .enumerate()
                .filter(|(channel, _)| row.mapped_after[*channel] == Some(index))
                .map(|(_, arn)| serde_json::json!({ "Type": "CHANNEL", "ARN": arn }))
                .collect();
            let answer = call(
                &router,
                "/describeMappedResourceConfiguration",
                serde_json::json!({ "StreamName": stream_name }),
            )
            .await;
            assert_eq!(
                answer.body.get("MappedResourceConfigurationList"),
                Some(&serde_json::Value::Array(expected.clone())),
                "case {case:?}: DescribeMappedResourceConfiguration for {stream_name:?} \
                 expected {expected:?}, got {:?}",
                answer.body
            );
        }
    }
}

/// RULE: there is no stream a channel's media is stored in when the identifier names no
/// channel this store holds, so the read seam answers `None` rather than a stream some
/// other record carries.
///
/// The rows differ along HOW the identifier fails to name a mapped channel: a well-formed
/// ARN of an absent channel, an ARN of another region, an ARN naming a stream rather than
/// a channel, and strings carrying no region field at all.
#[tokio::test]
async fn the_read_seam_resolves_no_stream_for_an_identifier_that_names_no_channel() {
    let (router, engine) = harness();

    let stream_arn = create_stream(&router, "unmapped-seam-stream").await;
    let channel_arn = create_channel(&router, "unmapped-seam-channel").await;
    poll_until_active(
        &router,
        "/describeStream",
        "StreamInfo",
        "Status",
        serde_json::json!({ "StreamName": "unmapped-seam-stream" }),
    )
    .await;
    poll_until_active(
        &router,
        "/describeSignalingChannel",
        "ChannelInfo",
        "ChannelStatus",
        serde_json::json!({ "ChannelName": "unmapped-seam-channel" }),
    )
    .await;

    let answer = call(
        &router,
        "/updateMediaStorageConfiguration",
        serde_json::json!({
            "ChannelARN": channel_arn,
            "MediaStorageConfiguration": { "Status": "ENABLED", "StreamARN": stream_arn },
        }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case \"map the channel so the store holds a mapping to miss\": expected 200, got {} {:?}",
        answer.status, answer.body
    );
    let seam = kvs::state::media_storage_stream_of(&*engine, &channel_arn);
    assert_eq!(
        seam,
        Some(stream_arn.clone()),
        "case \"the mapped channel itself\": expected the mapped stream, got {seam:?}"
    );

    // Each row is built FROM the minted ARN, so every one of them is the shape of
    // identifier a caller really holds rather than a hand-written string.
    let other_region = channel_arn.replacen(":us-east-1:", ":us-west-2:", 1);
    let absent_channel = {
        let (prefix, _) = channel_arn
            .split_once(":channel/")
            .expect("a minted ChannelARN names a channel resource");
        format!("{prefix}:channel/absent-seam-channel/1700000000000")
    };
    let no_region = channel_arn.replacen(":us-east-1:", "::", 1);
    for (case, identifier) in [
        ("an ARN naming a channel nothing created", absent_channel),
        ("an ARN of another region", other_region),
        ("an ARN naming a stream, not a channel", stream_arn.clone()),
        ("an ARN whose region field is empty", no_region),
        ("a string that is no ARN at all", "unmapped-seam-channel".to_string()),
        ("the empty string", String::new()),
    ] {
        let seam = kvs::state::media_storage_stream_of(&*engine, &identifier);
        assert_eq!(
            seam, None,
            "case {case:?} ({identifier:?}): expected no mapped stream, got {seam:?}"
        );
    }
}
