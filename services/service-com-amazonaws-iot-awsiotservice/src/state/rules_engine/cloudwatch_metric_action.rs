// SPDX-License-Identifier: CC0-1.0

//! `Action$cloudwatchMetric`, "Describes an action that captures a CloudWatch metric": the
//! DATAPOINT one selected message is captured as, and the hop the rules engine publishes it
//! over.
//!
//! One accepted message is one datapoint. The action states the series it is captured on
//! (`metricNamespace`, `metricName`), the observation itself (`metricValue`) and "the metric
//! unit supported by CloudWatch" (`metricUnit`), and the call AWS IoT makes with them is a
//! publish of that single observation — Amazon CloudWatch's own `PutMetricData` — so a later
//! read of the series over a window covering the publish reports a `Sum` of the values the
//! accepted messages carried and a `SampleCount` of how many there were. Each member is
//! resolved per message like every other action parameter, so one carrying `${…}` is computed
//! from the message ([`super::substitution_template`]) — a metric named for a segment of the
//! topic, or valued from an attribute of the payload, among them.
//!
//! "An optional Unix timestamp" (`CloudwatchMetricAction$metricTimestamp`): the instant the
//! datapoint is observed at, counted in SECONDS from the epoch, which is what a message
//! carrying its own reading time is captured under. An action naming none leaves the datapoint
//! stamped by CloudWatch when it took it, exactly as a publish that carries no timestamp is.
//!
//! What decides whether the publish is made at all is the action's role: `cloudwatchMetric`
//! names "the IAM role that allows access to the CloudWatch metric", AWS IoT acts AS that role,
//! and the call it makes is [`PUT_METRIC_DATA_ACTION`] on [`METRIC_DATA_RESOURCE`]
//! ([`super::super::rule_action_role`]). A role that does not admit this service principal or
//! does not grant that call is a datapoint NOT published, which is the only observable the
//! permission boundary has, and which the rule's `errorAction` reports.
//!
//! CloudWatch's own refusal of the publish — a namespace no publisher may write into, a unit it
//! does not know, a timestamp outside the window it accepts — is the action FAILING, reported in
//! CloudWatch's own words ([`super::refusal_of`]) rather than in a sentence worded here.
//!
//! What this engine cannot compute it does NOT publish (see [`super`]): a `metricValue` that
//! renders to text which is no measurement — one that reads as no number at all, or as one of
//! the values CloudWatch does not store ("special values (for example, NaN, +Infinity,
//! -Infinity) are not supported", `PutMetricData`) — and a `metricTimestamp` that renders to
//! text which is no Unix timestamp leave the action unperformed rather than performed on a
//! guessed observation.
//!
//! The call goes over the emulator's own IN-PROCESS transport, through the one construction of
//! the CloudWatch client this tree has ([`::service_common::cloudwatch_client`]), so the series
//! a rule names is the one this emulator serves itself: no socket is opened and no host name is
//! resolved.

use ::aws_sdk_cloudwatch::types::{MetricDatum, StandardUnit};

use super::substitution_template::Parameters;
use crate::ops::types::CloudwatchMetricAction;

/// The IAM action a `cloudwatchMetric` rule action performs: publishing an observation
/// "requires permission for the `cloudwatch:PutMetricData` action".
pub const PUT_METRIC_DATA_ACTION: &str = "cloudwatch:PutMetricData";

/// The resource that call is authorized on: a metric publish names no resource of its own —
/// CloudWatch has no ARN for a series and `PutMetricData` admits no resource-level permission —
/// so the call is made on the whole of the account's metric space.
pub const METRIC_DATA_RESOURCE: &str = "*";

/// The shape of the action this engine names in a rule-failure report, as the model names it.
pub const FAILED_ACTION: &str = "CloudwatchMetricAction";

