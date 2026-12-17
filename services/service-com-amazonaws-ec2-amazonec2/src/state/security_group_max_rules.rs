// SPDX-License-Identifier: CC0-1.0

//! One security group's OWN limit on how many inbound or outbound rules it may hold
//! (`MaxRules`), the asynchronous update that sets or removes it, and the status that update
//! reports while it is in flight and once it has settled.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.
//!
//! "Use `MaxRules` to set a limit for one security group that differs from your quota for
//! inbound or outbound rules per security group. The value applies separately to IPv4
//! inbound, IPv4 outbound, IPv6 inbound, and IPv6 outbound rules"
//! (`ModifySecurityGroupAttribute`): those four are exactly the buckets this store already
//! counts a group's rules in ([`MAX_SECURITY_GROUP_RULES_PER_DIRECTION`], per direction and
//! address family), so a group's `MaxRules` REPLACES the account quota in each of them —
//! which is what [`ComAmazonawsEc2Amazonec2State::security_group_rules_per_direction_limit`]
//! answers and every writer of a rule is held to.
//!
//! "The update is asynchronous. The operation returns `maxRulesUpdate` with a status of
//! `modify-in-progress`. To check the result, use `DescribeSecurityGroups`" (the same doc):
//! the requested value is recorded beside the group with the instant the outcome falls due,
//! one [`TRANSITION_DELAY`] out — the span every other clock-owed move of this crate takes —
//! and [`ComAmazonawsEc2Amazonec2State::materialize_due_security_group_max_rules_updates`]
//! applies it, so the update settles at that instant whether or not anybody calls again.

use super::*;
use crate::ops::types::MaxRulesUpdate;

/// The `MaxRulesUpdateStatusCode` member an update that is still in flight reports:
/// "`modify-in-progress`: The update is in progress" (`MaxRulesUpdate$Status`).
///
/// The whole catalog is the generated
/// [`crate::ops::types::MAX_RULES_UPDATE_STATUS_CODE_VALUES`]; the three members this store
/// writes are named here so no writer spells one itself.
pub const MAX_RULES_UPDATE_IN_PROGRESS: &str = "modify-in-progress";

/// "`modify-complete`: The update succeeded" (`MaxRulesUpdate$Status`) — where an update
/// whose due instant has passed and whose new value the group's rules fit inside lands.
pub const MAX_RULES_UPDATE_COMPLETE: &str = "modify-complete";

/// "`modify-failed`: The update failed. For the reason, see `message`"
/// (`MaxRulesUpdate$Status`) — where an update the group's own rules, or the quota of a
/// network interface that uses it, do not admit lands instead.
pub const MAX_RULES_UPDATE_FAILED: &str = "modify-failed";

/// The smallest `MaxRules` a request may ask for: "The value must be at least 1"
/// (`ModifySecurityGroupAttributeRequest$MaxRules`, and the same sentence on
/// `CreateSecurityGroupRequest$MaxRules`). The model declares no `@range` for either member,
/// so a handler is the only place the floor can be enforced.
pub const MIN_SECURITY_GROUP_MAX_RULES: i32 = 1;

/// The largest `MaxRules` a request may ask for: "can't exceed your quota for security group
/// rules per network interface" (the same two sentences).
///
/// A published AWS quota, not a capacity bound invented here: "the multiple of security
/// groups per network interface and rules per security group cannot exceed 1,000" (Amazon VPC
/// quotas, "Security groups") — the ceiling on the rules one network interface's groups may
/// grant between them, which is therefore the ceiling on what any one of those groups may be
/// given.
pub const MAX_SECURITY_GROUP_RULES_PER_NETWORK_INTERFACE: i32 = 1_000;

/// Why an update that asked for fewer rules than the group already holds failed, as
/// `MaxRulesUpdate$Message` reports it: "The update fails if the security group has more
/// rules than the new value" (`ModifySecurityGroupAttribute`).
///
/// Entirely FIXED text: the counts it would otherwise name are a property of the group a
/// caller can read for itself, and the sentence states what has to change.
pub const MAX_RULES_UPDATE_RULE_COUNT_MESSAGE: &str =
    "The security group has more rules than the requested MaxRules value.";

