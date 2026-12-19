// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch STATE of the alarms a plan associates, read when an execution's report is
//! generated.
//!
//! `ReportConfiguration` is "Configuration for automatic report generation for plan
//! executions. When configured, Region switch automatically generates a report after each
//! plan execution that includes execution events, plan configuration, and CloudWatch alarm
//! states."
//! (`smithy_query(query="shape", shape="ReportConfiguration", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`),
//! so a report carries, for each alarm the plan associates, the state Amazon CloudWatch
//! holds for that alarm.
//!
//! WHICH alarm a record is about is what the record itself names: `AssociatedAlarm$resourceIdentifier`
//! is `@required`, "The resource identifier for alarms that you associate with a plan". An
//! alarm's own ARN carries both the Region it lives in and, as `alarm:<name>`, the name
//! CloudWatch holds it under, so an identifier spelled as one is read in that Region; an
//! identifier that is a bare alarm name names an alarm of the Region the execution ran in.
//! A Region ends up in the AUTHORITY of the endpoint this hop is addressed on, so it is read
//! under the Region grammar every model states for the field
//! ([`::service_common::arn::region_of`]) rather than as arbitrary text.
//!
//! The state is READ rather than assumed: it comes from CloudWatch's own API, driven over
//! this emulator's in-process transport through the ONE shared construction of that client
//! ([`::service_common::cloudwatch_client`]), exactly as the report object itself is written
//! through Amazon S3's. What a report carries for an alarm is therefore what
//! `cloudwatch:DescribeAlarms` answered about it, and an alarm nothing answered for — one the
//! account holds none of, or an identifier that names no alarm at all — carries no state
//! rather than a state this service invented.
//!
//! No store is held while CloudWatch is asked: the lookup runs on the report-generation pass,
//! with this service's own guard already released (see [`super::settle_due`]).
//!
//! What one pass asks is BOUNDED by constants rather than by what a caller configured: at
//! most [`MAX_ALARM_STATES`] alarms are asked about for one report, in one call per Region and
//! at most [`MAX_ALARM_NAMES`] alarms per call, so a plan carrying more alarms than that makes
//! no more work than one carrying exactly that many. Nothing here grows with the number of
//! executions held or of calls made.

use ::std::collections::{BTreeMap, BTreeSet, HashMap};

use ::aws_smithy_types::error::display::DisplayErrorContext;
use ::smithy_server_runtime::EmbeddedEmulator;

use super::*;

/// The ARN vendor of an Amazon CloudWatch alarm, which an `AssociatedAlarm$resourceIdentifier`
/// spelled as an ARN names one of.
const ALARM_ARN_VENDOR: &str = "cloudwatch";

/// The resource TYPE an alarm's ARN carries: `arn:aws:cloudwatch:<region>:<account>:alarm:<name>`.
const ALARM_RESOURCE_TYPE: &str = "alarm";

/// How many alarms one `DescribeAlarms` call may ask about: `DescribeAlarmsInput$AlarmNames`
/// is `@length(0..100)`
/// (`smithy_query(query="shape", shape="DescribeAlarmsInput", model_path="services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json")`),
/// so a plan associating more alarms than that is asked about in several calls.
const MAX_ALARM_NAMES: usize = 100;

/// How many alarms the report of ONE execution reads the state of.
///
/// `AssociatedAlarmMap` states no size of its own, so this is the ceiling this service puts on
/// the work one generated report does — the same policy every other store here follows (see
/// the table in [`super`]): the alarms the document lists FIRST are the ones asked about, and
/// an alarm past the ceiling carries no state, which is the same absence an alarm nothing
/// answered for carries. One report therefore asks at most this many alarms about, in at most
/// this many calls, whatever a plan was created with.
const MAX_ALARM_STATES: usize = 100;

