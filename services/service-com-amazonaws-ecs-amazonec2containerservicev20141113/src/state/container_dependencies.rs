// SPDX-License-Identifier: CC0-1.0

//! The STARTUP DEPENDENCIES a registration's container definitions declare: the condition one
//! container waits for another on, and the condition that can only be met by a container that
//! is probed.
//!
//! `ContainerDependency$condition` documents what each condition waits for, and two of them
//! name a requirement on the container being waited FOR.
//!
//! "`HEALTHY` - This condition validates that the dependent container passes its Docker health
//! check before permitting other containers to start. This requires that the dependent
//! container has health checks configured." A container with no `healthCheck` is never probed,
//! so it can never pass one — a task whose startup waits on that could never start at all,
//! which is why the registration is refused rather than stored.
//!
//! The two conditions that wait for the container to END — "`COMPLETE` - This condition
//! validates that a dependent container runs to completion (exits) before permitting other
//! containers to start ... This condition can't be set on an essential container" and
//! "`SUCCESS` - This condition is the same as `COMPLETE`, but it also requires that the
//! container exits with a `zero` status. This condition can't be set on an essential
//! container" — name a container the task is expected to outlive, and an ESSENTIAL container
//! is one whose exit stops the whole task (`ContainerDefinition$essential`: "If a container
//! that is marked as essential fails or stops for any reason, all other containers that are
//! part of the task are stopped"), so nothing could start after it. Such a registration is
//! refused rather than stored too.
//!
//! Both rules are about the container list as a WHOLE (the dependency names another container
//! of the same revision) and neither is expressible in the model, so they are checked here,
//! once, for every operation that registers container definitions
//! ([`crate::ops::register_task_definition`] and
//! [`crate::ops::register_daemon_task_definition`]) — which is why it reads a borrowed
//! [`ContainerStartupDependencies`] view rather than one of the two container shapes this API
//! declares. A registration that breaks it is refused BEFORE any revision is allocated, so
//! the family's revision counter does not advance for a request Amazon ECS never persists.

use crate::ops::types::{ContainerDefinition, ContainerDependency, DaemonContainerDefinition};

// The conditions these rules are about, spelled once for this crate beside the readings the
// scheduler weighs a dependency by ([`super::container_health`]), and the default a container
// that said nothing about being essential carries ([`super::DEFAULT_CONTAINER_ESSENTIAL`]).
use super::{
    CONTAINER_CONDITION_COMPLETE, CONTAINER_CONDITION_HEALTHY, CONTAINER_CONDITION_SUCCESS,
    DEFAULT_CONTAINER_ESSENTIAL,
};

/// What one container definition says about the containers its start waits for, read off
/// whichever container shape the registration carries (`ContainerDefinition` or
/// `DaemonContainerDefinition`, whose members for this rule are the same).
#[derive(Debug, Clone, Copy)]
pub struct ContainerStartupDependencies<'a> {
    /// `ContainerDefinition$name` — how the dependencies of the other containers name this
    /// one.
    pub name: &'a str,
    /// Whether this container is PROBED: it declares a `healthCheck` ("The container health
    /// check command and associated configuration parameters for the container").
    pub declares_health_check: bool,
    /// Whether this container is ESSENTIAL — the member as it is RESOLVED, so a container
    /// that said nothing carries the default its own doc states
    /// ([`DEFAULT_CONTAINER_ESSENTIAL`]).
    pub essential: bool,
    /// `ContainerDefinition$dependsOn` — the containers this one's start waits for.
    pub depends_on: &'a [ContainerDependency],
}

impl<'a> ContainerStartupDependencies<'a> {
    /// Read one `ContainerDefinition` of a task-definition registration.
    pub fn of_container(definition: &'a ContainerDefinition) -> Self {
        Self {
            name: definition.name.as_deref().unwrap_or_default(),
            declares_health_check: definition.health_check.is_some(),
            essential: definition.essential.unwrap_or(DEFAULT_CONTAINER_ESSENTIAL),
            depends_on: definition.depends_on.as_deref().unwrap_or_default(),
        }
    }

    /// Read one `DaemonContainerDefinition` of a daemon registration: the same members,
    /// declared on that resource's own container shape.
    pub fn of_daemon_container(definition: &'a DaemonContainerDefinition) -> Self {
        Self {
            name: definition.name.as_deref().unwrap_or_default(),
            declares_health_check: definition.health_check.is_some(),
            essential: definition.essential.unwrap_or(DEFAULT_CONTAINER_ESSENTIAL),
            depends_on: definition.depends_on.as_deref().unwrap_or_default(),
        }
    }
}

