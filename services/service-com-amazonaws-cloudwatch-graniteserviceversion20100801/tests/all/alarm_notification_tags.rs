// SPDX-License-Identifier: CC0-1.0

//! The alarm's TAGS in the notification its actions receive, end to end over the wire with
//! CloudWatch, SNS and SQS on one engine — so what is asserted is what a subscriber reads off the
//! message on the queue subscribed to the alarm's topic.
//!
//! The RULE asserted: **an alarm whose `ActionConfiguration.AlarmTagsPropagation` is enabled
//! carries its own tags on the notification its state change publishes, beside the status of that
//! snapshot, and an alarm whose configuration does not enable them carries neither member.**
//! Which tags: "Only the alarm's tags with these keys are included" for `IncludedTagKeys`, "All
//! of the alarm's tags except those with these keys" for `ExcludedTagKeys`, and "If you specify
//! neither, all of the alarm's tags are included. This includes tags that you add to the alarm
//! later." (`smithy_query(query="doc",shape="AlarmTagsPropagation")`) — so a listed key the alarm
//! carries no tag under is not invented.
//!
//! The rows differ along what the rule generalises over: which kind of alarm publishes
//! (a metric alarm and a composite alarm), whether the configuration is absent, present and off,
//! or on, and which key list narrows the tags (an include list, an exclude list, neither).

use serde_json::{json, Value};

use crate::harness::{
    emulator, given_topic_with_subscriber, rpc, set_alarm_state, until_notified, Emulator,
    TARGET_PREFIX,
};

/// The namespace the metric-alarm rows watch. Nothing is published into it, so the only state
/// change any row makes is the one it forces.
const NAMESPACE: &str = "sim/AlarmTagPropagation";

/// The alarm every row creates, and the child a composite row watches.
const ALARM: &str = "tagged-alarm";
const CHILD: &str = "tagged-child";

/// The tags every row's alarm is created with.
const TAGS: [(&str, &str); 3] = [
    ("owner", "platform"),
    ("region-group", "west"),
    ("team", "observability"),
];

/// The member a notification carries the tags on, and the one that reports the snapshot's
/// outcome.
const TAGS_MEMBER: &str = "AlarmTags";
const STATUS_MEMBER: &str = "AlarmTagsStatus";

/// Which kind of alarm a row publishes from.
#[derive(Debug, Clone, Copy)]
enum Kind {
    /// A metric alarm over a series of its own.
    Metric,
    /// A composite alarm over one child metric alarm.
    Composite,
}

/// One row: the alarm's `ActionConfiguration`, and the tags its notification must carry — `None`
/// where the notification must carry neither member.
struct Row {
    /// What this row is, for the failure message of every assertion it makes.
    case: &'static str,
    /// Which kind of alarm publishes.
    kind: Kind,
    /// The `ActionConfiguration` the alarm is written with, if any.
    configuration: Option<Value>,
    /// The `(key, value)` pairs the notification must carry, in order.
    expected: Option<Vec<(&'static str, &'static str)>>,
}

/// One CloudWatch call, requiring a 200.
async fn cw(emulator: &Emulator, operation: &str, body: &Value) -> Value {
    rpc(emulator, "monitoring", TARGET_PREFIX, operation, body).await
}

/// The `Tags` member every alarm below is created with.
fn tag_list() -> Value {
    Value::Array(
        TAGS.iter()
            .map(|(key, value)| json!({"Key": key, "Value": value}))
            .collect(),
    )
}

/// Create the row's alarm, wired to `topic`, and answer nothing — the alarm is driven by a forced
/// state below.
async fn given_alarm(emulator: &Emulator, kind: Kind, configuration: Option<&Value>, topic: &str) {
    let mut request = match kind {
        Kind::Metric => json!({
            "AlarmName": ALARM,
            "Namespace": NAMESPACE,
            "MetricName": "Errors",
            "Statistic": "Average",
            "Period": 60,
            "EvaluationPeriods": 1,
            "Threshold": 1.0,
            "ComparisonOperator": "GreaterThanThreshold",
            "TreatMissingData": "missing",
            "AlarmActions": [topic],
            "Tags": tag_list(),
        }),
        Kind::Composite => json!({
            "AlarmName": ALARM,
            "AlarmRule": format!("ALARM(\"{CHILD}\")"),
            "AlarmActions": [topic],
            "Tags": tag_list(),
        }),
    };
    if let Some(configuration) = configuration {
        request["ActionConfiguration"] = configuration.clone();
    }
    let operation = match kind {
        Kind::Metric => "PutMetricAlarm",
        Kind::Composite => "PutCompositeAlarm",
    };
    if matches!(kind, Kind::Composite) {
        // The child the rule reads: no action list of its own, so every notification on the
        // row's queue is the composite's.
        cw(
            emulator,
            "PutMetricAlarm",
            &json!({
                "AlarmName": CHILD,
                "Namespace": NAMESPACE,
                "MetricName": "Errors",
                "Statistic": "Average",
                "Period": 60,
                "EvaluationPeriods": 1,
                "Threshold": 1.0,
                "ComparisonOperator": "GreaterThanThreshold",
                "TreatMissingData": "missing",
            }),
        )
        .await;
    }
    cw(emulator, operation, &request).await;
}

/// The first notification on `url` that announces a move into `ALARM`.
async fn alarm_notification(emulator: &Emulator, case: &str, url: &str) -> Value {
    let delivered = until_notified(emulator, url).await;
    delivered
        .iter()
        .find(|notification| notification["NewStateValue"].as_str() == Some("ALARM"))
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the forced ALARM must publish a notification, got {delivered:?}")
        })
}

