// SPDX-License-Identifier: CC0-1.0

//! The INSIGHTS TARGET a media insights pipeline configuration's sinks deliver to, resolved
//! where the service that owns the target holds it.
//!
//! A sink element names the resource the pipeline's insights are written into
//! (`KinesisDataStreamSinkConfiguration$InsightsTarget`), and the member's modelled
//! `@pattern` only says the value is ARN-shaped: the real service resolves the target when the
//! configuration is created, so a configuration is never stored pointing at a resource that
//! does not exist. A target the owning service holds nothing under is one of the "resources in
//! the request" the operation's modelled `NotFoundException` is about. This module is that one
//! resolution, kept out of the handler so the store and the hop stay separable.
//!
//! The question is put to this emulator's own Amazon Kinesis, the way every emulated service
//! reaches another: the AWS SDK over the emulator's in-process transport, through the operation
//! callback — the ONE construction of that hop ([`::service_common::kinesis_client`]) — which
//! opens no socket, resolves no name and reaches nothing outside this process. So the stream a
//! client staged with `CreateStream` is the stream this read resolves, and a `DeleteStream` is
//! observable here at the next create.
//!
//! Only what the owning service ANSWERED establishes anything, which is the rule every
//! cross-service pre-condition in this tree follows (see [`crate::state::source_stream`] and
//! [`crate::state::sink_bucket`] for the same reading of another service's answer): a target is
//! absent only where its owner SAID it holds nothing under that ARN. A value that names no
//! resource of that service, an emulator assembled with no Kinesis to ask, and an answer that
//! could not be read leave the question open rather than refused.
//!
//! Nothing here holds a store guard: the question is awaited.

use crate::ops::types::MediaInsightsPipelineConfigurationElement;

/// The ARN vendor (service namespace) field of a data stream Amazon Kinesis holds, which is
/// what a [`crate::state::insights_elements::DATA_STREAM_SINK_TYPE`] element's target has to
/// name for there to be anything to resolve.
const KINESIS_VENDOR: &str = "kinesis";

/// How many sink targets ONE request can have resolved: a configuration carries at most
/// [`crate::state::MAX_INSIGHTS_CONFIGURATION_ELEMENTS`] elements and each element names at
/// most one target, so the walk below is bounded by the store's own element cap rather than by
/// what a request carried.
pub const MAX_RESOLVED_SINK_TARGETS: usize = crate::state::MAX_INSIGHTS_CONFIGURATION_ELEMENTS;

/// Every data-stream sink target `elements` names, in the order the request carried them, at
/// most [`MAX_RESOLVED_SINK_TARGETS`] of them.
///
/// Read over each element's `Type` — the member that names what an element IS — so an element
/// carrying a data-stream sink configuration under another type names no target here, and one
/// declaring the data-stream type with no configuration or no target under it contributes
/// nothing to resolve. Duplicates are kept: a set naming one stream twice asks the same
/// question twice and is answered the same way.
#[must_use]
pub fn data_stream_targets(
    elements: &[MediaInsightsPipelineConfigurationElement],
) -> Vec<&str> {
    elements
        .iter()
        .filter(|element| {
            element.r#type == crate::state::insights_elements::DATA_STREAM_SINK_TYPE
        })
        .filter_map(|element| element.kinesis_data_stream_sink_configuration.as_ref())
        .filter_map(|configuration| configuration.insights_target.as_deref())
        .take(MAX_RESOLVED_SINK_TARGETS)
        .collect()
}

