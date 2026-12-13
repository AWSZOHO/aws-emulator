// SPDX-License-Identifier: CC0-1.0

//! The dependency graph a job's steps form: which step waits for which, and whether that
//! wait is over.
//!
//! An Open Job Description step declares the steps it waits for by NAME
//! (`dependencies: [{dependsOn: <step name>}]`, read by [`super::job_template_work`] and
//! stored on the step it was declared on), so an edge of the graph is resolved to step ids
//! through the job that holds both of its ends. Every edge is therefore reachable from BOTH
//! of its steps: as a DEPENDENCY of the step that declared it, and as a CONSUMER of the
//! step it names. The two listings of a step's edges (`ListStepDependencies`,
//! `ListStepConsumers`) and the counts a step summary carries (`dependencyCounts`) are
//! three views of this one graph.

use std::time::SystemTime;

use super::{Job, Step, TASK_RUN_STATUS_SUCCEEDED};
use crate::ops::types::DependencyCounts;

/// `DependencyConsumerResolutionStatus` an edge carries once the step it waits for is done.
///
/// From `smithy_query(query="shape", shape="DependencyConsumerResolutionStatus")`:
/// `RESOLVED`, `UNRESOLVED`.
pub const DEPENDENCY_STATUS_RESOLVED: &str = "RESOLVED";

/// `DependencyConsumerResolutionStatus` an edge carries while the step it waits for still
/// has work left to do.
pub const DEPENDENCY_STATUS_UNRESOLVED: &str = "UNRESOLVED";

/// One edge of a job's step dependency graph, seen from one of its two steps: the step at
/// the OTHER end, and whether the wait that edge describes is over.
#[derive(Debug, Clone)]
pub struct StepEdge {
    pub step_id: String,
    pub status: String,
}

impl Job {
    /// The edges to the steps the step `step_id` waits for, in the order its template
    /// declared them.
    ///
    /// A declared name is resolved to the step of THIS job that carries it; a name no step
    /// of the job carries names no step to wait for and is left out rather than reported as
    /// an id that resolves to nothing — the rule every id this service reports follows.
    pub fn step_dependencies(&self, step_id: &str) -> Vec<StepEdge> {
        let Some(step) = self.steps.iter().find(|step| step.step_id == step_id) else {
            return Vec::new();
        };
        step.dependencies
            .iter()
            .filter_map(|name| self.steps.iter().find(|other| &other.name == name))
            .map(|dependency| self.edge_to(dependency))
            .collect()
    }

    /// The edges from the steps that wait for the step `step_id`, in the order the job
    /// declares those steps.
    ///
    /// The same edges [`Self::step_dependencies`] reports, read from the other end: a step
    /// is a consumer of the one it named, so the step the edge points at is this one and the
    /// step reported is the one that declared it.
    pub fn step_consumers(&self, step_id: &str) -> Vec<StepEdge> {
        let Some(step) = self.steps.iter().find(|step| step.step_id == step_id) else {
            return Vec::new();
        };
        self.steps
            .iter()
            .filter(|consumer| consumer.dependencies.iter().any(|name| name == &step.name))
            .map(|consumer| StepEdge {
                step_id: consumer.step_id.clone(),
                // An edge is resolved by the step it WAITS FOR, whichever end it is read
                // from, so every edge into this step is resolved by this step.
                status: self.resolution_status(step).to_string(),
            })
            .collect()
    }

    /// How many of the step `step_id`'s edges are resolved and how many are not, in both
    /// directions, as `dependencyCounts` reports them.
    ///
    /// `None` for a step in no edge at all: such a step waits for nothing and nothing waits
    /// for it, so there is no dependency relationship to count — which is not the same as a
    /// step whose edges are all resolved.
    pub fn step_dependency_counts(&self, step_id: &str) -> Option<DependencyCounts> {
        let dependencies = self.step_dependencies(step_id);
        let consumers = self.step_consumers(step_id);
        if dependencies.is_empty() && consumers.is_empty() {
            return None;
        }
        Some(DependencyCounts {
            dependencies_resolved: resolved(&dependencies),
            dependencies_unresolved: unresolved(&dependencies),
            consumers_resolved: resolved(&consumers),
            consumers_unresolved: unresolved(&consumers),
        })
    }

    /// The edge whose other end is `dependency`: the step waited for, and whether that wait
    /// is over.
    fn edge_to(&self, dependency: &Step) -> StepEdge {
        StepEdge {
            step_id: dependency.step_id.clone(),
            status: self.resolution_status(dependency).to_string(),
        }
    }

