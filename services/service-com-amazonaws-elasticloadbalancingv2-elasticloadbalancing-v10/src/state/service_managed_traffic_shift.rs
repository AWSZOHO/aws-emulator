// SPDX-License-Identifier: CC0-1.0

//! The TRAFFIC SHIFT another Amazon Web Services service performs on a listener of this
//! account, and the one seam it performs it through.
//!
//! A service that deploys a workload behind an Application Load Balancer shifts that
//! workload's traffic between two target groups by changing what a listener rule FORWARDS
//! to: the groups the rule's forward action names and the weight each of them carries —
//! `TargetGroupTuple$Weight`, "[t]he weight. The range is 0 to 999", whose weights "are
//! relative to one another", so the share a group receives is its weight over the total
//! ([`super::forward_distribution`]). That is the same configuration a `ModifyRule` caller
//! writes and the same one every request against the listener is distributed by
//! (`crate::service::target_group_selection`), so the shift has to land in THIS store: a copy
//! kept by the shifting service would be a configuration no reader of this store can see and
//! no request would be routed by.
//!
//! The shifting service names the rule it shifts with by ARN, and that ARN may name any of the
//! resources a forward can live on: a listener RULE, the LISTENER itself — whose default actions
//! are what a request matching no rule of it is answered by — or that listener's own DEFAULT
//! RULE, which is the rule those default actions are. All three are accepted here, so the
//! shifting service passes on exactly the identifier its own caller configured.
//!
//! Only a FORWARD action is shifted. An action that redirects, answers a fixed response or
//! authenticates distributes among no target group at all, so there is no share for a weight
//! to state and such a rule is left exactly as it is.
//!
//! LOCKING. This takes THIS store's lock for the one write and drops it before returning. The
//! shifting service calls in with no guard of its own store held, so no cycle exists.

use crate::ops::types::{Action, ForwardActionConfig, TargetGroupTuple};

/// The `Action$Type` that distributes a request among target groups, from the modelled
/// `ActionTypeEnum`: the one action a traffic shift is about.
pub const FORWARD_ACTION_TYPE: &str = "forward";

/// Shift the traffic of the listener rule — or the listener — `arn` names onto `weights`: each
/// target group the shift distributes among, with the weight it is to carry.
///
/// Every FORWARD action of that resource is left distributing among exactly those groups at
/// exactly those weights, and the stickiness it was configured with is kept: the shift moves
/// the shares, not the rest of the routing configuration. Answers whether this store held the
/// resource at all.
///
/// A shift that names no group writes nothing: a forward has to be able to select a group
/// ([`super::check_forward_weights`]), so a distribution over nothing is not a configuration
/// this store may be left holding.
pub fn shift_service_managed_traffic<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    arn: &str,
    weights: &[(String, i32)],
) -> bool {
    if weights.iter().all(|(_, weight)| *weight <= 0) {
        return false;
    }
    let Some(state) = super::service_state(engine) else {
        return false;
    };
    let mut guard = state.lock();
    // The LISTENER's own default actions, for a shifting service that named the listener — or
    // that named the listener's own DEFAULT RULE, which is the rule those actions ARE
    // (`DescribeRules` reports them as the rule a listener nothing else has added a rule to
    // carries, and `ListenerRecord::default_rule_arn` is the ARN it names them under).
    let default_rule = guard
        .listeners
        .values()
        .find(|listener| listener.default_rule_arn() == arn)
        .map(|listener| listener.arn.clone());
    let named = default_rule.as_deref().unwrap_or(arn);
    if let Some(listener) = guard.listeners.get_mut(named) {
        shift_forward_actions(&mut listener.default_actions, weights);
        return true;
    }
    for listener in guard.listeners.values_mut() {
        let Some(rule) = listener.rules.iter_mut().find(|rule| rule.arn == arn) else {
            continue;
        };
        shift_forward_actions(&mut rule.actions, weights);
        return true;
    }
    false
}

