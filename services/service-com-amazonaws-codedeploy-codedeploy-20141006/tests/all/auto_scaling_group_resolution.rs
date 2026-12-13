// SPDX-License-Identifier: CC0-1.0

//! The AUTO SCALING GROUPS a deployment group deploys to, resolved against the
//! service that OWNS them — driven over the wire through the same front door a
//! client uses, with Amazon EC2 Auto Scaling mounted beside CodeDeploy on one
//! engine.
//!
//! RULE: `autoScalingGroups` names groups of Amazon EC2 Auto Scaling, and
//! CodeDeploy deploys to the instances those groups hold, so a name no group of the
//! account answers to names no fleet: the write is refused with the modelled
//! `InvalidAutoScalingGroupException` (HTTP 400) and nothing is stored, while a
//! group the account DOES hold — created through that service's own
//! `CreateAutoScalingGroup` — is stored and reads back. The authority is that
//! service's own records: a name resolves because the account holds the group, not
//! because of how the name is spelled.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{error_code, Emulator};

/// The role every deployment group below runs as; this suite mounts no IAM, so the
/// account has no records to resolve it against and only the group's own
/// configuration is judged.
const SERVICE_ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// The sentence a call naming groups the account does not hold is refused with: its
/// variable part is the names the request sent, in the order it sent them.
fn missing_groups(names: &[&str]) -> String {
    format!("AutoScaling Groups do not exist: {}", names.join(", "))
}

/// Create the application every case below creates its groups under.
async fn given_application(emulator: &Emulator, name: &str) {
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": name, "computePlatform": "Server"}),
        )
        .await;
}

