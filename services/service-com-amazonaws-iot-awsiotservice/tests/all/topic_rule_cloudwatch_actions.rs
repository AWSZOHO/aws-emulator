// SPDX-License-Identifier: CC0-1.0

//! The two CloudWatch topic-rule actions, `Action$cloudwatchMetric` and `Action$cloudwatchAlarm`,
//! end to end over the wire through the real `MultiServiceRouter` — the IoT control plane, the
//! IoT data plane, IAM and CloudWatch on ONE shared engine, the shape `core/router/src/lib.rs`
//! mounts them in — so each action's effect is observed where a client observes it: as the
//! datapoint CloudWatch's own `GetMetricStatistics` serves and as the state and the history its
//! own `DescribeAlarms` and `DescribeAlarmHistory` serve. Nothing about a rule action is
//! reported to the publisher, which is why every publish below is answered 200 and every
//! assertion is made through CloudWatch.
//!
//! The RULES asserted here:
//!
//! * every message a matching, ENABLED rule accepts captures exactly one `cloudwatchMetric`
//!   datapoint — the action's `metricValue` on the series its `metricNamespace` and `metricName`
//!   render to, in the unit it names — so a read of that series over a window covering the
//!   publishes reports a `Sum` of the values accepted and a `SampleCount` of how many messages
//!   there were; a message the rule's statement does not select captures none, a disabled rule
//!   captures none until `EnableTopicRule` resumes it, and the action is performed only where its
//!   `roleArn` both admits the IoT service principal and grants `cloudwatch:PutMetricData`. Every
//!   message a rule MATCHES is counted once on that rule's own `AWS/IoT` topic-match series
//!   whatever its statement then selected, so a filtered message advances the match count while
//!   the action captures nothing for it;
//! * every message such a rule accepts sets the alarm a `cloudwatchAlarm` action names to the
//!   `stateValue` it renders with the `stateReason` it renders, so the alarm's own state becomes
//!   that value and its history gains a `StateUpdate` naming that state and that reason.
//!
//! The tables span those classes rather than one recorded case: the first varies what decides
//! WHETHER and WHAT is captured (a statement with and without a `WHERE` condition, a metric named
//! by a topic segment, an integer and a fractional reading, a unit per row, a message carrying no
//! reading and one whose reading is no measurement, and a publish to a topic the rule's filter
//! does not cover); the second the rule's own enabled state across `DisableTopicRule` /
//! `EnableTopicRule`; the third what the action's ROLE says about the call; and the fourth the
//! state and reason a message carries, including a second message that moves the alarm again; and
//! the fifth the alarm a grant NAMES, so the ARN the action authorizes its call on is pinned
//! against the ARN CloudWatch itself reports for the alarm rather than against a wildcard.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::state::rules_engine::action_metrics::{
    COUNT_UNIT, NAMESPACE, RULE_NAME_DIMENSION, TOPIC_MATCH_METRIC,
};
use service_com_amazonaws_iot_awsiotservice::state::rules_engine::cloudwatch_alarm_action::SET_ALARM_STATE_ACTION;
use service_com_amazonaws_iot_awsiotservice::state::rules_engine::cloudwatch_metric_action::{
    METRIC_DATA_RESOURCE, PUT_METRIC_DATA_ACTION,
};
use service_com_amazonaws_iot_awsiotservice::state::SERVICE_PRINCIPAL;
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

// The percent encoder and the awsQuery/XML readers the rules-engine suites beside this one
// already own.
use crate::topic_rule_kinesis_action::{encode_component, form_encode, xml_text};

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The SQL version every rule of this suite is written against.
const SQL_VERSION: &str = "2016-03-23";

/// The half-window every statistics read covers, in seconds, and the period it reads at: wide
/// enough that the datapoints a case published fall inside it whatever second the case ran in.
const WINDOW_SECS: f64 = 900.0;
const PERIOD_SECS: i64 = 60;

