// SPDX-License-Identifier: CC0-1.0

//! How `DeleteAlarms` WORDS the refusal of a batch that names a log alarm beside an alarm of
//! another kind.
//!
//! THE RULE: "Log alarms cannot be batch deleted." (`DeleteAlarms`) — a request whose
//! `AlarmNames` names a log alarm beside any other alarm is refused whole, in the
//! request-validation class with HTTP 400, and the message is the FIXED sentence of the
//! composition the request made: a log alarm named together with a metric or composite alarm is
//! refused with `Cannot delete log alarms together with metric or composite alarms in the same
//! request`, and a batch that names a log alarm beside no alarm of either kind — several log
//! alarms, or a log alarm beside a name no alarm carries — with the rule the operation publishes,
//! `Log alarms cannot be batch deleted.`. Neither carries a variable part — not how many names the
//! request sent, not any of the names — because what is wrong is the COMPOSITION of the batch
//! rather than any one value in it. A client (or an SDK error mapper) that matches the sentence
//! AWS words for this class has to recognise it whatever batch produced it.
//!
//! The rows span what the rule generalises over: the KIND of alarm the log alarm is batched with
//! (a metric alarm, a composite alarm, another log alarm, and a name no alarm carries), HOW MANY
//! names the batch holds (two, three and four), the ORDER the names arrive in (the log alarm first
//! and last), and whether the same log alarm is named twice. One row is the recorded case; the
//! others are the same class.
//!
//! `tests/all/log_alarms.rs` asserts that such a request removes nothing and that a log alarm
//! named ON ITS OWN is deleted; this suite is about the sentence.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, call, error_code, error_message, log_alarm_request, ok};

/// The log alarm every row batches something with.
const LOG_ALARM: &str = "mixed-batch-log";

/// A second log alarm, so one row batches two alarms of the SAME kind.
const OTHER_LOG_ALARM: &str = "mixed-batch-log-too";

/// The metric alarm one row batches it with.
const METRIC_ALARM: &str = "mixed-batch-metric";

/// The composite alarm another row batches it with.
const COMPOSITE_ALARM: &str = "mixed-batch-composite";

/// A name this store holds no alarm under.
const ABSENT: &str = "mixed-batch-absent";

/// The fixed sentence AWS refuses a log alarm batched with a metric or composite alarm with, end
/// to end.
const MIXED_REFUSAL: &str =
    "Cannot delete log alarms together with metric or composite alarms in the same request";

/// The fixed sentence it refuses a batch that names a log alarm beside no alarm of either other
/// kind with: the rule `DeleteAlarms` publishes, in its own words and punctuation.
const NOT_BATCHED_REFUSAL: &str = "Log alarms cannot be batch deleted.";

/// Write the alarms every row deletes from: two log alarms, a metric alarm and a composite alarm
/// whose rule references the metric alarm.
async fn given_alarms(router: &MultiServiceRouter) {
    for name in [LOG_ALARM, OTHER_LOG_ALARM] {
        ok(router, "PutLogAlarm", &log_alarm_request(name)).await;
    }
    ok(
        router,
        "PutMetricAlarm",
        &json!({
            "AlarmName": METRIC_ALARM,
            "Namespace": "Custom/MixedBatch",
            "MetricName": "Errors",
            "Statistic": "Average",
            "Period": 60,
            "EvaluationPeriods": 1,
            "Threshold": 1.0,
            "ComparisonOperator": "GreaterThanThreshold",
        }),
    )
    .await;
    ok(
        router,
        "PutCompositeAlarm",
        &json!({
            "AlarmName": COMPOSITE_ALARM,
            "AlarmRule": format!("ALARM(\"{METRIC_ALARM}\")"),
        }),
    )
    .await;
}

/// The names of the alarms of `alarm_type` this store still holds.
async fn held(router: &MultiServiceRouter, alarm_type: &str, list: &str) -> Vec<String> {
    let described = ok(
        router,
        "DescribeAlarms",
        &json!({"AlarmTypes": [alarm_type]}),
    )
    .await;
    described[list]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|alarm| alarm.get("AlarmName").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect()
}