/// The `deploymentGroupInfo` `GetDeploymentGroup` answers for `group`.
async fn stored_group(emulator: &Emulator, application: &str, group: &str) -> Value {
    emulator
        .ok(
            "GetDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await["deploymentGroupInfo"]
        .clone()
}

/// The Auto Scaling group names a stored deployment group reports.
fn reported_groups(stored: &Value) -> Vec<String> {
    stored["autoScalingGroups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|held| held["name"].as_str().map(str::to_string))
        .collect()
}

/// RULE, at the operation that CREATES a group: every name the request states has
/// to answer to a group the account holds, and the refusal names the ones that do
/// not.
///
/// Rows differ along how many groups are named, how many of them the account holds
/// and in which positions, and along a repeated name.
#[tokio::test]
async fn a_created_group_may_only_name_auto_scaling_groups_the_account_holds() {
    let emulator = Emulator::new();
    let application = "asg-resolution";
    given_application(&emulator, application).await;
    // The two groups this account holds, created through Auto Scaling's own API.
    for held in ["asg-web", "asg-api"] {
        emulator.given_auto_scaling_group(held).await;
    }

    /// One row: the case, the names the call states, and the names the refusal must
    /// report (`None` for a call that is served).
    type Row<'a> = (&'a str, Vec<&'a str>, Option<Vec<&'a str>>);
    // (case, the names the call states, the names the refusal must report)
    let cases: Vec<Row> = vec![
        ("one group the account holds", vec!["asg-web"], None),
        (
            "both groups the account holds",
            vec!["asg-web", "asg-api"],
            None,
        ),
        (
            "one group named twice",
            vec!["asg-web", "asg-web"],
            None,
        ),
        ("no group at all", vec![], None),
        (
            "a group the account does not hold",
            vec!["asg-ghost"],
            Some(vec!["asg-ghost"]),
        ),
        (
            "a held group beside one the account does not hold",
            vec!["asg-web", "asg-ghost"],
            Some(vec!["asg-ghost"]),
        ),
        (
            "two the account does not hold, in the order they were sent",
            vec!["asg-ghost", "asg-phantom"],
            Some(vec!["asg-ghost", "asg-phantom"]),
        ),
        (
            // The account holds `asg-web`, not a name that merely resembles it:
            // the authority is the owner's records, not the spelling.
            "a name resembling a held group",
            vec!["asg-web-2"],
            Some(vec!["asg-web-2"]),
        ),
    ];

    for (index, (case, named, expected)) in cases.iter().enumerate() {
        let group = format!("asg-resolution-{index}");
        let mut request = json!({
            "applicationName": application,
            "deploymentGroupName": group,
            "serviceRoleArn": SERVICE_ROLE,
        });
        if !named.is_empty() {
            request["autoScalingGroups"] = json!(named);
        }
        let (status, body) = emulator.call("CreateDeploymentGroup", request).await;

        if let Some(missing) = expected {
            let sentence = missing_groups(missing);
            assert_eq!(
                (status, error_code(&body).as_str(), body["message"].as_str()),
                (
                    400,
                    "InvalidAutoScalingGroupException",
                    Some(sentence.as_str())
                ),
                "case {case:?}: expected 400 InvalidAutoScalingGroupException {sentence:?}, got \
                 {status} with {body:?}"
            );
            // The refused create stored nothing: the group resolves to nothing.
            let (read_status, read_body) = emulator
                .call(
                    "GetDeploymentGroup",
                    json!({"applicationName": application, "deploymentGroupName": group}),
                )
                .await;
            let not_found = format!("No Deployment Group found for name: {group}");
            assert_eq!(
                (
                    read_status,
                    error_code(&read_body).as_str(),
                    read_body["message"].as_str()
                ),
                (
                    400,
                    "DeploymentGroupDoesNotExistException",
                    Some(not_found.as_str())
                ),
                "case {case:?}: expected the refused group to resolve to nothing, got \
                 {read_status} with {read_body:?}"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: expected the group to be created, got {status} with {body:?}"
        );
        // And the group reads back carrying exactly the Auto Scaling groups it was
        // created with, each reported by the name the request stated.
        let stored = stored_group(&emulator, application, &group).await;
        let reported = reported_groups(&stored);
        // The stored list is what the request stated, as it stated it: naming one
        // group twice costs one resolution and is stored as the caller sent it.
        let expected_names: Vec<String> = named.iter().map(|name| (*name).to_string()).collect();
        assert_eq!(
            reported, expected_names,
            "case {case:?}: expected the stored group to carry {expected_names:?}, got {stored:?}"
        );
    }
}

/// RULE, at the other operation that WRITES a group: an update may not move a group
/// onto a name the account holds no group for, and the group it refuses keeps the
/// groups it had; a name the account DOES hold replaces them.
#[tokio::test]
async fn an_update_may_only_name_auto_scaling_groups_the_account_holds() {
    let emulator = Emulator::new();
    let application = "asg-resolution-update";
    given_application(&emulator, application).await;
    for held in ["asg-original", "asg-replacement"] {
        emulator.given_auto_scaling_group(held).await;
    }
    let group = "asg-resolution-update-group";
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": SERVICE_ROLE,
                "autoScalingGroups": ["asg-original"],
            }),
        )
        .await;

    // An update naming a group the account does not hold is refused, and changes
    // nothing — not the Auto Scaling groups, and not the member it named beside
    // them.
    let (status, body) = emulator
        .call(
            "UpdateDeploymentGroup",
            json!({
                "applicationName": application,
                "currentDeploymentGroupName": group,
                "autoScalingGroups": ["asg-ghost"],
                "serviceRoleArn": "arn:aws:iam::123456789012:role/OtherCodeDeployRole",
            }),
        )
        .await;
    let sentence = missing_groups(&["asg-ghost"]);
    assert_eq!(
        (status, error_code(&body).as_str(), body["message"].as_str()),
        (
            400,
            "InvalidAutoScalingGroupException",
            Some(sentence.as_str())
        ),
        "case \"an update naming a group the account does not hold\": expected 400 \
         InvalidAutoScalingGroupException {sentence:?}, got {status} with {body:?}"
    );
    let stored = stored_group(&emulator, application, group).await;
    assert_eq!(
        reported_groups(&stored),
        vec!["asg-original".to_string()],
        "case \"a refused update\": expected the group to keep the Auto Scaling groups it had, \
         got {stored:?}"
    );
    assert_eq!(
        stored["serviceRoleArn"].as_str(),
        Some(SERVICE_ROLE),
        "case \"a refused update\": expected nothing else it named to be applied, got {stored:?}"
    );

    // An update naming a group the account DOES hold replaces the list.
    emulator
        .ok(
            "UpdateDeploymentGroup",
            json!({
                "applicationName": application,
                "currentDeploymentGroupName": group,
                "autoScalingGroups": ["asg-replacement"],
            }),
        )
        .await;
    let stored = stored_group(&emulator, application, group).await;
    assert_eq!(
        reported_groups(&stored),
        vec!["asg-replacement".to_string()],
        "case \"an update naming a held group\": expected the replacement list, got {stored:?}"
    );

    // And a group Auto Scaling no longer holds stops resolving at once: the
    // authority is that service's own records, read per call rather than cached.
    let (status, body) = emulator
        .auto_scaling_query(
            "DeleteAutoScalingGroup",
            &[("AutoScalingGroupName", "asg-original")],
        )
        .await;
    assert_eq!(
        status, 200,
        "DeleteAutoScalingGroup must succeed, got {status}: {body}"
    );
    let (status, body) = emulator
        .call(
            "UpdateDeploymentGroup",
            json!({
                "applicationName": application,
                "currentDeploymentGroupName": group,
                "autoScalingGroups": ["asg-original"],
            }),
        )
        .await;
    let sentence = missing_groups(&["asg-original"]);
    assert_eq!(
        (status, error_code(&body).as_str(), body["message"].as_str()),
        (
            400,
            "InvalidAutoScalingGroupException",
            Some(sentence.as_str())
        ),
        "case \"a group the owner no longer holds\": expected 400 \
         InvalidAutoScalingGroupException {sentence:?}, got {status} with {body:?}"
    );
}
