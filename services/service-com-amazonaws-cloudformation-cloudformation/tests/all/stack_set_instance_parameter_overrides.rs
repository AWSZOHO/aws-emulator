// SPDX-License-Identifier: CC0-1.0

//! What a stack set's OWN configuration change does to each instance's `ParameterOverrides`,
//! end to end over the awsQuery wire.
//!
//! The rule every case here holds the service to: **a stack instance's `ParameterOverrides`
//! belong to that instance, so an operation that changes the stack set's own configuration
//! leaves every instance's overrides exactly as they stand and redeploys each selected
//! instance from the stack set's new values with its own overrides applied on top.**
//!
//! The table spans what the rule generalises over rather than one recorded request: how the
//! overrides got onto the instances (the deployment that created them, and a later
//! `UpdateStackInstances`), and which instances the stack-set update selects (every one of
//! them, only the one in the stack set's own Region, and only the one in the other Region) —
//! a selection the rule must not distinguish, since the overrides are the instance's
//! whichever operation touched it.

use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    call, call_in, member, router, wait_for_the_transition, xml_blocks, xml_text, xml_texts,
    ACCOUNT_ID, REGION,
};

/// A second target Region beside the one the StackSet's own calls are signed for.
///
/// SOURCE: an entry of `emulator_telemetry::policy::KNOWN_REGIONS`, the one catalog of Region
/// codes this emulator holds, which every `RegionList` entry is checked against.
const REGION_B: &str = "us-west-2";

/// The template a StackSet here is created from: one topic whose `DisplayName` is the
/// parameter in force on the instance that deploys it, so a read of the instance's own stack
/// says which value that instance is really running.
const TEMPLATE: &str = r#"{"Parameters":{"Note":{"Type":"String","Default":"created-note"}},
     "Resources":{"Topic":{"Type":"AWS::SNS::Topic",
     "Properties":{"DisplayName":{"Ref":"Note"}}}}}"#;

/// The parameter every case overrides, declared by [`TEMPLATE`].
const PARAMETER: &str = "Note";

/// The value each instance pins the parameter to, which the stack-set update must not take
/// away from it.
const PINNED: &str = "pinned-by-the-instance";

/// The value the stack-set update puts in force on the StackSet itself.
const REVISED: &str = "revised-by-the-stack-set";

/// The `Accounts.member.N` / `Regions.member.N` members one selection states.
fn selection(accounts: &[&str], regions: &[&str]) -> Vec<(String, String)> {
    let mut members = Vec::new();
    for (index, account) in accounts.iter().enumerate() {
        members.push(member(&format!("Accounts.member.{}", index + 1), account));
    }
    for (index, region) in regions.iter().enumerate() {
        members.push(member(&format!("Regions.member.{}", index + 1), region));
    }
    members
}

/// The `ParameterOverrides.member.1.*` members one pinned override states.
fn pinned_override() -> Vec<(String, String)> {
    vec![
        member("ParameterOverrides.member.1.ParameterKey", PARAMETER),
        member("ParameterOverrides.member.1.ParameterValue", PINNED),
    ]
}

/// `DescribeStackInstance` for one account and Region pair, read through the StackSet's own
/// Region.
async fn describe_stack_instance(
    router: &MultiServiceRouter,
    stack_set_name: &str,
    region: &str,
) -> (u16, String) {
    call(
        router,
        "DescribeStackInstance",
        &[
            member("StackSetName", stack_set_name),
            member("StackInstanceAccount", ACCOUNT_ID),
            member("StackInstanceRegion", region),
        ],
    )
    .await
}

/// The `ParameterValue` a read reports for `key`, out of the first `block` list the response
/// carries (`Parameters` on a StackSet or a stack, `ParameterOverrides` on an instance).
fn parameter_value(body: &str, block: &str, key: &str) -> Option<String> {
    let list = xml_blocks(body, block).into_iter().next()?;
    let keys = xml_texts(&list, "ParameterKey");
    let values = xml_texts(&list, "ParameterValue");
    keys.iter()
        .position(|held| held == key)
        .and_then(|index| values.get(index).cloned())
}

/// The `OperationId` a call that starts a StackSet operation answered with.
fn operation_id_of(case: &str, http_status: u16, body: &str) -> String {
    assert_eq!(
        http_status, 200,
        "case {case:?}: expected the call to succeed, got {http_status} {body}"
    );
    xml_text(body, "OperationId")
        .unwrap_or_else(|| panic!("case {case:?}: no OperationId in {body}"))
}

/// ONE row: where the instances' overrides came from, and which instances the stack-set
/// update selects.
struct Row {
    /// What the row is, named in every assertion it drives.
    case: &'static str,
    /// Whether the deployment that CREATED the instances carried the override, rather than a
    /// later `UpdateStackInstances` putting it on them.
    pinned_at_create: bool,
    /// Whether each Region is acted on by a call of its OWN — the instances deployed one
    /// Region at a time, and the overrides pinned one Region at a time — rather than by one
    /// call naming both.
    one_region_at_a_time: bool,
    /// The Regions the stack-set update selects, or `None` for a request that selects none
    /// and so acts on every instance.
    selects: Option<&'static [&'static str]>,
}