/// The datapoint ONE selected message is captured as: every member of the action as it was
/// rendered for that message.
#[derive(Debug, Clone, PartialEq)]
pub struct Datapoint {
    /// "The CloudWatch metric namespace name" the series lives in.
    pub namespace: String,
    /// "The CloudWatch metric name" of the series.
    pub metric_name: String,
    /// "The CloudWatch metric value": the one observation this message captures.
    pub value: f64,
    /// "The metric unit supported by CloudWatch" the observation is measured in.
    pub unit: String,
    /// The instant the observation is stamped with, in seconds from the epoch, and `None` for
    /// an action naming no `metricTimestamp` — a datapoint CloudWatch stamps itself.
    pub at_secs: Option<f64>,
}

/// Why a `cloudwatchMetric` action captures NO datapoint for a message, which is an action this
/// engine leaves unperformed rather than performed on a value it had to guess.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoDatapoint {
    /// The named member carries a substitution template this engine does not evaluate over the
    /// message ([`super::substitution_template`]).
    Unrenderable(&'static str),
    /// `metricValue` rendered to text that is no measurement CloudWatch stores, carried here as
    /// it rendered.
    NoMeasurement(String),
    /// `metricTimestamp` rendered to text that is no Unix timestamp, carried here as it
    /// rendered.
    NoTimestamp(String),
}

impl Datapoint {
    /// The datapoint `action` captures for the message `parameters` is about.
    pub fn of(
        action: &CloudwatchMetricAction,
        parameters: &Parameters,
    ) -> Result<Self, NoDatapoint> {
        let namespace = parameters
            .rendered(&action.metric_namespace)
            .ok_or(NoDatapoint::Unrenderable("metricNamespace"))?;
        let metric_name = parameters
            .rendered(&action.metric_name)
            .ok_or(NoDatapoint::Unrenderable("metricName"))?;
        let unit = parameters
            .rendered(&action.metric_unit)
            .ok_or(NoDatapoint::Unrenderable("metricUnit"))?;
        let rendered_value = parameters
            .rendered(&action.metric_value)
            .ok_or(NoDatapoint::Unrenderable("metricValue"))?;
        let value = measurement(&rendered_value)
            .ok_or_else(|| NoDatapoint::NoMeasurement(rendered_value.clone()))?;
        let at_secs = match action.metric_timestamp.as_deref() {
            None => None,
            Some(stated) => {
                let rendered = parameters
                    .rendered(stated)
                    .ok_or(NoDatapoint::Unrenderable("metricTimestamp"))?;
                Some(
                    unix_timestamp(&rendered)
                        .ok_or_else(|| NoDatapoint::NoTimestamp(rendered.clone()))?,
                )
            }
        };
        Ok(Self {
            namespace,
            metric_name,
            value,
            unit,
            at_secs,
        })
    }

    /// The datum one publish of this datapoint carries: the single observation, its unit as the
    /// action spelled it, and its instant where the action stated one.
    fn datum(&self) -> MetricDatum {
        MetricDatum::builder()
            .metric_name(&self.metric_name)
            .value(self.value)
            .unit(StandardUnit::from(self.unit.as_str()))
            .set_timestamp(
                self.at_secs
                    .map(::aws_smithy_types::DateTime::from_secs_f64),
            )
            .build()
    }
}

/// The measurement the rendered `metricValue` text states, and `None` for text that states
/// none.
///
/// A datapoint's value is a number, so the text is read as one ([`finite_number`]) — and the
/// values CloudWatch itself does not store are no measurement either: "special values (for
/// example, NaN, +Infinity, -Infinity) are not supported" (`PutMetricData`), so text naming one
/// of them states no observation this engine can capture. A number CloudWatch refuses for its
/// MAGNITUDE is a measurement all the same: that refusal is CloudWatch's own to give, and the
/// rule's `errorAction` reports it in its words.
#[must_use]
pub fn measurement(rendered: &str) -> Option<f64> {
    finite_number(rendered)
}