/// `ClientException$message` for a registration in which a container's start waits for
/// another container to be HEALTHY while that container declares no health check.
///
/// ONE fixed sentence: it names neither of the two containers and neither the condition's
/// position in the list nor the member path it came in on. RECORDED behaviour, with no
/// trailing period.
pub const HEALTHY_DEPENDENCY_NEEDS_HEALTH_CHECK_MESSAGE: &str =
    "A dependency container with HEALTHY condition must have health check configured";

/// `ClientException$message` for a registration in which a container's start waits for
/// another container to END while that container is one the task cannot outlive.
///
/// ONE fixed sentence naming BOTH conditions that wait for a container to end
/// ([`TERMINAL_CONTAINER_CONDITIONS`]) whichever of the two the dependency carried, and
/// neither of the two containers. RECORDED behaviour, with no trailing period, as the
/// sibling sentence above carries none.
pub const TERMINAL_DEPENDENCY_ON_ESSENTIAL_MESSAGE: &str =
    "A dependency container with SUCCESS or COMPLETE condition cannot be an essential \
     container";

/// The conditions that wait for the container they name to END, which an essential container
/// never does while its task runs: `ContainerDependency$condition`'s `COMPLETE` and
/// `SUCCESS`, each documented "This condition can't be set on an essential container".
const TERMINAL_CONTAINER_CONDITIONS: [&str; 2] =
    [CONTAINER_CONDITION_COMPLETE, CONTAINER_CONDITION_SUCCESS];

