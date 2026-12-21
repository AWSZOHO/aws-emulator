// SPDX-License-Identifier: CC0-1.0

//! The MANAGED HOOKS CodeDeploy keeps on each Auto Scaling group a deployment
//! group deploys to: the one place those hooks are named, installed and removed.
//!
//! # The rule this module implements
//!
//! A deployment group that names Auto Scaling groups deploys to the instances
//! those groups LAUNCH, and an instance that joins such a group has to receive the
//! group's current revision before it serves traffic. CodeDeploy arranges that by
//! installing a lifecycle hook of its own on the Auto Scaling group — the "launch
//! hook that CodeDeploy installed into the Auto Scaling group", which a read of the
//! deployment group reports back under `AutoScalingGroup$hook`
//! (`smithy_query(query="shape",shape="AutoScalingGroup")`) — so the Auto Scaling
//! group HOLDS a hook once a deployment group is wired to it, and holds none again
//! once it is not.
//!
//! An instance LEAVING such a group is the mirror image: a deployment group may ask
//! CodeDeploy to run its deployment lifecycle on a terminating instance too, which
//! is what `terminationHookEnabled` asks for ("Set `terminationHookEnabled` to true
//! to have CodeDeploy install a termination hook into your Auto Scaling group",
//! `smithy_query(query="doc",shape="CreateDeploymentGroupInput",member="terminationHookEnabled")`).
//! That is a SECOND hook on the same Auto Scaling group, on the terminating
//! transition rather than the launching one, reported by the same read under
//! `AutoScalingGroup$terminationHook` — "the name of the termination hook that
//! CodeDeploy installed into the Auto Scaling group" — and a group that asked for
//! none carries none.
//!
//! Both hooks are resources of Amazon EC2 Auto Scaling, so they are written where
//! they LIVE: that service's own group record ([`super::auto_scaling_groups`]),
//! through that service's own upsert, so `DescribeLifecycleHooks` reports the very
//! hooks CodeDeploy installed and the group's own delete takes them with the group.
//! Nothing here holds a second copy of a hook; the deployment group keeps only the
//! NAMES it installed per Auto Scaling group
//! ([`super::DeploymentGroup::auto_scaling_launch_hooks`] and
//! [`super::DeploymentGroup::auto_scaling_termination_hooks`]), which is what a read
//! of the deployment group reports and what the call that unwires the group removes.
//!
//! A hook is installed AS the deployment group's service role, so a role that may
//! not install it is refused the call that would
//! ([`super::auto_scaling_hook_permissions`]) and nothing here runs.
//!
//! The hooks notify CodeDeploy through a queue of CODEDEPLOY's own
//! ([`HOOK_NOTIFICATION_QUEUE`]) rather than through anything of the calling
//! account: that target is a reference the hook carries so a reader of the Auto
//! Scaling group sees the hook as CodeDeploy configures it, and nothing here claims
//! the account holds such a queue or writes one into another service's store.
//!
//! Like every other reach into another service's store, this is done with THIS
//! service's store unlocked: the hooks are minted inside the write that stores the
//! deployment group and installed once that write has landed.

use std::collections::BTreeMap;

use ::service_com_amazonaws_autoscaling_autoscaling_2011_01_01::state::{
    LifecycleHookPut, TRANSITION_LAUNCHING, TRANSITION_TERMINATING,
};

use super::auto_scaling_groups::auto_scaling_state;

/// The fixed part of the name CodeDeploy gives its managed LAUNCH hook, which is
/// what tells a reader of an Auto Scaling group's hooks that CodeDeploy installed
/// this one rather than the account itself.
pub const LAUNCH_HOOK_NAME_PREFIX: &str = "CodeDeploy-managed-automatic-launch-deployment-hook";

/// The same for the managed TERMINATION hook: the one CodeDeploy installs on the
/// terminating transition for a deployment group that asked for it, named after the
/// transition it holds exactly as the launch hook is named after its own.
pub const TERMINATION_HOOK_NAME_PREFIX: &str =
    "CodeDeploy-managed-automatic-termination-deployment-hook";

/// How long a managed hook holds the instance it caught for, in the seconds
/// `HeartbeatTimeout` counts: the window CodeDeploy gives itself to run the group's
/// deployment lifecycle on an instance that has just joined — or is about to leave —
/// which is ten minutes.
pub const HOOK_HEARTBEAT_TIMEOUT: i32 = 600;

