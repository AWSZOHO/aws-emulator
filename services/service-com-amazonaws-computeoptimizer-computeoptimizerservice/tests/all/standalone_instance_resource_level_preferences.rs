// SPDX-License-Identifier: CC0-1.0

//! A resource-level recommendation preference is created only for a STANDALONE instance.
//!
//! "You also cannot create recommendation preferences at the resource level for instances that
//! are part of an Auto Scaling group. You can create recommendation preferences at the resource
//! level only for standalone instances" (`PutRecommendationPreferences$scope`) — the second
//! prohibition of the same note whose first half (an Auto Scaling group preference is written at
//! a `ResourceArn` scope and nowhere else) `tests/all/client_refusal_wording.rs` pins.
//!
//! One rule, asserted over the forms the class takes rather than over one instance: whether an
//! instance is part of a group is Amazon EC2 Auto Scaling's own record, so the rows below differ
//! along HOW a group holds the instance the scope names — a member in service, one still
//! launching, one parked in or entering `Standby`, one on its way out of the group, one already
//! detached, and an instance no group ever held — and over EVERY group of the account's own
//! inventory, beside the group's own ARN, which a resource-level preference may still be written
//! at.
//!
//! Every call goes through the shared wire harness (`tests/all/harness.rs`), i.e. the same
//! `MultiServiceRouter::dispatch` the emulator's front door uses, so what these tests prove is
//! what a client sees.

use std::sync::Arc;

use serde_json::json;
use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::{
    DEFAULT_LOOK_BACK_PERIOD, INSTANCE_IN_AUTO_SCALING_GROUP_SCOPE_MESSAGE,
    RESOURCE_TYPE_AUTO_SCALING_GROUP, RESOURCE_TYPE_EC2_INSTANCE, SCOPE_RESOURCE_ARN,
};

use crate::harness::{
    analysed_auto_scaling_group_inventory, auto_scaling_group_arn, call, effective_for,
    emulator_with_engine, error_code, get_preferences, instance_arn, opt_in,
};

/// An Amazon EC2 instance the account's Auto Scaling inventory holds no group for: the
/// standalone instance every "a preference may be created" row below is written at.
const STANDALONE_INSTANCE: &str = "i-0123456789abcdef0";

/// How a group holds the instance one row names, stated in Amazon EC2 Auto Scaling's own
/// lifecycle vocabulary (`autoscaling::state::LIFECYCLE_*`, the states that service's inventory
/// records a member in), with whether a resource-level preference may be created for it.
struct MembershipCase {
    /// What the row is.
    case: &'static str,
    /// The `LifecycleState` the group's record puts the instance in, or `None` for an instance
    /// no group holds at all.
    lifecycle_state: Option<&'static str>,
    /// Whether a resource-level preference may be created for that instance.
    accepted: bool,
    /// The look-back period this row writes — a different one per row, so no row's verdict can
    /// come from the preference it carried.
    look_back_period: &'static str,
}

/// An instance is part of a group for as long as the group HOLDS it: a member in service is
/// part of it, so is one still launching and one parked in (or entering) `Standby`, which the
/// group still counts as its own; a member terminating, detaching or already detached has left
/// the group and stands alone again.
fn membership_cases() -> Vec<MembershipCase> {
    vec![
        MembershipCase {
            case: "a member in service",
            lifecycle_state: Some(autoscaling::state::LIFECYCLE_IN_SERVICE),
            accepted: false,
            look_back_period: "DAYS_93",
        },
        MembershipCase {
            case: "a member still launching",
            lifecycle_state: Some(autoscaling::state::LIFECYCLE_PENDING),
            accepted: false,
            look_back_period: "DAYS_32",
        },
        MembershipCase {
            case: "a member entering Standby",
            lifecycle_state: Some(autoscaling::state::LIFECYCLE_ENTERING_STANDBY),
            accepted: false,
            look_back_period: "DAYS_14",
        },
        MembershipCase {
            case: "a member parked in Standby",
            lifecycle_state: Some(autoscaling::state::LIFECYCLE_STANDBY),
            accepted: false,
            look_back_period: "DAYS_32",
        },
        MembershipCase {
            case: "a member being terminated",
            lifecycle_state: Some(autoscaling::state::LIFECYCLE_TERMINATING),
            accepted: true,
            look_back_period: "DAYS_93",
        },
        MembershipCase {
            case: "a member being detached",
            lifecycle_state: Some(autoscaling::state::LIFECYCLE_DETACHING),
            accepted: true,
            look_back_period: "DAYS_32",
        },
        MembershipCase {
            case: "a member already detached",
            lifecycle_state: Some(autoscaling::state::LIFECYCLE_DETACHED),
            accepted: true,
            look_back_period: "DAYS_14",
        },
        MembershipCase {
            case: "an instance no group holds",
            lifecycle_state: None,
            accepted: true,
            look_back_period: "DAYS_93",
        },
    ]
}

