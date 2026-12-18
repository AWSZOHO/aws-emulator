// SPDX-License-Identifier: CC0-1.0

//! The bounds the TRAFFIC-SHIFTING members of a `deploymentConfiguration` are held to.
//!
//! A deployment strategy other than the rolling update shifts production traffic from the
//! blue service revision to the green one in SHARES of that traffic, each share followed by
//! a wait, and the model publishes the range of each of those members in its own
//! documentation rather than as a range constraint on its shape
//! (`smithy_query(query="shape",shape="CanaryConfiguration")`,
//! `smithy_query(query="shape",shape="LinearConfiguration")`):
//!
//! * `CanaryConfiguration$canaryPercent` — "The percentage of production traffic to shift to
//!   the new service revision during the canary phase. Valid values are multiples of 0.1
//!   from 0.1 to 100.0."
//! * `LinearConfiguration$stepPercent` — "The percentage of production traffic to shift in
//!   each step during a linear deployment. Valid values are multiples of 0.1 from 3.0 to
//!   100.0."
//! * `CanaryConfiguration$canaryBakeTimeInMinutes` and
//!   `LinearConfiguration$stepBakeTimeInMinutes` — "Valid values are 0 to 1440 minutes (24
//!   hours)", the same wait [`super::BAKE_TIME_RANGE_MINUTES`] bounds for the bake time the
//!   configuration itself carries.
//!
//! RULE: a published bound on a member of a deployment configuration is enforced
//! INCLUSIVELY — the value AT either end is accepted, and a value outside is refused `400`
//! `InvalidParameterException` with nothing created or updated — so the share of traffic a
//! deployment is asked to shift, and the time it is asked to wait between shifts, are ones a
//! deployment could really perform.
//!
//! Read here ONCE, for every operation that takes a `deploymentConfiguration`
//! ([`super::deployment_configuration_violation`]), so a configuration one of them refuses
//! cannot be written by another.

use super::*;

/// The inclusive range `CanaryConfiguration$canaryPercent` admits: "Valid values are
/// multiples of 0.1 from 0.1 to 100.0."
pub const CANARY_PERCENT_RANGE: (f64, f64) = (0.1, 100.0);

/// The inclusive range `LinearConfiguration$stepPercent` admits: "Valid values are multiples
/// of 0.1 from 3.0 to 100.0." A linear deployment's steps are EQUAL shares of the traffic, so
/// its floor sits above the canary's.
pub const STEP_PERCENT_RANGE: (f64, f64) = (3.0, 100.0);

/// How the refusal names the share a CANARY deployment shifts first, in the prose the
/// sentence is written in.
pub const CANARY_PERCENT_SUBJECT: &str = "Canary";

/// How the refusal names the share a LINEAR deployment shifts at each step.
pub const STEP_PERCENT_SUBJECT: &str = "Step";

/// `InvalidParameterException$message` for a traffic-shifting percentage outside the range
/// its own member publishes: Amazon ECS names the share, states BOTH ends of the range and
/// that they are included, and echoes no value from the request.
///
/// One decimal place each, which is how the member publishes its range and the resolution
/// ("multiples of 0.1") it admits values at.
pub fn traffic_shift_percent_message(subject: &str, (min, max): (f64, f64)) -> String {
    format!("{subject} percent must be between {min:.1} and {max:.1} inclusive")
}

/// The refusal a requested `deploymentConfiguration` earns for a member of its
/// traffic-shifting configuration that falls outside the range the member publishes, or
/// `None` when every one of them is in range — and for a configuration that names no
/// strategy configuration at all, which bounds nothing.
///
/// Each member is judged on the value the REQUEST carried: a member the request leaves out
/// takes the default the model documents for it, which is inside its own range.
pub fn traffic_shift_violation(configuration: &DeploymentConfiguration) -> Option<String> {
    if let Some(canary) = configuration.canary_configuration.as_ref() {
        if let Some(percent) = canary.canary_percent {
            if outside(percent, CANARY_PERCENT_RANGE) {
                return Some(traffic_shift_percent_message(
                    CANARY_PERCENT_SUBJECT,
                    CANARY_PERCENT_RANGE,
                ));
            }
        }
        if let Some(message) =
            bake_time_violation(canary.canary_bake_time_in_minutes, configuration)
        {
            return Some(message);
        }
    }
    if let Some(linear) = configuration.linear_configuration.as_ref() {
        if let Some(percent) = linear.step_percent {
            if outside(percent, STEP_PERCENT_RANGE) {
                return Some(traffic_shift_percent_message(
                    STEP_PERCENT_SUBJECT,
                    STEP_PERCENT_RANGE,
                ));
            }
        }
        if let Some(message) = bake_time_violation(linear.step_bake_time_in_minutes, configuration)
        {
            return Some(message);
        }
    }
    None
}

/// Whether `value` falls outside an INCLUSIVE range — the value at either end is inside it.
///
/// A percentage the request did not carry is no value of the member at all, so only the
/// values a request states reach here.
fn outside(value: f64, (min, max): (f64, f64)) -> bool {
    !(min..=max).contains(&value)
}

