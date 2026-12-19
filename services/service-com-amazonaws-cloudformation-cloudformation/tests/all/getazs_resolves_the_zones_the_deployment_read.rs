// SPDX-License-Identifier: CC0-1.0

//! What `Fn::GetAZs` resolves to for ONE deployment, and what a selection out of that list
//! answers.
//!
//! The rule under test: **the Availability Zones `Fn::GetAZs` lists for a deployment are the
//! zones of its Region the ACCOUNT holds a default subnet in — the set the deployment read
//! where it ran (`crate::state::availability_zones`) — and the zones the Region PUBLISHES only
//! where it read none at all.** An `Fn::Select` is then judged against the list it really has:
//! an index no zone of that list stands at selects nothing, so the deployment cannot be carried
//! out and reports CloudFormation's own template error for it.
//!
//! The account's own default subnets belong to Amazon EC2, so the END-TO-END rule — a zone
//! whose default subnet is deleted leaving the list, and a stack rolling back when a selection
//! reads past it — is driven through both services in
//! `core/router/tests/all/cloudformation_getazs_tracks_the_default_subnet_set.rs`. This suite
//! holds the EVALUATION itself to the rule, over tables whose rows differ in what the
//! deployment read (a set of its own, a shorter one, nothing at all) and in where the index of
//! a selection falls in it.

use std::collections::BTreeMap;

use service_com_amazonaws_cloudformation_cloudformation::state::stack_outputs;
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    self, Budget, Scope, StackScope, Template,
};
use service_com_amazonaws_cloudformation_cloudformation::state::StoredResource;

/// The stack the rows are evaluated for.
const REGION: &str = "us-east-1";
const STACK_NAME: &str = "zones-stack";
const STACK_ID: &str = "arn:aws:cloudformation:us-east-1:000000000000:stack/zones-stack/0000";

/// The zones the Region PUBLISHES, read off the one table this tree keeps them in
/// (`service_common::aws_availability_zones`) — the same table Amazon EC2's
/// `DescribeAvailabilityZones` answers from, and so the set a deployment that read none of the
/// account's own subnets falls back to.
fn published() -> Vec<String> {
    ::service_common::aws_availability_zones::availability_zones(REGION)
}

/// Everything one evaluation needs beside the template: the tables a scope borrows.
#[derive(Default)]
struct Tables {
    parameters: BTreeMap<String, String>,
    parameter_types: BTreeMap<String, String>,
    resources: BTreeMap<String, StoredResource>,
    imports: BTreeMap<String, String>,
    stack_outputs: stack_outputs::Values,
}

/// The scope `StoredStack::deploy_template` builds, with `zones` as the set this deployment
/// read — `None` for a deployment that read none.
fn scope<'a>(
    declared: &'a Template,
    tables: &'a Tables,
    zones: Option<&'a [String]>,
) -> Scope<'a> {
    Scope {
        stack: StackScope {
            region: REGION,
            stack_name: STACK_NAME,
            stack_id: STACK_ID,
            notification_arns: &[],
        },
        parameters: &tables.parameters,
        parameter_types: &tables.parameter_types,
        resources: &tables.resources,
        mappings: &declared.mappings,
        conditions: &declared.conditions,
        imports: &tables.imports,
        stack_outputs: &tables.stack_outputs,
        availability_zones: zones,
    }
}

/// The tables `body` puts in force.
fn tables(declared: &Template) -> Tables {
    Tables {
        parameters: declared.parameter_defaults(),
        parameter_types: declared.parameter_types(),
        ..Tables::default()
    }
}

/// Evaluate `body`'s outputs the way a deployment that read `zones` does.
fn outputs(body: &str, zones: Option<&[String]>) -> BTreeMap<String, Option<String>> {
    let declared = template::parse(body).expect("the template body is readable");
    let tables = tables(&declared);
    let mut budget = Budget::new();
    template::evaluate_outputs(&declared, &scope(&declared, &tables, zones), &mut budget)
        .into_iter()
        .map(|output| (output.key, output.value))
        .collect()
}

/// The deployment's own verdict on `body`'s selections, for a deployment that read `zones`: the
/// index of the first one that reads past the end of the list it selects from.
fn zone_selection_failure(body: &str, zones: &[String]) -> Option<usize> {
    let declared = template::parse(body).expect("the template body is readable");
    let tables = tables(&declared);
    let mut budget = Budget::new();
    template::zone_selection_failure(
        &declared,
        &scope(&declared, &tables, Some(zones)),
        &mut budget,
    )
}

/// The template whose one output joins the whole list the function answers.
const JOINING: &str = r#"{
  "Resources": {"Vpc": {"Type": "AWS::EC2::VPC", "Properties": {"CidrBlock": "10.0.0.0/16"}}},
  "Outputs": {"Zones": {"Value": {"Fn::Join": [",", {"Fn::GetAZs": ""}]}}}
}"#;