/// The role every action of this suite names unless a case names its own.
const ACTION_ROLE: &str = "rule_cloudwatch_publisher";

/// The emulator: the IoT control plane, the IoT data plane, IAM and CloudWatch on ONE engine.
struct Emulator {
    router: MultiServiceRouter,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_iotdataplane_iotmoonrakerservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    Emulator { router }
}

/// One HTTP answer: the status and the body, read as JSON where there is one.
struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

impl Emulator {
    /// One request to the service whose signing name is `signing_name`: the credential scope is
    /// how the router picks the claiming service, and the signature itself is never checked —
    /// the harness turns request authentication off.
    async fn send(
        &self,
        method: &str,
        uri: &str,
        signing_name: &str,
        content_type: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> Answer {
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDTESTIOT/20260101/{REGION}/{signing_name}/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            )
            .header("content-type", content_type);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = self
            .router
            .dispatch(
                request
                    .body(bytes::Bytes::from(body))
                    .expect("a well-formed request"),
            )
            .await;
        Answer {
            status: response.status().as_u16(),
            body: response.into_body().to_vec(),
        }
    }

    /// `CreateTopicRule`: the restJson1 `POST /rules/{ruleName}` of the IoT control plane, whose
    /// body IS the `topicRulePayload`.
    async fn create_topic_rule(&self, case: &str, rule_name: &str, payload: &Value) {
        let answer = self
            .send(
                "POST",
                &format!("/rules/{rule_name}"),
                "iot",
                "application/json",
                &[],
                serde_json::to_vec(payload).expect("the payload serializes"),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: CreateTopicRule({rule_name}) answered {} {}",
            answer.status,
            answer.text()
        );
    }

    /// `EnableTopicRule` (`POST /rules/{ruleName}/enable`) or `DisableTopicRule`
    /// (`POST /rules/{ruleName}/disable`), the calls that decide whether a stored rule runs.
    async fn set_rule_enabled(&self, case: &str, rule_name: &str, enabled: bool) {
        let verb = if enabled { "enable" } else { "disable" };
        let answer = self
            .send(
                "POST",
                &format!("/rules/{rule_name}/{verb}"),
                "iot",
                "application/json",
                &[],
                Vec::new(),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: the {verb} of {rule_name} answered {} {}",
            answer.status,
            answer.text()
        );
    }

    /// `Publish` of the IoT data plane (`POST /topics/{topic}` at QoS 1), the call the rules
    /// engine runs on. An accepted publish is a 200 whatever the rules did with it.
    async fn publish(&self, case: &str, topic: &str, payload: &str) {
        let answer = self
            .send(
                "POST",
                &format!("/topics/{}?qos=1", encode_component(topic)),
                "iotdata",
                "application/octet-stream",
                &[],
                payload.as_bytes().to_vec(),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: Publish({topic}) answered {} {}",
            answer.status,
            answer.text()
        );
    }

    /// One CloudWatch call, answered with its body.
    async fn cloudwatch(&self, case: &str, operation: &str, body: &Value) -> Value {
        let answer = self
            .send(
                "POST",
                "/",
                "monitoring",
                "application/x-amz-json-1.0",
                &[(
                    "x-amz-target",
                    &format!("GraniteServiceVersion20100801.{operation}"),
                )],
                serde_json::to_vec(body).expect("the request serializes"),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: {operation} answered {} {}",
            answer.status,
            answer.text()
        );
        answer.json()
    }

    /// One IAM call over the `awsQuery` protocol, answered with its XML body.
    async fn iam(&self, case: &str, action: &str, params: &[(&str, &str)]) -> String {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (name, value) in params {
            body.push('&');
            body.push_str(&form_encode(name));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let answer = self
            .send(
                "POST",
                "/",
                "iam",
                "application/x-www-form-urlencoded",
                &[],
                body.into_bytes(),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: {action} answered {} {}",
            answer.status,
            answer.text()
        );
        answer.text()
    }
}

/// A trust policy admitting one service principal.
fn trust_policy(principal: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principal },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// An identity policy allowing one action on one resource.
fn identity_policy(action: &str, resource: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": action, "Resource": resource }],
    })
    .to_string()
}

