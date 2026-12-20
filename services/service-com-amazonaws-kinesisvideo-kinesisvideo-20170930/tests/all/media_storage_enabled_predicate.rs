// SPDX-License-Identifier: CC0-1.0

//! Every gate that asks "is this channel's media storage ENABLED" reads the ONE predicate
//! the record states.
//!
//! RULE under test: whether a signaling channel stores its media in a stream is the
//! record's own answer — its configuration is `ENABLED` and names the stream its data is
//! stored in — so the WebRTC ingestion gate on
//! `GetSignalingChannelEndpoint`, the channel half of the media-storage delete interlock
//! (`DeleteSignalingChannel`) and the stream half of that same interlock (`DeleteStream`)
//! all answer from it and never disagree about one store.
//!
//! The rows differ along HOW the record reached the state the gates read: never
//! configured, configured `ENABLED` onto a stream, configured and then disabled again, and
//! explicitly disabled without ever having been enabled.
//!
//! The router harness, the request/error helpers and the stream activation poll are the
//! sibling `stream_data_retention` and `stream_configuration` suites' — all suites are
//! modules of this crate's one test target, so what those suites publish is shared rather
//! than copied. The channel activation poll below is this suite's own: the sibling copy is
//! private to its suite.

use std::time::Duration;

use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as kvs;
use smithy_server_runtime::MultiServiceRouter;

use crate::stream_configuration::poll_until_active;
use crate::stream_data_retention::{call, error_code, error_message, harness};

/// The `Status` a channel reports once the clock owes it no further move, from
/// `smithy_query(query="shape", shape="ChannelStatus")`.
const ACTIVE: &str = "ACTIVE";

/// How often [`poll_until_channel_active`] looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// How long [`poll_until_channel_active`] keeps looking before it gives up. Generous on
/// purpose: the activation span is not what these cases assert, only that it settles.
const ACTIVATION_DEADLINE: Duration = Duration::from_secs(60);

/// Create a stream named `name` that retains data — WebRTC ingestion is recorded only into
/// a retaining stream — and return its `StreamARN`.
async fn create_retaining_stream(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "/createStream",
        serde_json::json!({ "StreamName": name, "DataRetentionInHours": 24 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name:?}: CreateStream expected HTTP 200, got {status} with {body:?}"
    );
    body.get("StreamARN")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: CreateStream returned no StreamARN: {body:?}"))
        .to_string()
}

/// Create a signaling channel named `name` and return its `ChannelARN`.
async fn create_channel(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "/createSignalingChannel",
        serde_json::json!({ "ChannelName": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name:?}: CreateSignalingChannel expected HTTP 200, got {status} with {body:?}"
    );
    body.get("ChannelARN")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {name:?}: CreateSignalingChannel returned no ChannelARN: {body:?}")
        })
        .to_string()
}