/// Why an update a network interface's own quota does not admit failed, as
/// `MaxRulesUpdate$Message` reports it: "The update fails … if a network interface that uses
/// the security group would exceed its quota for security group rules per network interface"
/// (`ModifySecurityGroupAttribute`). Fixed text, for the reason
/// [`MAX_RULES_UPDATE_RULE_COUNT_MESSAGE`] gives.
pub const MAX_RULES_UPDATE_INTERFACE_QUOTA_MESSAGE: &str =
    "A network interface that uses the security group would exceed its quota for security \
     group rules per network interface.";

/// The parameter EC2 names a security group's own rule limit by, as the ec2Query wire spells
/// it. Named here so the create, the modify and the reset word one refusal about it the same
/// way.
pub const SECURITY_GROUP_MAX_RULES_PARAMETER: &str = "maxRules";

/// How EC2 names the KIND of resource in a refusal made solely for the state a security group
/// is in ([`incorrect_state_of`]): the two writers of its attribute share it, so neither can
/// name the resource differently.
pub const SECURITY_GROUP_RESOURCE_KIND: &str = "Security group";

/// The one member of the modelled `SecurityGroupAttributeName` catalog, and so the only
/// attribute `ResetSecurityGroupAttribute` can act on: "the name of the attribute to reset.
/// Specify `maxRules`" (`ResetSecurityGroupAttributeRequest$Attribute`).
///
/// The whole catalog is the generated
/// [`crate::ops::types::SECURITY_GROUP_ATTRIBUTE_NAME_VALUES`]; this names the member the
/// handler compares against, which the test below pins to that catalog.
pub const SECURITY_GROUP_ATTRIBUTE_MAX_RULES: &str = "maxRules";

/// Hold a `MaxRules` a request carried to the bounds the model documents for it, and answer
/// the value it asks for — `None` where the request named none at all.
///
/// "The value must be at least 1 and can't exceed your quota for security group rules per
/// network interface" (`CreateSecurityGroupRequest$MaxRules` and
/// `ModifySecurityGroupAttributeRequest$MaxRules`): the floor is a fact of the value
/// ([`MIN_SECURITY_GROUP_MAX_RULES`]) and the ceiling the published quota
/// ([`MAX_SECURITY_GROUP_RULES_PER_NETWORK_INTERFACE`]) — which the refusal does NOT name,
/// for the reason [`RULES_PER_SECURITY_GROUP_LIMIT_EXCEEDED_MESSAGE`] gives: a quota in force
/// is a property of the account rather than of the refusal. Neither member carries a
/// modelled `@range`, so this is the only place either bound is enforced, and both writers
/// read it here so they cannot take different values.
pub fn validated_security_group_max_rules<E>(
    requested: Option<i32>,
) -> Result<Option<i32>, Scaffolded<E>> {
    let Some(max_rules) = requested else {
        return Ok(None);
    };
    if max_rules < MIN_SECURITY_GROUP_MAX_RULES {
        return Err(invalid_parameter_value(format!(
            "{sentence}. MaxRules must be at least {MIN_SECURITY_GROUP_MAX_RULES}",
            sentence = invalid_value_for_parameter_message(
                SECURITY_GROUP_MAX_RULES_PARAMETER,
                &max_rules.to_string(),
            ),
        )));
    }
    if max_rules > MAX_SECURITY_GROUP_RULES_PER_NETWORK_INTERFACE {
        return Err(invalid_parameter_value(format!(
            "{sentence}. MaxRules cannot exceed your quota for security group rules per \
             network interface",
            sentence = invalid_value_for_parameter_message(
                SECURITY_GROUP_MAX_RULES_PARAMETER,
                &max_rules.to_string(),
            ),
        )));
    }
    Ok(Some(max_rules))
}