    /// Whether an edge waiting for `step` is resolved.
    ///
    /// The wait an edge describes is over once the work it waits for has been DONE, so an
    /// edge is resolved exactly while the step it waits for reports a run that ran to
    /// completion, and unresolved until then — including while that step is still running
    /// and for a run of it that ended any other way.
    fn resolution_status(&self, step: &Step) -> &'static str {
        if step.run_status(&self.task_run_status) == TASK_RUN_STATUS_SUCCEEDED {
            DEPENDENCY_STATUS_RESOLVED
        } else {
            DEPENDENCY_STATUS_UNRESOLVED
        }
    }

    /// Cancel the work of this job that can never run because a step it waits for has ended
    /// without succeeding, as the service doing it at `at`.
    ///
    /// An edge is resolved only by a step whose run ran to completion (see
    /// [`Job::resolution_status`]), so a step whose run has ENDED any other way never
    /// resolves the edges into the steps that declared it: those steps can never start, and
    /// the service cancels the run they are still waiting for rather than leaving them
    /// waiting for a wait that is over. The cancellation follows the edges in ONE direction
    /// — from a step to its consumers, and on to THEIR consumers — so the steps the ended
    /// step itself waited for, and every step not downstream of it, are left exactly as they
    /// are, and so is every task whose own run already ended
    /// ([`Step::cancel_runnable_tasks`]).
    ///
    /// Answers whether anything moved, so a job whose graph owes nothing is not re-settled.
    pub(super) fn cancel_work_blocked_by_ended_steps(&mut self, at: SystemTime) -> bool {
        let mut moved = false;
        // Cancelling a step's run makes that step one more step whose run ended without
        // succeeding, so the steps waiting for IT are reached by the next pass: the sweep
        // repeats until a pass moves nothing, which walks the graph to any depth and stops
        // on a cycle, where every step has already been cancelled once.
        loop {
            let blocked = self.steps_blocked_by_ended_dependencies();
            let mut pass_moved = false;
            for step_id in blocked {
                if let Some(step) = self.step_mut(&step_id) {
                    pass_moved |= step.cancel_runnable_tasks(super::SERVICE_PRINCIPAL, at);
                }
            }
            if !pass_moved {
                return moved;
            }
            moved = true;
        }
    }

    /// The steps of this job that wait for a step whose run has ended without succeeding, by
    /// step id.
    ///
    /// An edge names the step it waits for by NAME, as the job's template declared it, so a
    /// step is blocked when one of the names it declared is carried by a step of this job
    /// whose run is over and did not succeed.
    fn steps_blocked_by_ended_dependencies(&self) -> Vec<String> {
        let ended: Vec<&str> = self
            .steps
            .iter()
            .filter(|step| run_ended_without_succeeding(&step.run_status(&self.task_run_status)))
            .map(|step| step.name.as_str())
            .collect();
        if ended.is_empty() {
            return Vec::new();
        }
        self.steps
            .iter()
            .filter(|step| {
                step.dependencies
                    .iter()
                    .any(|name| ended.contains(&name.as_str()))
            })
            .map(|step| step.step_id.clone())
            .collect()
    }
}

/// Whether a run reporting `status` is over and did not succeed.
///
/// The two ends a run of a step's tasks reaches other than completion
/// (`smithy_query(query="shape", shape="TaskRunStatus")`): the run was cancelled, or it
/// failed. Both are over, so the wait an edge into that step describes can never be
/// resolved; every other status is a run that has not ended yet, and the step it belongs to
/// can still resolve its edges.
fn run_ended_without_succeeding(status: &str) -> bool {
    matches!(
        status,
        super::TASK_RUN_STATUS_CANCELED | super::TASK_RUN_STATUS_FAILED
    )
}

/// How many of `edges` are resolved.
fn resolved(edges: &[StepEdge]) -> i32 {
    count(edges, DEPENDENCY_STATUS_RESOLVED)
}

/// How many of `edges` are not resolved yet.
fn unresolved(edges: &[StepEdge]) -> i32 {
    count(edges, DEPENDENCY_STATUS_UNRESOLVED)
}

/// How many of `edges` carry `status`, saturating at what the modeled `Integer` count holds.
fn count(edges: &[StepEdge], status: &str) -> i32 {
    i32::try_from(edges.iter().filter(|edge| edge.status == status).count()).unwrap_or(i32::MAX)
}
