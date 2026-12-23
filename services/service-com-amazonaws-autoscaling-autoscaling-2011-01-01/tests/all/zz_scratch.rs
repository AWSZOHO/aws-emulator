// SPDX-License-Identifier: CC0-1.0

//! The BOUNDS a `StartInstanceRefresh` request's preferences are held to.
//!
//! RULE under test: every bound `RefreshPreferences` carries is the model's own, so a value
//! outside one is refused with the constraint sentence the service answers a modelled range
//! with — `BakeTime` is `@range(min: 0, max: 172800)` and `CheckpointDelay` is
//! `@range(min: 0, max: 172800)`, while `MinHealthyPercentage` is `@range(min: 0, max: 100)`
//! and `MaxHealthyPercentage` `@range(min: 100, max: 200)`
//! (`smithy_query(query="shape",shape="RefreshPreferences")`). The refusal is HTTP 400 with
//! the error code `ValidationError` and the message
//! `1 validation error detected: Value '<value>' at '<member path>' failed to satisfy
//! constraint: Member must have value less than or equal to <max>` (or `greater than or equal
//! to <min>`), whose variable parts are the value the request sent, the member it sent it at
//! and the bound the model declares — and it is answered BEFORE anything the request names is
//! resolved, so a request naming a group that does not exist is refused for the bound just
//! the same.
//!
//! The rows span what the rule generalises over: WHICH bounded member carries the value, each
//! published bound of that member and one past it, and whether the group the request names
//! exists at all.

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{borrowed, emulator, p, query, seed_subnets, tag_value, xml_unescape};

/// The launch source the group here launches from.
const TEMPLATE: &str = "lt-preference-bounds";

/// The group every row that names an existing group asks a refresh of.
const GROUP: &str = "asg-preference-bounds";

/// A name no group of the account answers to, for the rows that prove the bound is weighed
/// before the group is resolved.
const ABSENT_GROUP: &str = "asg-preference-bounds-absent";

/// The published bounds of the two members these rows carry a value at, written out here and
/// NOT taken from the crate so a wrong bound in the implementation cannot make a row pass.
/// From the model's own `RefreshPreferences`
/// (`smithy_query(query="shape",shape="RefreshPreferences")`).
const BAKE_TIME_MAX: i64 = 172_800;
const CHECKPOINT_DELAY_MAX: i64 = 172_800;
const MIN_HEALTHY_MAX: i64 = 100;

/// One row of the table: the member the value is sent at, the value, the group the request
/// names, and the bound the refusal states when the value is outside it.
struct Row {
    case: &'static str,
    member: &'static str,
    /// The member path the refusal names, as the service spells it on the wire.
    path: &'static str,
    value: i64,
    group: &'static str,
    /// The maximum the value is weighed against, and `None` for a row inside the bound.
    refused_above: Option<i64>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a bake time one second above the maximum",
        member: "Preferences.BakeTime",
        path: "preferences.bakeTime",
        value: BAKE_TIME_MAX + 1,
        group: GROUP,
        refused_above: Some(BAKE_TIME_MAX),
    },
    Row {
        case: "a bake time far above the maximum",
        member: "Preferences.BakeTime",
        path: "preferences.bakeTime",
        value: BAKE_TIME_MAX * 7,
        group: GROUP,
        refused_above: Some(BAKE_TIME_MAX),
    },
    Row {
        case: "a bake time above the maximum, on a group the account does not hold",
        member: "Preferences.BakeTime",
        path: "preferences.bakeTime",
        value: BAKE_TIME_MAX + 1,
        group: ABSENT_GROUP,
        refused_above: Some(BAKE_TIME_MAX),
    },
    Row {
        case: "the bake time at the maximum, which the model admits",
        member: "Preferences.BakeTime",
        path: "preferences.bakeTime",
        value: BAKE_TIME_MAX,
        group: GROUP,
        refused_above: None,
    },
    Row {
        case: "a checkpoint delay above its own maximum",
        member: "Preferences.CheckpointDelay",
        path: "preferences.checkpointDelay",
        value: CHECKPOINT_DELAY_MAX + 1,
        group: GROUP,
        refused_above: Some(CHECKPOINT_DELAY_MAX),
    },
    Row {
        case: "a minimum healthy percentage above its own maximum",
        member: "Preferences.MinHealthyPercentage",
        path: "preferences.minHealthyPercentage",
        value: MIN_HEALTHY_MAX + 1,
        group: GROUP,
        refused_above: Some(MIN_HEALTHY_MAX),
    },
];

/// The sentence the service answers a value above a modelled maximum with, built from the
/// value the request sent, the member it sent it at and the maximum the model declares.
fn above_the_maximum_message(value: i64, path: &str, maximum: i64) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy constraint: \
         Member must have value less than or equal to {maximum}"
    )
}

/// One emulator with a group serving one instance, which every row asks a refresh of.
async fn fixture() -> MultiServiceRouter {
    let (router, engine) = emulator();
    crate::support::create_launch_template(&router, TEMPLATE).await;
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .id
        .clone();
    let params = vec![
        p("AutoScalingGroupName", GROUP),
        p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
        p("MinSize", "0"),
        p("MaxSize", "3"),
        p("DesiredCapacity", "1"),
        p("VPCZoneIdentifier", subnet),
    ];
    let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "the group {GROUP:?} must be created, got {status} with {body:?}"
    );
    router
}

/// RULE: a preference outside the bound its member declares is refused with the constraint
/// sentence, whatever the request names, and one inside it is served.
#[tokio::test]
async fn a_preference_outside_its_modelled_bound_is_refused() {
    let router = fixture().await;
    for row in ROWS {
        let case = row.case;
        let value = row.value.to_string();
        let (status, body) = query(
            &router,
            "StartInstanceRefresh",
            &[
                ("AutoScalingGroupName", row.group),
                (row.member, value.as_str()),
            ],
        )
        .await;
        match row.refused_above {
            Some(maximum) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: a value outside the bound is refused, got {status} with \
                     {body:?}"
                );
                let code = xml_unescape(&tag_value(&body, "Code"));
                assert_eq!(
                    code, "ValidationError",
                    "case {case:?}: the refusal carries the service's client refusal code, got \
                     {code:?} in {body:?}"
                );
                let message = xml_unescape(&tag_value(&body, "Message"));
                assert_eq!(
                    message,
                    above_the_maximum_message(row.value, row.path, maximum),
                    "case {case:?}: the refusal states the value, the member and the bound, got \
                     {message:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a value the model admits is served, got {status} with \
                     {body:?}"
                );
                let id = xml_unescape(&tag_value(&body, "InstanceRefreshId"));
                assert!(
                    !id.is_empty(),
                    "case {case:?}: the served refresh answers the id it is tracked by, got \
                     {body:?}"
                );
                // The refresh this row started is cancelled again, so the next row asks a
                // group with no refresh of its own in progress.
                let (status, body) = query(
                    &router,
                    "CancelInstanceRefresh",
                    &[("AutoScalingGroupName", row.group)],
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: the refresh it started is cancellable, got {status} with \
                     {body:?}"
                );
            }
        }
    }
}
