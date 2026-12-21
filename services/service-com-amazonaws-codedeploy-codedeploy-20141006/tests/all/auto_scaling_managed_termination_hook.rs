// SPDX-License-Identifier: CC0-1.0

//! The MANAGED TERMINATION HOOK CodeDeploy keeps on the Auto Scaling groups a
//! deployment group deploys to, beside the launch hook — driven over the wire with
//! IAM and Amazon EC2 Auto Scaling mounted beside CodeDeploy on one engine, so every
//! hook is read back through the service that OWNS it.
//!
//! RULE under test: every Auto Scaling group a deployment group deploys to carries
//! that group's managed LAUNCH hook, and carries its managed TERMINATION hook
//! exactly when the group asks for one — which is what `terminationHookEnabled`
//! asks ("Set `terminationHookEnabled` to true to have CodeDeploy install a
//! termination hook into your Auto Scaling group",
//! `smithy_query(query="doc",shape="CreateDeploymentGroupInput",member="terminationHookEnabled")`).
//! A read of the deployment group reports each of them, under
//! `AutoScalingGroup$hook` and `AutoScalingGroup$terminationHook`
//! (`smithy_query(query="shape",shape="AutoScalingGroup")`); a call that stops the
//! group deploying to an Auto Scaling group, or stops it asking for a termination
//! hook, takes the hook off that group; and installing is an UPSERT, so a hook
//! something removed from the Auto Scaling group is back after the next call that
//! wires the deployment group to it.
//!
//! The launch hook on its own, and the service role both hooks are kept under, are
//! the subject of `tests/all/auto_scaling_managed_launch_hook.rs`, whose fixtures
//! this suite shares.

use serde_json::json;

use crate::auto_scaling_managed_launch_hook::{
    given_application, given_role_with_policy, hook_count, hooks_of, policy_of,
    reported_auto_scaling_groups, statement,
};
use crate::codedeploy_lifecycle::{xml_field, Emulator};

/// The transition each managed hook acts on, as Amazon EC2 Auto Scaling names them
/// ("to create a lifecycle hook for scale-out events, specify
/// autoscaling:EC2_INSTANCE_LAUNCHING ... for scale-in events, specify
/// autoscaling:EC2_INSTANCE_TERMINATING").
const LAUNCH_TRANSITION: &str = "autoscaling:EC2_INSTANCE_LAUNCHING";
const TERMINATION_TRANSITION: &str = "autoscaling:EC2_INSTANCE_TERMINATING";

/// The fixed part of each managed hook's name: the transition it holds an instance
/// at is part of what CodeDeploy calls it.
const LAUNCH_PREFIX: &str = "CodeDeploy-managed-automatic-launch-deployment-hook";
const TERMINATION_PREFIX: &str = "CodeDeploy-managed-automatic-termination-deployment-hook";

/// One lifecycle hook of an Auto Scaling group, as that service reports it: its name
/// and the transition it acts on.
type Hook = (String, String);

/// Every lifecycle hook the Auto Scaling group `name` holds, read through that
/// service's own `DescribeLifecycleHooks` and ordered by hook name, so a case reads
/// the hooks themselves rather than one field of the first of them.
async fn installed_hooks(emulator: &Emulator, name: &str) -> Vec<Hook> {
    let body = hooks_of(emulator, name).await;
    let mut hooks: Vec<Hook> = body
        .split("</member>")
        .filter_map(|member| {
            // One member of the answer carries one hook, so the suite's reader of a
            // single `awsQuery` field answers for each of them in turn.
            Some((
                xml_field(member, "LifecycleHookName")?,
                xml_field(member, "LifecycleTransition")?,
            ))
        })
        .collect();
    hooks.sort();
    hooks
}

/// The hook names the deployment group reports for its one Auto Scaling group:
/// `(hook, terminationHook)`, each absent where the group carries none.
async fn reported_hooks(
    emulator: &Emulator,
    application: &str,
    group: &str,
) -> (Option<String>, Option<String>) {
    let reported = reported_auto_scaling_groups(emulator, application, group).await;
    let held = reported.first().cloned().unwrap_or_default();
    (
        held["hook"].as_str().map(str::to_string),
        held["terminationHook"].as_str().map(str::to_string),
    )
}

/// A service role granted every Auto Scaling call the managed hooks cost.
async fn hook_role(emulator: &Emulator, name: &str) -> String {
    given_role_with_policy(
        emulator,
        name,
        &policy_of(&[statement("Allow", &["autoscaling:*"], &["*"])]),
    )
    .await
}

