// SPDX-License-Identifier: CC0-1.0

//! The ELEMENT SET of a media insights pipeline configuration read as ONE topology: which
//! sinks the processors it carries deliver to, which sinks those processors cannot run
//! without, and what audio layout they can be run over.
//!
//! `MediaInsightsPipelineConfigurationElements` is a flat list, so the model can say that an
//! element is a processor or a sink but not which COMBINATIONS route: a sink no processor in
//! the set delivers to has nothing to carry, and a processor whose delivery sink is absent has
//! nowhere to put what it computes. The real service admits only a routable set, so the create
//! and the update ask the question here, over each element's `Type` — the member that names
//! what an element IS — which is why the rules below hold however the elements are ordered and
//! judge an element carrying another type's configuration as the type it declares.
//!
//! The element types are the `MediaInsightsPipelineConfigurationElementType` enum
//! (`smithy_query(query="shape",
//! shape="MediaInsightsPipelineConfigurationElementType")`): `AmazonTranscribeCallAnalyticsProcessor
//! | VoiceAnalyticsProcessor | AmazonTranscribeProcessor | KinesisDataStreamSink |
//! LambdaFunctionSink | SqsQueueSink | SnsTopicSink | S3RecordingSink |
//! VoiceEnhancementSink`.
//!
//! The two refusals this module words are the modelled 400 `BadRequestException` — the input
//! restriction class both the create and the update declare — and each carries fixed text with
//! no part of the request in it.
//!
//! Nothing here reaches another service or holds a store guard: these are rules over the list
//! the request carried. The sink TARGETS the set names are resolved separately, where their
//! owning services hold them ([`crate::state::sink_target`]).

use crate::ops::types::{
    KinesisVideoStreamSourceRuntimeConfiguration, MediaInsightsPipelineConfigurationElement,
};

/// The `MediaInsightsPipelineConfigurationElementType` value that names the plain
/// transcription processor — one of the two [`crate::state::TRANSCRIBE_PROCESSOR_TYPES`].
pub const TRANSCRIBE_PROCESSOR_TYPE: &str = "AmazonTranscribeProcessor";

/// The `MediaInsightsPipelineConfigurationElementType` value that names the CALL ANALYTICS
/// transcription processor — the other of the two, and the one whose insights are computed per
/// speaker, so the audio it runs over has to carry one channel per speaker
/// ([`requires_two_channel_audio`]).
pub const CALL_ANALYTICS_PROCESSOR_TYPE: &str = "AmazonTranscribeCallAnalyticsProcessor";

/// The `MediaInsightsPipelineConfigurationElementType` value that names the DATA STREAM sink:
/// the insights sink every transcription processor delivers its transcript insights to, and
/// the one sink a transcription processor cannot run without
/// ([`ElementSetRefused::RequiredSinkMissing`]).
pub const DATA_STREAM_SINK_TYPE: &str = "KinesisDataStreamSink";

/// The `MediaInsightsPipelineConfigurationElementType` values that name a sink only the
/// VOICE ANALYTICS processor ([`crate::state::VOICE_ANALYTICS_PROCESSOR_TYPE`]) delivers to:
/// the queue, topic and function sinks, which carry a per-call voice-analytics notification
/// rather than the per-utterance insights a transcription processor streams.
///
/// A set carrying one of them and no voice-analytics processor therefore describes a delivery
/// nothing in it produces ([`ElementSetRefused::SinkNotPermitted`]).
pub const VOICE_ANALYTICS_SINK_TYPES: [&str; 3] =
    ["SqsQueueSink", "SnsTopicSink", "LambdaFunctionSink"];

/// The `message` a set missing a sink one of its processors requires is refused with.
///
/// The model states no text for it, so this is RECORDED behaviour: a fixed string with no
/// variable parts — it names neither the processor that requires the sink nor the sink type.
pub const REQUIRED_SINK_MISSING_MESSAGE: &str = "One or more required sinks are missing";

/// The `message` a set carrying a sink its processors do not deliver to is refused with.
///
/// Recorded behaviour as well: fixed text naming neither the sink nor the processors.
pub const SINK_NOT_PERMITTED_MESSAGE: &str =
    "One or more sinks are not permitted with the current processor configuration";

/// The `message` a pipeline start whose configuration runs call analytics over audio that is
/// not two-channel is refused with.
///
/// Recorded behaviour: fixed text, carrying neither the configuration's identifier nor the
/// channel count the source declared.
pub const TWO_CHANNEL_AUDIO_MESSAGE: &str =
    "PipelineConfiguration with TranscribeCallAnalyticsProcessor only supports two-channel \
     audio input";

/// How many channels the audio a CALL ANALYTICS processor runs over carries: one per speaker,
/// which is the top of the modelled `StreamChannelDefinition$NumberOfChannels` range
/// (`@range(min: 1, max: 2)`, `smithy_query(query="shape",
/// shape="StreamChannelDefinition")`) — so the one-channel value the shape admits is in range
/// for the shape and out of bounds for this processor.
pub const CALL_ANALYTICS_CHANNELS: i32 = 2;

