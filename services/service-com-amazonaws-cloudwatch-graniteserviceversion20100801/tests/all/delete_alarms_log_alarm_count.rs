// SPDX-License-Identifier: CC0-1.0

//! How `DeleteAlarms` WORDS the refusal of a batch that names MORE THAN ONE log alarm.
//!
//! THE RULE: "Log alarms cannot be batch deleted." (`DeleteAlarms`) is a limit of one log alarm
//! per request, and a request over it is refused whole, in the request-validation class with HTTP
//! 400, with the sentence `Cannot delete [N] Log Alarms as only one log alarm delete is allowed in
//! single request`. Its only variable part is N: how many LOG ALARMS the request named — the
//! alarms the store really holds under those names, deduplicated, and not the number of
//! `AlarmNames` entries it sent. Nothing else of the request is in it: none of the names, and no
//! other count. A client (or an SDK error mapper) that branches on the sentence AWS words for this
//! class has to recognise it whatever batch produced it, and read N off it.
//!
//! The rows span what the rule generalises over: HOW MANY log alarms the batch names (two, three
//! and four), the ORDER they arrive in, whether a name no alarm carries rides along (it is no log
//! alarm, so it is not counted) and whether the same log alarm is named twice (one name, one
//! alarm). The two-log-alarm row is the recorded case; the others are the same class.
//!
//! `tests/all/delete_alarms_mixed_alarm_kinds.rs` is about the OTHER refusal of the same rule — a
//! log alarm named together with a metric or composite alarm, whose sentence carries no count at
//! all.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, call, error_code, error_message, log_alarm_request, ok};

/// The log alarms the rows delete from, in the order `DescribeAlarms` reports them.
const LOG_ALARMS: [&str; 4] = [
    "count-batch-log-a",
    "count-batch-log-b",
    "count-batch-log-c",
    "count-batch-log-d",
];

/// A name this store holds no alarm under: no log alarm, so no part of the count.
const ABSENT: &str = "count-batch-absent";

/// The sentence a batch naming `log_alarms` log alarms is refused with, end to end.
fn refusal(log_alarms: usize) -> String {
    format!(
        "Cannot delete [{log_alarms}] Log Alarms as only one log alarm delete is allowed in \
         single request"
    )
}

/// The names of the log alarms this store still holds.
async fn held_log_alarms(router: &MultiServiceRouter) -> Vec<String> {
    let described = ok(router, "DescribeAlarms", &json!({"AlarmTypes": ["LogAlarm"]})).await;
    described["LogAlarms"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|alarm| alarm.get("AlarmName").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect()
}

#[tokio::test]
async fn a_batch_naming_several_log_alarms_is_refused_with_the_count_of_log_alarms() {
    let router = build_router();
    for name in LOG_ALARMS {
        ok(&router, "PutLogAlarm", &log_alarm_request(name)).await;
    }
    let [first, second, third, fourth] = LOG_ALARMS;

    // (case, the AlarmNames the batch carries, the number of LOG alarms it names)
    let rows: Vec<(&str, Vec<&str>, usize)> = vec![
        ("two log alarms", vec![first, second], 2),
        ("the same two, in the other order", vec![second, first], 2),
        ("three log alarms", vec![first, second, third], 3),
        ("four log alarms", vec![first, second, third, fourth], 4),
        (
            "two log alarms and a name no alarm carries",
            vec![first, ABSENT, second],
            2,
        ),
        (
            "three log alarms and two names no alarm carries",
            vec![ABSENT, third, "count-batch-also-absent", fourth, second],
            3,
        ),
        (
            "the same log alarm twice beside another",
            vec![first, first, second],
            2,
        ),
    ];

    for (case, names, log_alarms) in rows {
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
        let expected = refusal(log_alarms);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // The count is the only value of the request in the sentence: no name the batch carried
        // is part of it.
        for name in names {
            assert!(
                !message.contains(name),
                "case {case:?}: the sentence must name no alarm, got {message:?}"
            );
        }
    }

    // The refusal is a refusal: every log alarm the batches named is still there, so the sentence
    // above is what a caller gets instead of a partial deletion.
    assert_eq!(
        held_log_alarms(&router).await,
        LOG_ALARMS.map(ToString::to_string).to_vec(),
        "the refused batches must leave every log alarm in place"
    );

    // Under the limit, the deletion is made: ONE log alarm, whether or not a name this store
    // holds no alarm under rides along — such a name is no log alarm, so it takes no part of the
    // one delete the request is allowed.
    ok(&router, "DeleteAlarms", &json!({"AlarmNames": [first]})).await;
    ok(
        &router,
        "DeleteAlarms",
        &json!({"AlarmNames": [second, ABSENT]}),
    )
    .await;
    assert_eq!(
        held_log_alarms(&router).await,
        vec![third.to_string(), fourth.to_string()],
        "a batch naming one log alarm deletes it and nothing else"
    );
}
