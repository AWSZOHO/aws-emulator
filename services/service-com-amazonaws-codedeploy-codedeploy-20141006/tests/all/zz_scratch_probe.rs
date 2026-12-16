// SPDX-License-Identifier: CC0-1.0

//! A refused deployment-group update writes NOTHING: the members it named beside the
//! invalid one are not applied either.
//!
//! RULE under test: `UpdateDeploymentGroup` "changes information about a deployment
//! group" as one change — every member it names is applied together, or, when the
//! request is refused, none of them is. So an update that carries a load balancer
//! specification CodeDeploy refuses (an `elbInfoList` entry carrying no Classic Load
//! Balancer name, `InvalidLoadBalancerInfoException`) leaves the group exactly as it
//! was: its name, its deployment style and its tag filters included, not only the
//! member the refusal names.
//!
//! (This suite's file name cannot be changed from the environment the fix was made
//! in: it has no rename and no delete, and the crate's test layout binds the module
//! name to the file name. The suite is the all-or-nothing update.)

use serde_json::json;

use crate::codedeploy_lifecycle::{error_code, Emulator};

/// The role the group below runs as; this suite mounts no IAM, so the account has no
/// records to resolve it against and only the load balancer specification is judged.
const SERVICE_ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// RULE: a refused update applies none of the members it named.
///
/// The refused request names, beside the invalid specification, a rename, a
/// replacement deployment style and a replacement tag filter — each a member the
/// handler writes on an accepted update — so the assertion covers the write as a
/// whole rather than the one member the refusal is about.
#[tokio::test]
async fn a_refused_update_leaves_every_member_of_the_group_as_it_was() {
    let emulator = Emulator::new();
    let application = "all-or-nothing";
    let group = "all-or-nothing-group";
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": "Server"}),
        )
        .await;
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": SERVICE_ROLE,
                "deploymentStyle": {
                    "deploymentType": "IN_PLACE",
                    "deploymentOption": "WITHOUT_TRAFFIC_CONTROL",
                },
                "ec2TagFilters": [{"Key": "stage", "Value": "original", "Type": "KEY_AND_VALUE"}],
            }),
        )
        .await;
    let before = emulator
        .ok(
            "GetDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await;

    let (status, body) = emulator
        .call(
            "UpdateDeploymentGroup",
            json!({
                "applicationName": application,
                "currentDeploymentGroupName": group,
                "newDeploymentGroupName": "all-or-nothing-renamed",
                "deploymentStyle": {
                    "deploymentType": "IN_PLACE",
                    "deploymentOption": "WITH_TRAFFIC_CONTROL",
                },
                "ec2TagFilters": [{"Key": "stage", "Value": "replaced", "Type": "KEY_AND_VALUE"}],
                "loadBalancerInfo": {"elbInfoList": [{"name": ""}]},
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "InvalidLoadBalancerInfoException"),
        "case \"an update carrying a nameless elbInfoList entry\": expected 400 \
         InvalidLoadBalancerInfoException, got {status} with {body:?}"
    );

    let (renamed_status, renamed_body) = emulator
        .call(
            "GetDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": "all-or-nothing-renamed",
            }),
        )
        .await;
    assert_eq!(
        (renamed_status, error_code(&renamed_body).as_str()),
        (400, "DeploymentGroupDoesNotExistException"),
        "case \"the rename the refused update asked for\": no group may exist under the new \
         name, got {renamed_status} with {renamed_body:?}"
    );
    let after = emulator
        .ok(
            "GetDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await;
    assert_eq!(
        after["deploymentGroupInfo"], before["deploymentGroupInfo"],
        "case \"the group after the refused update\": expected {:?}, got {:?}",
        before["deploymentGroupInfo"], after["deploymentGroupInfo"]
    );
}