/// The first sink target among the ones `elements` names that its owning service ANSWERED it
/// holds nothing under.
///
/// `None` when every named target resolves, when the set names none at all, and whenever
/// nothing was established about one (the module docs say when) — a configuration is refused
/// only on what the owning service said.
///
/// The Region each question is put in is the TARGET ARN's own, read through
/// `service_common::arn::region_of` — the one owner of that rule, which reports the field only
/// when it is a Region LABEL, precisely because the value ends up in an endpoint URL's
/// authority. A value naming no Region of that service is nothing this emulator can ask about,
/// so it refuses nothing.
///
/// Call it with NO state guard held — it awaits.
pub async fn absent_sink_target(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    elements: &[MediaInsightsPipelineConfigurationElement],
) -> Option<String> {
    for target in data_stream_targets(elements) {
        let Some(region) = ::service_common::arn::region_of(target, KINESIS_VENDOR) else {
            continue;
        };
        if ::service_common::kinesis_client::stream_is_absent(ctx, region, target).await {
            return Some(target.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{KinesisDataStreamSinkConfiguration, SqsQueueSinkConfiguration};

    const FIRST: &str = "arn:aws:kinesis:us-west-2:000000000000:stream/first";
    const SECOND: &str = "arn:aws:kinesis:us-west-2:000000000000:stream/second";

    /// A data-stream sink element targeting `target`, or declaring the type with no
    /// configuration when `target` is `None`.
    fn data_stream_sink(target: Option<&str>) -> MediaInsightsPipelineConfigurationElement {
        MediaInsightsPipelineConfigurationElement {
            r#type: crate::state::insights_elements::DATA_STREAM_SINK_TYPE.to_string(),
            kinesis_data_stream_sink_configuration: target.map(|arn| {
                KinesisDataStreamSinkConfiguration {
                    insights_target: Some(arn.to_string()),
                }
            }),
            ..MediaInsightsPipelineConfigurationElement::default()
        }
    }

    /// A queue sink element targeting `target`: another service's target, which this
    /// resolution does not ask Kinesis about.
    fn queue_sink(target: &str) -> MediaInsightsPipelineConfigurationElement {
        MediaInsightsPipelineConfigurationElement {
            r#type: "SqsQueueSink".to_string(),
            sqs_queue_sink_configuration: Some(SqsQueueSinkConfiguration {
                insights_target: Some(target.to_string()),
            }),
            ..MediaInsightsPipelineConfigurationElement::default()
        }
    }

    /// RULE: every data-stream sink's target is one to resolve, in request order, and an
    /// element that names none — or names another service's — contributes nothing.
    #[test]
    fn every_data_stream_sink_target_is_one_to_resolve() {
        let rows: &[(&str, Vec<MediaInsightsPipelineConfigurationElement>, Vec<&str>)] = &[
            ("no elements at all", vec![], vec![]),
            ("one data-stream sink", vec![data_stream_sink(Some(FIRST))], vec![FIRST]),
            (
                "two data-stream sinks",
                vec![data_stream_sink(Some(FIRST)), data_stream_sink(Some(SECOND))],
                vec![FIRST, SECOND],
            ),
            (
                "one target named twice",
                vec![data_stream_sink(Some(FIRST)), data_stream_sink(Some(FIRST))],
                vec![FIRST, FIRST],
            ),
            (
                "a data-stream sink carrying no configuration",
                vec![data_stream_sink(None)],
                vec![],
            ),
            (
                "a data-stream sink carrying no target",
                vec![MediaInsightsPipelineConfigurationElement {
                    r#type: crate::state::insights_elements::DATA_STREAM_SINK_TYPE.to_string(),
                    kinesis_data_stream_sink_configuration: Some(
                        KinesisDataStreamSinkConfiguration {
                            insights_target: None,
                        },
                    ),
                    ..MediaInsightsPipelineConfigurationElement::default()
                }],
                vec![],
            ),
            (
                "another service's sink beside one of these",
                vec![
                    queue_sink("arn:aws:sqs:us-west-2:000000000000:insights"),
                    data_stream_sink(Some(SECOND)),
                ],
                vec![SECOND],
            ),
        ];
        for (case, elements, expected) in rows {
            let actual = data_stream_targets(elements);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            assert!(
                actual.len() <= MAX_RESOLVED_SINK_TARGETS,
                "case {case:?}: at most {MAX_RESOLVED_SINK_TARGETS} targets are resolved, got {}",
                actual.len()
            );
        }
    }

    /// RULE: the walk is capped at [`MAX_RESOLVED_SINK_TARGETS`], whatever a value carries, so
    /// no caller chooses how many resolutions one request makes.
    #[test]
    fn no_request_resolves_more_than_the_element_cap() {
        let overlong: Vec<MediaInsightsPipelineConfigurationElement> =
            (0..MAX_RESOLVED_SINK_TARGETS + 8)
                .map(|_| data_stream_sink(Some(FIRST)))
                .collect();
        let actual = data_stream_targets(&overlong);
        assert_eq!(
            actual.len(),
            MAX_RESOLVED_SINK_TARGETS,
            "expected the walk capped at {MAX_RESOLVED_SINK_TARGETS}, got {}",
            actual.len()
        );
    }
}
