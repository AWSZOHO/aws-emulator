// SPDX-License-Identifier: CC0-1.0

//! The ONE walk over a response body that asserts every `Timestamp` this service serializes
//! is an epoch-seconds number at millisecond resolution — kept here because
//! [`crate::codepipeline_source_and_deploy_declaration`] reads it.
//!
//! The suite that used to stand here drove the rest: what a CodePipeline action execution
//! records about WHO performed it and WHAT the provider that performed it called the work,
//! over CodePipeline and Amazon S3 on one shared engine, which it mounted itself rather than
//! through `build_router`. Amazon S3 is reachable from the owning crate's own
//! integration-test target, so it needed none of the other service crates this crate's one
//! integration-test target links, whose compiled code has to stay inside the link budget; its
//! rows, and its own copy of the walk below, now run at
//! `services/service-com-amazonaws-codepipeline-codepipeline-20150709/tests/all/action_execution_provenance.rs`.

use serde_json::Value;

/// The members of this service that carry a `Timestamp`, as the model declares them
/// (`smithy_query query="shape"` on `PipelineSummary` (`created`/`updated`),
/// `PipelineMetadata` (`created`/`updated`), `GetPipelineStateOutput`
/// (`created`/`updated`), `ActionExecution` (`lastStatusChange`), `ActionExecutionDetail`
/// (`startTime`/`lastUpdateTime`), `PipelineExecutionSummary`
/// (`startTime`/`lastUpdateTime`), `TransitionState` (`lastChangedAt`),
/// `PutApprovalResultOutput` (`approvedAt`), `ActionRevision` (`created`) and
/// `ListWebhookItem` (`lastTriggered`)). Every number a response carries under one of
/// these names is a serialized timestamp, wherever in the body it sits.
const TIMESTAMP_MEMBERS: [&str; 8] = [
    "approvedAt",
    "created",
    "lastChangedAt",
    "lastStatusChange",
    "lastTriggered",
    "lastUpdateTime",
    "startTime",
    "updated",
];

/// The serialized form of one timestamp member: its fractional digits with trailing zeros
/// dropped, as the wire carries them. A number written with no fraction at all has none.
fn fractional_digits(number: &Value) -> String {
    let serialized = number.to_string();
    match serialized.split_once('.') {
        Some((_whole, fraction)) => fraction.trim_end_matches('0').to_string(),
        None => String::new(),
    }
}

/// Assert that every timestamp member anywhere in `body` is serialized at millisecond
/// resolution, and answer how many were found, so a response carrying none cannot pass the
/// assertion vacuously.
pub(crate) fn assert_millisecond_timestamps(case: &str, operation: &str, body: &Value) -> usize {
    match body {
        Value::Object(members) => members
            .iter()
            .map(|(name, value)| {
                let mut found = assert_millisecond_timestamps(case, operation, value);
                if TIMESTAMP_MEMBERS.contains(&name.as_str()) && value.is_number() {
                    found += 1;
                    let digits = fractional_digits(value);
                    assert!(
                        digits.len() <= 3,
                        "case {case:?}: {operation} serializes {name} at millisecond \
                         resolution, got {value} with {} fractional digits",
                        digits.len()
                    );
                }
                found
            })
            .sum(),
        Value::Array(items) => items
            .iter()
            .map(|item| assert_millisecond_timestamps(case, operation, item))
            .sum(),
        _ => 0,
    }
}
