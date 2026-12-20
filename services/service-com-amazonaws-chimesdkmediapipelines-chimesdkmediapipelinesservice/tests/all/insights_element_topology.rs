// SPDX-License-Identifier: CC0-1.0

//! What a media insights pipeline configuration's `Elements` have to add up to, and what
//! audio layout the processors they declare can be run over — end to end over HTTP.
//!
//! Every assertion goes through the wire: the suite reuses the lifecycle suite's `Emulator`
//! harness, which mounts this service on the real `MultiServiceRouter` and dispatches
//! `http::Request`s, so what it pins is the emulator's HTTP behaviour and not an internal
//! helper.
//!
//! The RULES under test, each one level above the recorded case (one list, one pair of types):
//!
//! > `Elements` describes ONE routable topology, so a create or an update is refused with the
//! > modelled 400 `BadRequestException`, storing and changing nothing, when a PROCESSOR in the
//! > set has no sink to deliver to — a transcription processor
//! > (`AmazonTranscribeProcessor` or `AmazonTranscribeCallAnalyticsProcessor`) without the
//! > `KinesisDataStreamSink` — with the fixed message "One or more required sinks are
//! > missing"; and when a SINK in the set has nothing feeding it — a `SqsQueueSink`,
//! > `SnsTopicSink` or `LambdaFunctionSink` without a `VoiceAnalyticsProcessor` — with the
//! > fixed message "One or more sinks are not permitted with the current processor
//! > configuration".
//!
//! > A configuration running `AmazonTranscribeCallAnalyticsProcessor` computes its insights per
//! > speaker, so a start whose `KinesisVideoStreamSourceRuntimeConfiguration` declares a stream
//! > carrying other than two channels is refused with the same modelled 400 and starts nothing.
//!
//! The rows span what the rules generalise over: which processor is present, which sink is
//! present, how many of each, the order they are declared in, a set with no processor at all,
//! the operation the list arrives on (create and update, which replaces the stored list
//! wholesale), and — for the channel rule — the channel count each named stream declares,
//! across both published bounds of the modelled `NumberOfChannels` range and which stream of
//! the list carries it.

use serde_json::{json, Value};

use crate::media_insights_pipeline_configuration_lifecycle::{
    Emulator, Response, BAD_REQUEST_EXCEPTION, ROLE_ARN,
};

/// The routes this suite drives, from `smithy_query(query="digest")`.
const CONFIGURATIONS: &str = "/media-insights-pipeline-configurations";
const PIPELINES: &str = "/media-insights-pipelines";
const MEDIA_PIPELINES: &str = "/sdk-media-pipelines";

/// The `ErrorCode` the modelled `BadRequestException` carries in its body `Code` member.
/// Source: `smithy_query(query="shape",shape="ErrorCode")`.
const ERROR_CODE_BAD_REQUEST: &str = "BadRequest";

/// The messages the two element-set refusals carry. Written out HERE rather than taken from
/// the service's own constants, so any change to either wording fails this suite. Recorded
/// behaviour: fixed text with no part of the request in it.
const REQUIRED_SINK_MISSING: &str = "One or more required sinks are missing";
const SINK_NOT_PERMITTED: &str =
    "One or more sinks are not permitted with the current processor configuration";

/// The message a start of a call-analytics configuration over audio that is not two-channel
/// carries, written out here for the same reason.
const TWO_CHANNEL_AUDIO: &str =
    "PipelineConfiguration with TranscribeCallAnalyticsProcessor only supports two-channel \
     audio input";

/// The element `Type` values this suite composes sets out of, from
/// `smithy_query(query="shape",shape="MediaInsightsPipelineConfigurationElementType")`.
const TRANSCRIBE: &str = "AmazonTranscribeProcessor";
const CALL_ANALYTICS: &str = "AmazonTranscribeCallAnalyticsProcessor";
const VOICE_ANALYTICS: &str = "VoiceAnalyticsProcessor";
const DATA_STREAM_SINK: &str = "KinesisDataStreamSink";
const QUEUE_SINK: &str = "SqsQueueSink";
const TOPIC_SINK: &str = "SnsTopicSink";
const FUNCTION_SINK: &str = "LambdaFunctionSink";
const RECORDING_SINK: &str = "S3RecordingSink";
const ENHANCEMENT_SINK: &str = "VoiceEnhancementSink";

