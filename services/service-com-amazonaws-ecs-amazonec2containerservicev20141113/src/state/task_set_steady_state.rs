// SPDX-License-Identifier: CC0-1.0

//! What a TASK SET reaching its steady state writes onto the EVENT STREAM of the service
//! it belongs to.
//!
//! `Service$events` is "the event stream for your service", and the convergence of a
//! service whose tasks come from a task set is the convergence of those task sets: a
//! service with an external deployment controller places no task of its own
//! ([`ServiceRecord::places_tasks`]), so the steady state its stream announces is the one
//! its task sets reach rather than one its own scheduler settles
//! ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::settle_services`], which
//! writes the two entries of a rolling deployment).
//!
//! Two entries, in the order the scheduler writes them: the TASK SET's own transition, and
//! then the service's steady state once every task set it holds has reached one. The
//! wording follows the service event messages Amazon ECS documents ("Amazon ECS service
//! event messages" in the Developer Guide), completed only by the service's name and the
//! task set's id, both read off the records.

use super::*;

/// `ServiceEvent$message` for the task set `task_set_id` of the service `service_name`
/// having reached its steady state: the fixed text with the service and the task set it is
/// about, which is how every entry of this stream names the resources it reports on.
pub fn task_set_steady_state_message(service_name: &str, task_set_id: &str) -> String {
    format!("(service {service_name}, taskSet {task_set_id}) updated state to STEADY_STATE.")
}

/// `ServiceEvent$message` for the service `service_name` holding everything it wants — the
/// sentence a client polls the stream for, written both when a ROLLING deployment's own
/// rollout settles ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::settle_services`])
/// and when the task sets a service deploys through have converged, so the two paths cannot
/// word the same steady state two ways.
pub fn service_steady_state_message(service_name: &str) -> String {
    format!("(service {service_name}) has reached a steady state.")
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Whether `task_set` holds the tasks it is scaled to with nothing on its way up or
    /// out: `TaskSet$stabilityStatus` is `STEADY_STATE` when "the task `runningCount` is
    /// equal to the `computedDesiredCount`" and "the `pendingCount` is 0", and a task set
    /// whose steady state the scheduler has not confirmed yet
    /// ([`TaskSetRecord::stable_due_at`]) or that is being drained away has reached none.
    ///
    /// The ONE reading of a task set's steady state: what the task set reports as its
    /// `stabilityStatus` ([`Self::task_set_view`]) and what the service's own event stream
    /// announces are the same question asked twice.
    pub fn task_set_is_steady(&self, task_set: &TaskSetRecord) -> bool {
        let tally = self.task_set_tally(task_set);
        task_set.stable_due_at.is_none()
            && task_set.status != TASK_SET_DRAINING
            && tally.running == self.computed_desired_count(task_set)
            && tally.pending == 0
    }

    /// Write what the task set `task_set_arn` reaching its steady state at `at` owes the
    /// event stream of the service it belongs to.
    ///
    /// The task set's own transition is written for whichever service holds it. The
    /// service's steady state follows it only for a service whose tasks COME from its task
    /// sets — one placing its own tasks reaches its steady state through its rollout
    /// instead — and only once every task set it holds has reached one, which is the
    /// instant that service holds everything it wants. That instant is also what
    /// `Service$runStatus` reports from ([`ServiceRecord::reached_steady_state`]), so the
    /// stream and the run status cannot disagree.
    pub(super) fn record_task_set_steady_state(&mut self, task_set_arn: &str, at: SystemTime) {
        let Some(task_set) = self
            .task_sets
            .values()
            .find(|task_set| task_set.arn == task_set_arn)
            .cloned()
        else {
            return;
        };
        let key = (task_set.cluster_name.clone(), task_set.service_name.clone());
        let Some(service) = self.services.get(&key) else {
            return;
        };
        let service_name = service.name.clone();
        // A service the scheduler places the tasks of settles through its own rollout, and
        // a service on its way out is not converging on anything.
        let owes_steady_state = !service.places_tasks()
            && service.is_active()
            && !service.reached_steady_state
            && self
                .service_task_sets(&key.0, &key.1)
                .iter()
                .all(|held| self.task_set_is_steady(held));
        let mut events = vec![self.mint_service_event(
            at,
            task_set_steady_state_message(&service_name, &task_set.id),
        )];
        if owes_steady_state {
            events.push(self.mint_service_event(at, service_steady_state_message(&service_name)));
        }
        if let Some(service) = self.services.get_mut(&key) {
            service.record_events(events);
            if owes_steady_state {
                service.reached_steady_state = true;
            }
        }
    }
}
