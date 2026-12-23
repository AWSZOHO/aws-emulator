// SPDX-License-Identifier: CC0-1.0

//! `Action$cloudwatchAlarm`, "Describes an action that updates a CloudWatch alarm": the STATE
//! one selected message sets the named alarm to, and the hop the rules engine sets it over.
//!
//! Every message a matching, enabled rule accepts sets the alarm the action names to the state
//! the action states: `stateValue`, "the value of the alarm state. Acceptable values are: OK,
//! ALARM, INSUFFICIENT_DATA", with `stateReason`, "the reason for the alarm change" — which is
//! Amazon CloudWatch's own `SetAlarmState`, so the alarm's current state becomes that value and
//! its history gains the state update naming that value and that reason. Both members are
//! resolved per message like every other action parameter, so one carrying `${…}` is computed
//! from the message ([`super::substitution_template`]) — the state and the reason a device's own
//! reading carries among them.
//!
//! What decides whether the call is made at all is the action's role: `cloudwatchAlarm` names
//! "the IAM role that allows access to the CloudWatch alarm", AWS IoT acts AS that role, and the
//! call it makes is [`SET_ALARM_STATE_ACTION`] on the alarm the action names
//! ([`super::super::rule_action_role`]). A role that does not admit this service principal or
//! does not grant that call is an alarm NOT moved, which is the only observable the permission
//! boundary has, and which the rule's `errorAction` reports.
//!
//! CloudWatch's own refusal — an alarm the account does not hold, a state value outside the
//! three it accepts — is the action FAILING, reported in CloudWatch's own words
//! ([`super::refusal_of`]) rather than in a sentence worded here.
//!
//! The call goes over the emulator's own IN-PROCESS transport, through the one construction of
//! the CloudWatch client this tree has ([`::service_common::cloudwatch_client`]), so the alarm a
//! rule names is one this emulator serves itself: no socket is opened and no host name is
//! resolved.

use ::aws_sdk_cloudwatch::types::StateValue;

use super::substitution_template::Parameters;
use crate::ops::types::CloudwatchAlarmAction;

/// The IAM action a `cloudwatchAlarm` rule action performs on the alarm it names: forcing an
/// alarm's state "requires permission for the `cloudwatch:SetAlarmState` action".
pub const SET_ALARM_STATE_ACTION: &str = "cloudwatch:SetAlarmState";

/// The shape of the action this engine names in a rule-failure report, as the model names it.
pub const FAILED_ACTION: &str = "CloudwatchAlarmAction";

/// The ARN of the alarm `alarm_name` in `region`, which is the resource the action's role has to
/// be granted the call on.
///
/// Minted by the service that HOLDS the alarm, through its own accessor, so the resource this
/// engine authorizes the call on is the ARN a client reads back off the alarm itself rather than
/// a second shaping of it here.
#[must_use]
pub fn alarm_arn(region: &str, alarm_name: &str) -> String {
    ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::alarm_arn(
        region, alarm_name,
    )
}

/// The state ONE selected message sets an alarm to: the action's members as they were rendered
/// for that message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlarmState {
    /// "The CloudWatch alarm name" the state is set on.
    pub alarm_name: String,
    /// "The value of the alarm state" the alarm is moved to.
    pub state_value: String,
    /// "The reason for the alarm change", which the alarm's history item carries.
    pub state_reason: String,
}

impl AlarmState {
    /// The state `action` sets for the message `parameters` is about, or the member whose
    /// substitution template this engine does not evaluate over that message — an action it
    /// leaves unperformed rather than performed on a guessed state
    /// ([`super::substitution_template`]).
    pub fn of(
        action: &CloudwatchAlarmAction,
        parameters: &Parameters,
    ) -> Result<Self, &'static str> {
        Ok(Self {
            alarm_name: parameters.rendered(&action.alarm_name).ok_or("alarmName")?,
            state_value: parameters.rendered(&action.state_value).ok_or("stateValue")?,
            state_reason: parameters
                .rendered(&action.state_reason)
                .ok_or("stateReason")?,
        })
    }
}