/// An element of `element_type` carrying the configuration that type declares, so a row is a
/// request a client could really send rather than a bare `Type`.
fn element(element_type: &str) -> Value {
    match element_type {
        TRANSCRIBE => json!({
            "Type": TRANSCRIBE,
            "AmazonTranscribeProcessorConfiguration": { "LanguageCode": "en-US" },
        }),
        CALL_ANALYTICS => json!({
            "Type": CALL_ANALYTICS,
            "AmazonTranscribeCallAnalyticsProcessorConfiguration": { "LanguageCode": "en-US" },
        }),
        VOICE_ANALYTICS => json!({
            "Type": VOICE_ANALYTICS,
            "VoiceAnalyticsProcessorConfiguration": {
                "SpeakerSearchStatus": "Enabled",
                "VoiceToneAnalysisStatus": "Enabled",
            },
        }),
        DATA_STREAM_SINK => json!({
            "Type": DATA_STREAM_SINK,
            "KinesisDataStreamSinkConfiguration": {
                "InsightsTarget": "arn:aws:kinesis:us-west-2:000000000000:stream/insights",
            },
        }),
        QUEUE_SINK => json!({
            "Type": QUEUE_SINK,
            "SqsQueueSinkConfiguration": {
                "InsightsTarget": "arn:aws:sqs:us-west-2:000000000000:insights",
            },
        }),
        TOPIC_SINK => json!({
            "Type": TOPIC_SINK,
            "SnsTopicSinkConfiguration": {
                "InsightsTarget": "arn:aws:sns:us-west-2:000000000000:insights",
            },
        }),
        FUNCTION_SINK => json!({
            "Type": FUNCTION_SINK,
            "LambdaFunctionSinkConfiguration": {
                "InsightsTarget": "arn:aws:lambda:us-west-2:000000000000:function:insights",
            },
        }),
        RECORDING_SINK => json!({
            "Type": RECORDING_SINK,
            "S3RecordingSinkConfiguration": {
                "Destination": "arn:aws:s3:::insights-bucket/recordings",
                "RecordingFileFormat": "Wav",
            },
        }),
        other => json!({ "Type": other }),
    }
}

/// The `Elements` list of every `Type` in `types`, in that order.
fn elements(types: &[&str]) -> Value {
    Value::Array(types.iter().map(|wanted| element(wanted)).collect())
}

/// What the service answers a row with: served, or refused with this sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    Served,
    Refused(&'static str),
}

