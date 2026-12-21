// SPDX-License-Identifier: CC0-1.0

//! The load-balancer target group a predictive scaling metric specification's `ResourceLabel`
//! names, and the precondition the policy is subject to: that target group has to be ATTACHED
//! to the resource the scalable target scales.
//!
//! `ResourceLabel` is "a label that uniquely identifies a target group"
//! (`PredictiveScalingPredefinedLoadMetricSpecification$ResourceLabel` and its two siblings),
//! documented in the form
//! `app/<load-balancer-name>/<load-balancer-id>/targetgroup/<target-group-name>/<target-group-id>`
//! — so the label names a target group of a load balancer, and the metric the policy forecasts
//! from is the series that target group publishes FOR this resource. A target group the
//! resource is not registered with publishes no such series, so the policy could never be
//! evaluated: the label is refused at admission rather than resolving to an empty forecast
//! later.
//!
//! Where the attachment lives is the owning service's own state: an ECS service's load
//! balancers are the `loadBalancers` it was created or updated with, each naming a
//! `targetGroupArn`, which is read from that service's store exactly as the capacity a
//! registration resolves is ([`super::resolve_ecs_capacity`]). A namespace whose resource this
//! emulator cannot read the attachments of resolves NOTHING — neither an attachment nor a
//! refusal — exactly as a namespace whose owning store is absent does, so a label is never
//! refused on a guess.

use crate::ops::types::PredictiveScalingPolicyConfiguration;

use super::TargetKey;

/// Where a `ResourceLabel` names the target group inside the load balancer it belongs to.
///
/// The label is `<load balancer>/targetgroup/<target-group-name>/<target-group-id>`, so the
/// target group begins at the step this separator opens.
const TARGET_GROUP_STEP: &str = "/targetgroup/";

/// The target group `resource_label` names — `targetgroup/<name>/<id>`, the way a target
/// group's own ARN spells its resource — or `None` for a label that names none.
///
/// The portion AFTER the load balancer, which is both what the `TargetGroup` dimension of an
/// Application Load Balancer metric carries ([`super::predictive_metric_series`]) and the
/// resource part of the target group's ARN, so one reading answers the metric's dimension and
/// the attachment check alike.
#[must_use]
pub fn labelled_target_group(resource_label: &str) -> Option<String> {
    let (_, target_group) = resource_label.split_once(TARGET_GROUP_STEP)?;
    (!target_group.is_empty()).then(|| format!("targetgroup/{target_group}"))
}

/// The target groups attached to the resource `target` scales, or `None` where this emulator
/// cannot read them.
///
/// Each is the resource part of the attachment's `targetGroupArn`, which is what a
/// `ResourceLabel` names ([`labelled_target_group`]). `Some(empty)` is a resource that exists
/// and has NO target group attached, which is a refusal; `None` is "nothing was resolved" —
/// the namespace's attachments are not state this emulator holds, the owning store is not on
/// this engine, or the resource is no longer there — and refuses nothing.
pub fn attached_target_groups<Eng: Send + Sync + 'static>(
    engine: &Eng,
    target: &TargetKey,
) -> Option<Vec<String>> {
    use ::service_com_amazonaws_ecs_amazonec2containerservicev20141113 as ecs;

    // ECS is the one namespace whose attachments this emulator holds, and the one namespace a
    // predictive scaling policy is supported for at all ("PredictiveScaling—Only supported for
    // Amazon ECS", `PutScalingPolicyRequest$PolicyType`).
    if target.service_namespace != "ecs" {
        return None;
    }
    let (cluster, service_name) = super::split_ecs_resource_id(&target.resource_id)?;
    let store = ecs::state::service_state(engine)?;
    let store = store.lock();
    let service = store
        .services
        .get(&(cluster.to_string(), service_name.to_string()))
        .filter(|service| service.is_active())?;
    Some(
        service
            .load_balancers
            .iter()
            .filter_map(|binding| binding.target_group_arn.as_deref())
            .map(target_group_of_arn)
            .collect(),
    )
}