/// The state ONE alarm is in, as CloudWatch reports it.
///
/// Every member is what the alarm carries, so an alarm CloudWatch reports without one leaves
/// it absent rather than defaulted: `MetricAlarm`/`CompositeAlarm` declare `StateValue`,
/// `StateReason` and `StateUpdatedTimestamp` as optional members.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlarmState {
    /// "The state value for the alarm" — one of CloudWatch's `StateValue` values.
    pub state_value: Option<String>,
    /// "An explanation for the alarm state, in text format."
    pub state_reason: Option<String>,
    /// "The time stamp of the last update to the value of either the `StateValue` or
    /// `EvaluationState` parameters."
    pub state_updated_timestamp: Option<DateTime>,
}

/// The states of the alarms one report is about, keyed by the `resourceIdentifier` the plan
/// associates the alarm under — so two records naming the same alarm report the same state,
/// and a record nothing answered for has no entry at all.
pub type AlarmStates = HashMap<String, AlarmState>;

/// The state CloudWatch holds for each of `identifiers`, asked for in the Region each
/// identifier names and `default_region` for the ones that name none.
///
/// Call it with NO store lock held: every call it makes is an in-process call this emulator
/// serves.
pub async fn alarm_states(
    callback: &EmbeddedEmulator,
    default_region: &str,
    identifiers: &[String],
) -> AlarmStates {
    // One call per Region rather than one per alarm, so a plan associating many alarms of
    // one Region is one question about all of them.
    let resolved = selected(identifiers, default_region);
    let mut wanted: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (_, region, name) in &resolved {
        wanted.entry(region).or_default().insert(name);
    }
    let mut answered: BTreeMap<&str, HashMap<String, AlarmState>> = BTreeMap::new();
    for (region, names) in &wanted {
        let names: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
        answered.insert(region, described(callback, region, &names).await);
    }
    let mut states = AlarmStates::new();
    for (identifier, region, name) in resolved {
        if let Some(state) = answered.get(region).and_then(|held| held.get(name)) {
            states.insert(identifier.clone(), state.clone());
        }
    }
    states
}

/// The alarms ONE report asks about: each identifier that names an alarm, with the Region and
/// the name it names, in the order the document lists them and at most [`MAX_ALARM_STATES`] of
/// them.
///
/// The ceiling is what keeps the pass below bounded whatever a plan was created with: the work
/// one report does is a function of this constant, not of how many alarms a caller associated.
fn selected<'a>(
    identifiers: &'a [String],
    default_region: &'a str,
) -> Vec<(&'a String, &'a str, &'a str)> {
    identifiers
        .iter()
        .take(MAX_ALARM_STATES)
        .filter_map(|identifier| {
            let (region, name) = alarm_lookup(identifier, default_region)?;
            Some((identifier, region, name))
        })
        .collect()
}

/// The Region an alarm identifier names and the name CloudWatch holds that alarm under, or
/// `None` when the identifier names no CloudWatch alarm at all.
///
/// An identifier spelled as an ARN is read as one: only an alarm ARN of CloudWatch, whose
/// Region field is a Region LABEL and whose resource is `alarm:<name>` with a non-empty name,
/// names an alarm. Anything else is a bare alarm NAME, read in `default_region` — CloudWatch
/// holds an alarm under a name of `@length(1..255)`, so a blank identifier names none.
fn alarm_lookup<'a>(identifier: &'a str, default_region: &'a str) -> Option<(&'a str, &'a str)> {
    let identifier = identifier.trim();
    // An ARN "begins with `arn:`, so a value that does not is not one"
    // (`::service_common::arn::ARN_PREFIX`) — which is also why an alarm NAME carrying colons
    // is still read as a name.
    if identifier.starts_with(::service_common::arn::ARN_PREFIX) {
        let region = ::service_common::arn::region_of(identifier, ALARM_ARN_VENDOR)?;
        let name = ::service_common::arn::resource_id_of_type(identifier, ALARM_RESOURCE_TYPE)?;
        return (!name.is_empty()).then_some((region, name));
    }
    (!identifier.is_empty()).then_some((default_region, identifier))
}