/// Is `allowed` the `SecurityGroupAttributeName` catalog — the value set the model declares
/// for the attribute of a security group an action reads or resets
/// ([`crate::ops::types::SECURITY_GROUP_ATTRIBUTE_NAME_VALUES`])?
///
/// Keyed to the TYPE's value set, the way every catalog-keyed refusal of this crate is
/// ([`is_modelled_catalog`] records that rule), so a value outside it is refused in the same
/// words wherever the model names the type — the boundary wording
/// ([`crate::service::parameter_refusals`]) and the handler that resolves the member
/// ([`crate::ops::reset_security_group_attribute`]) alike.
pub fn is_security_group_attribute_catalog(allowed: &[String]) -> bool {
    is_modelled_catalog(
        allowed,
        crate::ops::types::SECURITY_GROUP_ATTRIBUTE_NAME_VALUES,
    )
}

impl ComAmazonawsEc2Amazonec2State {
    /// How many rules `group_id` may hold in ONE direction, in each address-family bucket of
    /// it: the group's own `MaxRules` when one is in force, and the account quota
    /// ([`MAX_SECURITY_GROUP_RULES_PER_DIRECTION`]) otherwise.
    ///
    /// The ONE reading of that limit, so every writer of a rule — the two authorizes and the
    /// modify — weighs a request against the same number, and a group whose `MaxRules` an
    /// update has changed is held to the new one from the instant that update completed.
    pub fn security_group_rules_per_direction_limit(&self, group_id: &str) -> usize {
        self.security_groups
            .get(group_id)
            .and_then(|group| group.max_rules)
            .and_then(|max_rules| usize::try_from(max_rules).ok())
            .unwrap_or(MAX_SECURITY_GROUP_RULES_PER_DIRECTION)
    }

    /// Whether an update to `group_id`'s `MaxRules` is still in flight.
    ///
    /// "If another update is in progress, the request fails with an `IncorrectState` error"
    /// (`ModifySecurityGroupAttribute` and `ResetSecurityGroupAttribute`): the question both
    /// writers ask before they record one, so two updates of one group can never be in flight
    /// at once.
    pub fn security_group_max_rules_update_in_progress(&self, group_id: &str) -> bool {
        self.security_group_max_rules_updates.contains_key(group_id)
    }

    /// Record the update a request asks for on `group_id` — `requested` being the value
    /// `MaxRules` takes when it completes, or `None` for the reset that removes it — and
    /// answer the `MaxRulesUpdate` the group now reports.
    ///
    /// The group's `MaxRules` itself is NOT changed here: "the update is asynchronous …
    /// returns `maxRulesUpdate` with a status of `modify-in-progress`. To check the result,
    /// use `DescribeSecurityGroups`" (`ModifySecurityGroupAttribute`), and "to find the
    /// current value, check `maxRules`" (`SecurityGroup$MaxRulesUpdate`) — so the limit in
    /// force stays the old one until the update's due instant has passed
    /// ([`Self::materialize_due_security_group_max_rules_updates`]).
    ///
    /// Answers `None` when the store holds no such group, so a caller cannot record an update
    /// against a group that is not there.
    pub fn start_security_group_max_rules_update(
        &mut self,
        group_id: &str,
        requested: Option<i32>,
    ) -> Option<MaxRulesUpdate> {
        let group = self.security_groups.get_mut(group_id)?;
        let update = MaxRulesUpdate {
            // "The requested `MaxRules` value. This value isn't present if the update removes
            // `MaxRules` from the security group" (`MaxRulesUpdate$Value`) — so a reset
            // reports none, which is exactly what `requested` carries for one.
            value: requested,
            status: Some(MAX_RULES_UPDATE_IN_PROGRESS.to_string()),
            // "This value is present only if the status is `modify-failed`"
            // (`MaxRulesUpdate$Message`).
            message: None,
        };
        group.max_rules_update = Some(update.clone());
        self.security_group_max_rules_updates
            .insert(group_id.to_string(), ClockTransition::starting_now(requested));
        Some(update)
    }

    /// Record the update a CREATE made by giving a brand-new group a `MaxRules` of its own.
    ///
    /// "Setting `MaxRules` when you create a security group also counts as an update"
    /// (`SecurityGroup$MaxRulesUpdate`), and the created group carries the value from the
    /// create — `CreateSecurityGroup` answers it — so the limit is in force at once and only
    /// the UPDATE it counts as is still settling. Its reported `Value` is absent for the same
    /// reason the doc gives: "this value isn't present … if you set `MaxRules` when you
    /// created the security group" (`MaxRulesUpdate$Value`).
    pub fn set_security_group_max_rules_at_creation(&mut self, group_id: &str, max_rules: i32) {
        let Some(group) = self.security_groups.get_mut(group_id) else {
            return;
        };
        group.max_rules = Some(max_rules);
        group.max_rules_update = Some(MaxRulesUpdate {
            value: None,
            status: Some(MAX_RULES_UPDATE_IN_PROGRESS.to_string()),
            message: None,
        });
        self.security_group_max_rules_updates.insert(
            group_id.to_string(),
            ClockTransition::starting_now(Some(max_rules)),
        );
    }