/// Look at `DescribeSignalingChannel` until `name` reports [`ACTIVE`], the one status a
/// mapping write and an endpoint read are served in.
///
/// The CONDITION is what a case waits on, not a stretch of the clock, so a loaded host only
/// takes longer rather than failing; the deadline is a hung-store bound, not a timing
/// assertion.
async fn poll_until_channel_active(router: &MultiServiceRouter, name: &str) {
    let deadline = std::time::Instant::now() + ACTIVATION_DEADLINE;
    loop {
        let (_, body) = call(
            router,
            "/describeSignalingChannel",
            serde_json::json!({ "ChannelName": name }),
        )
        .await;
        let status = body
            .get("ChannelInfo")
            .and_then(|info| info.get("ChannelStatus"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        if status == ACTIVE {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "channel {name:?} never reached {ACTIVE}: last status {status:?} in {body:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Ask `GetSignalingChannelEndpoint` for one protocol on `channel_arn`.
async fn endpoint_for(
    router: &MultiServiceRouter,
    channel_arn: &str,
    protocol: &str,
) -> (u16, serde_json::Value) {
    call(
        router,
        "/getSignalingChannelEndpoint",
        serde_json::json!({
            "ChannelARN": channel_arn,
            "SingleMasterChannelEndpointConfiguration": {
                "Protocols": [protocol],
                "Role": "MASTER",
            },
        }),
    )
    .await
}

/// RULE: a signaling channel stores its media in a stream exactly while its media-storage
/// configuration is `ENABLED` and names that stream, and that single answer is what every
/// gate keyed on it reads — the `WEBRTC` endpoint a channel configured for ingestion
/// announces, the channel delete the configuration interlocks, and the delete of the stream
/// the same mapping holds — so for one store the three never disagree, while a gate keyed
/// on something else (the `HTTPS` endpoint) is untouched by the mapping.
///
/// The rows differ along how the record reached the state the gates read: never configured,
/// `ENABLED` onto a retaining stream, `ENABLED` and then disabled again, and `DISABLED`
/// without ever having been enabled.
#[tokio::test]
async fn every_gate_on_a_channels_media_storage_reads_the_one_predicate() {
    /// One row: the configuration calls to make, and whether the channel stores its media
    /// afterwards.
    struct Row {
        case: &'static str,
        /// `Some(true)` enables the configuration onto the row's stream, `Some(false)`
        /// disables it; the calls are made in order.
        configuration_calls: &'static [bool],
        stores_media: bool,
    }

    let rows = [
        Row {
            case: "a channel whose configuration was never written",
            configuration_calls: &[],
            stores_media: false,
        },
        Row {
            case: "a channel mapped onto a retaining stream",
            configuration_calls: &[true],
            stores_media: true,
        },
        Row {
            case: "a channel mapped and then disabled again",
            configuration_calls: &[true, false],
            stores_media: false,
        },
        Row {
            case: "a channel disabled without ever having been enabled",
            configuration_calls: &[false],
            stores_media: false,
        },
    ];

    let router = harness();

    // Every row's pair is created first and polled once afterwards: a create is
    // asynchronous, and the calls below are served for an ACTIVE record only.
    let mut pairs: Vec<(String, String, String, String)> = Vec::new();
    for index in 0..rows.len() {
        let stream_name = format!("predicate-stream-{index}");
        let channel_name = format!("predicate-channel-{index}");
        let stream_arn = create_retaining_stream(&router, &stream_name).await;
        let channel_arn = create_channel(&router, &channel_name).await;
        pairs.push((stream_name, stream_arn, channel_name, channel_arn));
    }
    for (stream_name, _, channel_name, _) in &pairs {
        poll_until_active(&router, stream_name).await;
        poll_until_channel_active(&router, channel_name).await;
    }

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (_, stream_arn, _, channel_arn) = &pairs[index];

        for enabling in row.configuration_calls {
            let configuration = if *enabling {
                serde_json::json!({ "Status": "ENABLED", "StreamARN": stream_arn })
            } else {
                serde_json::json!({ "Status": "DISABLED" })
            };
            let (status, body) = call(
                &router,
                "/updateMediaStorageConfiguration",
                serde_json::json!({
                    "ChannelARN": channel_arn,
                    "MediaStorageConfiguration": configuration,
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the configuration call (enabling={enabling}) expected HTTP \
                 200, got {status} with {body:?}"
            );
        }

        // A gate keyed on something else is untouched by the mapping: an HTTPS endpoint is
        // announced for a channel whatever its media storage says.
        let (status, body) = endpoint_for(&router, channel_arn, "HTTPS").await;
        assert_eq!(
            status, 200,
            "case {case:?}: the HTTPS endpoint expected HTTP 200, got {status} with {body:?}"
        );

        // Reader one: the WebRTC ingestion gate.
        let (status, body) = endpoint_for(&router, channel_arn, "WEBRTC").await;
        // The endpoint is announced for a channel that DOES store its media; each delete is
        // refused for exactly that channel — one predicate, read by both.
        let endpoint_status = if row.stores_media { 200 } else { 400 };
        let delete_status = if row.stores_media { 400 } else { 200 };
        assert_eq!(
            status, endpoint_status,
            "case {case:?}: the WEBRTC endpoint expected HTTP {endpoint_status}, got {status} \
             with {body:?}"
        );
        if row.stores_media {
            let announced = body
                .get("ResourceEndpointList")
                .and_then(serde_json::Value::as_array)
                .map(Vec::len)
                .unwrap_or_default();
            assert_eq!(
                announced, 1,
                "case {case:?}: expected one announced endpoint, got {announced} in {body:?}"
            );
        } else {
            assert_eq!(
                error_code(&body),
                "InvalidArgumentException",
                "case {case:?}: got {body:?}"
            );
            assert_eq!(
                error_message(&body),
                "MediaStorageConfiguration is required for WEBRTC protocol",
                "case {case:?}: got {body:?}"
            );
        }

        // Reader two: the stream half of the delete interlock.
        let (status, body) = call(
            &router,
            "/deleteStream",
            serde_json::json!({ "StreamARN": stream_arn }),
        )
        .await;
        assert_eq!(
            status, delete_status,
            "case {case:?}: DeleteStream expected HTTP {delete_status}, got {status} with \
             {body:?}"
        );
        if row.stores_media {
            assert_eq!(
                (
                    error_code(&body).as_str(),
                    error_message(&body).as_str()
                ),
                (
                    "ResourceInUseException",
                    kvs::state::MEDIA_STORAGE_MAPPED_DELETE_MESSAGE
                ),
                "case {case:?}: got {body:?}"
            );
        }

        // Reader three: the channel half of the SAME interlock, which the two hand-rolled
        // copies used to read a second way.
        let (status, body) = call(
            &router,
            "/deleteSignalingChannel",
            serde_json::json!({ "ChannelARN": channel_arn }),
        )
        .await;
        assert_eq!(
            status, delete_status,
            "case {case:?}: DeleteSignalingChannel expected HTTP {delete_status}, got \
             {status} with {body:?}"
        );
        if row.stores_media {
            assert_eq!(
                (
                    error_code(&body).as_str(),
                    error_message(&body).as_str()
                ),
                (
                    "ResourceInUseException",
                    kvs::state::MEDIA_STORAGE_ENABLED_DELETE_MESSAGE
                ),
                "case {case:?}: got {body:?}"
            );
        }
    }
}