/// A role trusting `principal` and carrying an inline policy allowing `allowed` where one is
/// named; answered with the ARN IAM persisted.
async fn given_role(
    emulator: &Emulator,
    case: &str,
    name: &str,
    principal: &str,
    allowed: Option<(&str, &str)>,
) -> String {
    let trust = trust_policy(principal);
    let created = emulator
        .iam(
            case,
            "CreateRole",
            &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
        )
        .await;
    let arn = xml_text(&created, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: CreateRole reported no Arn: {created}"));
    if let Some((action, resource)) = allowed {
        let document = identity_policy(action, resource);
        emulator
            .iam(
                case,
                "PutRolePolicy",
                &[
                    ("RoleName", name),
                    ("PolicyName", "rule-action"),
                    ("PolicyDocument", &document),
                ],
            )
            .await;
    }
    arn
}

/// Now, in epoch seconds, which is what the read window below is centred on.
fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64())
}

/// What `GetMetricStatistics` reports for one series over the window around now, in the unit the
/// action named it in: `(Sum, SampleCount)` — the magnitude and the count a client reads a
/// telemetry metric by.
async fn statistics(
    emulator: &Emulator,
    case: &str,
    namespace: &str,
    metric: &str,
    unit: &str,
) -> (f64, f64) {
    let now = now_secs();
    let stats = emulator
        .cloudwatch(
            case,
            "GetMetricStatistics",
            &json!({
                "Namespace": namespace,
                "MetricName": metric,
                "StartTime": now - WINDOW_SECS,
                "EndTime": now + WINDOW_SECS,
                "Period": PERIOD_SECS,
                "Statistics": ["Sum", "SampleCount"],
                "Unit": unit,
            }),
        )
        .await;
    let datapoints = stats["Datapoints"].as_array().cloned().unwrap_or_default();
    (
        datapoints.iter().filter_map(|point| point["Sum"].as_f64()).sum(),
        datapoints
            .iter()
            .filter_map(|point| point["SampleCount"].as_f64())
            .sum(),
    )
}