/// The element sets the rules are asserted over: which processor, which sink, how many of
/// each, and the order they are declared in.
fn element_set_rows() -> Vec<(&'static str, Vec<&'static str>, Expected)> {
    vec![
        (
            "a transcription processor with the sink it delivers to",
            vec![TRANSCRIBE, DATA_STREAM_SINK],
            Expected::Served,
        ),
        (
            "the call-analytics processor with the sink it delivers to",
            vec![CALL_ANALYTICS, DATA_STREAM_SINK],
            Expected::Served,
        ),
        (
            "the same pair declared the other way round",
            vec![DATA_STREAM_SINK, CALL_ANALYTICS],
            Expected::Served,
        ),
        (
            "a transcription processor with no sink at all",
            vec![TRANSCRIBE],
            Expected::Refused(REQUIRED_SINK_MISSING),
        ),
        (
            "the call-analytics processor with a recording sink only",
            vec![CALL_ANALYTICS, RECORDING_SINK],
            Expected::Refused(REQUIRED_SINK_MISSING),
        ),
        (
            "the call-analytics processor whose only sink is the queue sink",
            vec![CALL_ANALYTICS, QUEUE_SINK],
            Expected::Refused(REQUIRED_SINK_MISSING),
        ),
        (
            "the queue sink beside a processor that has its own sink",
            vec![CALL_ANALYTICS, DATA_STREAM_SINK, QUEUE_SINK],
            Expected::Refused(SINK_NOT_PERMITTED),
        ),
        (
            "the topic sink beside a processor that has its own sink",
            vec![TRANSCRIBE, DATA_STREAM_SINK, TOPIC_SINK],
            Expected::Refused(SINK_NOT_PERMITTED),
        ),
        (
            "the function sink declared before the processor that has its own sink",
            vec![FUNCTION_SINK, TRANSCRIBE, DATA_STREAM_SINK],
            Expected::Refused(SINK_NOT_PERMITTED),
        ),
        (
            "the queue sink with no processor at all",
            vec![QUEUE_SINK],
            Expected::Refused(SINK_NOT_PERMITTED),
        ),
        (
            "every voice-analytics sink with the processor that delivers to them",
            vec![VOICE_ANALYTICS, QUEUE_SINK, TOPIC_SINK, FUNCTION_SINK],
            Expected::Served,
        ),
        (
            "that set with a transcription processor and its own sink added",
            vec![
                VOICE_ANALYTICS,
                CALL_ANALYTICS,
                DATA_STREAM_SINK,
                QUEUE_SINK,
            ],
            Expected::Served,
        ),
        (
            "the voice-analytics processor on its own",
            vec![VOICE_ANALYTICS],
            Expected::Served,
        ),
        (
            "the data-stream sink on its own",
            vec![DATA_STREAM_SINK],
            Expected::Served,
        ),
        (
            "the media sinks on their own",
            vec![RECORDING_SINK, ENHANCEMENT_SINK],
            Expected::Served,
        ),
    ]
}

/// A create body carrying `types` as its `Elements`, under `name`.
fn create_body(name: &str, types: &[&str]) -> Value {
    json!({
        "MediaInsightsPipelineConfigurationName": name,
        "ResourceAccessRoleArn": ROLE_ARN,
        "Elements": elements(types),
    })
}

/// Assert `response` is the modelled 400 worded with `message`.
fn assert_refused(case: &str, response: &Response, message: &str) {
    assert_eq!(
        response.status, 400,
        "case {case:?}: expected the modelled 400, got {} body {:?}",
        response.status, response.body
    );
    assert_eq!(
        response.error_code(),
        BAD_REQUEST_EXCEPTION,
        "case {case:?}: expected the modelled error shape, got {:?}",
        response.body
    );
    assert_eq!(
        response.body.pointer("/Code").and_then(Value::as_str),
        Some(ERROR_CODE_BAD_REQUEST),
        "case {case:?}: expected the modelled ErrorCode, got {:?}",
        response.body
    );
    let actual = response
        .body
        .pointer("/Message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert_eq!(
        actual, message,
        "case {case:?}: expected the element-set wording, got {actual:?}"
    );
    assert!(
        response
            .body
            .pointer("/RequestId")
            .and_then(Value::as_str)
            .is_some_and(|id| !id.is_empty()),
        "case {case:?}: every error of this service carries a RequestId: {:?}",
        response.body
    );
}

/// How many entries the listing reports under `name`.
async fn listed_under(emulator: &Emulator, name: &str) -> usize {
    let listed = emulator.call("GET", CONFIGURATIONS, None).await;
    assert_eq!(
        listed.status, 200,
        "the listing must answer 200, got {} body {:?}",
        listed.status, listed.body
    );
    listed
        .body
        .pointer("/MediaInsightsPipelineConfigurations")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter(|entry| {
                    entry["MediaInsightsPipelineConfigurationName"].as_str() == Some(name)
                })
                .count()
        })
        .unwrap_or_default()
}