/// The instant the rendered `metricTimestamp` text states, in seconds from the epoch, and
/// `None` for text that states none.
///
/// "An optional Unix timestamp" (`CloudwatchMetricAction$metricTimestamp`): a Unix timestamp
/// counts seconds from the epoch, so the text is read as that count ([`finite_number`]) — a
/// fractional one included, since CloudWatch stamps a datapoint to finer than a second.
///
/// A count no instant can be counted in is no Unix timestamp: seconds from the epoch are held as
/// a whole number of seconds and a fraction, so a magnitude past what that holds
/// ([`MAX_EPOCH_SECONDS`]) would be carried as some other instant entirely rather than as the one
/// the text stated.
#[must_use]
pub fn unix_timestamp(rendered: &str) -> Option<f64> {
    finite_number(rendered).filter(|at| at.abs() <= MAX_EPOCH_SECONDS)
}

/// The number `rendered` states, and `None` for text stating none: the ONE reading of an action
/// parameter as a number, so the value and the instant are read alike.
///
/// A value no arithmetic settles is no number here: `NaN` and the infinities parse as `f64` and
/// are left out, because neither states an observation or an instant.
fn finite_number(rendered: &str) -> Option<f64> {
    rendered
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

/// How far from the epoch, in seconds, an instant this engine stamps a datapoint with may be:
/// the whole-second count a timestamp is held as is a 64-bit one, so a magnitude past it names no
/// instant that count can carry.
const MAX_EPOCH_SECONDS: f64 = i64::MAX as f64;

/// Publish `datapoint` as one observation on its series.
///
/// `Err` is why nothing was published, worded by whatever refused it — CloudWatch's own
/// message, which is what the rule's `errorAction` reports.
pub async fn put_metric_data(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    datapoint: &Datapoint,
) -> Result<(), String> {
    let published = ::service_common::cloudwatch_client::cloudwatch_client(ctx.callback(), region)
        .put_metric_data()
        .namespace(&datapoint.namespace)
        .metric_data(datapoint.datum())
        .send()
        .await;
    published
        .map(|_| ())
        .map_err(|error| super::refusal_of(&error))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The topic every row below publishes to, and the message it publishes.
    const TOPIC: &str = "sensors/room-1/temp";
    const PAYLOAD: &str = r#"{"reading":4,"ratio":0.5,"label":"warm","at":"1460381160",
        "empty":null}"#;

    /// An action whose members are the four required literals, so a row changes only the one
    /// member it is about.
    fn metric_action(
        namespace: &str,
        metric: &str,
        value: &str,
        unit: &str,
    ) -> CloudwatchMetricAction {
        CloudwatchMetricAction {
            role_arn: "arn:aws:iam::123456789012:role/rule-metric-publisher".to_string(),
            metric_namespace: namespace.to_string(),
            metric_name: metric.to_string(),
            metric_value: value.to_string(),
            metric_unit: unit.to_string(),
            metric_timestamp: None,
        }
    }

    /// RULE: the datapoint an action captures for a message is every member of the action
    /// rendered over that message, with the value read as a number and the timestamp as a
    /// count of seconds from the epoch; a member that renders to nothing, a value that is no
    /// measurement and a timestamp that is no Unix timestamp each capture nothing.
    #[test]
    fn the_datapoint_is_each_member_rendered_over_the_message() {
        // The rows differ along which member carries a template and what KIND of value it is
        // worth: a literal, a topic segment, an integer attribute, a fractional one, a value
        // the message does not carry, a text value that is no number, and the special values
        // CloudWatch does not store.
        let rows: &[(&str, CloudwatchMetricAction, Result<Datapoint, NoDatapoint>)] = &[
            (
                "literal members throughout",
                metric_action("Telemetry", "alpha", "10", "Count"),
                Ok(Datapoint {
                    namespace: "Telemetry".to_string(),
                    metric_name: "alpha".to_string(),
                    value: 10.0,
                    unit: "Count".to_string(),
                    at_secs: None,
                }),
            ),
            (
                "a metric named by a topic segment and valued from the payload",
                metric_action("Telemetry", "${topic(2)}", "${reading}", "None"),
                Ok(Datapoint {
                    namespace: "Telemetry".to_string(),
                    metric_name: "room-1".to_string(),
                    value: 4.0,
                    unit: "None".to_string(),
                    at_secs: None,
                }),
            ),
            (
                "a fractional value",
                metric_action("Telemetry", "alpha", "${ratio}", "Percent"),
                Ok(Datapoint {
                    namespace: "Telemetry".to_string(),
                    metric_name: "alpha".to_string(),
                    value: 0.5,
                    unit: "Percent".to_string(),
                    at_secs: None,
                }),
            ),
            (
                "arithmetic over the payload",
                metric_action("Telemetry", "alpha", "${reading * 2}", "Count"),
                Ok(Datapoint {
                    namespace: "Telemetry".to_string(),
                    metric_name: "alpha".to_string(),
                    value: 8.0,
                    unit: "Count".to_string(),
                    at_secs: None,
                }),
            ),
            (
                "a namespace the message has no value for",
                metric_action("${absent}", "alpha", "10", "Count"),
                Err(NoDatapoint::Unrenderable("metricNamespace")),
            ),
            (
                "a metric name the message has no value for",
                metric_action("Telemetry", "${absent}", "10", "Count"),
                Err(NoDatapoint::Unrenderable("metricName")),
            ),
            (
                "a unit the message has no value for",
                metric_action("Telemetry", "alpha", "10", "${absent}"),
                Err(NoDatapoint::Unrenderable("metricUnit")),
            ),
            (
                "a value the message has no value for",
                metric_action("Telemetry", "alpha", "${absent}", "Count"),
                Err(NoDatapoint::Unrenderable("metricValue")),
            ),
            (
                "a value that is text rather than a measurement",
                metric_action("Telemetry", "alpha", "${label}", "Count"),
                Err(NoDatapoint::NoMeasurement("warm".to_string())),
            ),
            (
                "a value CloudWatch does not store",
                metric_action("Telemetry", "alpha", "NaN", "Count"),
                Err(NoDatapoint::NoMeasurement("NaN".to_string())),
            ),
        ];
        let parameters = Parameters::of(TOPIC, PAYLOAD.as_bytes());
        for (case, action, expected) in rows {
            let actual = Datapoint::of(action, &parameters);
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// One row of the timestamp table: what the case is, the `metricTimestamp` the action
    /// states, and the instant the datapoint is then stamped with.
    type TimestampRow<'a> = (&'a str, Option<&'a str>, Result<Option<f64>, NoDatapoint>);

    /// RULE, over the optional member alone: the datapoint is stamped with the Unix timestamp
    /// the action states, computed from the message where that member is a template, and an
    /// action stating none leaves it to CloudWatch.
    #[test]
    fn the_stated_timestamp_is_what_the_datapoint_is_stamped_with() {
        let rows: &[TimestampRow<'_>] = &[
            ("no timestamp at all", None, Ok(None)),
            ("a literal Unix timestamp", Some("1460381160"), Ok(Some(1_460_381_160.0))),
            (
                "a fractional Unix timestamp",
                Some("1460381160.25"),
                Ok(Some(1_460_381_160.25)),
            ),
            (
                "a timestamp carried by the message",
                Some("${at}"),
                Ok(Some(1_460_381_160.0)),
            ),
            (
                "a timestamp the message has no value for",
                Some("${absent}"),
                Err(NoDatapoint::Unrenderable("metricTimestamp")),
            ),
            (
                "a timestamp that is no Unix timestamp",
                Some("${label}"),
                Err(NoDatapoint::NoTimestamp("warm".to_string())),
            ),
            (
                "a count no instant can be counted in",
                Some("1e300"),
                Err(NoDatapoint::NoTimestamp("1e300".to_string())),
            ),
        ];
        let parameters = Parameters::of(TOPIC, PAYLOAD.as_bytes());
        for (case, stated, expected) in rows {
            let mut action = metric_action("Telemetry", "alpha", "10", "Count");
            action.metric_timestamp = stated.map(str::to_string);
            let actual = Datapoint::of(&action, &parameters).map(|datapoint| datapoint.at_secs);
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected {expected:?} for {stated:?}, got {actual:?}"
            );
        }
    }
}