/// RULE at the call that creates the group: the Auto Scaling group carries the
/// launch hook always and the termination hook exactly when the group asked for one,
/// each on its own transition, and the deployment group reports both by name.
///
/// Rows differ along what the request said about `terminationHookEnabled` — asked
/// for, declined, and not named at all, the last two being the group that asks for
/// no termination hook.
#[tokio::test]
async fn a_group_carries_the_termination_hook_exactly_when_it_asks_for_one() {
    let emulator = Emulator::with_iam();
    let application = "asg-termination-create";
    given_application(&emulator, application).await;

    // (case, what the request said about the member, whether a termination hook is
    // expected)
    let rows: &[(&str, Option<bool>, bool)] = &[
        ("a group that asks for a termination hook", Some(true), true),
        ("a group that declines one", Some(false), false),
        ("a group that does not name the member", None, false),
    ];

    for (index, (case, asked, expected)) in rows.iter().enumerate() {
        let asg = format!("asg-termination-create-{index}");
        emulator.given_auto_scaling_group(&asg).await;
        let role = hook_role(&emulator, &format!("CodeDeployTerminationRole{index}")).await;
        let group = format!("asg-termination-group-{index}");
        let mut request = json!({
            "applicationName": application,
            "deploymentGroupName": group,
            "serviceRoleArn": role,
            "autoScalingGroups": [asg.as_str()],
        });
        if let Some(asked) = asked {
            request["terminationHookEnabled"] = json!(asked);
        }
        emulator.ok("CreateDeploymentGroup", request).await;

        let hooks = installed_hooks(&emulator, &asg).await;
        let (hook, termination_hook) = reported_hooks(&emulator, application, &group).await;
        let launch = hook.clone().unwrap_or_default();
        assert!(
            launch.starts_with(LAUNCH_PREFIX),
            "case {case:?}: expected the reported launch hook to carry its own prefix, got \
             {hook:?}"
        );
        let mut wanted: Vec<Hook> = vec![(launch, LAUNCH_TRANSITION.to_string())];
        if *expected {
            let termination = termination_hook.clone().unwrap_or_default();
            assert!(
                termination.starts_with(TERMINATION_PREFIX),
                "case {case:?}: expected the reported termination hook to carry its own prefix, \
                 got {termination_hook:?}"
            );
            wanted.push((termination, TERMINATION_TRANSITION.to_string()));
        } else {
            assert_eq!(
                termination_hook, None,
                "case {case:?}: expected no termination hook to be reported, got \
                 {termination_hook:?}"
            );
        }
        wanted.sort();
        assert_eq!(
            hooks, wanted,
            "case {case:?}: expected the Auto Scaling group to hold exactly {wanted:?}, got \
             {hooks:?}"
        );
    }
}

/// RULE at the call that updates the group: asking for a termination hook installs
/// one on every Auto Scaling group the group deploys to, and declining it again
/// takes it off — while the launch hook beside it keeps the name it was installed
/// under throughout.
///
/// Rows are the updates applied in sequence to one group, each naming only
/// `terminationHookEnabled`, so what the hooks do follows from that member alone.
#[tokio::test]
async fn asking_for_the_termination_hook_installs_it_and_declining_it_removes_it() {
    let emulator = Emulator::with_iam();
    let application = "asg-termination-update";
    given_application(&emulator, application).await;
    let asg = "asg-termination-update-web";
    emulator.given_auto_scaling_group(asg).await;
    let role = hook_role(&emulator, "CodeDeployTerminationUpdateRole").await;
    let group = "asg-termination-update-group";
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": role,
                "autoScalingGroups": [asg],
            }),
        )
        .await;
    let (created_launch, created_termination) =
        reported_hooks(&emulator, application, group).await;
    assert_eq!(
        created_termination, None,
        "case \"the created group\": expected no termination hook before one was asked for, got \
         {created_termination:?}"
    );

    // (case, what the update says about the member, whether a termination hook is
    // expected afterwards)
    let rows: &[(&str, bool, bool)] = &[
        ("an update asking for the termination hook", true, true),
        ("an update asking for it again", true, true),
        ("an update declining it", false, false),
        ("an update asking for it once more", true, true),
    ];

    let mut carried_termination: Option<String> = None;
    for (case, asked, expected) in rows {
        emulator
            .ok(
                "UpdateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "currentDeploymentGroupName": group,
                    "terminationHookEnabled": asked,
                }),
            )
            .await;
        let (launch, termination) = reported_hooks(&emulator, application, group).await;
        assert_eq!(
            launch, created_launch,
            "case {case:?}: expected the launch hook to keep the name it was installed under, got \
             {launch:?}"
        );
        let hooks = installed_hooks(&emulator, asg).await;
        assert_eq!(
            hook_count(&hooks_of(&emulator, asg).await),
            if *expected { 2 } else { 1 },
            "case {case:?}: expected the Auto Scaling group to hold the hooks the group asks for, \
             got {hooks:?}"
        );
        if *expected {
            let name = termination.clone().unwrap_or_default();
            assert!(
                name.starts_with(TERMINATION_PREFIX)
                    && hooks
                        .iter()
                        .any(|(hook, transition)| *hook == name
                            && transition == TERMINATION_TRANSITION),
                "case {case:?}: expected the reported termination hook to be the one installed on \
                 the terminating transition, got {termination:?} in {hooks:?}"
            );
            // An update that asks for the hook the group already carries keeps the
            // hook it already carries rather than minting a second one.
            if let Some(carried) = carried_termination.as_ref() {
                assert_eq!(
                    &name, carried,
                    "case {case:?}: expected the termination hook already installed, got {name:?}"
                );
            }
            carried_termination = Some(name);
        } else {
            assert_eq!(
                termination, None,
                "case {case:?}: expected the termination hook to be gone, got {termination:?}"
            );
            carried_termination = None;
        }
    }
}

