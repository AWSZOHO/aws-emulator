// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the TARGET key a `dateTimeConverter` processor writes its result to.
//!
//! RULE: the conversion is written at "the JSON field to store the result in" — the key the
//! processor's `target` names, whatever that key is called — and the member admits a key
//! between 1 and 128 characters, so a longer one is refused as the parameter it is and no
//! transformer is stored. Source: the `DateTimeConverter` structure, whose `target` targets
//! `Target`, `@length(min: 1, max: 128)`
//! (`smithy_query(query="shape",shape="DateTimeConverter")`).
//!
//! What a transformer produces is observed the way a client observes it: a metric filter put
//! with `applyOnTransformedLogs` is applied to "the transformed version of the log events
//! instead of the original ingested log events", so a filter whose pattern selects the
//! converted value at the target key publishes exactly where the conversion wrote it. Every
//! write goes over the wire and the datapoints are read from the CloudWatch emulator's own
//! metric store on the shared engine.
//!
//! The table spans what the rule generalises over: the target key at each end of the member's
//! published bound, and one character past it.
//!
//! Which value the conversion writes over a key the event already holds is the processor's
//! `overwriteIfExists` switch, with its own suite
//! (`tests/all/date_time_converter_overwrite_switch.rs`).

use serde_json::{json, Value};

use crate::harness::{base_ms, error_code, group_with_stream, Logs};
use crate::metric_filter_extraction::published;

/// The metric name every row publishes under.
const METRIC: &str = "Converted";

/// The published bounds of `DateTimeConverter$target`. Source: the `Target` shape,
/// `@length(min: 1, max: 128)`.
const TARGET_MIN_CHARS: usize = 1;
const TARGET_MAX_CHARS: usize = 128;

/// The source field every converter reads, the pattern it is read under, and the format it
/// writes its target in — the year of the source date, so the converted value is one a filter
/// pattern can name.
const SOURCE: &str = "when";
const MATCH_PATTERN: &str = "yyyy-MM-dd";
const TARGET_FORMAT: &str = "yyyy";

/// The message every row ingests, and the value `TARGET_FORMAT` renders its date as.
const MESSAGE: &str = r#"{"when":"2024-03-05"}"#;
const CONVERTED: &str = "2024";

/// The code CloudWatch Logs answers for a parameter it will not accept. `PutTransformer`
/// declares it and declares no `ValidationException`.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The pipeline a log group carries: a parser, then a converter writing to `target`.
fn transformer(target: &str) -> Value {
    json!([
        {"parseJSON": {}},
        {"dateTimeConverter": {
            "source": SOURCE,
            "target": target,
            "matchPatterns": [MATCH_PATTERN],
            "targetFormat": TARGET_FORMAT,
        }},
    ])
}

/// A metric filter on `group` that publishes `1` under `namespace` for every TRANSFORMED event
/// carrying the converted value at `target`.
fn filter_body(group: &str, target: &str, namespace: &str) -> Value {
    json!({
        "logGroupName": group,
        "filterName": "converted",
        "filterPattern": format!("{{ $.{target} = \"{CONVERTED}\" }}"),
        "applyOnTransformedLogs": true,
        "metricTransformations": [{
            "metricName": METRIC,
            "metricNamespace": namespace,
            "metricValue": "1",
        }],
    })
}

/// The conversion lands at the key the processor names, for a target key of any length the
/// member admits.
#[tokio::test]
async fn the_conversion_lands_at_the_target_key_the_processor_names() {
    let logs = Logs::new();
    let at = base_ms();

    // (case, the target key the converter names)
    let rows: [(&str, String); 3] = [
        (
            "a target key of one character, the shortest the member admits",
            "t".repeat(TARGET_MIN_CHARS),
        ),
        ("a target key of its own name", "when_year".to_string()),
        (
            "the longest target key the member admits",
            "t".repeat(TARGET_MAX_CHARS),
        ),
    ];

    for (index, (case, target)) in rows.into_iter().enumerate() {
        let group = format!("/datetime-target/{index}");
        let namespace = format!("DateTimeTarget{index}");
        group_with_stream(&logs, &group, "events", None).await;
        logs.ok(
            "PutTransformer",
            &json!({"logGroupIdentifier": &group, "transformerConfig": transformer(&target)}),
        )
        .await;
        logs.ok("PutMetricFilter", &filter_body(&group, &target, &namespace))
            .await;
        logs.ok(
            "PutLogEvents",
            &json!({
                "logGroupName": &group,
                "logStreamName": "events",
                "logEvents": [{"timestamp": at, "message": MESSAGE}],
            }),
        )
        .await;

        let datapoints = published(&logs, &namespace, METRIC);
        assert!(
            !datapoints.is_empty(),
            "case {case}: expected the converted value at the target key {} characters long, \
             got {datapoints:?}",
            target.len()
        );
    }
}

/// One character past that bound is refused on the member it arrived at, and the log group
/// carries no transformer afterwards.
#[tokio::test]
async fn a_target_key_past_the_published_maximum_is_refused() {
    let logs = Logs::new();
    let group = "/datetime-target/past-the-maximum";
    group_with_stream(&logs, group, "events", None).await;

    for (case, target) in [
        (
            "one character past the maximum",
            "t".repeat(TARGET_MAX_CHARS + 1),
        ),
        ("the empty target key", String::new()),
    ] {
        let (status, body) = logs
            .call(
                "PutTransformer",
                &json!({"logGroupIdentifier": group, "transformerConfig": transformer(&target)}),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_PARAMETER,
            "case {case}: expected {INVALID_PARAMETER}, got {body}"
        );
        let stored = logs
            .ok("GetTransformer", &json!({"logGroupIdentifier": group}))
            .await;
        assert_eq!(
            stored["transformerConfig"].as_array().map(Vec::len),
            Some(0),
            "case {case}: a refused put stores no transformer, got {stored}"
        );
    }
}