/// The rows, spanning how the overrides were set and which instances the update selects.
const ROWS: &[Row] = &[
    Row {
        case: "pinned at create, the update selects every instance",
        pinned_at_create: true,
        one_region_at_a_time: false,
        selects: None,
    },
    Row {
        case: "pinned at create, one Region at a time, the update selects every instance",
        pinned_at_create: true,
        one_region_at_a_time: true,
        selects: None,
    },
    Row {
        case: "pinned by UpdateStackInstances, the update selects every instance",
        pinned_at_create: false,
        one_region_at_a_time: false,
        selects: None,
    },
    Row {
        case: "pinned by UpdateStackInstances, one Region at a time, the update selects every \
               instance",
        pinned_at_create: false,
        one_region_at_a_time: true,
        selects: None,
    },
    Row {
        case: "pinned by UpdateStackInstances, the update selects the StackSet's own Region",
        pinned_at_create: false,
        one_region_at_a_time: false,
        selects: Some(&[REGION]),
    },
    Row {
        case: "pinned by UpdateStackInstances, the update selects the other Region",
        pinned_at_create: false,
        one_region_at_a_time: false,
        selects: Some(&[REGION_B]),
    },
];

#[tokio::test]
async fn a_stack_set_parameter_update_keeps_every_instances_own_overrides() {
    let router = router();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let stack_set_name = format!("instance-overrides-{index}");

        // A StackSet whose own parameter value is the created one, with an instance in each
        // of the two Regions.
        let (http_status, body) = call(
            &router,
            "CreateStackSet",
            &[
                member("StackSetName", &stack_set_name),
                member("TemplateBody", TEMPLATE),
                member("Parameters.member.1.ParameterKey", PARAMETER),
                member("Parameters.member.1.ParameterValue", "created-note"),
            ],
        )
        .await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: expected CreateStackSet to succeed, got {http_status} {body}"
        );

        // The instances: deployed by ONE call naming both Regions, or by a call per Region —
        // the rule does not distinguish them, so each row takes its own way there.
        let deployed_in: Vec<&[&str]> = if row.one_region_at_a_time {
            vec![&[REGION], &[REGION_B]]
        } else {
            vec![&[REGION, REGION_B]]
        };
        for regions in &deployed_in {
            let mut members = vec![member("StackSetName", &stack_set_name)];
            members.extend(selection(&[ACCOUNT_ID], regions));
            if row.pinned_at_create {
                members.extend(pinned_override());
            }
            let (http_status, body) = call(&router, "CreateStackInstances", &members).await;
            operation_id_of(case, http_status, &body);
            wait_for_the_transition().await;
        }

        // ...and the overrides each instance pins, for a row that did not pin them at create.
        if !row.pinned_at_create {
            for regions in &deployed_in {
                let mut members = vec![member("StackSetName", &stack_set_name)];
                members.extend(selection(&[ACCOUNT_ID], regions));
                members.extend(pinned_override());
                let (http_status, body) = call(&router, "UpdateStackInstances", &members).await;
                operation_id_of(case, http_status, &body);
                wait_for_the_transition().await;
            }
        }

        // Both instances carry the override BEFORE the stack set's own parameters change, so
        // what the assertions below are about is the update and not the pinning.
        for region in [REGION, REGION_B] {
            let (http_status, body) =
                describe_stack_instance(&router, &stack_set_name, region).await;
            assert_eq!(
                http_status, 200,
                "case {case:?}: expected the instance in {region} to be described, got \
                 {http_status} {body}"
            );
            assert_eq!(
                parameter_value(&body, "ParameterOverrides", PARAMETER).as_deref(),
                Some(PINNED),
                "case {case:?}: expected the instance in {region} to carry the pinned \
                 override before the StackSet update, got {body}"
            );
        }

        // The StackSet's OWN parameters change.
        let mut members = vec![
            member("StackSetName", &stack_set_name),
            member("UsePreviousTemplate", "true"),
            member("Parameters.member.1.ParameterKey", PARAMETER),
            member("Parameters.member.1.ParameterValue", REVISED),
        ];
        if let Some(regions) = row.selects {
            members.extend(selection(&[ACCOUNT_ID], regions));
        }
        let (http_status, body) = call(&router, "UpdateStackSet", &members).await;
        operation_id_of(case, http_status, &body);
        wait_for_the_transition().await;

        // The StackSet itself carries the revised value...
        let (http_status, body) = call(
            &router,
            "DescribeStackSet",
            &[member("StackSetName", &stack_set_name)],
        )
        .await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: expected DescribeStackSet to succeed, got {http_status} {body}"
        );
        assert_eq!(
            parameter_value(&body, "Parameters", PARAMETER).as_deref(),
            Some(REVISED),
            "case {case:?}: expected the StackSet to carry the revised value, got {body}"
        );

        // ...and every instance still carries its OWN override, whichever of them the update
        // selected, with that override in force on the stack it deploys.
        for region in [REGION, REGION_B] {
            let (http_status, body) =
                describe_stack_instance(&router, &stack_set_name, region).await;
            assert_eq!(
                http_status, 200,
                "case {case:?}: expected the instance in {region} to be described, got \
                 {http_status} {body}"
            );
            assert_eq!(
                parameter_value(&body, "ParameterOverrides", PARAMETER).as_deref(),
                Some(PINNED),
                "case {case:?}: expected the instance in {region} to keep the pinned \
                 override, got {body}"
            );
            let stack_id = xml_text(&body, "StackId")
                .unwrap_or_else(|| panic!("case {case:?}: no StackId in {body}"));
            let (http_status, body) = call_in(
                &router,
                region,
                "DescribeStacks",
                &[member("StackName", &stack_id)],
            )
            .await;
            assert_eq!(
                http_status, 200,
                "case {case:?}: expected the stack in {region} to be described, got \
                 {http_status} {body}"
            );
            assert_eq!(
                parameter_value(&body, "Parameters", PARAMETER).as_deref(),
                Some(PINNED),
                "case {case:?}: expected the instance's stack in {region} to deploy the \
                 pinned value, got {body}"
            );
        }
    }
}