/// The zone set the selection rows are evaluated against.
fn read_zones() -> Vec<String> {
    vec![
        "us-east-1a".to_string(),
        "us-east-1b".to_string(),
        "us-east-1c".to_string(),
    ]
}

/// RULE: the list is the one the deployment READ, and the Region's published zones only where
/// it read none.
#[test]
fn fn_getazs_lists_the_zones_the_deployment_read() {
    // The rows differ along what the deployment read: a set of its own, a shorter one, and no
    // reading at all — a deployment that established no set of the account's own, which the
    // zones the Region publishes answer for.
    let rows: &[(&str, Option<Vec<String>>)] = &[
        ("the zones the deployment read", Some(read_zones())),
        (
            "a shorter set, one zone having been withdrawn",
            Some(vec!["us-east-1a".to_string(), "us-east-1f".to_string()]),
        ),
        ("a deployment that read none", None),
    ];
    for (case, read) in rows {
        let expected = match read {
            Some(zones) => zones.join(","),
            None => published().join(","),
        };
        let reported = outputs(JOINING, read.as_deref());
        assert_eq!(
            reported.get("Zones").cloned().flatten(),
            Some(expected.clone()),
            "case {case:?}: expected the output to carry {expected:?}, got {:?}",
            reported.get("Zones")
        );
    }
}

/// The template of one selection row: an output reading the zone at `index`.
fn selecting(index: usize) -> String {
    format!(
        r#"{{
  "Resources": {{"Vpc": {{"Type": "AWS::EC2::VPC", "Properties": {{"CidrBlock": "10.0.0.0/16"}}}}}},
  "Outputs": {{"Zone": {{"Value": {{"Fn::Select": [{index}, {{"Fn::GetAZs": ""}}]}}}}}}
}}"#
    )
}

/// RULE: a selection is judged against the list the deployment really has — an index inside it
/// selects that zone, and one past its end selects nothing, which is a template error the
/// deployment reports rather than an output left blank.
#[test]
fn a_selection_is_judged_against_the_list_the_deployment_read() {
    let read = read_zones();
    // The rows differ along where the index falls in that list: its first element, its last, one
    // past its end, and far past it.
    let rows: &[(&str, usize, bool)] = &[
        ("the first zone of the list", 0, true),
        ("the last zone of the list", 2, true),
        ("one index past its end", 3, false),
        ("far past its end", 11, false),
    ];
    for (case, index, selects) in rows {
        let body = selecting(*index);
        let reported = outputs(&body, Some(&read));
        let expected = selects.then(|| read.get(*index).cloned()).flatten();
        assert_eq!(
            reported.get("Zone").cloned().flatten(),
            expected,
            "case {case:?}: expected the output to carry {expected:?}, got {:?}",
            reported.get("Zone")
        );
        let failure = zone_selection_failure(&body, &read);
        let expected_failure = (!selects).then_some(*index);
        assert_eq!(
            failure, expected_failure,
            "case {case:?}: expected the deployment's verdict to be {expected_failure:?}, got \
             {failure:?}"
        );
    }
}

/// RULE: a selection over a list that is NOT the zone list is no part of that verdict — the
/// length of such a list is fixed by the submitted document and the request, which is where a
/// selection past its end is refused instead.
#[test]
fn a_selection_over_another_list_is_no_zone_failure() {
    let rows: &[(&str, &str, Option<&str>)] = &[
        (
            "a literal list, an index inside it",
            r#"{"Fn::Select": [1, ["first", "second"]]}"#,
            Some("second"),
        ),
        (
            "a split string, an index inside it",
            r#"{"Fn::Select": [2, {"Fn::Split": [",", "a,b,c"]}]}"#,
            Some("c"),
        ),
        (
            "a literal list, an index past its end",
            r#"{"Fn::Select": [5, ["first", "second"]]}"#,
            None,
        ),
    ];
    for (case, value, expected) in rows {
        let body = format!(
            r#"{{
  "Resources": {{"Vpc": {{"Type": "AWS::EC2::VPC", "Properties": {{"CidrBlock": "10.0.0.0/16"}}}}}},
  "Outputs": {{"Picked": {{"Value": {value}}}}}
}}"#
        );
        let read = read_zones();
        assert_eq!(
            zone_selection_failure(&body, &read),
            None,
            "case {case:?}: expected no zone-selection failure for a list the zones decide \
             nothing about"
        );
        let reported = outputs(&body, Some(&read));
        assert_eq!(
            reported.get("Picked").cloned().flatten().as_deref(),
            *expected,
            "case {case:?}: expected the output to carry {expected:?}, got {:?}",
            reported.get("Picked")
        );
    }
}