/// How many messages the rule `rule` MATCHED, read off its own `AWS/IoT` topic-match series:
/// what tells a rule that SAW a message from one whose statement acted on it.
async fn topic_matches(emulator: &Emulator, case: &str, rule: &str) -> f64 {
    let now = now_secs();
    let stats = emulator
        .cloudwatch(
            case,
            "GetMetricStatistics",
            &json!({
                "Namespace": NAMESPACE,
                "MetricName": TOPIC_MATCH_METRIC,
                "Dimensions": [{ "Name": RULE_NAME_DIMENSION, "Value": rule }],
                "StartTime": now - WINDOW_SECS,
                "EndTime": now + WINDOW_SECS,
                "Period": PERIOD_SECS,
                "Statistics": ["Sum"],
                "Unit": COUNT_UNIT,
            }),
        )
        .await;
    stats["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|point| point["Sum"].as_f64())
        .sum()
}

/// One row of the `cloudwatchMetric` table.
struct MetricRow {
    case: &'static str,
    /// The rule the row creates, and the namespace segment its series lives under.
    rule: &'static str,
    /// The topic the rule's `FROM` clause names.
    topic: &'static str,
    /// The `WHERE` condition the statement carries, empty for a statement carrying none.
    condition: &'static str,
    /// The `metricName` the action states, which may be a substitution template.
    metric: &'static str,
    /// The metric name it renders to, which is the series the row reads.
    rendered: &'static str,
    /// The `metricUnit` the action states, which is also the unit the read filters by.
    unit: &'static str,
    /// What the row publishes, as `(topic, payload)`.
    publishes: &'static [(&'static str, &'static str)],
    /// The `(Sum, SampleCount)` the series must then hold.
    expected: (f64, f64),
    /// How many of those publishes the rule MATCHED — every message published on its own topic,
    /// whatever its statement then selected.
    matched: f64,
}

/// RULE: one accepted message is one datapoint carrying the action's rendered `metricValue` on
/// the series its rendered namespace and name address, in the unit it states — so a window over
/// the publishes holds the sum of the values accepted and counts the messages that were. The
/// rule's own topic-match series counts every message published on its topic beside it, whatever
/// the statement selected.
#[tokio::test]
async fn each_accepted_message_captures_one_datapoint_on_the_series_the_action_renders() {
    let rows: &[MetricRow] = &[
        MetricRow {
            case: "two accepted messages sum on one series",
            rule: "metric_sum",
            topic: "readings/alpha/raw",
            condition: "",
            metric: "alpha",
            rendered: "alpha",
            unit: "Count",
            publishes: &[
                ("readings/alpha/raw", r#"{"reading":4}"#),
                ("readings/alpha/raw", r#"{"reading":6}"#),
            ],
            expected: (10.0, 2.0),
            matched: 2.0,
        },
        MetricRow {
            case: "a where clause suppresses only the message it filters",
            rule: "metric_filtered",
            topic: "readings/filtered/raw",
            condition: " WHERE reading > 10",
            metric: "filtered",
            rendered: "filtered",
            unit: "None",
            publishes: &[
                ("readings/filtered/raw", r#"{"reading":20}"#),
                ("readings/filtered/raw", r#"{"reading":30}"#),
                ("readings/filtered/raw", r#"{"reading":5}"#),
            ],
            expected: (50.0, 2.0),
            matched: 3.0,
        },
        MetricRow {
            case: "a metric named by a segment of the topic",
            rule: "metric_topic_segment",
            topic: "readings/beta/raw",
            condition: "",
            metric: "${topic(2)}",
            rendered: "beta",
            unit: "Percent",
            publishes: &[("readings/beta/raw", r#"{"reading":7}"#)],
            expected: (7.0, 1.0),
            matched: 1.0,
        },
        MetricRow {
            case: "fractional readings",
            rule: "metric_fraction",
            topic: "readings/fraction/raw",
            condition: "",
            metric: "fraction",
            rendered: "fraction",
            unit: "Seconds",
            publishes: &[
                ("readings/fraction/raw", r#"{"reading":0.25}"#),
                ("readings/fraction/raw", r#"{"reading":0.75}"#),
            ],
            expected: (1.0, 2.0),
            matched: 2.0,
        },
        MetricRow {
            case: "a message carrying no reading captures nothing",
            rule: "metric_absent",
            topic: "readings/absent/raw",
            condition: "",
            metric: "absent",
            rendered: "absent",
            unit: "Count",
            publishes: &[("readings/absent/raw", r#"{"other":1}"#)],
            expected: (0.0, 0.0),
            matched: 1.0,
        },
        MetricRow {
            case: "a reading that is no measurement captures nothing",
            rule: "metric_text",
            topic: "readings/text/raw",
            condition: "",
            metric: "text",
            rendered: "text",
            unit: "Count",
            publishes: &[("readings/text/raw", r#"{"reading":"warm"}"#)],
            expected: (0.0, 0.0),
            matched: 1.0,
        },
        MetricRow {
            case: "a publish the rule's filter does not cover captures nothing",
            rule: "metric_uncovered",
            topic: "readings/covered/raw",
            condition: "",
            metric: "uncovered",
            rendered: "uncovered",
            unit: "Count",
            publishes: &[("readings/elsewhere/raw", r#"{"reading":9}"#)],
            expected: (0.0, 0.0),
            matched: 0.0,
        },
    ];

    let emulator = emulator();
    let role = given_role(
        &emulator,
        "the metric rules",
        ACTION_ROLE,
        SERVICE_PRINCIPAL,
        Some((PUT_METRIC_DATA_ACTION, METRIC_DATA_RESOURCE)),
    )
    .await;

    for row in rows {
        let namespace = format!("IoTRuleMetrics/{}", row.rule);
        emulator
            .create_topic_rule(
                row.case,
                row.rule,
                &json!({
                    "sql": format!("SELECT * FROM '{}'{}", row.topic, row.condition),
                    "awsIotSqlVersion": SQL_VERSION,
                    "ruleDisabled": false,
                    "actions": [{
                        "cloudwatchMetric": {
                            "roleArn": role,
                            "metricNamespace": namespace,
                            "metricName": row.metric,
                            "metricValue": "${reading}",
                            "metricUnit": row.unit,
                        },
                    }],
                }),
            )
            .await;
        for (topic, payload) in row.publishes {
            emulator.publish(row.case, topic, payload).await;
        }
        let actual = statistics(&emulator, row.case, &namespace, row.rendered, row.unit).await;
        assert_eq!(
            actual, row.expected,
            "case {:?}: expected (Sum, SampleCount) {:?} on {}/{}, got {:?}",
            row.case, row.expected, namespace, row.rendered, actual
        );
        // The other half of the same message: a rule counts every message published on its
        // topic, so the matches advance whether or not the statement selected the message and
        // whether or not the action captured anything for it.
        let matched = topic_matches(&emulator, row.case, row.rule).await;
        assert_eq!(
            matched, row.matched,
            "case {:?}: expected {} matched message(s) on the {TOPIC_MATCH_METRIC} series of \
             {:?}, got {matched}",
            row.case, row.matched, row.rule
        );
    }
}

/// One stage of the enablement transition: what the stage is, the enablement call it makes
/// first (none where the stage changes nothing), the reading it publishes, and the
/// `(Sum, SampleCount)` the series must then hold.
type Stage<'a> = (&'a str, Option<bool>, &'a str, (f64, f64));

/// RULE, over the rule's own enabled state: a disabled rule accepts nothing and captures no
/// datapoint, `EnableTopicRule` resumes the capturing, and `DisableTopicRule` stops it again —
/// the transition a client diagnoses a quiet metric with.
#[tokio::test]
async fn a_disabled_rule_captures_nothing_until_enable_topic_rule_resumes_it() {
    let emulator = emulator();
    let role = given_role(
        &emulator,
        "the enablement transition",
        ACTION_ROLE,
        SERVICE_PRINCIPAL,
        Some((PUT_METRIC_DATA_ACTION, METRIC_DATA_RESOURCE)),
    )
    .await;
    let case = "a rule stored disabled";
    let rule = "metric_enablement";
    let topic = "readings/enablement/raw";
    let namespace = "IoTRuleMetrics/metric_enablement";
    emulator
        .create_topic_rule(
            case,
            rule,
            &json!({
                "sql": format!("SELECT * FROM '{topic}'"),
                "awsIotSqlVersion": SQL_VERSION,
                "ruleDisabled": true,
                "actions": [{
                    "cloudwatchMetric": {
                        "roleArn": role,
                        "metricNamespace": namespace,
                        "metricName": "enablement",
                        "metricValue": "${reading}",
                        "metricUnit": "Count",
                    },
                }],
            }),
        )
        .await;

    // Each stage publishes one reading and then reads the series: the sum and the count are
    // cumulative, so a stage that captures nothing leaves the previous stage's readings alone.
    let stages: &[Stage<'_>] = &[
        ("while the rule is disabled", None, r#"{"reading":3}"#, (0.0, 0.0)),
        (
            "after EnableTopicRule resumes it",
            Some(true),
            r#"{"reading":4}"#,
            (4.0, 1.0),
        ),
        (
            "with the rule still enabled",
            None,
            r#"{"reading":6}"#,
            (10.0, 2.0),
        ),
        (
            "after DisableTopicRule stops it again",
            Some(false),
            r#"{"reading":9}"#,
            (10.0, 2.0),
        ),
    ];
    for (stage, enabled, payload, expected) in stages {
        if let Some(enabled) = enabled {
            emulator.set_rule_enabled(stage, rule, *enabled).await;
        }
        emulator.publish(stage, topic, payload).await;
        let actual = statistics(&emulator, stage, namespace, "enablement", "Count").await;
        assert_eq!(
            actual, *expected,
            "case {stage:?}: expected (Sum, SampleCount) {expected:?}, got {actual:?}"
        );
    }
}

/// One row of the role table: what the action's role says about `cloudwatch:PutMetricData`.
struct RoleRow {
    case: &'static str,
    rule: &'static str,
    topic: &'static str,
    /// The service principal the role's trust policy admits.
    principal: &'static str,
    /// The one action and resource the role's inline policy allows, and `None` for a role
    /// carrying no inline policy at all.
    allowed: Option<(&'static str, &'static str)>,
    /// The `(Sum, SampleCount)` the one published reading must leave on the series.
    expected: (f64, f64),
}

/// RULE: the action is performed only while its role both admits this service principal and
/// grants the metric publish, so a role that withholds either captures nothing.
#[tokio::test]
async fn the_action_role_decides_whether_the_datapoint_is_captured() {
    let rows: &[RoleRow] = &[
        RoleRow {
            case: "the role grants the metric publish",
            rule: "role_granted",
            topic: "readings/role-granted/raw",
            principal: SERVICE_PRINCIPAL,
            allowed: Some((PUT_METRIC_DATA_ACTION, METRIC_DATA_RESOURCE)),
            expected: (11.0, 1.0),
        },
        RoleRow {
            case: "the role grants every CloudWatch action",
            rule: "role_wildcard",
            topic: "readings/role-wildcard/raw",
            principal: SERVICE_PRINCIPAL,
            allowed: Some(("cloudwatch:*", METRIC_DATA_RESOURCE)),
            expected: (11.0, 1.0),
        },
        RoleRow {
            case: "the role grants another CloudWatch action",
            rule: "role_other_action",
            topic: "readings/role-other/raw",
            principal: SERVICE_PRINCIPAL,
            allowed: Some((SET_ALARM_STATE_ACTION, METRIC_DATA_RESOURCE)),
            expected: (0.0, 0.0),
        },
        RoleRow {
            case: "the role carries no inline policy at all",
            rule: "role_no_policy",
            topic: "readings/role-none/raw",
            principal: SERVICE_PRINCIPAL,
            allowed: None,
            expected: (0.0, 0.0),
        },
    ];

    let emulator = emulator();
    for row in rows {
        let namespace = format!("IoTRuleMetrics/{}", row.rule);
        let role = given_role(&emulator, row.case, row.rule, row.principal, row.allowed).await;
        emulator
            .create_topic_rule(
                row.case,
                row.rule,
                &json!({
                    "sql": format!("SELECT * FROM '{}'", row.topic),
                    "awsIotSqlVersion": SQL_VERSION,
                    "ruleDisabled": false,
                    "actions": [{
                        "cloudwatchMetric": {
                            "roleArn": role,
                            "metricNamespace": namespace,
                            "metricName": "role",
                            "metricValue": "${reading}",
                            "metricUnit": "Count",
                        },
                    }],
                }),
            )
            .await;
        emulator
            .publish(row.case, row.topic, r#"{"reading":11}"#)
            .await;
        let actual = statistics(&emulator, row.case, &namespace, "role", "Count").await;
        assert_eq!(
            actual, row.expected,
            "case {:?}: expected (Sum, SampleCount) {:?}, got {:?}",
            row.case, row.expected, actual
        );
    }
}

/// The state and the reason an alarm reports, read through `DescribeAlarms`.
async fn alarm_state(emulator: &Emulator, case: &str, alarm: &str) -> (String, String) {
    let described = emulator
        .cloudwatch(case, "DescribeAlarms", &json!({ "AlarmNames": [alarm] }))
        .await;
    let reported = described["MetricAlarms"]
        .as_array()
        .and_then(|alarms| alarms.first().cloned())
        .unwrap_or(Value::Null);
    (
        reported["StateValue"].as_str().unwrap_or_default().to_string(),
        reported["StateReason"].as_str().unwrap_or_default().to_string(),
    )
}

/// Every `StateUpdate` the alarm's history holds, oldest first, as
/// `(stateValue, stateReason)` read out of the item's own `HistoryData` document — which is
/// where a client joining an alarm's transitions reads them.
async fn state_updates(emulator: &Emulator, case: &str, alarm: &str) -> Vec<(String, String)> {
    let history = emulator
        .cloudwatch(
            case,
            "DescribeAlarmHistory",
            &json!({ "AlarmName": alarm, "HistoryItemType": "StateUpdate", "ScanBy": "TimestampAscending" }),
        )
        .await;
    history["AlarmHistoryItems"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| {
            let data: Value = item["HistoryData"]
                .as_str()
                .and_then(|data| serde_json::from_str(data).ok())
                .unwrap_or(Value::Null);
            (
                data["newState"]["stateValue"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                data["newState"]["stateReason"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// The alarm `alarm`, created through CloudWatch's own `PutMetricAlarm` with its actions
/// switched off, so the only thing moving its state is the rule under test; answered with the
/// ARN CloudWatch itself reports for it, which nothing here builds.
async fn given_alarm(emulator: &Emulator, case: &str, alarm: &str) -> String {
    emulator
        .cloudwatch(
            case,
            "PutMetricAlarm",
            &json!({
                "AlarmName": alarm,
                "Namespace": "IoTRuleMetrics/alarms",
                "MetricName": "heat",
                "Statistic": "Sum",
                "Period": 60,
                "EvaluationPeriods": 1,
                "Threshold": 10.0,
                "ComparisonOperator": "GreaterThanThreshold",
                "ActionsEnabled": false,
            }),
        )
        .await;
    let described = emulator
        .cloudwatch(case, "DescribeAlarms", &json!({ "AlarmNames": [alarm] }))
        .await;
    described["MetricAlarms"]
        .as_array()
        .and_then(|alarms| alarms.first().cloned())
        .unwrap_or(Value::Null)["AlarmArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CloudWatch reported no AlarmArn for {alarm:?}"))
        .to_string()
}

/// RULE: every message a matching rule accepts sets the alarm the action names to the state
/// value and the reason it renders for that message, so the alarm reports that state and its
/// history records the update.
#[tokio::test]
async fn each_accepted_message_sets_the_alarm_to_the_state_and_reason_it_carries() {
    let emulator = emulator();
    let role = given_role(
        &emulator,
        "the alarm rule",
        ACTION_ROLE,
        SERVICE_PRINCIPAL,
        Some((SET_ALARM_STATE_ACTION, "*")),
    )
    .await;
    let alarm = "room-1-heat";
    let topic = "readings/alarm/raw";
    let rule = "alarm_state";
    given_alarm(&emulator, "the alarm rule", alarm).await;
    emulator
        .create_topic_rule(
            "the alarm rule",
            rule,
            &json!({
                "sql": format!("SELECT * FROM '{topic}'"),
                "awsIotSqlVersion": SQL_VERSION,
                "ruleDisabled": false,
                "actions": [{
                    "cloudwatchAlarm": {
                        "roleArn": role,
                        "alarmName": "${alarm}",
                        "stateValue": "${state}",
                        "stateReason": "device ${alarm} reported ${reason}",
                    },
                }],
            }),
        )
        .await;

    // The rows differ along the state value the message carries — each of the three the member
    // documents — and each is a further transition of the SAME alarm, so the history accumulates
    // one update per accepted message.
    let messages: &[(&str, &str, &str)] = &[
        ("the first message raises the alarm", "ALARM", "reading over limit"),
        ("a message clears it again", "OK", "reading back under limit"),
        (
            "a message reports that it cannot be decided",
            "INSUFFICIENT_DATA",
            "no readings at all",
        ),
    ];
    let mut expected_updates: Vec<(String, String)> = Vec::new();
    for (case, state, reason) in messages {
        emulator
            .publish(
                case,
                topic,
                &json!({ "alarm": alarm, "state": state, "reason": reason }).to_string(),
            )
            .await;
        let expected_reason = format!("device {alarm} reported {reason}");
        let reported = alarm_state(&emulator, case, alarm).await;
        assert_eq!(
            reported,
            ((*state).to_string(), expected_reason.clone()),
            "case {case:?}: expected the alarm to report {:?}, got {reported:?}",
            ((*state).to_string(), expected_reason.clone())
        );
        expected_updates.push(((*state).to_string(), expected_reason));
        let recorded = state_updates(&emulator, case, alarm).await;
        assert_eq!(
            recorded, expected_updates,
            "case {case:?}: expected the alarm history to hold {expected_updates:?}, got \
             {recorded:?}"
        );
    }
}

/// RULE, over the alarm action's role: the call is made on the ALARM the action names, so a role
/// granted `cloudwatch:SetAlarmState` on that alarm's own ARN sets it and a role granted it on
/// another alarm's ARN sets nothing.
#[tokio::test]
async fn the_action_role_decides_which_alarm_may_be_set() {
    let emulator = emulator();
    let case = "the alarm the grant names";
    // Two alarms, each with the ARN CloudWatch itself reports for it: the grant below names one
    // of them, so what is pinned is the resource the action is authorized on rather than a
    // wildcard.
    let granted_alarm = "room-2-heat";
    let other_alarm = "room-3-heat";
    let granted_arn = given_alarm(&emulator, case, granted_alarm).await;
    given_alarm(&emulator, case, other_alarm).await;

    // The rows differ along which alarm the message names, against ONE role granted the call on
    // the first alarm alone.
    let rows: &[(&str, &str, bool)] = &[
        (
            "the message names the alarm the grant names",
            granted_alarm,
            true,
        ),
        (
            "the message names another alarm of the same account",
            other_alarm,
            false,
        ),
    ];
    let role = given_role(
        &emulator,
        case,
        "rule_narrow_alarm_setter",
        SERVICE_PRINCIPAL,
        Some((SET_ALARM_STATE_ACTION, &granted_arn)),
    )
    .await;
    let topic = "readings/alarm-narrow/raw";
    let reason = "reading over limit";
    emulator
        .create_topic_rule(
            case,
            "alarm_narrow",
            &json!({
                "sql": format!("SELECT * FROM '{topic}'"),
                "awsIotSqlVersion": SQL_VERSION,
                "ruleDisabled": false,
                "actions": [{
                    "cloudwatchAlarm": {
                        "roleArn": role,
                        "alarmName": "${alarm}",
                        "stateValue": "ALARM",
                        "stateReason": reason,
                    },
                }],
            }),
        )
        .await;

    for (case, alarm, set) in rows {
        emulator
            .publish(case, topic, &json!({ "alarm": alarm }).to_string())
            .await;
        let recorded = state_updates(&emulator, case, alarm).await;
        let expected: Vec<(String, String)> = if *set {
            vec![("ALARM".to_string(), reason.to_string())]
        } else {
            Vec::new()
        };
        let by_the_rule: Vec<(String, String)> = recorded
            .iter()
            .filter(|(_, recorded_reason)| recorded_reason == reason)
            .cloned()
            .collect();
        assert_eq!(
            by_the_rule, expected,
            "case {case:?}: expected the history of {alarm:?} to hold {expected:?} from the rule, \
             got {recorded:?}"
        );
    }
}