/// The target group an ARN names, as a `ResourceLabel` spells one: the resource part of
/// `arn:<partition>:elasticloadbalancing:<region>:<account>:targetgroup/<name>/<id>`.
///
/// A value that is not an ARN is taken as the target group itself, so an attachment recorded
/// by its resource part alone is matched too.
fn target_group_of_arn(target_group_arn: &str) -> String {
    match target_group_arn.rsplit_once(':') {
        Some((_, resource)) => resource.to_string(),
        None => target_group_arn.to_string(),
    }
}

/// The target group a predefined metric specification of `config` names that is NOT among
/// `attached`, or `None` when every label names an attached one.
///
/// All three predefined specifications carry the member and are read the same way: the metric
/// pair, the scaling metric and the load metric each name "a specific target group from which
/// to determine" the series the policy forecasts, so each is subject to the same precondition.
/// A specification carrying no label, and a label naming no target group, name no target group
/// to check.
#[must_use]
pub fn unattached_target_group(
    config: &PredictiveScalingPolicyConfiguration,
    attached: &[String],
) -> Option<String> {
    config
        .metric_specifications
        .iter()
        .flat_map(|specification| {
            [
                specification
                    .predefined_metric_pair_specification
                    .as_ref()
                    .and_then(|predefined| predefined.resource_label.as_deref()),
                specification
                    .predefined_scaling_metric_specification
                    .as_ref()
                    .and_then(|predefined| predefined.resource_label.as_deref()),
                specification
                    .predefined_load_metric_specification
                    .as_ref()
                    .and_then(|predefined| predefined.resource_label.as_deref()),
            ]
        })
        .flatten()
        .filter_map(labelled_target_group)
        .find(|target_group| !attached.iter().any(|held| held == target_group))
}