    /// Settle every `MaxRules` update whose due instant has passed.
    ///
    /// Owed at that instant whether or not anybody called, which is why it is applied from
    /// [`Self::materialize_due_transitions`] and from the reads that report a group rather
    /// than by the call that asked for it: the update finished when its instant passed, not
    /// when somebody next asked about it.
    ///
    /// An update the group's own rules and the interfaces that use it admit takes effect —
    /// the group's `MaxRules` becomes the requested value, or goes away for a reset — and
    /// reports [`MAX_RULES_UPDATE_COMPLETE`]; one they do not admit changes nothing and
    /// reports [`MAX_RULES_UPDATE_FAILED`] with the reason
    /// ([`Self::security_group_max_rules_update_failure`]).
    pub fn materialize_due_security_group_max_rules_updates(&mut self, now: Instant) {
        let due: Vec<(String, Option<i32>)> = self
            .security_group_max_rules_updates
            .iter()
            .filter(|(_, pending)| now >= pending.due_at)
            .map(|(group_id, pending)| (group_id.clone(), pending.to))
            .collect();
        for (group_id, requested) in due {
            self.security_group_max_rules_updates.remove(&group_id);
            let failure = self.security_group_max_rules_update_failure(&group_id, requested);
            let Some(group) = self.security_groups.get_mut(&group_id) else {
                continue;
            };
            match failure {
                None => {
                    group.max_rules = requested;
                    if let Some(update) = group.max_rules_update.as_mut() {
                        update.status = Some(MAX_RULES_UPDATE_COMPLETE.to_string());
                    }
                }
                Some(message) => {
                    if let Some(update) = group.max_rules_update.as_mut() {
                        update.status = Some(MAX_RULES_UPDATE_FAILED.to_string());
                        update.message = Some(message.to_string());
                    }
                }
            }
        }
    }

    /// Why an update of `group_id` to `requested` fails, or `None` when it holds.
    ///
    /// The two documented causes, in the order the doc states them: "the update fails if the
    /// security group has more rules than the new value, or if a network interface that uses
    /// the security group would exceed its quota for security group rules per network
    /// interface" (`ModifySecurityGroupAttribute`). Both are read off the state the store
    /// HOLDS at the instant the update falls due — the rules the group holds in each bucket,
    /// and the limits the groups of each interface that uses it grant between them — so an
    /// update is judged by what the group then is rather than by what the request said.
    pub fn security_group_max_rules_update_failure(
        &self,
        group_id: &str,
        requested: Option<i32>,
    ) -> Option<&'static str> {
        let limit = security_group_max_rules_limit(requested);
        for is_egress in [false, true] {
            for family in SECURITY_GROUP_RULE_FAMILIES {
                if self.security_group_rule_family_count(group_id, is_egress, family) > limit {
                    return Some(MAX_RULES_UPDATE_RULE_COUNT_MESSAGE);
                }
            }
        }
        if self.security_group_max_rules_exceeds_interface_quota(group_id, requested) {
            return Some(MAX_RULES_UPDATE_INTERFACE_QUOTA_MESSAGE);
        }
        None
    }

    /// Whether giving `group_id` the limit `requested` asks for would take any network
    /// interface that uses it past its own quota
    /// ([`MAX_SECURITY_GROUP_RULES_PER_NETWORK_INTERFACE`]).
    ///
    /// The quota is on the rules ONE interface's security groups may grant between them —
    /// "the multiple of security groups per network interface and rules per security group
    /// cannot exceed 1,000" (Amazon VPC quotas) — so what is weighed is the sum of the limits
    /// of the groups each interface carries, with `group_id`'s own limit replaced by the one
    /// the update asks for. An interface no group of the account's reaches is not weighed at
    /// all, and a group no interface uses is never refused on this ground.
    fn security_group_max_rules_exceeds_interface_quota(
        &self,
        group_id: &str,
        requested: Option<i32>,
    ) -> bool {
        let quota = usize::try_from(MAX_SECURITY_GROUP_RULES_PER_NETWORK_INTERFACE)
            .unwrap_or(MAX_SECURITY_GROUP_RULES_PER_DIRECTION);
        let asked = security_group_max_rules_limit(requested);
        self.network_interfaces
            .values()
            .filter(|interface| {
                interface
                    .groups
                    .iter()
                    .flatten()
                    .any(|held| held.group_id.as_deref() == Some(group_id))
            })
            .any(|interface| {
                let granted = interface
                    .groups
                    .iter()
                    .flatten()
                    .filter_map(|held| held.group_id.as_deref())
                    .map(|held| {
                        if held == group_id {
                            asked
                        } else {
                            self.security_group_rules_per_direction_limit(held)
                        }
                    })
                    .fold(0_usize, usize::saturating_add);
                granted > quota
            })
    }
}