/// Set the alarm `state` names to the value it carries, with the reason it carries.
///
/// `Err` is why the alarm was NOT moved, worded by whatever refused it — CloudWatch's own
/// message, which is what the rule's `errorAction` reports.
pub async fn set_alarm_state(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    state: &AlarmState,
) -> Result<(), String> {
    let set = ::service_common::cloudwatch_client::cloudwatch_client(ctx.callback(), region)
        .set_alarm_state()
        .alarm_name(&state.alarm_name)
        .state_value(StateValue::from(state.state_value.as_str()))
        .state_reason(&state.state_reason)
        .send()
        .await;
    set.map(|_| ()).map_err(|error| super::refusal_of(&error))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The topic every row below publishes to, and the message it publishes.
    const TOPIC: &str = "sensors/room-1/temp";
    const PAYLOAD: &str = r#"{"state":"ALARM","reason":"reading over limit","alarm":"room-1",
        "empty":null}"#;

    fn alarm_action(alarm: &str, value: &str, reason: &str) -> CloudwatchAlarmAction {
        CloudwatchAlarmAction {
            role_arn: "arn:aws:iam::123456789012:role/rule-alarm-setter".to_string(),
            alarm_name: alarm.to_string(),
            state_value: value.to_string(),
            state_reason: reason.to_string(),
        }
    }

    /// RULE: the state an action sets for a message is each of its members rendered over that
    /// message, and a member the message has no value for sets nothing at all.
    #[test]
    fn the_state_set_is_each_member_rendered_over_the_message() {
        // The rows differ along which member carries a template and what it is worth: literals
        // throughout, a state and a reason the message carries, an alarm named by a topic
        // segment, a reason built from text around a template, and each member the message has
        // no value for.
        let rows: &[(&str, CloudwatchAlarmAction, Result<AlarmState, &str>)] = &[
            (
                "literal members throughout",
                alarm_action("room-1-heat", "OK", "back under the limit"),
                Ok(AlarmState {
                    alarm_name: "room-1-heat".to_string(),
                    state_value: "OK".to_string(),
                    state_reason: "back under the limit".to_string(),
                }),
            ),
            (
                "the state and the reason the message carries",
                alarm_action("room-1-heat", "${state}", "${reason}"),
                Ok(AlarmState {
                    alarm_name: "room-1-heat".to_string(),
                    state_value: "ALARM".to_string(),
                    state_reason: "reading over limit".to_string(),
                }),
            ),
            (
                "an alarm named by a topic segment",
                alarm_action("${topic(2)}-heat", "INSUFFICIENT_DATA", "no readings"),
                Ok(AlarmState {
                    alarm_name: "room-1-heat".to_string(),
                    state_value: "INSUFFICIENT_DATA".to_string(),
                    state_reason: "no readings".to_string(),
                }),
            ),
            (
                "a reason built from text around a template",
                alarm_action("room-1-heat", "ALARM", "device ${alarm} reported ${reason}"),
                Ok(AlarmState {
                    alarm_name: "room-1-heat".to_string(),
                    state_value: "ALARM".to_string(),
                    state_reason: "device room-1 reported reading over limit".to_string(),
                }),
            ),
            (
                "an alarm name the message has no value for",
                alarm_action("${absent}", "ALARM", "over the limit"),
                Err("alarmName"),
            ),
            (
                "a state value the message has no value for",
                alarm_action("room-1-heat", "${absent}", "over the limit"),
                Err("stateValue"),
            ),
            (
                "a reason whose value is null in the message",
                alarm_action("room-1-heat", "ALARM", "${empty}"),
                Err("stateReason"),
            ),
        ];
        let parameters = Parameters::of(TOPIC, PAYLOAD.as_bytes());
        for (case, action, expected) in rows {
            let actual = AlarmState::of(action, &parameters);
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
