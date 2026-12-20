// SPDX-License-Identifier: CC0-1.0

//! How often the SERVICE SCHEDULER tries again for a service whose tasks keep failing to
//! start.
//!
//! # The rule this module implements
//!
//! A service's scheduler "runs and maintains your desired number of tasks" (`CreateService`),
//! so a task that stops is replaced ([`super::service_steady_state`]). A task that stops
//! WITHOUT EVER HAVING RUN is a different matter: the configuration the service was given
//! cannot be launched at all — an image reference no registry serves, an execution resource
//! the agent could not retrieve — so replacing it at the cadence a healthy service is kept at
//! would start, and lose, a task over and over for as long as the service exists.
//!
//! Amazon ECS does not do that. Its scheduler carries THROTTLE LOGIC for exactly this case:
//! when a task of a service stops without having entered a `RUNNING` state, the scheduler
//! begins to incrementally slow down how often it attempts to start that service's tasks, and
//! says so on the service's own event stream
//! ([`unable_to_consistently_start_tasks_message`]) — which is what keeps a service that can
//! never start a task from spending the cluster's resources on launches that cannot be made,
//! and what a client watching the service sees instead of an unbroken stream of identical
//! failures. Once the service is UPDATED the scheduler resumes its ordinary scheduling,
//! because the launches it was losing were the PREVIOUS deployment's and the update rolls a
//! new one.
//!
//! # What the slowdown is read off
//!
//! The service's own tasks, which are where the losses are recorded: the launches of its
//! CURRENT deployment that were lost in a row, newest first
//! ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::consecutive_lost_launches`]),
//! counting a task Amazon ECS never started the containers of
//! ([`TaskRecord::failed_to_launch`]). So nothing has to remember a count beside those records
//! and nothing can disagree with them: a launch that REACHES `RUNNING` ends the run, and a
//! deployment the service has rolled since carries no run at all.
//!
//! The run is what the next attempt is held back by: the replacement after the first loss
//! follows at the span every other step of this store takes ([`TRANSITION_SPAN`]), and each
//! further loss doubles the wait up to a ceiling ([`MAX_LAUNCH_RETRY_SPAN`]). The spans are
//! this emulator's own — AWS documents the slowdown, not an interval for it — and the ladder
//! is what "incrementally" means: a service failing for a reason nobody fixes is tried rarely,
//! while one whose launch simply raced something is tried again at once.
//!
//! Nothing here decides WHEN the scheduler runs: the stored instants do, through the clock
//! pass every door and the pump share ([`super::service_steady_state`]), and the pump waits
//! for the attempt a held-back service is owed like every other step that scheduler owes
//! ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::next_scheduler_step_due_at`]).

use super::*;

/// `ServiceEvent$message` for a service whose tasks keep failing to start, which is what the
/// scheduler writes when it begins to throttle the launches of that service.
///
/// RECORDED and documented behaviour: `ServiceEvent` models only `id`/`createdAt`/`message`,
/// and the Amazon ECS Developer Guide's service event messages give this one for the throttle
/// above. The fixed text is the sentence; the variable part is the service, named in the
/// `(service <name>)` clause every entry of this stream names a service by.
#[must_use]
pub fn unable_to_consistently_start_tasks_message(service_name: &str) -> String {
    format!("(service {service_name}) is unable to consistently start tasks successfully.")
}

/// How many launches a service has to lose in a row before the scheduler says on the event
/// stream that it cannot consistently start that service's tasks.
///
/// More than one, because the sentence is about a REPEATED failure: one lost launch is a
/// launch that failed, and the scheduler replaces it. This emulator's own threshold — AWS
/// documents the message and the slowdown, not the count.
pub const LOST_LAUNCHES_BEFORE_THROTTLE_IS_REPORTED: u32 = 3;

/// The longest the scheduler holds a replacement back for, however many launches a service has
/// lost in a row.
///
/// This emulator's own ceiling, as the ladder below is: the slowdown is incremental and
/// bounded, so a service that has been failing for a long time is still tried now and then —
/// which is what lets a service whose cause was repaired come back with no call at all.
pub const MAX_LAUNCH_RETRY_SPAN: Duration = Duration::from_secs(30);