/// A resource-level preference is created for an instance exactly when no Auto Scaling group
/// holds it, and a refused request stores nothing: the instance keeps the documented default.
#[tokio::test]
async fn a_resource_level_instance_preference_is_created_only_for_a_standalone_instance() {
    let first_group = analysed_auto_scaling_group_inventory()
        .into_iter()
        .next()
        .expect("the harness registers at least one Auto Scaling group");
    let member = first_group.members[0];

    for row in membership_cases() {
        // A fresh emulator per row: what is asserted is this row's write, not the last.
        let (router, engine) = emulator_with_engine();
        opt_in(&router).await;

        let instance_id = match row.lifecycle_state {
            Some(lifecycle_state) => {
                hold_member_as(&engine, first_group.name, member, lifecycle_state);
                member
            }
            None => STANDALONE_INSTANCE,
        };
        let arn = instance_arn(instance_id);
        let scope = json!({"name": SCOPE_RESOURCE_ARN, "value": arn});

        let (status, body) = call(
            &router,
            "PutRecommendationPreferences",
            json!({
                "resourceType": RESOURCE_TYPE_EC2_INSTANCE,
                "scope": scope.clone(),
                "lookBackPeriod": row.look_back_period,
            }),
        )
        .await;

        let read = get_preferences(&router, RESOURCE_TYPE_EC2_INSTANCE, None).await;
        let details = read["recommendationPreferencesDetails"]
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected a list of preference details, got {read}",
                    row.case
                )
            })
            .clone();
        let effective = effective_for(&router, &arn).await;

        if row.accepted {
            assert_eq!(
                status, 200,
                "case {:?}: no group holds this instance, so the preference is created, got \
                 {status}: {body}",
                row.case
            );
            assert_eq!(
                details.len(),
                1,
                "case {:?}: expected the written record to be stored, got {read}",
                row.case
            );
            assert_eq!(
                details[0]["scope"],
                scope,
                "case {:?}: expected the record at the scope it was written at, got {read}",
                row.case
            );
            assert_eq!(
                effective["lookBackPeriod"],
                json!(row.look_back_period),
                "case {:?}: expected the written lookBackPeriod in force, got {effective}",
                row.case
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {:?}: a group holds this instance, so the preference is refused, got {status}: \
             {body}",
            row.case
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterValueException",
            "case {:?}: expected InvalidParameterValueException, got {body}",
            row.case
        );
        assert_eq!(
            body["message"],
            json!(INSTANCE_IN_AUTO_SCALING_GROUP_SCOPE_MESSAGE),
            "case {:?}: expected the service's sentence for the condition, got {body}",
            row.case
        );
        assert!(
            details.is_empty(),
            "case {:?}: a refused request must store nothing, got {read}",
            row.case
        );
        assert_eq!(
            effective["lookBackPeriod"],
            json!(DEFAULT_LOOK_BACK_PERIOD),
            "case {:?}: the instance must keep the documented default, got {effective}",
            row.case
        );
    }
}

/// The rule holds for EVERY group of the account's inventory and for every instance each of
/// them holds — while the group's own resource-level preference, the one the same note says
/// configures "all instances that are part of the specified Auto Scaling group", is still
/// created.
#[tokio::test]
async fn every_group_members_preference_is_refused_while_the_groups_own_is_created() {
    let (router, _engine) = emulator_with_engine();
    opt_in(&router).await;

    for group in analysed_auto_scaling_group_inventory() {
        for &member in group.members {
            let arn = instance_arn(member);
            let (status, body) = call(
                &router,
                "PutRecommendationPreferences",
                json!({
                    "resourceType": RESOURCE_TYPE_EC2_INSTANCE,
                    "scope": {"name": SCOPE_RESOURCE_ARN, "value": arn},
                    "enhancedInfrastructureMetrics": "Active",
                }),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {member:?} of {:?}: expected a refusal, got {status}: {body}",
                group.name
            );
            assert_eq!(
                body["message"],
                json!(INSTANCE_IN_AUTO_SCALING_GROUP_SCOPE_MESSAGE),
                "case {member:?} of {:?}: expected the service's sentence for the condition, got \
                 {body}",
                group.name
            );
        }

        // The group's own preference, at the scope the note writes one at.
        let group_arn = auto_scaling_group_arn(group.name);
        let (status, body) = call(
            &router,
            "PutRecommendationPreferences",
            json!({
                "resourceType": RESOURCE_TYPE_AUTO_SCALING_GROUP,
                "scope": {"name": SCOPE_RESOURCE_ARN, "value": group_arn},
                "lookBackPeriod": "DAYS_93",
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: a group's own resource-level preference is created, got {status}: {body}",
            group.name
        );
        let effective = effective_for(&router, &group_arn).await;
        assert_eq!(
            effective["lookBackPeriod"],
            json!("DAYS_93"),
            "case {:?}: expected the group's written lookBackPeriod in force, got {effective}",
            group.name
        );
    }

    // No member's refusal stored anything: the only instance-level records are none at all.
    let read = get_preferences(&router, RESOURCE_TYPE_EC2_INSTANCE, None).await;
    assert_eq!(
        read["recommendationPreferencesDetails"],
        json!([]),
        "a refused request must store nothing, got {read}"
    );
}

/// Put the group's record of one member into `lifecycle_state`, in the store that OWNS the
/// group: which instances a group holds, and in which state, is Amazon EC2 Auto Scaling's own
/// record rather than anything Compute Optimizer keeps.
fn hold_member_as(
    engine: &Arc<engine::InMemoryEngine>,
    group_name: &str,
    instance_id: &str,
    lifecycle_state: &str,
) {
    let state = autoscaling::state::service_state(&**engine)
        .expect("the in-memory engine carries the account's Auto Scaling store");
    let mut store = state.lock();
    let group = store
        .groups
        .get_mut(group_name)
        .expect("the harness registered this group");
    let member = group
        .instances
        .iter_mut()
        .find(|member| member.instance_id == instance_id)
        .expect("the harness put this instance in the group");
    member.lifecycle_state = lifecycle_state.to_string();
}