/// Why an element set is not a topology this service can route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementSetRefused {
    /// A processor in the set has no sink to deliver to: a transcription processor with no
    /// [`DATA_STREAM_SINK_TYPE`] element beside it.
    RequiredSinkMissing,
    /// A sink in the set has nothing feeding it: one of [`VOICE_ANALYTICS_SINK_TYPES`] with no
    /// voice-analytics processor in the set.
    SinkNotPermitted,
}

impl ElementSetRefused {
    /// The sentence this refusal is worded with, which is the whole `message` of the modelled
    /// `BadRequestException` it becomes.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::RequiredSinkMissing => REQUIRED_SINK_MISSING_MESSAGE,
            Self::SinkNotPermitted => SINK_NOT_PERMITTED_MESSAGE,
        }
    }
}

/// Why `elements` is not a routable topology, or `None` when it is.
///
/// The REQUIRED sink is asked about first: a set that both misses a sink its processors need
/// and carries one they do not deliver to is reported as the missing one, because the
/// processor's own delivery is what the set is built around.
///
/// A set carrying no processor at all is refused only for a sink that needs one
/// ([`VOICE_ANALYTICS_SINK_TYPES`]): the data-stream and recording sinks are the generic
/// insights and media targets, and a configuration may carry them with nothing in front of
/// them yet.
#[must_use]
pub fn element_set_refused(
    elements: &[MediaInsightsPipelineConfigurationElement],
) -> Option<ElementSetRefused> {
    let carries = |wanted: &str| elements.iter().any(|element| element.r#type == wanted);
    let transcribes = elements
        .iter()
        .any(|element| crate::state::TRANSCRIBE_PROCESSOR_TYPES.contains(&element.r#type.as_str()));
    if transcribes && !carries(DATA_STREAM_SINK_TYPE) {
        return Some(ElementSetRefused::RequiredSinkMissing);
    }
    let voice_analytics_sinks = elements
        .iter()
        .any(|element| VOICE_ANALYTICS_SINK_TYPES.contains(&element.r#type.as_str()));
    if voice_analytics_sinks && !carries(crate::state::VOICE_ANALYTICS_PROCESSOR_TYPE) {
        return Some(ElementSetRefused::SinkNotPermitted);
    }
    None
}

/// Whether `elements` runs the CALL ANALYTICS transcription processor, whose insights are
/// computed per speaker and so need one audio channel per speaker
/// ([`CALL_ANALYTICS_CHANNELS`]).
#[must_use]
pub fn requires_two_channel_audio(
    elements: &[MediaInsightsPipelineConfigurationElement],
) -> bool {
    elements
        .iter()
        .any(|element| element.r#type == CALL_ANALYTICS_PROCESSOR_TYPE)
}

/// Whether `source` names a media stream whose channel definition carries other than
/// [`CALL_ANALYTICS_CHANNELS`] channels.
///
/// Every stream of the runtime configuration is judged, because a pipeline ingests all of
/// them, and the recording source runtime configuration declares no channel layout at all
/// (`RecordingStreamConfiguration` carries only a `StreamArn`), so there is nothing to judge
/// there. `false` for a start that names no source: a start with nothing to ingest declares
/// no layout to refuse.
#[must_use]
pub fn source_is_not_two_channel(
    source: Option<&KinesisVideoStreamSourceRuntimeConfiguration>,
) -> bool {
    source.is_some_and(|configuration| {
        configuration.streams.iter().any(|stream| {
            stream.stream_channel_definition.number_of_channels != CALL_ANALYTICS_CHANNELS
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{StreamChannelDefinition, StreamConfiguration};

    /// An element of `element_type`, carrying no configuration of its own — the `Type` is what
    /// every rule here is judged over.
    fn element(element_type: &str) -> MediaInsightsPipelineConfigurationElement {
        MediaInsightsPipelineConfigurationElement {
            r#type: element_type.to_string(),
            ..MediaInsightsPipelineConfigurationElement::default()
        }
    }

    /// The elements of every `Type` in `types`.
    fn set(types: &[&str]) -> Vec<MediaInsightsPipelineConfigurationElement> {
        types.iter().map(|wanted| element(wanted)).collect()
    }

    /// RULE: a transcription processor needs the data-stream sink, the queue, topic and
    /// function sinks need the voice-analytics processor, and every other combination routes.
    ///
    /// The rows span what the rule generalises over: which processor is present, which sink
    /// is present, how many of each, the order they are declared in, and a set carrying no
    /// processor at all.
    #[test]
    fn only_a_routable_element_set_is_admitted() {
        let rows: &[(&str, Vec<&str>, Option<ElementSetRefused>)] = &[
            (
                "a transcription processor and its data-stream sink",
                vec![TRANSCRIBE_PROCESSOR_TYPE, DATA_STREAM_SINK_TYPE],
                None,
            ),
            (
                "the call-analytics processor and its data-stream sink",
                vec![CALL_ANALYTICS_PROCESSOR_TYPE, DATA_STREAM_SINK_TYPE],
                None,
            ),
            (
                "the sink declared before the processor",
                vec![DATA_STREAM_SINK_TYPE, CALL_ANALYTICS_PROCESSOR_TYPE],
                None,
            ),
            (
                "a transcription processor with no sink at all",
                vec![TRANSCRIBE_PROCESSOR_TYPE],
                Some(ElementSetRefused::RequiredSinkMissing),
            ),
            (
                "a transcription processor with a recording sink only",
                vec![CALL_ANALYTICS_PROCESSOR_TYPE, "S3RecordingSink"],
                Some(ElementSetRefused::RequiredSinkMissing),
            ),
            (
                "a transcription processor whose only sink is the queue sink",
                vec![CALL_ANALYTICS_PROCESSOR_TYPE, "SqsQueueSink"],
                Some(ElementSetRefused::RequiredSinkMissing),
            ),
            (
                "the queue sink beside a transcription processor that has its own sink",
                vec![
                    CALL_ANALYTICS_PROCESSOR_TYPE,
                    DATA_STREAM_SINK_TYPE,
                    "SqsQueueSink",
                ],
                Some(ElementSetRefused::SinkNotPermitted),
            ),
            (
                "the topic sink beside a transcription processor that has its own sink",
                vec![
                    TRANSCRIBE_PROCESSOR_TYPE,
                    DATA_STREAM_SINK_TYPE,
                    "SnsTopicSink",
                ],
                Some(ElementSetRefused::SinkNotPermitted),
            ),
            (
                "the function sink with no processor at all",
                vec!["LambdaFunctionSink"],
                Some(ElementSetRefused::SinkNotPermitted),
            ),
            (
                "every voice-analytics sink with the voice-analytics processor",
                vec![
                    crate::state::VOICE_ANALYTICS_PROCESSOR_TYPE,
                    "SqsQueueSink",
                    "SnsTopicSink",
                    "LambdaFunctionSink",
                ],
                None,
            ),
            (
                "the same set with a transcription processor and its sink added",
                vec![
                    crate::state::VOICE_ANALYTICS_PROCESSOR_TYPE,
                    CALL_ANALYTICS_PROCESSOR_TYPE,
                    DATA_STREAM_SINK_TYPE,
                    "SqsQueueSink",
                ],
                None,
            ),
            (
                "the voice-analytics processor on its own",
                vec![crate::state::VOICE_ANALYTICS_PROCESSOR_TYPE],
                None,
            ),
            (
                "the data-stream sink on its own",
                vec![DATA_STREAM_SINK_TYPE],
                None,
            ),
            (
                "the recording sinks on their own",
                vec!["S3RecordingSink", "VoiceEnhancementSink"],
                None,
            ),
            ("no elements at all", vec![], None),
        ];
        for (case, types, expected) in rows {
            let actual = element_set_refused(&set(types));
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A source runtime configuration whose streams carry `channels` channels each.
    fn source(channels: &[i32]) -> KinesisVideoStreamSourceRuntimeConfiguration {
        KinesisVideoStreamSourceRuntimeConfiguration {
            streams: channels
                .iter()
                .map(|number_of_channels| StreamConfiguration {
                    stream_arn: "arn:aws:kinesisvideo:us-west-2:000000000000:stream/s/1"
                        .to_string(),
                    fragment_number: None,
                    stream_channel_definition: StreamChannelDefinition {
                        number_of_channels: *number_of_channels,
                        channel_definitions: None,
                    },
                })
                .collect(),
            media_encoding: "pcm".to_string(),
            media_sample_rate: 8000,
        }
    }

    /// RULE: the call-analytics processor is the one that needs two-channel audio, and a
    /// source declaring any other channel count on ANY of its streams does not carry it.
    #[test]
    fn call_analytics_needs_two_channel_audio_on_every_source_stream() {
        let processors: &[(&str, Vec<&str>, bool)] = &[
            (
                "the call-analytics processor",
                vec![CALL_ANALYTICS_PROCESSOR_TYPE, DATA_STREAM_SINK_TYPE],
                true,
            ),
            (
                "the plain transcription processor",
                vec![TRANSCRIBE_PROCESSOR_TYPE, DATA_STREAM_SINK_TYPE],
                false,
            ),
            (
                "the voice-analytics processor",
                vec![crate::state::VOICE_ANALYTICS_PROCESSOR_TYPE],
                false,
            ),
            ("no processor at all", vec![DATA_STREAM_SINK_TYPE], false),
        ];
        for (case, types, expected) in processors {
            let actual = requires_two_channel_audio(&set(types));
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }

        let sources: &[(&str, Option<Vec<i32>>, bool)] = &[
            ("no source at all", None, false),
            ("one two-channel stream", Some(vec![2]), false),
            (
                "the two streams the model allows, both two-channel",
                Some(vec![2, 2]),
                false,
            ),
            ("one one-channel stream", Some(vec![1]), true),
            (
                "a two-channel stream beside a one-channel stream",
                Some(vec![2, 1]),
                true,
            ),
            ("a source naming no stream", Some(vec![]), false),
        ];
        for (case, channels, expected) in sources {
            let configuration = channels.as_ref().map(|counts| source(counts));
            let actual = source_is_not_two_channel(configuration.as_ref());
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
