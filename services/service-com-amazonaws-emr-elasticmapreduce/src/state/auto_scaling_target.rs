// SPDX-License-Identifier: CC0-1.0

//! The TARGET of the automatic-scaling policy pair: the instance group the request names,
//! and the cluster that scopes it.
//!
//! One concern, split out of [`super`]: `PutAutoScalingPolicy` and
//! `RemoveAutoScalingPolicy` carry the same pair of members — "the ID of a cluster. The
//! instance group to which the automatic scaling policy is applied is within this cluster"
//! and "the ID of the instance group to which the scaling policy is applied" (their member
//! docs, Smithy model) — so the pair is resolved ONCE here and neither operation can judge
//! the two ids in a different order or word one refusal differently.
//!
//! Neither operation models a client error, so every sentence below is recorded behavior,
//! as is the ORDER the two ids are judged in. An instance group id names ONE group of ONE
//! cluster, and that reference is what Amazon EMR resolves first:
//!
//! * an `InstanceGroupId` no cluster of this account carries a group under is refused in
//!   terms of the INSTANCE GROUP ([`unknown_instance_group_message`]), whatever the
//!   request's `ClusterId` resolves to — including a `ClusterId` that resolves nothing
//!   either, where the group is still the value named;
//! * a group id that DOES name a group of this account, sent with a `ClusterId` the
//!   account holds no cluster for, is refused in terms of the CLUSTER
//!   ([`unknown_cluster_message`]) — the sentence every cluster-scoped operation of this
//!   service answers an unresolved cluster id with;
//! * a cluster that resolved while carrying no group under that id is refused in terms of
//!   the group again, because the group the call names is no part of the cluster it names.
//!
//! Beside the target sits the one reading of what the SUBMITTED policy means on the cluster it
//! is attached to ([`stored_auto_scaling_policy`]): a dimension value naming the cluster by the
//! substitution token names this cluster, so the token is resolved where the policy is stored
//! and every path that attaches one goes through it.

use super::*;

/// The instance group an automatic-scaling policy call acts on, beside the ARN of the
/// cluster that scopes it — the member the attach answers next to the policy it persisted.
#[derive(Debug)]
pub struct AutoScalingTarget<'a> {
    pub cluster_arn: String,
    pub group: &'a mut InstanceGroupRecord,
}

impl ComAmazonawsEmrElasticmapreduceState {
    /// Whether any cluster of this account carries an instance group under
    /// `instance_group_id`.
    ///
    /// An instance group id is minted per group across every cluster of the account
    /// (`next_instance_group_seq`), so at most one group ever answers to one id and this
    /// says whether the reference names a group at all.
    ///
    /// The reference is read WITHOUT advancing a cluster's clock, because no transition a
    /// cluster owes adds a group to its record or takes one off — a group is created with
    /// the cluster and reported for the rest of its life, whatever state either has moved
    /// to — so what a clock-owed move would change is a group's STATE and never whether
    /// this id names one. The cluster the request named is advanced where it is resolved
    /// ([`Self::auto_scaling_target_mut`]), which is where a state-dependent decision is
    /// taken.
    pub fn holds_instance_group(&self, instance_group_id: &str) -> bool {
        self.clusters.values().any(|cluster| {
            cluster
                .groups
                .iter()
                .any(|group| group.id == instance_group_id)
        })
    }

    /// The instance group `instance_group_id` of the cluster `cluster_id`, with every
    /// transition the clock already made due applied — or the sentence the call is refused
    /// with, naming whichever of the two ids did not resolve (see this module's docs).
    pub fn auto_scaling_target_mut(
        &mut self,
        cluster_id: &str,
        instance_group_id: &str,
        now: SystemTime,
    ) -> Result<AutoScalingTarget<'_>, String> {
        if let Some(message) = self.auto_scaling_target_refusal(cluster_id, instance_group_id) {
            return Err(message);
        }
        let Some(cluster) = self.cluster_mut(cluster_id, now) else {
            return Err(unknown_cluster_message(cluster_id));
        };
        let cluster_arn = cluster.arn.clone();
        match cluster.group_mut(instance_group_id) {
            Some(group) => Ok(AutoScalingTarget { cluster_arn, group }),
            None => Err(unknown_instance_group_message(instance_group_id)),
        }
    }

    /// Why an automatic-scaling policy call naming the pair `cluster_id` /
    /// `instance_group_id` cannot be served, or `None` when the pair names a group this
    /// account holds inside the cluster it scoped it to.
    ///
    /// The ORDER and the wording are this module's one reading of the pair, so the call that
    /// goes on to ACT on the group ([`Self::auto_scaling_target_mut`]) and the layer that
    /// restores this check's precedence over the request's other members
    /// ([`crate::service`]) cannot judge the two ids differently. Reads alone: resolving the
    /// pair is not a report of either resource, so nothing the clock owes is materialised
    /// here — the call that acts on the group does that for the cluster it serves.
    pub fn auto_scaling_target_refusal(
        &self,
        cluster_id: &str,
        instance_group_id: &str,
    ) -> Option<String> {
        if !self.holds_instance_group(instance_group_id) {
            return Some(unknown_instance_group_message(instance_group_id));
        }
        let Some(cluster) = self.clusters.get(cluster_id) else {
            return Some(unknown_cluster_message(cluster_id));
        };
        if !cluster
            .groups
            .iter()
            .any(|group| group.id == instance_group_id)
        {
            return Some(unknown_instance_group_message(instance_group_id));
        }
        None
    }
}