/// The `(key, value)` pairs a notification carries on its tags member.
fn carried_tags(notification: &Value) -> Vec<(String, String)> {
    notification[TAGS_MEMBER]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|tag| {
            (
                tag["Key"].as_str().unwrap_or_default().to_string(),
                tag["Value"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// `pairs` as the owned pairs a notification is compared against.
fn owned(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

#[tokio::test]
async fn an_alarm_notification_carries_the_tags_its_configuration_asks_for() {
    let rows: Vec<Row> = vec![
        // The recorded shape: a composite alarm with an include list naming a key the alarm does
        // not carry beside the two it does.
        Row {
            case: "a composite alarm with an include list",
            kind: Kind::Composite,
            configuration: Some(json!({"AlarmTagsPropagation": {
                "Enabled": true,
                "IncludedTagKeys": ["owner", "region-group", "severity"],
            }})),
            expected: Some(vec![("owner", "platform"), ("region-group", "west")]),
        },
        // Neither list: every tag the alarm carries.
        Row {
            case: "a composite alarm propagating every tag",
            kind: Kind::Composite,
            configuration: Some(json!({"AlarmTagsPropagation": {"Enabled": true}})),
            expected: Some(vec![
                ("owner", "platform"),
                ("region-group", "west"),
                ("team", "observability"),
            ]),
        },
        // An exclude list: all of them except the listed key.
        Row {
            case: "a metric alarm with an exclude list",
            kind: Kind::Metric,
            configuration: Some(json!({"AlarmTagsPropagation": {
                "Enabled": true,
                "ExcludedTagKeys": ["team"],
            }})),
            expected: Some(vec![("owner", "platform"), ("region-group", "west")]),
        },
        // Switched off: "By default, the alarm's tags aren't included."
        Row {
            case: "a metric alarm with propagation switched off",
            kind: Kind::Metric,
            configuration: Some(json!({"AlarmTagsPropagation": {"Enabled": false}})),
            expected: None,
        },
        // No configuration at all, which is that same default.
        Row {
            case: "a composite alarm with no action configuration",
            kind: Kind::Composite,
            configuration: None,
            expected: None,
        },
    ];

    for Row {
        case,
        kind,
        configuration,
        expected,
    } in rows
    {
        let emulator = emulator();
        let (topic, queue_url) = given_topic_with_subscriber(&emulator, "tag-paging").await;
        given_alarm(&emulator, kind, configuration.as_ref(), &topic).await;
        // The drive: the alarm (or, for a composite, the child its rule reads) is forced into
        // ALARM, which is what fires the actions configured for that state.
        match kind {
            Kind::Metric => set_alarm_state(&emulator, ALARM, "ALARM").await,
            Kind::Composite => set_alarm_state(&emulator, CHILD, "ALARM").await,
        }

        let notification = alarm_notification(&emulator, case, &queue_url).await;
        assert_eq!(
            notification["AlarmName"].as_str(),
            Some(ALARM),
            "case {case:?}: the notification must name the alarm, got {notification}"
        );
        match expected {
            Some(pairs) => {
                let carried = carried_tags(&notification);
                assert_eq!(
                    carried,
                    owned(&pairs),
                    "case {case:?}: expected the tags {pairs:?}, got {carried:?} in {notification}"
                );
                assert_eq!(
                    notification[STATUS_MEMBER].as_str(),
                    Some("SUCCESS"),
                    "case {case:?}: the notification must report the tag snapshot's outcome, got \
                     {notification}"
                );
            }
            None => {
                assert!(
                    notification.get(TAGS_MEMBER).is_none()
                        && notification.get(STATUS_MEMBER).is_none(),
                    "case {case:?}: an alarm that does not propagate its tags carries neither \
                     member, got {notification}"
                );
            }
        }
    }
}

/// RULE: the tags are read when the transition is recorded, so a tag added LATER is on the next
/// notification — and only when its key is one the configuration includes.
#[tokio::test]
async fn a_tag_added_later_is_carried_only_under_an_included_key() {
    let emulator = emulator();
    let (topic, queue_url) = given_topic_with_subscriber(&emulator, "tag-paging-later").await;
    let configuration = json!({"AlarmTagsPropagation": {
        "Enabled": true,
        "IncludedTagKeys": ["owner", "region-group", "severity"],
    }});
    given_alarm(&emulator, Kind::Metric, Some(&configuration), &topic).await;

    let described = cw(&emulator, "DescribeAlarms", &json!({"AlarmNames": [ALARM]})).await;
    let arn = described["MetricAlarms"][0]["AlarmArn"]
        .as_str()
        .unwrap_or_else(|| panic!("DescribeAlarms {ALARM}: no AlarmArn in {described}"))
        .to_string();
    // One tag under a key the configuration includes, one under a key it does not.
    cw(
        &emulator,
        "TagResource",
        &json!({
            "ResourceARN": arn,
            "Tags": [
                {"Key": "severity", "Value": "page"},
                {"Key": "extra", "Value": "ignored"},
            ],
        }),
    )
    .await;

    set_alarm_state(&emulator, ALARM, "ALARM").await;
    let notification = alarm_notification(&emulator, "a tag added later", &queue_url).await;
    let carried = carried_tags(&notification);
    let keys: Vec<&str> = carried.iter().map(|(key, _)| key.as_str()).collect();
    assert!(
        carried.contains(&("severity".to_string(), "page".to_string())),
        "case \"a tag added later\": the tag added under an included key must be carried, got \
         {carried:?}"
    );
    assert!(
        !keys.contains(&"extra"),
        "case \"a tag added later\": a tag under a key the configuration does not include must be \
         left out, got {carried:?}"
    );
}