/// The per-bucket limit `requested` asks for: the value itself, or the account quota
/// ([`MAX_SECURITY_GROUP_RULES_PER_DIRECTION`]) for the reset that removes `MaxRules` —
/// "to reset `MaxRules` and use your account-level quota for inbound or outbound rules per
/// security group, specify `maxRules` for `Attribute`" (`ResetSecurityGroupAttribute`).
fn security_group_max_rules_limit(requested: Option<i32>) -> usize {
    requested
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or(MAX_SECURITY_GROUP_RULES_PER_DIRECTION)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every status this store writes is a member of the modelled catalog, so a regenerated
    /// enum that drops or renames one fails here rather than on the wire.
    #[test]
    fn every_written_status_is_a_modelled_catalog_member() {
        for status in [
            MAX_RULES_UPDATE_IN_PROGRESS,
            MAX_RULES_UPDATE_COMPLETE,
            MAX_RULES_UPDATE_FAILED,
        ] {
            assert!(
                crate::ops::types::MAX_RULES_UPDATE_STATUS_CODE_VALUES.contains(&status),
                "case {status:?}: the status must be a member of the modelled \
                 MaxRulesUpdateStatusCode catalog, which publishes {catalog:?}",
                catalog = crate::ops::types::MAX_RULES_UPDATE_STATUS_CODE_VALUES,
            );
        }
    }

    /// The attribute the reset acts on is a member of the modelled catalog too, so a
    /// regenerated enum that renames it fails here rather than on the wire.
    #[test]
    fn the_reset_attribute_is_a_modelled_catalog_member() {
        assert!(
            crate::ops::types::SECURITY_GROUP_ATTRIBUTE_NAME_VALUES
                .contains(&SECURITY_GROUP_ATTRIBUTE_MAX_RULES),
            "case {SECURITY_GROUP_ATTRIBUTE_MAX_RULES:?}: the attribute must be a member of \
             the modelled SecurityGroupAttributeName catalog, which publishes {catalog:?}",
            catalog = crate::ops::types::SECURITY_GROUP_ATTRIBUTE_NAME_VALUES,
        );
    }

    /// A reset asks for the account quota, and a modify for the value it names — the reading
    /// every judgement of an update goes through.
    #[test]
    fn the_requested_limit_is_the_value_or_the_account_quota() {
        // (case, what the request asked for, the per-bucket limit it means)
        let rows: [(&str, Option<i32>, usize); 4] = [
            ("reset", None, MAX_SECURITY_GROUP_RULES_PER_DIRECTION),
            ("one rule", Some(MIN_SECURITY_GROUP_MAX_RULES), 1),
            ("the account quota itself", Some(60), 60),
            (
                "the interface quota",
                Some(MAX_SECURITY_GROUP_RULES_PER_NETWORK_INTERFACE),
                1_000,
            ),
        ];
        for (case, requested, expected) in rows {
            let actual = security_group_max_rules_limit(requested);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the per-bucket limit {expected}, got {actual}"
            );
        }
    }
}