#[tokio::test]
async fn a_batch_naming_a_log_alarm_beside_another_is_refused_with_one_fixed_sentence() {
    let router = build_router();
    given_alarms(&router).await;

    // (case, the AlarmNames the batch carries, the sentence that composition is refused with)
    let rows: Vec<(&str, Vec<&str>, &str)> = vec![
        (
            "a log alarm and a metric alarm",
            vec![LOG_ALARM, METRIC_ALARM],
            MIXED_REFUSAL,
        ),
        (
            "a metric alarm and a log alarm, in the other order",
            vec![METRIC_ALARM, LOG_ALARM],
            MIXED_REFUSAL,
        ),
        (
            "a log alarm and a composite alarm",
            vec![LOG_ALARM, COMPOSITE_ALARM],
            MIXED_REFUSAL,
        ),
        (
            "two log alarms",
            vec![LOG_ALARM, OTHER_LOG_ALARM],
            NOT_BATCHED_REFUSAL,
        ),
        (
            "a log alarm and a name no alarm carries",
            vec![LOG_ALARM, ABSENT],
            NOT_BATCHED_REFUSAL,
        ),
        (
            "a log alarm, a metric alarm and a composite alarm",
            vec![LOG_ALARM, METRIC_ALARM, COMPOSITE_ALARM],
            MIXED_REFUSAL,
        ),
        (
            "four names, two of them log alarms",
            vec![METRIC_ALARM, ABSENT, OTHER_LOG_ALARM, LOG_ALARM],
            MIXED_REFUSAL,
        ),
        (
            "three log alarm names and nothing else",
            vec![OTHER_LOG_ALARM, LOG_ALARM, ABSENT],
            NOT_BATCHED_REFUSAL,
        ),
        (
            "the same log alarm twice beside a metric alarm",
            vec![LOG_ALARM, LOG_ALARM, METRIC_ALARM],
            MIXED_REFUSAL,
        ),
    ];

    for (case, names, refusal) in rows {
        let (status, body) = call(&router, "DeleteAlarms", &json!({"AlarmNames": names})).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected the request-validation class, got {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, refusal,
            "case {case:?}: expected the fixed sentence {refusal:?}, got {message:?}"
        );
        // Nothing of the request is in the sentence: no count, and no name the batch carried.
        for name in names {
            assert!(
                !message.contains(name),
                "case {case:?}: the sentence must name no alarm, got {message:?}"
            );
        }
        assert!(
            !message.chars().any(char::is_numeric),
            "case {case:?}: the sentence must carry no count, got {message:?}"
        );    }

    // The refusal is a refusal: every alarm the batches named is still there, so the sentence
    // above is what a caller gets instead of a partial deletion.
    assert_eq!(
        held(&router, "LogAlarm", "LogAlarms").await,
        vec![LOG_ALARM.to_string(), OTHER_LOG_ALARM.to_string()],
        "the refused batches must leave both log alarms in place"
    );
    assert_eq!(
        held(&router, "MetricAlarm", "MetricAlarms").await,
        vec![METRIC_ALARM.to_string()],
        "the refused batches must leave the metric alarm in place"
    );
    assert_eq!(
        held(&router, "CompositeAlarm", "CompositeAlarms").await,
        vec![COMPOSITE_ALARM.to_string()],
        "the refused batches must leave the composite alarm in place"
    );

    // And a batch of alarms of other kinds is NOT refused by this rule: the sentence belongs to
    // the composition that mixes a log alarm in, not to batching as such. The composite alarm
    // goes first, because the metric alarm it references cannot be deleted while it stands.
    ok(
        &router,
        "DeleteAlarms",
        &json!({"AlarmNames": [COMPOSITE_ALARM]}),
    )
    .await;
    ok(
        &router,
        "DeleteAlarms",
        &json!({"AlarmNames": [METRIC_ALARM, ABSENT]}),
    )
    .await;
    assert!(
        held(&router, "MetricAlarm", "MetricAlarms").await.is_empty(),
        "a batch naming no log alarm deletes the alarms it names"
    );
}