/// The queue CodeDeploy has its managed hooks notify it through, as the resource
/// part of its ARN: a hook tells CodeDeploy an instance is waiting by putting a
/// message on a queue of CodeDeploy's own, in the Region the deployment group runs
/// in.
pub const HOOK_NOTIFICATION_QUEUE: &str = "codedeploy-lifecycle-hook-notifications";

/// The result a managed hook defaults to when nothing completes the wait it holds
/// an instance at: the instance is ABANDONed rather than put into service, because
/// an instance that never received the revision is not one the group may serve
/// from. That is also Amazon EC2 Auto Scaling's own default for a hook that states
/// none
/// (`::service_com_amazonaws_autoscaling_autoscaling_2011_01_01::state::DEFAULT_LIFECYCLE_ACTION_RESULT`).
pub const HOOK_DEFAULT_RESULT: &str =
    ::service_com_amazonaws_autoscaling_autoscaling_2011_01_01::state::DEFAULT_LIFECYCLE_ACTION_RESULT;

/// Which managed hook a mint or an install is about: the two transitions of an
/// Auto Scaling group's lifecycle CodeDeploy holds an instance at, each with the
/// name prefix its hook carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagedHook {
    /// The hook on an instance JOINING the group, which every wired deployment
    /// group installs.
    Launch,
    /// The hook on an instance LEAVING it, which only a group whose
    /// `terminationHookEnabled` asked for one installs.
    Termination,
}

impl ManagedHook {
    /// The fixed part of the name a hook of this kind carries.
    #[must_use]
    pub fn name_prefix(self) -> &'static str {
        match self {
            Self::Launch => LAUNCH_HOOK_NAME_PREFIX,
            Self::Termination => TERMINATION_HOOK_NAME_PREFIX,
        }
    }

    /// The Auto Scaling lifecycle transition a hook of this kind holds an instance
    /// at (`LIFECYCLE_HOOK_TYPES` of the service that owns the hook).
    fn transition(self) -> &'static str {
        match self {
            Self::Launch => TRANSITION_LAUNCHING,
            Self::Termination => TRANSITION_TERMINATING,
        }
    }

    /// The label the unique part of this hook's name is minted under, so the two
    /// hooks of one deployment group never share a unique part.
    fn mint_label(self) -> &'static str {
        match self {
            Self::Launch => "auto-scaling-launch-hook",
            Self::Termination => "auto-scaling-termination-hook",
        }
    }
}

/// The name of the managed `hook` for the deployment group `deployment_group_name`,
/// made unique by `unique`.
///
/// Three parts: the kind's own prefix ([`ManagedHook::name_prefix`]), the deployment
/// group the hook belongs to and a unique suffix, so two deployment groups wired to
/// one Auto Scaling group carry one hook each and a group wired again gets a new
/// hook rather than overwriting the one that is there.
#[must_use]
pub fn hook_name(hook: ManagedHook, deployment_group_name: &str, unique: &str) -> String {
    format!(
        "{}-{}-{unique}",
        hook.name_prefix(),
        without_separators(deployment_group_name)
    )
}

/// `name` with every separator dropped, keeping its letters and digits in order.
///
/// `DeploymentGroupName` admits the punctuation `+=,.@_-`
/// (`smithy_query(query="shape",shape="DeploymentGroupName")`), while a hook's
/// name states the group as ONE segment between two `-`-joined parts, so the
/// group's own separators are left out of it.
fn without_separators(name: &str) -> String {
    name.chars().filter(char::is_ascii_alphanumeric).collect()
}

/// The Auto Scaling groups of `named` the account HOLDS, in the order the request
/// stated them and each once: the groups a managed hook can be installed on at all.
///
/// Read through the one resolution of a request's `autoScalingGroups` against the
/// service that owns them ([`super::auto_scaling_groups::held_groups`]), so a name
/// no group answers to takes no hook — there is no group to install one on, and
/// that name is refused for itself.
///
/// Call it with no store of this service locked.
pub fn hookable_groups<Eng: Send + Sync + 'static>(engine: &Eng, named: &[String]) -> Vec<String> {
    super::auto_scaling_groups::held_groups(engine, named)
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