#[tokio::test]
async fn each_instance_reports_the_overrides_its_own_deployment_stated() {
    // The other half of the same rule, over the two ways a deployment can STATE an instance's
    // overrides: a list with an entry in it, and a list with NO entries — the form an AWS SDK
    // sends for `ParameterOverrides=[]`, which states that this instance overrides nothing.
    // Each instance reports what its own deployment stated, and the stack set's own parameter
    // update leaves both exactly as they are.
    let router = router();
    let stack_set_name = "stated-overrides";
    let (http_status, body) = call(
        &router,
        "CreateStackSet",
        &[
            member("StackSetName", stack_set_name),
            member("TemplateBody", TEMPLATE),
            member("Parameters.member.1.ParameterKey", PARAMETER),
            member("Parameters.member.1.ParameterValue", "created-note"),
        ],
    )
    .await;
    assert_eq!(
        http_status, 200,
        "expected CreateStackSet to succeed, got {http_status} {body}"
    );

    // The instance in the StackSet's own Region states an EMPTY override list...
    let mut members = vec![
        member("StackSetName", stack_set_name),
        member("ParameterOverrides", ""),
    ];
    members.extend(selection(&[ACCOUNT_ID], &[REGION]));
    let (http_status, body) = call(&router, "CreateStackInstances", &members).await;
    operation_id_of("an empty override list", http_status, &body);
    wait_for_the_transition().await;

    // ...and the one in the other Region states an override of its own.
    let mut members = vec![member("StackSetName", stack_set_name)];
    members.extend(selection(&[ACCOUNT_ID], &[REGION_B]));
    members.extend(pinned_override());
    let (http_status, body) = call(&router, "CreateStackInstances", &members).await;
    operation_id_of("a stated override", http_status, &body);
    wait_for_the_transition().await;

    // The StackSet's own parameters change, over every instance it holds.
    let (http_status, body) = call(
        &router,
        "UpdateStackSet",
        &[
            member("StackSetName", stack_set_name),
            member("UsePreviousTemplate", "true"),
            member("Parameters.member.1.ParameterKey", PARAMETER),
            member("Parameters.member.1.ParameterValue", REVISED),
        ],
    )
    .await;
    operation_id_of("the StackSet's own parameter update", http_status, &body);
    wait_for_the_transition().await;

    // Each instance still reports exactly what its own deployment stated.
    for (region, expected) in [(REGION, None), (REGION_B, Some(PINNED))] {
        let (http_status, body) = describe_stack_instance(&router, stack_set_name, region).await;
        assert_eq!(
            http_status, 200,
            "expected the instance in {region} to be described, got {http_status} {body}"
        );
        assert_eq!(
            parameter_value(&body, "ParameterOverrides", PARAMETER).as_deref(),
            expected,
            "expected the instance in {region} to report {expected:?} as its override of \
             {PARAMETER}, got {body}"
        );
        // ...and its stack deploys the value that puts in force: the StackSet's revised value
        // where the instance overrides nothing, its own override where it does.
        let stack_id =
            xml_text(&body, "StackId").unwrap_or_else(|| panic!("no StackId in {body}"));
        let (http_status, body) = call_in(
            &router,
            region,
            "DescribeStacks",
            &[member("StackName", &stack_id)],
        )
        .await;
        assert_eq!(
            http_status, 200,
            "expected the stack in {region} to be described, got {http_status} {body}"
        );
        assert_eq!(
            parameter_value(&body, "Parameters", PARAMETER).as_deref(),
            Some(expected.unwrap_or(REVISED)),
            "expected the instance's stack in {region} to deploy {:?}, got {body}",
            expected.unwrap_or(REVISED)
        );
    }
}
