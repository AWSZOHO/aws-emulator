// SPDX-License-Identifier: CC0-1.0

//! Which INSTANCE-SELECTION member a deployment group reports, driven over the
//! wire through the same front door a client uses (the harness in
//! [`crate::codedeploy_lifecycle`]).
//!
//! The rule every case here checks: a group states the instances it deploys to in
//! one of two forms per fleet — a flat tag-FILTER list or a grouped TAG SET — and
//! a read reports the form the group HOLDS. A filter list it holds is reported as
//! that list, the empty list included; a group whose fleet is selected by a tag
//! set holds no filter list for that fleet at all, so the filter member is ABSENT
//! from the read rather than reported as an empty list.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::Emulator;

/// The service role every group here is created with.
const ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// One EC2 tag filter, as `EC2TagFilter` carries it (`Key`, `Value`, `Type`).
fn ec2_filter(key: &str) -> Value {
    json!({"Key": key, "Value": "on", "Type": "KEY_AND_VALUE"})
}

/// An `ec2TagSet` naming one group of one filter.
fn ec2_tag_set(key: &str) -> Value {
    json!({"ec2TagSetList": [[ec2_filter(key)]]})
}

/// An `onPremisesTagSet` naming one group of one filter.
fn on_premises_tag_set(key: &str) -> Value {
    json!({"onPremisesTagSetList": [[ec2_filter(key)]]})
}

/// Create `application` and a deployment group of it carrying `extra`, and answer
/// the group's name.
async fn seed(emulator: &Emulator, application: &str, extra: &Value) -> String {
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": "Server"}),
        )
        .await;
    let group = format!("{application}-dg");
    let mut request = json!({
        "applicationName": application,
        "deploymentGroupName": group,
        "serviceRoleArn": ROLE,
    });
    for (member, value) in extra.as_object().into_iter().flatten() {
        request[member] = value.clone();
    }
    emulator.ok("CreateDeploymentGroup", request).await;
    group
}

/// The `deploymentGroupInfo` `GetDeploymentGroup` answers for `group`.
async fn read_group(emulator: &Emulator, application: &str, group: &str) -> Value {
    emulator
        .ok(
            "GetDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await["deploymentGroupInfo"]
        .clone()
}

/// One row: the case name, the members the group is created with, the members an
/// update then names (`None` for no update at all), and what the read reports for
/// `ec2TagFilters` and `onPremisesInstanceTagFilters` — `Value::Null` standing for
/// a member the response does not carry.
type SelectionCase<'a> = (&'a str, Value, Option<Value>, Value, Value);

/// RULE: a read reports the instance-selection form the group holds — a
/// tag-filter list as the list it holds, the empty list included, and no filter
/// member at all for a fleet the group selects by a tag set.
///
/// Rows differ along what the rule generalises over: which fleet (EC2,
/// on-premises) the selection is for, which form it takes, how many filters the
/// list carries, whether the form was set at create time or by an update, and
/// which form replaced which.
#[tokio::test]
async fn a_group_reports_the_selection_form_it_holds() {
    let emulator = Emulator::new();
    let cases: &[SelectionCase<'_>] = &[
        (
            "neither form named",
            json!({}),
            None,
            json!([]),
            json!([]),
        ),
        (
            "one EC2 filter",
            json!({"ec2TagFilters": [ec2_filter("stage")]}),
            None,
            json!([ec2_filter("stage")]),
            json!([]),
        ),
        (
            "two EC2 filters",
            json!({"ec2TagFilters": [ec2_filter("stage"), ec2_filter("tier")]}),
            None,
            json!([ec2_filter("stage"), ec2_filter("tier")]),
            json!([]),
        ),
        (
            "an EC2 tag set at create time",
            json!({"ec2TagSet": ec2_tag_set("stage")}),
            None,
            Value::Null,
            json!([]),
        ),
        (
            "an on-premises tag set at create time",
            json!({"onPremisesTagSet": on_premises_tag_set("rack")}),
            None,
            json!([]),
            Value::Null,
        ),
        (
            "a tag set for each fleet",
            json!({
                "ec2TagSet": ec2_tag_set("stage"),
                "onPremisesTagSet": on_premises_tag_set("rack"),
            }),
            None,
            Value::Null,
            Value::Null,
        ),
        (
            "an update replacing the EC2 filters with a tag set",
            json!({"ec2TagFilters": [ec2_filter("stage")]}),
            Some(json!({"ec2TagSet": ec2_tag_set("cohort")})),
            Value::Null,
            json!([]),
        ),
        (
            "an update replacing the on-premises filters with a tag set",
            json!({"onPremisesInstanceTagFilters": [ec2_filter("rack")]}),
            Some(json!({"onPremisesTagSet": on_premises_tag_set("cohort")})),
            json!([]),
            Value::Null,
        ),
        (
            "an update replacing a tag set with filters",
            json!({"ec2TagSet": ec2_tag_set("stage")}),
            Some(json!({"ec2TagFilters": [ec2_filter("cohort")]})),
            json!([ec2_filter("cohort")]),
            json!([]),
        ),
        (
            "an update clearing the filters of a group that has no tag set",
            json!({"ec2TagFilters": [ec2_filter("stage")]}),
            Some(json!({"ec2TagFilters": []})),
            json!([]),
            json!([]),
        ),
    ];

    for (index, (case, created, updated, ec2, on_premises)) in cases.iter().enumerate() {
        let application = format!("selection-form-{index:02}");
        let group = seed(&emulator, &application, created).await;
        if let Some(patch) = updated {
            let mut request = json!({
                "applicationName": application,
                "currentDeploymentGroupName": group,
            });
            for (member, value) in patch.as_object().into_iter().flatten() {
                request[member] = value.clone();
            }
            emulator.ok("UpdateDeploymentGroup", request).await;
        }

        let info = read_group(&emulator, &application, &group).await;
        assert_eq!(
            info["ec2TagFilters"], *ec2,
            "case {case:?}: expected ec2TagFilters {ec2:?}, got {:?}",
            info["ec2TagFilters"]
        );
        assert_eq!(
            info["onPremisesInstanceTagFilters"], *on_premises,
            "case {case:?}: expected onPremisesInstanceTagFilters {on_premises:?}, got {:?}",
            info["onPremisesInstanceTagFilters"]
        );
        // A member the response does not carry is absent from the body itself,
        // not sent as JSON null.
        for (member, expected) in [
            ("ec2TagFilters", ec2),
            ("onPremisesInstanceTagFilters", on_premises),
        ] {
            assert_eq!(
                info.get(member).is_none(),
                expected.is_null(),
                "case {case:?}: expected {member} {}, got {info:?}",
                if expected.is_null() {
                    "to be omitted"
                } else {
                    "to be present"
                }
            );
        }
    }
}

/// RULE: the selection form a group holds is the same whichever reader answers
/// it, so the batch reader reports exactly what the single-group reader does.
#[tokio::test]
async fn every_reader_reports_the_same_selection_form() {
    let emulator = Emulator::new();
    let application = "selection-form-readers";
    let group = seed(
        &emulator,
        application,
        &json!({"ec2TagSet": ec2_tag_set("stage")}),
    )
    .await;

    let read = read_group(&emulator, application, &group).await;
    let batched = emulator
        .ok(
            "BatchGetDeploymentGroups",
            json!({"applicationName": application, "deploymentGroupNames": [group]}),
        )
        .await["deploymentGroupsInfo"][0]
        .clone();

    assert_eq!(
        batched, read,
        "case {group:?}: expected the batch reader to report the single reader's record {read:?}, \
         got {batched:?}"
    );
}