/// RULE: a create whose `Elements` are not a routable topology is the modelled 400 with the
/// refusal's own fixed sentence and stores nothing; a routable one is served and reads back.
#[tokio::test]
async fn only_a_routable_element_set_is_created() {
    let emulator = Emulator::new();

    for (index, (case, types, expected)) in element_set_rows().into_iter().enumerate() {
        let name = format!("topology-{index}");
        let answered = emulator.create(create_body(&name, &types)).await;
        match expected {
            Expected::Refused(message) => {
                assert_refused(case, &answered, message);
                // Nothing was created: the name resolves to no configuration, the listing
                // holds no entry under it, and so the name is still free.
                let read_back = emulator.get(&name).await;
                assert_eq!(
                    read_back.status, 404,
                    "case {case:?}: a refused create must store nothing, got {} body {:?}",
                    read_back.status, read_back.body
                );
                assert_eq!(
                    listed_under(&emulator, &name).await,
                    0,
                    "case {case:?}: a refused create must leave the listing without that name"
                );
            }
            Expected::Served => {
                assert_eq!(
                    answered.status, 201,
                    "case {case:?}: expected the create to be served, got {} body {:?}",
                    answered.status, answered.body
                );
                let stored = emulator.get(&name).await;
                assert_eq!(
                    stored
                        .body
                        .pointer("/MediaInsightsPipelineConfiguration/Elements"),
                    answered
                        .body
                        .pointer("/MediaInsightsPipelineConfiguration/Elements"),
                    "case {case:?}: the stored elements must be what the create reported"
                );
                assert_eq!(
                    listed_under(&emulator, &name).await,
                    1,
                    "case {case:?}: a served create must appear in the listing exactly once"
                );
            }
        }
    }
}

/// RULE (the same rule on the UPDATE, which replaces the stored list wholesale): an update to
/// an unroutable set is the same refusal and leaves the stored configuration exactly as it
/// was, while an update to a routable one is served.
#[tokio::test]
async fn only_a_routable_element_set_replaces_a_stored_one() {
    let emulator = Emulator::new();
    let name = "topology-update";
    let created = emulator
        .create(create_body(name, &[TRANSCRIBE, DATA_STREAM_SINK]))
        .await;
    assert_eq!(
        created.status, 201,
        "setup: the create must be served, got {} body {:?}",
        created.status, created.body
    );
    for (case, types, expected) in element_set_rows() {
        // Snapshotted per row: a served row updates the record (its `UpdatedTimestamp` among
        // the rest), so what a refusal must leave alone is the record as THIS row found it.
        let before = emulator.get(name).await;
        let answered = emulator
            .call(
                "PUT",
                &format!("{CONFIGURATIONS}/{name}"),
                Some(json!({
                    "ResourceAccessRoleArn": ROLE_ARN,
                    "Elements": elements(&types),
                })),
            )
            .await;
        match expected {
            Expected::Refused(message) => {
                assert_refused(case, &answered, message);
                let after = emulator.get(name).await;
                assert_eq!(
                    after.body.pointer("/MediaInsightsPipelineConfiguration"),
                    before.body.pointer("/MediaInsightsPipelineConfiguration"),
                    "case {case:?}: a refused update must leave the stored configuration \
                     untouched"
                );
            }
            Expected::Served => {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: expected the update to be served, got {} body {:?}",
                    answered.status, answered.body
                );
                let stored = emulator.get(name).await;
                assert_eq!(
                    stored
                        .body
                        .pointer("/MediaInsightsPipelineConfiguration/Elements"),
                    answered
                        .body
                        .pointer("/MediaInsightsPipelineConfiguration/Elements"),
                    "case {case:?}: the stored elements must be what the update reported"
                );
                // Put the configuration back to the routable set the rows start from, so one
                // served row cannot decide what the next row updates from.
                let restored = emulator
                    .call(
                        "PUT",
                        &format!("{CONFIGURATIONS}/{name}"),
                        Some(json!({
                            "ResourceAccessRoleArn": ROLE_ARN,
                            "Elements": elements(&[TRANSCRIBE, DATA_STREAM_SINK]),
                        })),
                    )
                    .await;
                assert_eq!(
                    restored.status, 200,
                    "case {case:?}: the restoring update must be served, got {} body {:?}",
                    restored.status, restored.body
                );
            }
        }
    }
}

