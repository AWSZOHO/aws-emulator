// SPDX-License-Identifier: CC0-1.0

//! What an enumerated type's value set is, and the order a refusal LISTS it in.
//!
//! Two rules, both about the TYPE rather than about any one operation or member:
//!
//! 1. The values a member admits are the values its enumerated type admits on the
//!    wire — which, for one type of this service, is wider than the model snapshot
//!    declares, so the snapshot is restated by this crate's overlay model
//!    (`smithy-model/LOCAL-ADDITIONS.md`). A request naming an admitted value is
//!    SERVED; a request naming a value outside the type is refused.
//! 2. A refusal of a value outside an enumerated type lists that type's whole value
//!    set, in the order THIS SERVICE lists it
//!    (`crate::service::stated_enum_value_sets`), which is neither the order the
//!    model declares the values in nor a sort of them. The order belongs to the
//!    type, so every member targeting it — in any operation — lists one order.
//!
//! The table below is therefore keyed on the enumerated TYPE, one row per type this
//! service publishes an order for, with a second row for one type at another member
//! so that "every member targeting it" is driven rather than assumed. The sentence
//! each row expects is written out in full here rather than read from the crate, so
//! a set or an order that drifts fails.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::ops::types::ADMITTED_SCHEDULED_ACTION_TYPES;

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_db_revision_patch_revision::shapes_of;
use crate::cluster_lifecycle::{all_text, Emulator};

/// `com.amazonaws.redshift#ScheduledActionTypeValues` as Amazon Redshift LISTS it.
const STATED_SCHEDULED_ACTION_TYPE_SET: &str = "PauseCluster, RestoreFromClusterSnapshot, \
                                                ResizeCluster, ResumeCluster, DeleteCluster, \
                                                ModifyClusterParameterGroup, CreateCluster";

/// `com.amazonaws.redshift#ActionType` as Amazon Redshift LISTS it.
const STATED_ACTION_TYPE_SET: &str = "resize-cluster, restore-cluster, recommend-node-config";

/// `com.amazonaws.redshift#DataShareStatusForProducer` as Amazon Redshift LISTS it.
const STATED_PRODUCER_DATA_SHARE_STATUS_SET: &str =
    "ACTIVE, PENDING_AUTHORIZATION, AUTHORIZED, DEAUTHORIZED, REJECTED";

/// `com.amazonaws.redshift#UsageLimitBreachAction` as Amazon Redshift LISTS it.
const STATED_BREACH_ACTION_SET: &str = "log, disable, emit-metric";

/// One row of the value-set table: the enumerated type it is about, a request that
/// carries a value outside it, where that value sits in the request, and the set the
/// clause must list.
struct ValueSetCase {
    /// The enumerated type, and which member carried the value.
    case: &'static str,
    action: &'static str,
    params: &'static [(&'static str, &'static str)],
    /// The member path the clause names, as the request bound it.
    member_path: &'static str,
    /// The value the request carried, echoed back by the clause.
    rejected: &'static str,
    /// The type's whole value set, in the order this service lists it.
    value_set: &'static str,
}

/// Every enumerated type this service publishes an order for, driven at a member
/// that carries one.
///
/// The rows differ along the TYPE — a type whose set the overlay widens, two whose
/// values are hyphenated lower case, one upper-case and underscored — and the last
/// two rows are ONE type at two different operations' members, which is what makes
/// the order a property of the type rather than of the clause that happens to list
/// it.
const VALUE_SET_CASES: &[ValueSetCase] = &[
    ValueSetCase {
        case: "ScheduledActionTypeValues at DescribeScheduledActions.TargetActionType",
        action: "DescribeScheduledActions",
        params: &[("TargetActionType", "StopCluster")],
        member_path: "targetActionType",
        rejected: "StopCluster",
        value_set: STATED_SCHEDULED_ACTION_TYPE_SET,
    },
    ValueSetCase {
        case: "ActionType at DescribeNodeConfigurationOptions.ActionType",
        action: "DescribeNodeConfigurationOptions",
        params: &[("ActionType", "resize-clusters")],
        member_path: "actionType",
        rejected: "resize-clusters",
        value_set: STATED_ACTION_TYPE_SET,
    },
    ValueSetCase {
        case: "DataShareStatusForProducer at DescribeDataSharesForProducer.Status",
        action: "DescribeDataSharesForProducer",
        params: &[("Status", "ACTIVATED")],
        member_path: "status",
        rejected: "ACTIVATED",
        value_set: STATED_PRODUCER_DATA_SHARE_STATUS_SET,
    },
    ValueSetCase {
        case: "UsageLimitBreachAction at ModifyUsageLimit.BreachAction",
        action: "ModifyUsageLimit",
        params: &[
            ("UsageLimitId", "0123abcd-ef45-6789-abcd-ef0123456789"),
            ("BreachAction", "suspend"),
        ],
        member_path: "breachAction",
        rejected: "suspend",
        value_set: STATED_BREACH_ACTION_SET,
    },
    ValueSetCase {
        case: "UsageLimitBreachAction at CreateUsageLimit.BreachAction",
        action: "CreateUsageLimit",
        params: &[
            ("ClusterIdentifier", "value-set-cluster"),
            ("FeatureType", "spectrum"),
            ("LimitType", "data-scanned"),
            ("Amount", "1024"),
            ("BreachAction", "halt"),
        ],
        member_path: "breachAction",
        rejected: "halt",
        value_set: STATED_BREACH_ACTION_SET,
    },
];