/// One managed hook of `hook`'s kind per Auto Scaling group of `named`, keyed by
/// that group's name: the names this write INSTALLS, minted before anything is
/// stored.
///
/// `named` are the groups a hook can be installed on ([`hookable_groups`]).
/// `counter` is the store's own id counter ([`super::mint_uuid_from`]), so each
/// hook's unique part is minted exactly as every other id of this service is, and a
/// name stated twice costs one hook.
pub fn minted_hooks(
    counter: &mut u64,
    hook: ManagedHook,
    deployment_group_name: &str,
    named: &[String],
) -> BTreeMap<String, String> {
    let mut hooks: BTreeMap<String, String> = BTreeMap::new();
    for name in named {
        let name = name.trim();
        if name.is_empty() || hooks.contains_key(name) {
            continue;
        }
        let unique = super::mint_uuid_from(counter, hook.mint_label());
        hooks.insert(
            name.to_string(),
            hook_name(hook, deployment_group_name, &unique),
        );
    }
    hooks
}

/// Install each hook of `hooks` on the Auto Scaling group it is keyed by, in that
/// service's own store, on the transition `hook`'s kind holds an instance at.
///
/// `region` is the Region the deployment group runs in, which is where the queue the
/// hook notifies lives, and `role_arn` the group's service role, the role the hook
/// publishes to that queue under — the pair Amazon EC2 Auto Scaling requires a hook
/// with a notification target to carry
/// (`smithy_query(query="doc",shape="PutLifecycleHookType",member="RoleARN")`).
///
/// Installing is an UPSERT of the hook by name, so a hook something removed from
/// the Auto Scaling group is put back by the next call that wires the deployment
/// group to it, and one that is already there is left as it stands.
///
/// A group the account no longer holds takes no hook: the hook lives on the group,
/// so there is nothing to install it on. An engine carrying no Auto Scaling store
/// installs nothing.
///
/// Call it with no store of this service locked: it takes the Auto Scaling store's
/// lock.
pub fn install_hooks<Eng: Send + Sync + 'static>(
    engine: &Eng,
    hook: ManagedHook,
    region: &str,
    role_arn: &str,
    hooks: &BTreeMap<String, String>,
) {
    if hooks.is_empty() {
        return;
    }
    let Some(held) = auto_scaling_state(engine) else {
        return;
    };
    let put = LifecycleHookPut {
        lifecycle_transition: Some(hook.transition().to_string()),
        notification_target_arn: Some(notification_target_arn(region)),
        role_arn: Some(role_arn.to_string()),
        notification_metadata: None,
        heartbeat_timeout: Some(HOOK_HEARTBEAT_TIMEOUT),
        default_result: Some(HOOK_DEFAULT_RESULT.to_string()),
    };
    let mut groups = held.lock();
    for (group_name, hook_name) in hooks {
        let Some(group) = groups.groups.get_mut(group_name) else {
            continue;
        };
        if let Err(refusal) = group.put_lifecycle_hook(hook_name, &put) {
            // At `warn` because the deployment group is wired to a group whose hook
            // could not be installed, which is what `hooksNotCleanedUp` reports the
            // other way round.
            ::tracing::warn!(
                group = group_name,
                hook = hook_name,
                ?refusal,
                "a managed CodeDeploy hook could not be installed on an Auto Scaling group"
            );
        }
    }
}

/// Remove each hook of `hooks` — pairs of the Auto Scaling group's name and the
/// hook's — from the group it is named with.
///
/// A list of PAIRS rather than a map keyed by group, because several deployment
/// groups may be wired to one Auto Scaling group and each keeps a hook of its own
/// on it, and one deployment group keeps two: a removal names every hook it is
/// taking away.
///
/// A group the account no longer holds carries no hook of this deployment group
/// either — the group's own delete took its hooks with it — and neither does one
/// something already removed the hook from, so both are nothing to do. Called when
/// a deployment group stops deploying to an Auto Scaling group: the group's delete,
/// and an update that re-wires it or stops asking for its termination hook. The
/// removal is by NAME, so it is the same call whichever transition the hook held.
///
/// Call it with no store of this service locked.
pub fn remove_hooks<Eng: Send + Sync + 'static>(engine: &Eng, hooks: &[(String, String)]) {
    if hooks.is_empty() {
        return;
    }
    let Some(held) = auto_scaling_state(engine) else {
        return;
    };
    let mut groups = held.lock();
    for (group_name, hook_name) in hooks {
        if let Some(group) = groups.groups.get_mut(group_name) {
            group.delete_lifecycle_hook(hook_name);
        }
    }
}

/// The hooks of `hooks`, keyed by Auto Scaling group, as the pairs
/// [`remove_hooks`] takes.
#[must_use]
pub fn hook_pairs(hooks: &BTreeMap<String, String>) -> Vec<(String, String)> {
    hooks
        .iter()
        .map(|(group, hook)| (group.clone(), hook.clone()))
        .collect()
}

