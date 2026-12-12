// SPDX-License-Identifier: CC0-1.0

//! WHEN a buffer the destination's data processing is going to hand to a Lambda function is
//! flushed: the conditions of the TRANSFORMATION beside the destination's own
//! ([`super::transformed_delivery_window`]). The window the destination's own hints ask for,
//! and the text accounting a client-supplied `MetadataExtractionQuery` has to pass, are the
//! sibling module [`super::window_tests`].

/// RULE: a buffer the destination's data processing is going to hand to a Lambda function
/// has the TRANSFORMATION's buffering conditions in force beside the destination's own, and
/// the first condition satisfied is what flushes it — so its window is the shortest of the
/// interval the destination asked for, the interval the processor asked for and the span
/// this emulator chooses for a buffer it is going to transform, floored at the delivery
/// span.
#[test]
fn a_transformed_buffer_is_held_for_the_shortest_condition_in_force() {
    use std::time::Duration;

    use super::{
        delivery_window, transformed_delivery_window, BufferingHints, FULL_BUFFER_DELIVERY_SPAN,
        TRANSFORMED_BUFFER_DELIVERY_SPAN,
    };

    // (case, the destination's interval in seconds, the processor's
    // `BufferIntervalInSeconds` value, the window the rule gives it). The rows span what
    // the rule generalises over: a destination interval at each end of the modelled
    // `@range` 0..900 and values across it, a processor naming no interval (its documented
    // default of 60) and ones naming intervals above and below the chosen span, and the
    // case where the destination's own interval is the shortest condition of the three.
    let rows: Vec<(&str, Option<i32>, Option<&str>, Duration)> = vec![
        (
            "no hints and no processor interval: the chosen span",
            None,
            None,
            TRANSFORMED_BUFFER_DELIVERY_SPAN,
        ),
        (
            "the shortest interval the member admits, floored at the delivery span",
            Some(0),
            None,
            FULL_BUFFER_DELIVERY_SPAN,
        ),
        (
            "a destination interval of one second, which is shorter than the span",
            Some(1),
            None,
            Duration::from_secs(1),
        ),
        (
            "a destination interval of a minute",
            Some(60),
            Some("60"),
            TRANSFORMED_BUFFER_DELIVERY_SPAN,
        ),
        (
            "the documented default interval stated explicitly",
            Some(300),
            Some("300"),
            TRANSFORMED_BUFFER_DELIVERY_SPAN,
        ),
        (
            "the longest interval either side admits",
            Some(900),
            Some("900"),
            TRANSFORMED_BUFFER_DELIVERY_SPAN,
        ),
        (
            "a processor interval shorter than the chosen span",
            Some(900),
            Some("1"),
            Duration::from_secs(1),
        ),
        (
            "a processor interval of zero, floored at the delivery span",
            Some(60),
            Some("0"),
            FULL_BUFFER_DELIVERY_SPAN,
        ),
        (
            "a processor parameter that is no number at all: its documented default",
            Some(900),
            Some("soon"),
            TRANSFORMED_BUFFER_DELIVERY_SPAN,
        ),
    ];

    for (case, interval, processor_interval, expected) in rows {
        let hints = interval.map(|interval_in_seconds| BufferingHints {
            size_in_m_bs: None,
            interval_in_seconds: Some(interval_in_seconds),
        });
        let transform = super::lambda_processor::LambdaTransform::of(Some(
            &processing_configuration(processor_interval),
        ))
        .expect("the configuration names a function");
        let window = transformed_delivery_window(hints.as_ref(), 1, &transform);
        assert_eq!(
            window, expected,
            "case {case:?}: expected the window {expected:?}, got {window:?}"
        );
        assert!(
            window >= FULL_BUFFER_DELIVERY_SPAN,
            "case {case:?}: no window is shorter than the delivery span, got {window:?}"
        );
        // The transformation never LENGTHENS the wait its destination asked for.
        assert!(
            window <= delivery_window(hints.as_ref(), 1),
            "case {case:?}: a transformed buffer is never held longer than its \
                 destination's own window, got {window:?}"
        );
    }
}

/// An enabled `ProcessingConfiguration` naming a Lambda function, carrying
/// `BufferIntervalInSeconds` where `processor_interval` states one.
fn processing_configuration(
    processor_interval: Option<&str>,
) -> crate::ops::types::ProcessingConfiguration {
    let mut parameters = vec![crate::ops::types::ProcessorParameter {
        parameter_name: crate::state::LAMBDA_ARN_PARAMETER.to_string(),
        parameter_value: "arn:aws:lambda:us-east-1:000000000000:function:transform"
            .to_string(),
    }];
    if let Some(interval) = processor_interval {
        parameters.push(crate::ops::types::ProcessorParameter {
            parameter_name: crate::state::BUFFER_INTERVAL_PARAMETER.to_string(),
            parameter_value: interval.to_string(),
        });
    }
    crate::ops::types::ProcessingConfiguration {
        enabled: Some(true),
        processors: Some(vec![crate::ops::types::Processor {
            r#type: crate::state::LAMBDA_PROCESSOR_TYPE.to_string(),
            parameters: Some(parameters),
        }]),
    }
}