/// A value outside an enumerated type is refused with the validation envelope, and
/// the clause lists that type's whole set in the order this service states it.
#[tokio::test]
async fn an_enum_refusal_lists_the_published_value_set_in_the_order_the_service_states_it() {
    let emulator = Emulator::new();

    for ValueSetCase {
        case,
        action,
        params,
        member_path,
        rejected,
        value_set,
    } in VALUE_SET_CASES
    {
        let answer = emulator.call(action, params).await;
        assert_eq!(
            (answer.status, answer.error_code().as_deref()),
            (400, Some("ValidationError")),
            "case {case:?}: expected 400 / ValidationError, got {} / {:?} with body {}",
            answer.status,
            answer.error_code(),
            answer.body
        );
        let expected = format!(
            "1 validation error detected: Value '{rejected}' at '{member_path}' failed to satisfy \
             constraint: Member must satisfy enum value set: [{value_set}]"
        );
        assert_eq!(
            answer.text("Message").as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the message {expected:?}, got {:?} with body {}",
            answer.text("Message"),
            answer.body
        );
    }
}

/// The set a clause lists belongs to the TYPE, so it does not depend on the value
/// that missed it: the same set comes back whatever the rejected value looks like.
#[tokio::test]
async fn the_listed_set_does_not_depend_on_the_value_that_missed_it() {
    let emulator = Emulator::new();

    // Rows differ along the rejected VALUE — a near-miss of an admitted value, one
    // differing only in case, one in another of this type's spellings, a value
    // belonging to another domain of this service, and one carrying a space.
    for (case, supplied) in [
        ("a near-miss of an admitted value", "ResizeClusters"),
        ("an admitted value in capitals", "PAUSECLUSTER"),
        ("an admitted value hyphenated", "Resume-Cluster"),
        ("a value of another domain of this service", "resize-cluster"),
        ("an admitted value with a trailing space", "CreateCluster "),
    ] {
        let answer = emulator
            .call("DescribeScheduledActions", &[("TargetActionType", supplied)])
            .await;
        assert_eq!(
            (answer.status, answer.error_code().as_deref()),
            (400, Some("ValidationError")),
            "case {case:?}: expected 400 / ValidationError, got {} / {:?} with body {}",
            answer.status,
            answer.error_code(),
            answer.body
        );
        let expected = format!(
            "1 validation error detected: Value '{supplied}' at 'targetActionType' failed to \
             satisfy constraint: Member must satisfy enum value set: \
             [{STATED_SCHEDULED_ACTION_TYPE_SET}]"
        );
        assert_eq!(
            answer.text("Message").as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the message {expected:?}, got {:?} with body {}",
            answer.text("Message"),
            answer.body
        );
    }
}

/// A role ARN a scheduled action assumes; an IAM role is another service's
/// resource, so the value is only carried.
const SCHEDULER_ROLE: &str = "arn:aws:iam::123456789012:role/RedshiftScheduler";

/// A cron expression of the format `ScheduledAction$Schedule` documents.
const WEEKLY_CRON: &str = "cron(0 10 ? * MON *)";

/// Every value `ScheduledActionTypeValues` admits is SERVED by
/// `DescribeScheduledActions`, narrowing the list to the actions of that type —
/// which is an empty page for a type no stored action triggers, not a refusal.
#[tokio::test]
async fn every_admitted_scheduled_action_type_filters_rather_than_refuses() {
    let emulator = Emulator::new();
    let cluster = "value-set-scheduler";
    let created_cluster = emulator.create_minimal(cluster).await;
    assert_eq!(
        created_cluster.status, 200,
        "case seed cluster: expected 200, got {} with body {}",
        created_cluster.status, created_cluster.body
    );
    emulator
        .poll_until(
            "seed cluster",
            "DescribeClusters",
            &[("ClusterIdentifier", cluster)],
            |answer| answer.text("ClusterStatus").as_deref() == Some(state::STATUS_AVAILABLE),
        )
        .await;

    // One stored action, whose target action triggers `PauseCluster`.
    let action_name = "value-set-pause";
    let created = emulator
        .call(
            "CreateScheduledAction",
            &[
                ("ScheduledActionName", action_name),
                ("Schedule", WEEKLY_CRON),
                ("IamRole", SCHEDULER_ROLE),
                ("TargetAction.PauseCluster.ClusterIdentifier", cluster),
            ],
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case seed scheduled action: expected 200, got {} with body {}",
        created.status, created.body
    );

    for admitted in ADMITTED_SCHEDULED_ACTION_TYPES {
        let answer = emulator
            .call(
                "DescribeScheduledActions",
                &[("TargetActionType", admitted)],
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {admitted:?}: an admitted type must be served, got {} with body {}",
            answer.status, answer.body
        );
        // Only the stored action's own type selects it; every other admitted type
        // selects nothing, and says so with an empty page.
        let expected: Vec<String> = if *admitted == "PauseCluster" {
            vec![action_name.to_string()]
        } else {
            Vec::new()
        };
        assert_eq!(
            all_text(&answer.body, "ScheduledActionName"),
            expected,
            "case {admitted:?}: expected the actions {expected:?}, got body {}",
            answer.body
        );
    }
}