/// RULE where the hook went missing: installing a managed hook is an upsert of it on
/// the Auto Scaling group, so a hook something DELETED from that group is installed
/// again by the next call that wires the deployment group to the same group — and
/// deleting the deployment group takes both hooks with it, which is what answering an
/// empty `hooksNotCleanedUp` states.
#[tokio::test]
async fn an_update_naming_the_same_group_reinstalls_a_hook_that_was_removed() {
    let emulator = Emulator::with_iam();
    let application = "asg-termination-reinstall";
    given_application(&emulator, application).await;
    let asg = "asg-termination-reinstall-web";
    emulator.given_auto_scaling_group(asg).await;
    let role = hook_role(&emulator, "CodeDeployReinstallRole").await;
    let group = "asg-termination-reinstall-group";
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": role,
                "autoScalingGroups": [asg],
                "terminationHookEnabled": true,
            }),
        )
        .await;
    let installed = installed_hooks(&emulator, asg).await;
    assert_eq!(
        installed.len(),
        2,
        "case \"the created group\": expected both managed hooks, got {installed:?}"
    );

    // Something outside CodeDeploy takes each hook off the Auto Scaling group,
    // through that service's own front door.
    for (hook, _) in &installed {
        let (status, body) = emulator
            .auto_scaling_query(
                "DeleteLifecycleHook",
                &[
                    ("AutoScalingGroupName", asg),
                    ("LifecycleHookName", hook.as_str()),
                ],
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {hook:?}: DeleteLifecycleHook must succeed, got {status} with {body}"
        );
    }
    let emptied = installed_hooks(&emulator, asg).await;
    assert!(
        emptied.is_empty(),
        "case \"the emptied Auto Scaling group\": expected no hook, got {emptied:?}"
    );

    // An update naming the SAME Auto Scaling group puts them back, under the names
    // the deployment group holds for it.
    emulator
        .ok(
            "UpdateDeploymentGroup",
            json!({
                "applicationName": application,
                "currentDeploymentGroupName": group,
                "autoScalingGroups": [asg],
            }),
        )
        .await;
    let reinstalled = installed_hooks(&emulator, asg).await;
    assert_eq!(
        reinstalled, installed,
        "case \"an update naming the same group\": expected both hooks back, got {reinstalled:?}"
    );
    let (hook, termination_hook) = reported_hooks(&emulator, application, group).await;
    let reported: Vec<String> = [hook, termination_hook].into_iter().flatten().collect();
    let mut names: Vec<String> = reinstalled.iter().map(|(name, _)| name.clone()).collect();
    names.sort();
    let mut reported_sorted = reported.clone();
    reported_sorted.sort();
    assert_eq!(
        reported_sorted, names,
        "case \"an update naming the same group\": expected the group to report the hooks it \
         holds, got {reported:?}"
    );

    // And deleting the deployment group takes both hooks with it.
    let deleted = emulator
        .ok(
            "DeleteDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await;
    assert_eq!(
        deleted["hooksNotCleanedUp"],
        json!([]),
        "case \"the deleted group\": expected every hook to be cleaned up, got {deleted:?}"
    );
    let after = installed_hooks(&emulator, asg).await;
    assert!(
        after.is_empty(),
        "case \"the deleted group\": expected both hooks to be gone, got {after:?}"
    );
}