/// The refusal a WAIT a strategy's configuration states earns for falling outside
/// [`super::BAKE_TIME_RANGE_MINUTES`], worded as the bake time the configuration itself
/// carries is: the whole range, and the strategy the deployment runs under.
fn bake_time_violation(
    minutes: Option<i32>,
    configuration: &DeploymentConfiguration,
) -> Option<String> {
    let minutes = minutes?;
    let (min, max) = BAKE_TIME_RANGE_MINUTES;
    (!(min..=max).contains(&minutes)).then(|| {
        super::bake_time_message(
            configuration
                .strategy
                .as_deref()
                .unwrap_or(DEPLOYMENT_STRATEGY_ROLLING),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{CanaryConfiguration, LinearConfiguration};

    /// A configuration carrying `canaryConfiguration` under the CANARY strategy.
    fn canary(percent: Option<f64>, bake: Option<i32>) -> DeploymentConfiguration {
        DeploymentConfiguration {
            strategy: Some("CANARY".to_string()),
            canary_configuration: Some(CanaryConfiguration {
                canary_percent: percent,
                canary_bake_time_in_minutes: bake,
            }),
            ..DeploymentConfiguration::default()
        }
    }

    /// A configuration carrying `linearConfiguration` under the LINEAR strategy.
    fn linear(percent: Option<f64>, bake: Option<i32>) -> DeploymentConfiguration {
        DeploymentConfiguration {
            strategy: Some("LINEAR".to_string()),
            linear_configuration: Some(LinearConfiguration {
                step_percent: percent,
                step_bake_time_in_minutes: bake,
            }),
            ..DeploymentConfiguration::default()
        }
    }

    /// RULE: each published bound is enforced inclusively, so each end is accepted and the
    /// value one resolution step past it is refused.
    ///
    /// The rows walk BOTH ends of both ranges, the value just outside each end, a value well
    /// inside, and the member left out — the catalogue of bounds taken from the two members'
    /// own docs, quoted in this module's header.
    #[test]
    fn a_traffic_shifting_percentage_is_held_to_its_published_range() {
        let rows: &[(&str, DeploymentConfiguration, Option<&str>)] = &[
            ("a canary at the floor", canary(Some(0.1), None), None),
            ("a canary at the ceiling", canary(Some(100.0), None), None),
            ("a canary well inside", canary(Some(5.0), None), None),
            ("a canary naming no share", canary(None, None), None),
            (
                "a canary one step under the floor",
                canary(Some(0.0), None),
                Some("Canary percent must be between 0.1 and 100.0 inclusive"),
            ),
            (
                "a canary one step over the ceiling",
                canary(Some(100.1), None),
                Some("Canary percent must be between 0.1 and 100.0 inclusive"),
            ),
            (
                "a canary far over the ceiling",
                canary(Some(1000.0), None),
                Some("Canary percent must be between 0.1 and 100.0 inclusive"),
            ),
            ("a linear step at the floor", linear(Some(3.0), None), None),
            (
                "a linear step at the ceiling",
                linear(Some(100.0), None),
                None,
            ),
            ("a linear step well inside", linear(Some(20.0), None), None),
            ("a linear naming no step", linear(None, None), None),
            (
                "a linear step one resolution step under the floor",
                linear(Some(2.9), None),
                Some("Step percent must be between 3.0 and 100.0 inclusive"),
            ),
            (
                "a linear step over the ceiling",
                linear(Some(100.1), None),
                Some("Step percent must be between 3.0 and 100.0 inclusive"),
            ),
        ];
        for (case, configuration, expected) in rows {
            let answer = traffic_shift_violation(configuration);
            assert_eq!(
                answer.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {answer:?}"
            );
        }
    }

    /// RULE: the wait a strategy states between shifts is held to the same range as the bake
    /// time the configuration itself carries, and refused in the same words.
    #[test]
    fn a_wait_between_traffic_shifts_is_held_to_the_bake_time_range() {
        let (min, max) = BAKE_TIME_RANGE_MINUTES;
        let rows: &[(&str, DeploymentConfiguration, Option<String>)] = &[
            ("a canary baking for none of it", canary(None, Some(min)), None),
            ("a canary baking for all of it", canary(None, Some(max)), None),
            (
                "a canary baking past it",
                canary(None, Some(max + 1)),
                Some(
                    "The bake time must be between 0 and 1440 for CANARY deployment strategy."
                        .to_string(),
                ),
            ),
            (
                "a canary baking for a negative time",
                canary(None, Some(-1)),
                Some(
                    "The bake time must be between 0 and 1440 for CANARY deployment strategy."
                        .to_string(),
                ),
            ),
            ("a linear step baking for all of it", linear(None, Some(max)), None),
            (
                "a linear step baking past it",
                linear(None, Some(max + 1)),
                Some(
                    "The bake time must be between 0 and 1440 for LINEAR deployment strategy."
                        .to_string(),
                ),
            ),
        ];
        for (case, configuration, expected) in rows {
            let answer = traffic_shift_violation(configuration);
            assert_eq!(
                answer, *expected,
                "case {case:?}: expected {expected:?}, got {answer:?}"
            );
        }
    }
}