/// The overlay restates the snapshot's `DescribeScheduledActionsMessage` exactly,
/// and widens exactly the one enumerated type whose wire value set is wider than
/// the snapshot declares.
///
/// This is the guard on the overlay (see `smithy-model/LOCAL-ADDITIONS.md`): a
/// snapshot refreshed with those values, with a member the overlay does not
/// restate, or with a changed target, fails here — and the local declaration
/// should then give way to the modelled shape.
#[test]
fn the_overlay_restates_the_snapshots_describe_scheduled_actions_message() {
    let snapshot =
        shapes_of("smithy-model/com-amazonaws-redshift-redshiftserviceversion20121201.json");
    let overlay = shapes_of("smithy-model/local-additions.json");

    let members_of = |shapes: &serde_json::Map<String, serde_json::Value>| {
        shapes["com.amazonaws.redshift#DescribeScheduledActionsMessage"]["members"]
            .as_object()
            .expect("DescribeScheduledActionsMessage declares members")
            .clone()
    };
    let snapshot_members = members_of(&snapshot);
    let overlay_members = members_of(&overlay);

    // Every member the snapshot declares is restated, at the SAME target: the
    // overlay generates the one input type this request is read into, so a member
    // it dropped would leave the request a member short.
    for (name, declared) in &snapshot_members {
        let restated = overlay_members.get(name).unwrap_or_else(|| {
            panic!("case {name}: the overlay must restate every member the snapshot declares")
        });
        assert_eq!(
            restated["target"], declared["target"],
            "case {name}: expected the overlay to target the shape the snapshot targets, got \
             {:?} against {:?}",
            restated["target"], declared["target"]
        );
    }

    // And it adds none.
    let added: Vec<&String> = overlay_members
        .keys()
        .filter(|name| !snapshot_members.contains_key(*name))
        .collect();
    assert!(
        added.is_empty(),
        "case the overlay's own members: the overlay restates this shape to widen a value set, \
         not to add a member, got {added:?}"
    );

    // The one difference is the value set of the type `TargetActionType` targets:
    // the snapshot's values are all admitted, four more beside them, and the
    // catalogue the crate validates against is exactly the overlay's declaration.
    let values_of = |shapes: &serde_json::Map<String, serde_json::Value>| -> Vec<String> {
        shapes["com.amazonaws.redshift#ScheduledActionTypeValues"]["members"]
            .as_object()
            .expect("ScheduledActionTypeValues declares members")
            .values()
            .map(|member| {
                member["traits"]["smithy.api#enumValue"]
                    .as_str()
                    .expect("an enum member declares its wire value")
                    .to_string()
            })
            .collect()
    };
    let snapshot_values = values_of(&snapshot);
    let overlay_values = values_of(&overlay);
    // As SETS: the declaration order is the model file's, while the order a refusal
    // lists the set in is the service's own and is pinned by the tables above.
    let sorted = |values: &[String]| {
        let mut sorted: Vec<String> = values.to_vec();
        sorted.sort();
        sorted
    };
    assert_eq!(
        sorted(&overlay_values),
        sorted(
            &ADMITTED_SCHEDULED_ACTION_TYPES
                .iter()
                .map(|value| (*value).to_string())
                .collect::<Vec<String>>()
        ),
        "case the admitted catalogue: expected the overlay's own declaration, got \
         {overlay_values:?}"
    );
    for value in &snapshot_values {
        assert!(
            overlay_values.contains(value),
            "case {value:?}: a value the snapshot declares must stay admitted, got \
             {overlay_values:?}"
        );
    }
    let widened: Vec<&String> = overlay_values
        .iter()
        .filter(|value| !snapshot_values.contains(value))
        .collect();
    assert_eq!(
        widened.len(),
        4,
        "case the widened values: expected the four the service admits beyond the snapshot, got \
         {widened:?}"
    );
}