/// The ARN of the queue the managed hooks notify CodeDeploy through
/// ([`HOOK_NOTIFICATION_QUEUE`]), in `region`: the Amazon SQS form
/// `arn:<partition>:sqs:<region>:<account>:<queue-name>`, with the account segment
/// from the engine rather than a literal.
fn notification_target_arn(region: &str) -> String {
    ::engine::emulator_arn("sqs", region, HOOK_NOTIFICATION_QUEUE)
}

#[cfg(test)]
mod tests {
    //! How a hook is NAMED and which groups one write mints a hook for. That the
    //! hooks are installed on the Auto Scaling group, and removed again, is
    //! asserted end to end against that service's own records in
    //! `tests/all/auto_scaling_managed_launch_hook.rs`.

    use super::*;

    #[test]
    fn the_hook_name_states_the_prefix_the_group_without_separators_and_the_unique_part() {
        // Rows differ along the separators the deployment group's name carries and
        // along the KIND of hook, whose prefix names the transition it holds;
        // `DeploymentGroupName` admits `+=,.@_-`
        // (`smithy_query(query="shape",shape="DeploymentGroupName")`).
        let cases: &[(&str, &str, &str)] = &[
            ("a name of letters alone", "web", "web"),
            ("a hyphenated name", "web-fleet", "webfleet"),
            ("an underscored name", "web_fleet", "webfleet"),
            ("a name of every admitted separator", "a+b=c,d.e@f_g-h", "abcdefgh"),
            ("a name carrying digits", "web-2", "web2"),
        ];

        for (case, group, compacted) in cases {
            for hook in [ManagedHook::Launch, ManagedHook::Termination] {
                let name = hook_name(hook, group, "0f1e2d3c");
                let expected = format!("{}-{compacted}-0f1e2d3c", hook.name_prefix());
                assert_eq!(
                    name, expected,
                    "case {case:?} on {hook:?}: expected {expected:?}, got {name:?}"
                );
            }
        }
    }

    #[test]
    fn one_hook_is_minted_per_distinct_group_named() {
        let named = vec![
            "asg-web".to_string(),
            " asg-api ".to_string(),
            "asg-web".to_string(),
            "  ".to_string(),
        ];
        for hook in [ManagedHook::Launch, ManagedHook::Termination] {
            let mut counter = 0;
            let hooks = minted_hooks(&mut counter, hook, "web-fleet", &named);
            let keys: Vec<&str> = hooks.keys().map(String::as_str).collect();
            assert_eq!(
                keys,
                vec!["asg-api", "asg-web"],
                "case \"a repeated name, a padded one and a blank one\" on {hook:?}: expected one \
                 hook per distinct group, got {hooks:?}"
            );
            let unique: ::std::collections::HashSet<&String> = hooks.values().collect();
            assert_eq!(
                unique.len(),
                hooks.len(),
                "case \"two groups\" on {hook:?}: expected a hook name of its own per group, got \
                 {hooks:?}"
            );
            for (group, name) in &hooks {
                assert!(
                    name.starts_with(&format!("{}-webfleet-", hook.name_prefix())),
                    "case {group:?} on {hook:?}: expected the managed hook name, got {name:?}"
                );
            }
        }
    }

    #[test]
    fn the_two_kinds_of_hook_never_share_a_name() {
        // One deployment group, one Auto Scaling group, both hooks minted from the
        // one id counter the store holds: the names differ in more than their
        // prefix, so neither call that removes one can take the other with it.
        let mut counter = 0;
        let named = vec!["asg-web".to_string()];
        let launch = minted_hooks(&mut counter, ManagedHook::Launch, "web-fleet", &named);
        let termination = minted_hooks(&mut counter, ManagedHook::Termination, "web-fleet", &named);
        let launch_name = launch.get("asg-web").cloned().unwrap_or_default();
        let termination_name = termination.get("asg-web").cloned().unwrap_or_default();
        assert_ne!(
            launch_name, termination_name,
            "case \"one group carrying both hooks\": expected two names, got {launch_name:?} twice"
        );
        assert!(
            launch_name.starts_with(LAUNCH_HOOK_NAME_PREFIX)
                && termination_name.starts_with(TERMINATION_HOOK_NAME_PREFIX),
            "case \"one group carrying both hooks\": expected each name to state its own \
             transition, got {launch_name:?} and {termination_name:?}"
        );
    }
}