/// How this service refuses a metric specification whose label names a target group the
/// resource is not registered with: the target group the label named, and the resource it is
/// not attached to, both taken from the request.
#[must_use]
pub fn target_group_not_attached_message(target_group: &str, resource_id: &str) -> String {
    format!("Target group {target_group} is not attached to resource {resource_id}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        PredictiveScalingMetricSpecification, PredictiveScalingPredefinedLoadMetricSpecification,
        PredictiveScalingPredefinedMetricPairSpecification,
        PredictiveScalingPredefinedScalingMetricSpecification,
    };

    /// A configuration carrying one load-metric label.
    fn with_load_label(label: &str) -> PredictiveScalingPolicyConfiguration {
        PredictiveScalingPolicyConfiguration {
            metric_specifications: vec![PredictiveScalingMetricSpecification {
                target_value: 10.0,
                predefined_load_metric_specification: Some(
                    PredictiveScalingPredefinedLoadMetricSpecification {
                        predefined_metric_type: "ALBRequestCount".to_string(),
                        resource_label: Some(label.to_string()),
                    },
                ),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    /// RULE: the target group a `ResourceLabel` names is the portion from its `targetgroup`
    /// step onwards, and a label with no such step names none.
    ///
    /// Rows differ along the form of the label: the documented one, one whose names carry
    /// their own hyphens and digits, one that stops at the step, and two that name no target
    /// group at all.
    #[test]
    fn the_labelled_target_group_is_the_portion_from_the_targetgroup_step() {
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "the documented form",
                "app/my-load-balancer/50dc6c495c0c9188/targetgroup/my-targets/73e2d6bc24d8a067",
                Some("targetgroup/my-targets/73e2d6bc24d8a067"),
            ),
            (
                "names carrying hyphens and digits",
                "app/alb-7/0000000000000001/targetgroup/tg-7-a/00000000000000ff",
                Some("targetgroup/tg-7-a/00000000000000ff"),
            ),
            (
                "a label that stops at the step",
                "app/my-load-balancer/50dc6c495c0c9188/targetgroup/",
                None,
            ),
            ("a label naming no target group", "app/my-alb/0", None),
            ("an empty label", "", None),
        ];
        for (case, label, expected) in rows {
            let actual = labelled_target_group(label);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a predefined metric specification whose label names a target group the resource
    /// does not hold is the one reported, whichever of the three predefined specifications
    /// carries it; a label naming an attached target group is not reported at all.
    #[test]
    fn an_unattached_target_group_is_reported_whichever_specification_names_it() {
        const ATTACHED_LABEL: &str =
            "app/my-load-balancer/50dc6c495c0c9188/targetgroup/my-targets/73e2d6bc24d8a067";
        const OTHER_LABEL: &str =
            "app/my-load-balancer/50dc6c495c0c9188/targetgroup/other/0123456789abcdef";
        let attached = vec!["targetgroup/my-targets/73e2d6bc24d8a067".to_string()];

        // Each of the three predefined specifications, carrying the unattached label.
        let pair = PredictiveScalingPolicyConfiguration {
            metric_specifications: vec![PredictiveScalingMetricSpecification {
                predefined_metric_pair_specification: Some(
                    PredictiveScalingPredefinedMetricPairSpecification {
                        predefined_metric_type: "ALBRequestCount".to_string(),
                        resource_label: Some(OTHER_LABEL.to_string()),
                    },
                ),
                ..Default::default()
            }],
            ..Default::default()
        };
        let scaling = PredictiveScalingPolicyConfiguration {
            metric_specifications: vec![PredictiveScalingMetricSpecification {
                predefined_scaling_metric_specification: Some(
                    PredictiveScalingPredefinedScalingMetricSpecification {
                        predefined_metric_type: "ALBRequestCountPerTarget".to_string(),
                        resource_label: Some(OTHER_LABEL.to_string()),
                    },
                ),
                ..Default::default()
            }],
            ..Default::default()
        };
        let rows: &[(&str, PredictiveScalingPolicyConfiguration, Option<&str>)] = &[
            (
                "a metric pair naming a target group the resource does not hold",
                pair,
                Some("targetgroup/other/0123456789abcdef"),
            ),
            (
                "a scaling metric naming a target group the resource does not hold",
                scaling,
                Some("targetgroup/other/0123456789abcdef"),
            ),
            (
                "a load metric naming a target group the resource does not hold",
                with_load_label(OTHER_LABEL),
                Some("targetgroup/other/0123456789abcdef"),
            ),
            (
                "a load metric naming the attached target group",
                with_load_label(ATTACHED_LABEL),
                None,
            ),
            (
                "a load metric naming no target group",
                with_load_label("app/my-alb/0"),
                None,
            ),
            (
                "a configuration with no metric specification at all",
                PredictiveScalingPolicyConfiguration::default(),
                None,
            ),
        ];
        for (case, config, expected) in rows {
            let actual = unattached_target_group(config, &attached);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }

        // With nothing attached, the label the resource DID hold above is reported too, so
        // what the check reads is the resource's attachments and not the label's shape.
        let actual = unattached_target_group(&with_load_label(ATTACHED_LABEL), &[]);
        assert_eq!(
            actual.as_deref(),
            Some("targetgroup/my-targets/73e2d6bc24d8a067"),
            "case \"no attachment at all\": expected the labelled target group to be \
             reported, got {actual:?}"
        );
    }

    /// RULE: an attachment is matched by the target group its ARN names, whatever Region or
    /// account the ARN carries.
    #[test]
    fn an_attachment_is_matched_by_the_target_group_its_arn_names() {
        let rows: &[(&str, &str, &str)] = &[
            (
                "a target group ARN",
                "arn:aws:elasticloadbalancing:us-east-1:123456789012:targetgroup/my-targets/73e2d6bc24d8a067",
                "targetgroup/my-targets/73e2d6bc24d8a067",
            ),
            (
                "an ARN in another partition and Region",
                "arn:aws-cn:elasticloadbalancing:cn-north-1:210987654321:targetgroup/tg/0000000000000001",
                "targetgroup/tg/0000000000000001",
            ),
            (
                "the resource part on its own",
                "targetgroup/my-targets/73e2d6bc24d8a067",
                "targetgroup/my-targets/73e2d6bc24d8a067",
            ),
        ];
        for (case, arn, expected) in rows {
            let actual = target_group_of_arn(arn);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