/// Leave every forward action of `actions` distributing among exactly `weights`.
///
/// The single-group spelling (`Action$TargetGroupArn`) is taken off the action it is on: the
/// two spellings are two readings of ONE distribution
/// ([`super::reported_forward_config`]), and a shift states the whole of it, so the group the
/// action named on its own is a group the shift either names at a weight of its own or has
/// moved the traffic off.
fn shift_forward_actions(actions: &mut [Action], weights: &[(String, i32)]) {
    let target_groups: Vec<TargetGroupTuple> = weights
        .iter()
        .map(|(target_group_arn, weight)| TargetGroupTuple {
            target_group_arn: Some(target_group_arn.clone()),
            weight: Some(*weight),
        })
        .collect();
    for action in actions
        .iter_mut()
        .filter(|action| action.r#type == FORWARD_ACTION_TYPE)
    {
        let stickiness = action
            .forward_config
            .as_ref()
            .and_then(|config| config.target_group_stickiness_config.clone());
        action.target_group_arn = None;
        action.forward_config = Some(ForwardActionConfig {
            target_groups: Some(target_groups.clone()),
            target_group_stickiness_config: stickiness,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One forward action over `arn`, in the single-group spelling.
    fn forward(arn: &str) -> Action {
        Action {
            r#type: FORWARD_ACTION_TYPE.to_string(),
            target_group_arn: Some(arn.to_string()),
            ..Action::default()
        }
    }

    /// The groups and weights `action` distributes among, as the record now holds them.
    fn distribution(action: &Action) -> Vec<(String, i32)> {
        action
            .forward_config
            .iter()
            .filter_map(|config| config.target_groups.as_ref())
            .flatten()
            .map(|tuple| {
                (
                    tuple.target_group_arn.clone().unwrap_or_default(),
                    tuple.weight.unwrap_or_default(),
                )
            })
            .collect()
    }

    /// The groups and weights ONE action distributes among, as a row states them and as the
    /// record holds them afterwards.
    type Distribution = Vec<(String, i32)>;

    /// One row of the shift table: what it is about, the actions it starts from, the shares the
    /// shift states, and the distribution each action is left holding.
    type ShiftRow = (&'static str, Vec<Action>, Distribution, Vec<Distribution>);

    /// RULE: a shift leaves every forward action distributing among exactly the groups and
    /// weights it states, and leaves every other kind of action alone.
    ///
    /// The rows span what the rule generalises over: the share the shift states (none of it,
    /// a part of it, all of it), the spelling the action was written in, and an action that
    /// forwards nothing.
    #[test]
    fn a_shift_leaves_every_forward_distributing_among_the_groups_it_states() {
        let rows: &[ShiftRow] = &[
            (
                "all of the traffic moved onto the second group",
                vec![forward("blue")],
                vec![("blue".to_string(), 0), ("green".to_string(), 100)],
                vec![vec![("blue".to_string(), 0), ("green".to_string(), 100)]],
            ),
            (
                "half of the traffic on each group",
                vec![forward("blue")],
                vec![("blue".to_string(), 50), ("green".to_string(), 50)],
                vec![vec![("blue".to_string(), 50), ("green".to_string(), 50)]],
            ),
            (
                "none of the traffic moved yet",
                vec![forward("blue")],
                vec![("blue".to_string(), 100), ("green".to_string(), 0)],
                vec![vec![("blue".to_string(), 100), ("green".to_string(), 0)]],
            ),
            (
                "an action that forwards nothing",
                vec![Action {
                    r#type: "fixed-response".to_string(),
                    ..Action::default()
                }],
                vec![("green".to_string(), 100)],
                vec![Vec::new()],
            ),
        ];
        for (case, actions, weights, expected) in rows {
            let mut actions = actions.clone();
            shift_forward_actions(&mut actions, weights);
            let held: Vec<Vec<(String, i32)>> = actions.iter().map(distribution).collect();
            assert_eq!(
                &held, expected,
                "case {case:?}: expected {expected:?}, got {held:?}"
            );
            for action in &actions {
                assert!(
                    action.r#type != FORWARD_ACTION_TYPE || action.target_group_arn.is_none(),
                    "case {case:?}: a shifted forward states its whole distribution, got {action:?}"
                );
            }
        }
    }
}