/// What CloudWatch answers about `names` in `region`, by alarm name — empty for a Region no
/// endpoint of this emulator is addressed in, and for a call nothing answered.
async fn described(
    callback: &EmbeddedEmulator,
    region: &str,
    names: &[String],
) -> HashMap<String, AlarmState> {
    let mut held: HashMap<String, AlarmState> = HashMap::new();
    // The Region ends up in the authority of the endpoint this hop is addressed on, so a
    // value that is not a Region label names no CloudWatch endpoint and nothing is asked at
    // all, rather than a host read off caller text being reached.
    let Some(region) = ::service_common::arn::region_label(region) else {
        ::tracing::warn!(
            region = %region,
            "an execution's plan associates alarms of no Region in which an alarm can be \
             held, so no alarm state was read for them"
        );
        return held;
    };
    let client = ::service_common::cloudwatch_client::cloudwatch_client(callback, region);
    for chunk in names.chunks(MAX_ALARM_NAMES) {
        let answered = client
            .describe_alarms()
            .set_alarm_names(Some(chunk.to_vec()))
            // "If you omit this parameter, only metric alarms are returned, even if composite
            // alarms or log alarms exist in the account" (`DescribeAlarmsInput$AlarmTypes`),
            // and a plan may associate an alarm of either kind — an application health alarm
            // over several signals is a composite one.
            .alarm_types(::aws_sdk_cloudwatch::types::AlarmType::MetricAlarm)
            .alarm_types(::aws_sdk_cloudwatch::types::AlarmType::CompositeAlarm)
            .send()
            .await;
        let answer = match answered {
            Ok(answer) => answer,
            Err(error) => {
                // Nothing answered about these alarms, so nothing is recorded for them: the
                // report carries no state rather than a state no answer established.
                ::tracing::warn!(
                    region = %region,
                    error = %DisplayErrorContext(&error),
                    "the alarms a plan associates could not be read, so an execution's \
                     report carries no state for them"
                );
                continue;
            }
        };
        // Both kinds of alarm carry the same three state members, so each is read through the
        // one projection below rather than twice.
        let metric = answer.metric_alarms().iter().filter_map(|alarm| {
            reported(
                alarm.alarm_name(),
                alarm.state_value().map(|value| value.as_str()),
                alarm.state_reason(),
                alarm.state_updated_timestamp(),
            )
        });
        let composite = answer.composite_alarms().iter().filter_map(|alarm| {
            reported(
                alarm.alarm_name(),
                alarm.state_value().map(|value| value.as_str()),
                alarm.state_reason(),
                alarm.state_updated_timestamp(),
            )
        });
        held.extend(metric.chain(composite));
    }
    held
}