/// How long the scheduler holds the next launch of a service that has lost `lost` launches in
/// a row back for: one [`TRANSITION_SPAN`] after the first, doubling with each further loss,
/// up to [`MAX_LAUNCH_RETRY_SPAN`].
#[must_use]
pub fn launch_retry_span(lost: u32) -> Duration {
    let doublings = lost.saturating_sub(1).min(16);
    TRANSITION_SPAN
        .saturating_mul(1u32 << doublings)
        .min(MAX_LAUNCH_RETRY_SPAN)
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// How many launches of `service`'s CURRENT deployment were lost IN A ROW, newest first,
    /// and when the last of them was lost.
    ///
    /// Read off the service's own task records, newest first: a task Amazon ECS never started
    /// the containers of is a lost launch ([`TaskRecord::failed_to_launch`]), and the first
    /// task that is anything else — one that ran, one the scheduler retired, one still coming
    /// up — ends the run. Tasks of a deployment this service has since rolled off are not in
    /// it at all, which is what makes an UPDATE resume ordinary scheduling.
    #[must_use]
    pub fn consecutive_lost_launches(&self, service: &ServiceRecord) -> (u32, Option<SystemTime>) {
        // Task ids are minted from a fixed-width monotonic counter and the ARN ends with the
        // id, so sorting the ARNs orders the service's launches oldest first — the same
        // ordering the scheduler reads its task set in ([`Self::scale_service`]).
        let mut launches: Vec<&TaskRecord> = self
            .tasks
            .values()
            .filter(|task| {
                task.cluster_name == service.cluster_name
                    && task.service_name.as_deref() == Some(service.name.as_str())
                    && task.started_by.as_deref() == Some(service.deployment_id.as_str())
            })
            .collect();
        launches.sort_by(|left, right| left.task_arn.cmp(&right.task_arn));
        let mut lost = 0u32;
        let mut last_lost_at = None;
        for task in launches.iter().rev() {
            if !task.failed_to_launch() {
                break;
            }
            if last_lost_at.is_none() {
                last_lost_at = task.launch_failed_at();
            }
            lost = lost.saturating_add(1);
        }
        (lost, last_lost_at)
    }

    /// Whether the scheduler is holding `service`'s next launch attempt back as of `now`, and
    /// so places nothing for it in this pass.
    #[must_use]
    pub fn launch_attempts_throttled(&self, service: &ServiceRecord, now: SystemTime) -> bool {
        self.next_launch_attempt_for(service)
            .is_some_and(|due| due > now)
    }

    /// When the scheduler may next attempt a launch for `service`, for a service whose
    /// launches it is holding back, and `None` for one it is scheduling at its ordinary
    /// cadence.
    fn next_launch_attempt_for(&self, service: &ServiceRecord) -> Option<SystemTime> {
        let (lost, last_lost_at) = self.consecutive_lost_launches(service);
        (lost > 0)
            .then_some(last_lost_at)?
            .map(|at| at + launch_retry_span(lost))
    }

    /// The earliest instant at which a service the scheduler is holding back owes its next
    /// launch attempt, if any — one of the instants the clock pump waits for, since the
    /// attempt is owed whether or not anybody calls again.
    pub(super) fn next_launch_attempt_due_at(&self, now: SystemTime) -> Option<SystemTime> {
        self.services
            .values()
            .filter(|service| service.is_active() && service.places_tasks())
            .filter_map(|service| self.next_launch_attempt_for(service))
            .filter(|due| *due > now)
            .min()
    }

    /// Write the scheduler's own account of a service whose launches it cannot consistently
    /// make onto that service's event stream, for each service `lost` names.
    ///
    /// `lost` is the key of every service that has just lost a launch, which the comparison
    /// that publishes the service action for those losses collects ([`super::task_events`]) —
    /// so the entry is written exactly where the loss is announced. A consecutive repeat of
    /// the same sentence is not appended, for the reason a repeated placement failure is not
    /// ([`Self::record_placement_failure`]): the stream holds the service's latest events, and
    /// re-stating one unchanged condition would push every other event out of it.
    pub(super) fn report_throttled_service_launches(
        &mut self,
        lost: &[((String, String), SystemTime)],
    ) {
        for (key, at) in lost {
            let Some(service) = self.services.get(key) else {
                continue;
            };
            let (count, _) = self.consecutive_lost_launches(service);
            if count < LOST_LAUNCHES_BEFORE_THROTTLE_IS_REPORTED {
                continue;
            }
            let message = unable_to_consistently_start_tasks_message(&service.name);
            if service
                .events
                .last()
                .is_some_and(|event| event.message == message)
            {
                continue;
            }
            let event = self.mint_service_event(*at, message);
            if let Some(service) = self.services.get_mut(key) {
                service.record_events([event]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the wait doubles with each further lost launch and is bounded.
    #[test]
    fn the_retry_ladder_doubles_and_is_bounded() {
        // (lost launches in a row, the span the next attempt is held back by)
        let rows: [(u32, Duration); 7] = [
            (0, TRANSITION_SPAN),
            (1, TRANSITION_SPAN),
            (2, TRANSITION_SPAN * 2),
            (3, TRANSITION_SPAN * 4),
            (4, TRANSITION_SPAN * 8),
            (12, MAX_LAUNCH_RETRY_SPAN),
            (u32::MAX, MAX_LAUNCH_RETRY_SPAN),
        ];
        for (lost, expected) in rows {
            let span = launch_retry_span(lost);
            assert!(
                span == expected,
                "case {lost:?} lost launches: expected {expected:?}, got {span:?}"
            );
            assert!(
                span <= MAX_LAUNCH_RETRY_SPAN,
                "case {lost:?} lost launches: expected at most {MAX_LAUNCH_RETRY_SPAN:?}, got \
                 {span:?}"
            );
        }
    }

    /// RULE: the sentence names the service in the clause this stream names a service by.
    #[test]
    fn the_throttle_sentence_names_its_service() {
        for name in ["web", "sim2real-probe-service"] {
            let written = unable_to_consistently_start_tasks_message(name);
            assert_eq!(
                written,
                format!("(service {name}) is unable to consistently start tasks successfully."),
                "case {name:?}: expected the scheduler's throttle sentence, got {written:?}"
            );
        }
    }
}
