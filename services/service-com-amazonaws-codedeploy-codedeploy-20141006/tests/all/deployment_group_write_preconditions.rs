// SPDX-License-Identifier: CC0-1.0

//! Two more preconditions a WRITE of a deployment group answers before it stores
//! anything, worded as CodeDeploy words them — driven over the wire, at both
//! operations that write a group, so neither can answer one of them differently.
//!
//! RULE 1 (the Auto Scaling group a copied replacement environment is copied FROM):
//! `greenFleetProvisioningOption` says how a blue/green deployment's replacement
//! environment comes about, and COPY_AUTO_SCALING_GROUP "uses settings from a
//! specified Auto Scaling group to define and create instances in a new Auto Scaling
//! group" (`smithy_query(query="shape",shape="GreenFleetProvisioningAction")`). The
//! settings are copied from ONE group, so a deployment group asking for that option
//! while naming anything other than exactly one Auto Scaling group describes a
//! replacement environment that could never be provisioned: it is refused 400
//! `InvalidBlueGreenDeploymentConfigurationException`, and the application then lists
//! no such group.
//!
//! RULE 2 (how many lists a tag set may hold): `ec2TagSet` / `onPremisesTagSet`
//! group the tags a deployment group selects its instances by, and
//! `TagSetListLimitExceededException` bounds how many of those lists one set may
//! hold (`smithy_query(query="shape",shape="TagSetListLimitExceededException")`). A
//! set past that bound is refused 400 with CodeDeploy's own sentence, which states
//! the bound and the remedy and interpolates nothing from the request.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{error_code, Emulator};

/// The role every group here carries; CodeDeploy only stores it.
const SERVICE_ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// `InvalidBlueGreenDeploymentConfigurationException` (HTTP 400): the sentence a
/// copied replacement environment without exactly one Auto Scaling group to copy from
/// is refused with. Entirely fixed text.
const COPY_NEEDS_ONE_GROUP: &str = "Exactly one AutoScaling group must be specified when \
                                    selecting the COPY_AUTO_SCALING_GROUP green fleet \
                                    provisioning option.";

/// `TagSetListLimitExceededException` (HTTP 400): the sentence a tag set holding more
/// lists than the bound is refused with. Entirely fixed text — the submitted count
/// does not stand in it.
const TAG_SET_LIST_LIMIT: &str = "The number of lists included in the tag set exceeded the \
                                  maximum allowed limit of 3. Remove the excess lists from the \
                                  request, and then try again.";

/// A blue/green configuration whose replacement environment is provisioned by
/// `action`, stating a ready option that can happen so only the provisioning option
/// is under test.
fn provisioned_by(action: &str) -> Value {
    json!({
        "deploymentReadyOption": {
            "actionOnTimeout": "CONTINUE_DEPLOYMENT",
            "waitTimeInMinutes": 0,
        },
        "greenFleetProvisioningOption": {"action": action},
    })
}

/// Create the application a case writes its groups under, on the EC2/on-premises
/// compute platform — the one whose deployments have a fleet of instances a
/// blue/green configuration can describe.
async fn given_application(emulator: &Emulator, name: &str) {
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": name, "computePlatform": "Server"}),
        )
        .await;
}