/// One answered alarm as this module holds it, or `None` for an alarm CloudWatch reported
/// without the name it is held under — there is nothing to key its state by.
fn reported(
    name: Option<&str>,
    state_value: Option<&str>,
    state_reason: Option<&str>,
    state_updated_timestamp: Option<&DateTime>,
) -> Option<(String, AlarmState)> {
    Some((
        name?.to_string(),
        AlarmState {
            state_value: state_value.map(str::to_string),
            state_reason: state_reason.map(str::to_string),
            state_updated_timestamp: state_updated_timestamp.copied(),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Region an identifier that names none falls back to.
    const EXECUTION_REGION: &str = "us-west-2";

    /// One row of the identifier table: the case, the `resourceIdentifier`, and the Region
    /// and alarm name it names.
    type LookupCase = (&'static str, String, Option<(&'static str, &'static str)>);

    /// RULE: an `AssociatedAlarm$resourceIdentifier` spelled as a CloudWatch alarm ARN names
    /// the alarm of that ARN's Region, one spelled as a bare name names an alarm of the
    /// Region the execution ran in, and one that names no alarm resolves to nothing.
    #[test]
    fn an_identifier_names_the_alarm_its_state_is_read_for() {
        let account = ::engine::emulator_account_id();
        // The rows differ along what the rule generalises over: the form of the identifier
        // (ARN or bare name), the Region the ARN names, the account it names, the vendor and
        // resource type it names, and the forms that name no alarm at all.
        let rows: Vec<LookupCase> = vec![
            (
                "an alarm ARN of the execution's own Region",
                format!("arn:aws:cloudwatch:us-west-2:{account}:alarm:health"),
                Some(("us-west-2", "health")),
            ),
            (
                "an alarm ARN of the plan's other Region",
                format!("arn:aws:cloudwatch:us-east-1:{account}:alarm:health"),
                Some(("us-east-1", "health")),
            ),
            (
                "an alarm ARN of another account",
                "arn:aws:cloudwatch:eu-west-1:123456789012:alarm:Health-Composite".to_string(),
                Some(("eu-west-1", "Health-Composite")),
            ),
            (
                "an alarm name carrying spaces and a slash",
                format!("arn:aws:cloudwatch:ap-southeast-2:{account}:alarm:tier one/health"),
                Some(("ap-southeast-2", "tier one/health")),
            ),
            (
                "a bare alarm name",
                "health".to_string(),
                Some((EXECUTION_REGION, "health")),
            ),
            (
                "a bare alarm name with surrounding whitespace",
                "  health  ".to_string(),
                Some((EXECUTION_REGION, "health")),
            ),
            (
                "an alarm name carrying as many colons as an ARN has fields",
                "tier:one:health:up:now".to_string(),
                Some((EXECUTION_REGION, "tier:one:health:up:now")),
            ),
            (
                "an ARN naming another vendor's resource",
                format!("arn:aws:route53:::healthcheck/{account}"),
                None,
            ),
            (
                "an ARN of CloudWatch naming another resource type",
                format!("arn:aws:cloudwatch:us-west-2:{account}:dashboard/health"),
                None,
            ),
            (
                "an alarm ARN carrying no alarm name",
                format!("arn:aws:cloudwatch:us-west-2:{account}:alarm:"),
                None,
            ),
            (
                "an alarm ARN whose Region field is no Region label",
                format!("arn:aws:cloudwatch:us west 2:{account}:alarm:health"),
                None,
            ),
            (
                "an alarm ARN whose Region field would re-point the endpoint",
                format!("arn:aws:cloudwatch:evil.example.com/:{account}:alarm:health"),
                None,
            ),
            ("no identifier at all", String::new(), None),
            ("a blank identifier", "   ".to_string(), None),
        ];
        for (case, identifier, expected) in &rows {
            let resolved = alarm_lookup(identifier, EXECUTION_REGION);
            assert_eq!(
                resolved, *expected,
                "case {case:?}: expected {expected:?} from {identifier:?}, got {resolved:?}"
            );
        }
    }

    /// RULE: one report asks about at most [`MAX_ALARM_STATES`] alarms, whatever a plan was
    /// created with, and they are the ones the document lists first.
    #[test]
    fn one_report_asks_about_a_bounded_number_of_alarms() {
        // The rows differ along the one thing the ceiling generalises over: how many alarms a
        // plan carries, below it, at it and well past it.
        for carried in [0_usize, 1, MAX_ALARM_STATES - 1, MAX_ALARM_STATES, MAX_ALARM_STATES * 3] {
            let identifiers: Vec<String> =
                (0..carried).map(|index| format!("alarm-{index}")).collect();
            let asked = selected(&identifiers, EXECUTION_REGION);
            assert_eq!(
                asked.len(),
                carried.min(MAX_ALARM_STATES),
                "case {carried} alarms: expected at most {MAX_ALARM_STATES} asked about, got {}",
                asked.len()
            );
            let first = asked.first().map(|(identifier, _, _)| identifier.as_str());
            assert_eq!(
                first,
                (carried > 0).then_some("alarm-0"),
                "case {carried} alarms: expected the first alarm of the document, got {first:?}"
            );
        }
    }
}
