// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for an AWS Auto Scaling SCALING PLAN and what `Fn::GetAtt` reads off it —
//! one concern of [`super`], carried here so that file stays inside the line bound this project
//! holds a file to.
//!
//! The resource's identity is the plan's ARN, which names the plan by BOTH halves of the handle
//! every call of that service on it takes — its name and its version:
//! `CreateScalingPlan$ScalingPlanName` is required and no property of the type states one, so the
//! NAME is CloudFormation's own to generate, and the ARN around it is what the type's `Ref`
//! returns and what its own `ScalingPlanArn` attribute carries. Both are built by the one builder
//! that the arms addressing the plan read the name back out of
//! ([`crate::state::provisioner::autoscaling_plans`]), so the identity this table publishes and
//! the plan those arms call about cannot come apart.
//!
//! The VERSION is AWS Auto Scaling's to assign, and its own documentation fixes what it assigns
//! ([`crate::state::provisioner::autoscaling_plans::FIRST_SCALING_PLAN_VERSION`]): "this value is
//! always 1. Currently, you cannot have multiple scaling plan versions". So that is the version
//! the identity carries, and the create reports the one that service really answered as the
//! resource's own `ScalingPlanVersion` attribute.

use super::*;

/// What `Ref` returns for a scaling plan before the create has answered, and what `Fn::GetAtt`
/// reads off it: the ARN under both `Ref` and the type's own `ScalingPlanArn`, so the two readers
/// of a plan's identity cannot disagree, beside the name the plan is created under and the
/// version that service assigns one.
///
/// `attributes` is the map the caller is building for the resource, so this adds to the one map
/// every row of the table adds to.
pub(super) fn scaling_plan_return_values(
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    use crate::state::provisioner::autoscaling_plans as plans;

    let arn = plans::scaling_plan_arn(region, name, plans::FIRST_SCALING_PLAN_VERSION);
    attributes.insert(plans::SCALING_PLAN_ARN_ATTRIBUTE.to_string(), arn.clone());
    attributes.insert(
        plans::SCALING_PLAN_NAME_ATTRIBUTE.to_string(),
        name.to_string(),
    );
    attributes.insert(
        plans::SCALING_PLAN_VERSION_ATTRIBUTE.to_string(),
        plans::FIRST_SCALING_PLAN_VERSION.to_string(),
    );
    (arn, attributes)
}