/// The substitution token an automatic scaling policy writes the cluster's OWN id as.
///
/// "You can use the `${emr.clusterId}` substitution for the cluster ID" in the dimension value
/// of an automatic scaling rule's CloudWatch alarm (Amazon EMR Management Guide, "Using
/// automatic scaling with a custom policy for instance groups"): the policy is written before
/// the cluster it will run on is known, and Amazon EMR resolves the token when it STORES the
/// policy — so the dimension really names this cluster's metrics and every later read of the
/// policy reports the id rather than the token.
pub const CLUSTER_ID_SUBSTITUTION_TOKEN: &str = "${emr.clusterId}";

/// The automatic scaling policy `policy` as the cluster `cluster_id` stores it: every
/// CloudWatch alarm dimension value with [`CLUSTER_ID_SUBSTITUTION_TOKEN`] resolved to that
/// cluster's id.
///
/// Applied by EVERY path that attaches a policy to a group of a cluster — the launch that
/// configures one, the addition of a group that carries one, and `PutAutoScalingPolicy` — so
/// what is PERSISTED carries the resolved value and no read has to resolve anything. The token
/// is replaced wherever it occurs inside a value, the rest of the value standing as written,
/// because the substitution names a part of the dimension rather than the whole of it;
/// everything else of the policy passes through exactly as submitted.
pub fn stored_auto_scaling_policy(
    mut policy: AutoScalingPolicy,
    cluster_id: &str,
) -> AutoScalingPolicy {
    for rule in &mut policy.rules {
        for dimension in rule
            .trigger
            .cloud_watch_alarm_definition
            .dimensions
            .iter_mut()
            .flatten()
        {
            if let Some(value) = dimension.value.as_mut() {
                *value = value.replace(CLUSTER_ID_SUBSTITUTION_TOKEN, cluster_id);
            }
        }
    }
    policy
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::types::{
        CloudWatchAlarmDefinition, MetricDimension, ScalingAction, ScalingConstraints, ScalingRule,
        ScalingTrigger,
    };

    /// A policy carrying one rule whose alarm names the dimensions `dimensions`.
    fn policy_with(dimensions: Vec<MetricDimension>) -> AutoScalingPolicy {
        AutoScalingPolicy {
            constraints: ScalingConstraints {
                min_capacity: 1,
                max_capacity: 4,
            },
            rules: vec![ScalingRule {
                name: "scale-out".to_string(),
                description: None,
                action: ScalingAction::default(),
                trigger: ScalingTrigger {
                    cloud_watch_alarm_definition: CloudWatchAlarmDefinition {
                        comparison_operator: "LESS_THAN".to_string(),
                        metric_name: "YARNMemoryAvailablePercentage".to_string(),
                        period: 300,
                        threshold: 15.0,
                        dimensions: Some(dimensions),
                        ..CloudWatchAlarmDefinition::default()
                    },
                },
            }],
        }
    }

    /// RULE: the cluster-id substitution token is resolved to the cluster's own id in every
    /// CloudWatch alarm dimension value a stored policy carries, wherever it occurs in the
    /// value, and nothing else of the value is touched.
    #[test]
    fn the_cluster_id_token_is_resolved_where_a_dimension_value_carries_it() {
        let rows: [(&str, &str, &str); 5] = [
            ("the token alone", CLUSTER_ID_SUBSTITUTION_TOKEN, "j-ABC123"),
            (
                "the token inside a longer value",
                "cluster-${emr.clusterId}-metrics",
                "cluster-j-ABC123-metrics",
            ),
            (
                "the token twice",
                "${emr.clusterId}/${emr.clusterId}",
                "j-ABC123/j-ABC123",
            ),
            ("a value naming the cluster itself", "j-ABC123", "j-ABC123"),
            (
                "a value carrying no token",
                "JobFlowId-not-a-token",
                "JobFlowId-not-a-token",
            ),
        ];
        for (case, submitted, expected) in rows {
            let stored = stored_auto_scaling_policy(
                policy_with(vec![MetricDimension {
                    key: Some("JobFlowId".to_string()),
                    value: Some(submitted.to_string()),
                }]),
                "j-ABC123",
            );
            let actual = stored.rules[0]
                .trigger
                .cloud_watch_alarm_definition
                .dimensions
                .as_ref()
                .and_then(|dimensions| dimensions.first())
                .and_then(|dimension| dimension.value.clone());
            assert_eq!(
                actual.as_deref(),
                Some(expected),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: every dimension of every rule is resolved, and a policy naming no dimension at
    /// all is stored exactly as submitted.
    #[test]
    fn every_dimension_of_the_policy_is_resolved() {
        let stored = stored_auto_scaling_policy(
            policy_with(vec![
                MetricDimension {
                    key: Some("JobFlowId".to_string()),
                    value: Some(CLUSTER_ID_SUBSTITUTION_TOKEN.to_string()),
                },
                MetricDimension {
                    key: Some("Other".to_string()),
                    value: Some(CLUSTER_ID_SUBSTITUTION_TOKEN.to_string()),
                },
            ]),
            "j-9",
        );
        let values: Vec<Option<String>> = stored.rules[0]
            .trigger
            .cloud_watch_alarm_definition
            .dimensions
            .clone()
            .unwrap_or_default()
            .into_iter()
            .map(|dimension| dimension.value)
            .collect();
        assert_eq!(
            values,
            vec![Some("j-9".to_string()), Some("j-9".to_string())],
            "case \"two dimensions\": both are resolved, got {values:?}"
        );
        let none = stored_auto_scaling_policy(policy_with(Vec::new()), "j-9");
        assert!(
            none.rules[0]
                .trigger
                .cloud_watch_alarm_definition
                .dimensions
                .as_ref()
                .is_some_and(Vec::is_empty),
            "case \"no dimension\": the policy is stored as submitted, got {:?}",
            none.rules[0].trigger.cloud_watch_alarm_definition.dimensions
        );
    }
}