/// The FIRST dependency of `containers` that names a container it could never be met by,
/// stated as the refusal's message — or `None` when every condition names a container of the
/// list that can meet it.
///
/// Two conditions are weighed, each against the container the dependency NAMES: a `HEALTHY`
/// condition needs that container to declare a health check, and a condition that waits for
/// it to end ([`TERMINAL_CONTAINER_CONDITIONS`]) needs it to be one the task can outlive.
///
/// The containers are walked in the order the request lists them, and each one's
/// dependencies in the order it declares them, so the refusal a list earns never depends on
/// anything but its values.
///
/// A condition naming a container the list does NOT describe is left alone: the dependency
/// names no container of this revision at all, which is a different condition from one whose
/// container cannot meet it, and Amazon ECS states these sentences about a container of the
/// list.
pub fn container_dependency_violation(
    containers: &[ContainerStartupDependencies<'_>],
) -> Option<String> {
    for container in containers {
        for dependency in container.depends_on {
            let Some(named) = containers
                .iter()
                .find(|candidate| candidate.name == dependency.container_name)
            else {
                continue;
            };
            if dependency.condition == CONTAINER_CONDITION_HEALTHY
                && !named.declares_health_check
            {
                return Some(HEALTHY_DEPENDENCY_NEEDS_HEALTH_CHECK_MESSAGE.to_string());
            }
            if TERMINAL_CONTAINER_CONDITIONS.contains(&dependency.condition.as_str())
                && named.essential
            {
                return Some(TERMINAL_DEPENDENCY_ON_ESSENTIAL_MESSAGE.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A container that waits for nothing, is not probed and is DISPENSABLE: the base every
    /// row below changes, so a row is about the one member it sets.
    fn plain(name: &str) -> ContainerStartupDependencies<'_> {
        ContainerStartupDependencies {
            name,
            declares_health_check: false,
            essential: false,
            depends_on: &[],
        }
    }

    /// One dependency on `container_name` under `condition`.
    fn waits_for(container_name: &str, condition: &str) -> ContainerDependency {
        ContainerDependency {
            container_name: container_name.to_string(),
            condition: condition.to_string(),
        }
    }

    /// RULE: a `HEALTHY` condition needs the container it names to declare a health check;
    /// every other condition needs nothing of its probe.
    #[test]
    fn only_the_healthy_condition_requires_a_probe() {
        // (the condition the dependency carries, whether an unprobed dependency is refused)
        let rows: &[(&str, bool)] = &[
            ("START", false),
            ("COMPLETE", false),
            ("SUCCESS", false),
            (CONTAINER_CONDITION_HEALTHY, true),
        ];
        for (condition, refused) in rows {
            let dependencies = [waits_for("sidecar", condition)];
            let mut app = plain("app");
            app.depends_on = &dependencies;
            let unprobed = container_dependency_violation(&[plain("sidecar"), app]);
            assert_eq!(
                unprobed.is_some(),
                *refused,
                "case {condition:?}: expected refused == {refused}, got {unprobed:?}"
            );
            if *refused {
                assert_eq!(
                    unprobed.as_deref(),
                    Some(HEALTHY_DEPENDENCY_NEEDS_HEALTH_CHECK_MESSAGE),
                    "case {condition:?}: expected the fixed sentence, got {unprobed:?}"
                );
            }
            let mut probed = plain("sidecar");
            probed.declares_health_check = true;
            let beside = container_dependency_violation(&[probed, app]);
            assert!(
                beside.is_none(),
                "case {condition:?}: a probed dependency satisfies every condition, got \
                 {beside:?}"
            );
        }
    }

    /// RULE: a condition that waits for the container it names to END needs that container
    /// to be one the task can outlive; the conditions that wait for it to START or to pass
    /// its probe need nothing of the kind.
    #[test]
    fn only_a_terminal_condition_requires_a_dispensable_container() {
        // (the condition the dependency carries, whether a dependency on an ESSENTIAL
        //  container is refused)
        let rows: &[(&str, bool)] = &[
            ("START", false),
            (CONTAINER_CONDITION_HEALTHY, false),
            (CONTAINER_CONDITION_COMPLETE, true),
            (CONTAINER_CONDITION_SUCCESS, true),
        ];
        for (condition, refused) in rows {
            let dependencies = [waits_for("sidecar", condition)];
            let mut app = plain("app");
            app.depends_on = &dependencies;
            // Probed, so the `HEALTHY` row is about the essential flag alone.
            let mut essential = plain("sidecar");
            essential.declares_health_check = true;
            essential.essential = true;
            let answer = container_dependency_violation(&[essential, app]);
            assert_eq!(
                answer.is_some(),
                *refused,
                "case {condition:?}: expected refused == {refused}, got {answer:?}"
            );
            if *refused {
                assert_eq!(
                    answer.as_deref(),
                    Some(TERMINAL_DEPENDENCY_ON_ESSENTIAL_MESSAGE),
                    "case {condition:?}: expected the fixed sentence, got {answer:?}"
                );
            }
            let mut dispensable = plain("sidecar");
            dispensable.declares_health_check = true;
            let beside = container_dependency_violation(&[dispensable, app]);
            assert!(
                beside.is_none(),
                "case {condition:?}: a dispensable, probed container satisfies every \
                 condition, got {beside:?}"
            );
        }
    }

    /// RULE: a container that says nothing about being essential IS one
    /// ([`DEFAULT_CONTAINER_ESSENTIAL`]), so the view a registration is read through carries
    /// the resolved member.
    #[test]
    fn an_undeclared_container_is_essential() {
        let declared_nothing = ContainerDefinition {
            name: Some("sidecar".to_string()),
            ..ContainerDefinition::default()
        };
        let view = ContainerStartupDependencies::of_container(&declared_nothing);
        assert_eq!(
            view.essential, DEFAULT_CONTAINER_ESSENTIAL,
            "case \"a container that declared no essential member\": expected the documented \
             default, got {}",
            view.essential
        );
        let daemon = DaemonContainerDefinition {
            name: Some("sidecar".to_string()),
            ..DaemonContainerDefinition::default()
        };
        let daemon_view = ContainerStartupDependencies::of_daemon_container(&daemon);
        assert_eq!(
            daemon_view.essential, DEFAULT_CONTAINER_ESSENTIAL,
            "case \"a daemon container that declared no essential member\": expected the \
             documented default, got {}",
            daemon_view.essential
        );
    }

    /// RULE: the dependency is resolved against the list the request carries, whatever order
    /// the two containers come in, and a name the list does not describe is not this
    /// condition.
    #[test]
    fn the_dependency_is_resolved_against_the_list() {
        let dependencies = [waits_for("sidecar", CONTAINER_CONDITION_HEALTHY)];
        let mut app = plain("app");
        app.depends_on = &dependencies;
        for (case, list) in [
            ("the dependency first", vec![plain("sidecar"), app]),
            ("the dependency last", vec![app, plain("sidecar")]),
        ] {
            let answer = container_dependency_violation(&list);
            assert_eq!(
                answer.as_deref(),
                Some(HEALTHY_DEPENDENCY_NEEDS_HEALTH_CHECK_MESSAGE),
                "case {case:?}: expected the fixed sentence, got {answer:?}"
            );
        }
        let elsewhere = container_dependency_violation(&[app]);
        assert!(
            elsewhere.is_none(),
            "case \"a container the list does not describe\": expected no refusal of this \
             rule, got {elsewhere:?}"
        );
    }
}