/// The deployment group names the application lists.
async fn listed_groups(emulator: &Emulator, application: &str) -> Vec<String> {
    emulator
        .ok(
            "ListDeploymentGroups",
            json!({"applicationName": application}),
        )
        .await["deploymentGroups"]
        .as_array()
        .map(|names| {
            names
                .iter()
                .map(|name| name.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// RULE 1, at both writers of a deployment group.
///
/// Rows differ along the provisioning option the configuration asks for and along
/// what the group's `autoScalingGroups` names: none at all, a non-null empty list,
/// one group, the same group twice, and two groups.
#[tokio::test]
async fn a_copied_replacement_environment_needs_exactly_one_auto_scaling_group() {
    let emulator = Emulator::with_iam();
    let application = "copy-asg-app";
    given_application(&emulator, application).await;
    for name in ["copy-asg-one", "copy-asg-two"] {
        emulator.given_auto_scaling_group(name).await;
    }

    // (case, the provisioning action, the `autoScalingGroups` the request states,
    // whether the write is refused)
    let rows: &[(&str, &str, Option<&[&str]>, bool)] = &[
        (
            "a copy naming no Auto Scaling group at all",
            "COPY_AUTO_SCALING_GROUP",
            None,
            true,
        ),
        (
            "a copy naming a non-null empty list",
            "COPY_AUTO_SCALING_GROUP",
            Some(&[]),
            true,
        ),
        (
            "a copy naming two Auto Scaling groups",
            "COPY_AUTO_SCALING_GROUP",
            Some(&["copy-asg-one", "copy-asg-two"]),
            true,
        ),
        (
            "a copy naming one Auto Scaling group",
            "COPY_AUTO_SCALING_GROUP",
            Some(&["copy-asg-one"]),
            false,
        ),
        (
            // One group stated twice is one group to copy from.
            "a copy naming one Auto Scaling group twice",
            "COPY_AUTO_SCALING_GROUP",
            Some(&["copy-asg-one", "copy-asg-one"]),
            false,
        ),
        (
            "discovering existing instances, naming no group",
            "DISCOVER_EXISTING",
            None,
            false,
        ),
        (
            "discovering existing instances, naming two groups",
            "DISCOVER_EXISTING",
            Some(&["copy-asg-one", "copy-asg-two"]),
            false,
        ),
    ];

    for (index, (case, action, named, refused)) in rows.iter().enumerate() {
        let group = format!("copy-asg-group-{index}");
        let mut request = json!({
            "applicationName": application,
            "deploymentGroupName": group,
            "serviceRoleArn": SERVICE_ROLE,
            "blueGreenDeploymentConfiguration": provisioned_by(action),
        });
        if let Some(named) = named {
            request["autoScalingGroups"] = json!(named);
        }
        let (status, body) = emulator
            .call("CreateDeploymentGroup", request.clone())
            .await;

        if *refused {
            assert_eq!(
                (status, error_code(&body).as_str(), body["message"].as_str()),
                (
                    400,
                    "InvalidBlueGreenDeploymentConfigurationException",
                    Some(COPY_NEEDS_ONE_GROUP)
                ),
                "case {case:?}: expected the create to be refused, got {status} with {body:?}"
            );
            assert!(
                !listed_groups(&emulator, application).await.contains(&group),
                "case {case:?}: expected the refused group not to exist, got it listed"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the group to be created, got {status} with {body:?}"
            );
        }

        // The UPDATE is judged the same way, on the configuration and the Auto
        // Scaling groups the group would END UP with: a group created without the
        // configuration is moved onto it by this call.
        let updated = format!("copy-asg-updated-{index}");
        emulator
            .ok(
                "CreateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": updated,
                    "serviceRoleArn": SERVICE_ROLE,
                }),
            )
            .await;
        let mut update = json!({
            "applicationName": application,
            "currentDeploymentGroupName": updated,
            "blueGreenDeploymentConfiguration": provisioned_by(action),
        });
        if let Some(named) = named {
            update["autoScalingGroups"] = json!(named);
        }
        let (status, body) = emulator.call("UpdateDeploymentGroup", update).await;
        if *refused {
            assert_eq!(
                (status, error_code(&body).as_str(), body["message"].as_str()),
                (
                    400,
                    "InvalidBlueGreenDeploymentConfigurationException",
                    Some(COPY_NEEDS_ONE_GROUP)
                ),
                "case {case:?} at the update: expected it to be refused, got {status} with \
                 {body:?}"
            );
            let kept = emulator
                .ok(
                    "GetDeploymentGroup",
                    json!({"applicationName": application, "deploymentGroupName": updated}),
                )
                .await["deploymentGroupInfo"]
                .clone();
            assert!(
                kept["blueGreenDeploymentConfiguration"].is_null(),
                "case {case:?} at the update: expected the refused update to store nothing, got \
                 {kept:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?} at the update: expected it to be served, got {status} with {body:?}"
            );
        }
    }
}

/// `count` tag groups, each selecting on one key, as the member `set_member` carries
/// them.
fn tag_set(set_member: &str, count: usize) -> Value {
    let groups: Vec<Value> = (0..count)
        .map(|index| json!([{"Key": format!("group-{index}"), "Value": "on", "Type": "KEY_AND_VALUE"}]))
        .collect();
    json!({ set_member: groups })
}

/// RULE 2, at both writers and over both tag sets.
///
/// Rows differ along the member the set is carried in (`ec2TagSet` and
/// `onPremisesTagSet`, the two members the bound applies to) and along how many
/// lists it holds: the bound itself, one past it, and well past it.
#[tokio::test]
async fn a_tag_set_past_the_published_bound_is_refused_with_codedeploys_sentence() {
    let emulator = Emulator::new();
    let application = "tag-set-bound-app";
    given_application(&emulator, application).await;

    let sets: &[(&str, &str)] = &[
        ("ec2TagSet", "ec2TagSetList"),
        ("onPremisesTagSet", "onPremisesTagSetList"),
    ];
    // The bound `TagSetListLimitExceededException` states is 3.
    let counts: &[(usize, bool)] = &[(3, false), (4, true), (10, true)];

    for (member, list_member) in sets {
        for (count, refused) in counts {
            let case = format!("{count} lists in {member}");
            let group = format!("tag-set-{member}-{count}");
            let (status, body) = emulator
                .call(
                    "CreateDeploymentGroup",
                    json!({
                        "applicationName": application,
                        "deploymentGroupName": group,
                        "serviceRoleArn": SERVICE_ROLE,
                        member.to_string(): tag_set(list_member, *count),
                    }),
                )
                .await;
            if *refused {
                assert_eq!(
                    (status, error_code(&body).as_str(), body["message"].as_str()),
                    (
                        400,
                        "TagSetListLimitExceededException",
                        Some(TAG_SET_LIST_LIMIT)
                    ),
                    "case {case:?}: expected the create to be refused, got {status} with {body:?}"
                );
                assert!(
                    !listed_groups(&emulator, application).await.contains(&group),
                    "case {case:?}: expected the refused group not to exist, got it listed"
                );
            } else {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the group to be created, got {status} with {body:?}"
                );
            }

            // And the same sentence from the update, over a group that exists.
            let updated = format!("tag-set-updated-{member}-{count}");
            emulator
                .ok(
                    "CreateDeploymentGroup",
                    json!({
                        "applicationName": application,
                        "deploymentGroupName": updated,
                        "serviceRoleArn": SERVICE_ROLE,
                    }),
                )
                .await;
            let (status, body) = emulator
                .call(
                    "UpdateDeploymentGroup",
                    json!({
                        "applicationName": application,
                        "currentDeploymentGroupName": updated,
                        member.to_string(): tag_set(list_member, *count),
                    }),
                )
                .await;
            if *refused {
                assert_eq!(
                    (status, error_code(&body).as_str(), body["message"].as_str()),
                    (
                        400,
                        "TagSetListLimitExceededException",
                        Some(TAG_SET_LIST_LIMIT)
                    ),
                    "case {case:?} at the update: expected it to be refused, got {status} with \
                     {body:?}"
                );
            } else {
                assert_eq!(
                    status, 200,
                    "case {case:?} at the update: expected it to be served, got {status} with \
                     {body:?}"
                );
            }
        }
    }
}