/// A source runtime configuration whose streams declare `channels` channels each, with the
/// encoding and sample rate the model requires beside them.
fn source(channels: &[i64]) -> Value {
    json!({
        "Streams": channels
            .iter()
            .map(|number_of_channels| json!({
                "StreamArn": "arn:aws:kinesisvideo:us-west-2:000000000000:stream/audio/1700000000000",
                "StreamChannelDefinition": { "NumberOfChannels": number_of_channels },
            }))
            .collect::<Vec<Value>>(),
        "MediaEncoding": "pcm",
        "MediaSampleRate": 8000,
    })
}

/// RULE: a start of a configuration running the call-analytics processor is served only for
/// two-channel source audio; any other channel count is the modelled 400 with the fixed
/// sentence and starts nothing, while the same source under a configuration running the plain
/// transcription processor is served.
#[tokio::test]
async fn call_analytics_starts_only_over_two_channel_audio() {
    let emulator = Emulator::new();
    let analytics = configuration(&emulator, "channels-analytics", &[
        CALL_ANALYTICS,
        DATA_STREAM_SINK,
    ])
    .await;
    let transcribe = configuration(&emulator, "channels-transcribe", &[
        TRANSCRIBE,
        DATA_STREAM_SINK,
    ])
    .await;

    // The rows span the modelled `NumberOfChannels` range (1..2) and which stream of the
    // list declares which count, on both configurations.
    let rows: Vec<(&str, &str, Option<Vec<i64>>, bool)> = vec![
        (
            "call analytics over two-channel audio",
            analytics.as_str(),
            Some(vec![2]),
            false,
        ),
        (
            "call analytics over the two streams the model allows, both two-channel",
            analytics.as_str(),
            Some(vec![2, 2]),
            false,
        ),
        (
            "call analytics with no source at all",
            analytics.as_str(),
            None,
            false,
        ),
        (
            "call analytics over one-channel audio",
            analytics.as_str(),
            Some(vec![1]),
            true,
        ),
        (
            "call analytics whose second stream is one-channel",
            analytics.as_str(),
            Some(vec![2, 1]),
            true,
        ),
        (
            "the plain transcription processor over one-channel audio",
            transcribe.as_str(),
            Some(vec![1]),
            false,
        ),
        (
            "the plain transcription processor over two-channel audio",
            transcribe.as_str(),
            Some(vec![2]),
            false,
        ),
    ];

    let mut started = 0;
    for (case, configuration_arn, channels, refused) in rows {
        let mut body = json!({ "MediaInsightsPipelineConfigurationArn": configuration_arn });
        if let Some(counts) = &channels {
            body["KinesisVideoStreamSourceRuntimeConfiguration"] = source(counts);
        }
        let answered = emulator.call("POST", PIPELINES, Some(body)).await;
        if refused {
            assert_refused(case, &answered, TWO_CHANNEL_AUDIO);
        } else {
            assert_eq!(
                answered.status, 201,
                "case {case:?}: expected the modelled 201, got {} body {:?}",
                answered.status, answered.body
            );
            started += 1;
        }

        // A refused start leaves nothing behind: the emulator holds exactly the pipelines the
        // served rows minted.
        let listed = emulator.call("GET", MEDIA_PIPELINES, None).await;
        let held = listed
            .body
            .pointer("/MediaPipelines")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default();
        assert_eq!(
            held, started,
            "case {case:?}: expected {started} pipeline(s) after the start, got {:?}",
            listed.body
        );
    }
}

/// Create the configuration `name` with `types` as its elements and answer its ARN.
async fn configuration(emulator: &Emulator, name: &str, types: &[&str]) -> String {
    let created = emulator.create(create_body(name, types)).await;
    assert_eq!(
        created.status, 201,
        "setup {name:?}: the configuration must be created, got {} body {:?}",
        created.status, created.body
    );
    created
        .body
        .pointer("/MediaInsightsPipelineConfiguration/MediaInsightsPipelineConfigurationArn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup {name:?}: a configuration carries an ARN"))
        .to_string()
}
