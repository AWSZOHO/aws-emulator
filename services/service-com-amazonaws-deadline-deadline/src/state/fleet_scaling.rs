// SPDX-License-Identifier: CC0-1.0

//! How many workers this service RECOMMENDS a customer-managed fleet run, and the event that
//! carries each change of that recommendation onto the account's event bus.
//!
//! A customer-managed fleet is scaled by its own owner rather than by this service: the fleet
//! declares an auto scaling mode ([`crate::ops::types::AUTO_SCALING_MODE_VALUES`]), and a fleet
//! whose mode is [`AUTO_SCALING_MODE_EVENT_BASED`] is one whose owner has asked to be TOLD how
//! many workers the queued work needs, so that whatever provisions its workers — an Auto
//! Scaling group, a rule's target, a script — can act on it without polling this service. A
//! fleet in [`AUTO_SCALING_MODE_NO_SCALING`], and a service-managed fleet (which this service
//! scales itself), is told nothing.
//!
//! So the recommendation is published, not merely computed: a change of the recommended fleet
//! size goes to the account's default event bus ([`DEFAULT_EVENT_BUS`]) under the `source`
//! this service owns ([`DEADLINE_EVENT_SOURCE`]) and the `detail-type` of a fleet-size
//! recommendation ([`FLEET_SIZE_RECOMMENDATION_DETAIL_TYPE`]), carrying in the event `detail`
//! the farm and the fleet the recommendation is about and the size it moved FROM and TO. A
//! consumer with a rule on that pattern therefore learns that the fleet should grow without
//! making a further call.
//!
//! WHAT is recommended: the workers the fleet's own pending work needs. Work reaches a fleet
//! only through a queue-fleet association that is scheduling
//! ([`super::QUEUE_FLEET_ASSOCIATION_STATUS_ACTIVE`]) for a queue that is handing its work
//! over ([`super::QUEUE_STATUS_SCHEDULING`]) — the same reading of "this fleet may be given
//! this queue's work" the scheduler itself applies (`super::scheduling`) — so the pending work
//! is every task of those queues' jobs that is waiting for a worker
//! ([`super::TASK_RUN_STATUS_READY`]), one worker per waiting task, plus the idle workers the
//! fleet's auto scaling configuration asks to be kept standing by
//! (`standbyWorkerCount`, "the number of idle workers maintained and ready to process incoming
//! tasks"). The figure is then held inside the fleet's own worker-count window, because
//! `maxWorkerCount` is the number of workers this service "limits the number of workers to
//! less than or equal to" and `minWorkerCount` is the fleet's floor
//! (`smithy_query(query="operation", operation="UpdateFleet")`).
//!
//! WHEN it is published: when it CHANGES. The size a fleet nothing has been recommended for
//! is compared against the workers it is running, so a fleet switched to event-based scaling
//! with nothing queued is not told to stay where it is, while one with work waiting is told to
//! grow. The recommendation each fleet now carries is remembered beside the fleet
//! ([`super::Fleet::recommended_worker_count`]) so the next change is a change and not a
//! repetition; it is written by the PUBLISHER alone — never by a read of the fleet — so what a
//! later caller is told about the fleet does not depend on who published what.
//!
//! The evaluation is made by the doors that change the pull on a fleet (a job created or
//! retargeted, an association created, moved or taken away, a fleet updated, a worker given
//! its next task) and again at each instant the CLOCK still owes one of this farm's jobs,
//! because the work a job queues becomes ready on the clock
//! ([`super::job_creation_due_instants`]) and a consumer of the bus makes no call that could
//! carry that evaluation. Nothing sleeps inside a handler: the waiting is done by a bounded
//! task that resumes at the due instant ([`publish_fleet_size_recommendations`]).
//!
//! EventBridge is reached the way every emulated service reaches another: the AWS SDK over the
//! framework's in-process callback, through the ONE client construction
//! [`::service_common::eventbridge_client`] holds, so nothing here opens a socket or names
//! another service's crate, and the only thing the address is built from is the Region the
//! call that triggered the evaluation was signed for. Publication is BEST EFFORT — an emulator
//! with no EventBridge mounted has nowhere to publish — so a failure is traced and the
//! operation's own answer stands.

use ::std::time::Instant;

use ::smithy_server_runtime::EmbeddedEmulator;

use super::{
    ComAmazonawsDeadlineDeadlineState, Fleet, QUEUE_FLEET_ASSOCIATION_STATUS_ACTIVE,
    QUEUE_STATUS_SCHEDULING, TASK_RUN_STATUS_READY,
};
use crate::ops::types::FleetConfiguration;

/// The `source` every event this service publishes carries: the event source AWS publishes
/// this service's own events under, built from the service principal of its endpoint
/// (`smithy_query(query="service_info")` publishes the namespace `deadline`).
pub const DEADLINE_EVENT_SOURCE: &str = "aws.deadline";

/// The `detail-type` a change of a fleet's recommended size is published under — the whole
/// class of them, which is what a rule written for a fleet's auto scaling matches on.
pub const FLEET_SIZE_RECOMMENDATION_DETAIL_TYPE: &str = "Fleet Size Recommendation Change";

/// The bus an AWS service's own events go to.
pub const DEFAULT_EVENT_BUS: &str = "default";

/// The `AutoScalingMode` of a customer-managed fleet whose owner scales it on this service's
/// recommendations.
///
/// From `smithy_query(query="shape", shape="AutoScalingMode")`: `NO_SCALING`,
/// `EVENT_BASED_AUTO_SCALING`.
pub const AUTO_SCALING_MODE_EVENT_BASED: &str = "EVENT_BASED_AUTO_SCALING";

/// The `AutoScalingMode` of a customer-managed fleet whose size nothing is recommended for.
pub const AUTO_SCALING_MODE_NO_SCALING: &str = "NO_SCALING";

/// How many idle workers a fleet whose auto scaling configuration names none is kept standing
/// by with.
///
/// `standbyWorkerCount` is "the number of idle workers maintained and ready to process incoming
/// tasks. The default is 0" (`smithy_query(query="shape",
/// shape="CustomerManagedAutoScalingConfiguration")`).
pub const DEFAULT_STANDBY_WORKER_COUNT: i32 = 0;

/// How many farms this process evaluates recommendations for AT ONCE.
///
/// Each evaluation holds a slot until it ends, so the work in flight — and the in-process calls
/// it makes — cannot grow with the rate the doors that trigger it are called at. The figure is
/// far above the farms one client drives and far below the fleets this store holds, so an
/// ordinary client never meets it.
pub const MAX_CONCURRENT_RECOMMENDATION_PUBLICATIONS: usize = 64;

/// How many times one such evaluation looks again, once per clock-owed instant of the farm it
/// is about.
///
/// A created job owes two moves ([`super::job_creation_due_instants`]) and an update one, so a
/// handful of rounds covers the moves one call can leave owed; the cap is what stops a store
/// that is being written to continuously from keeping one task alive for ever.
pub const MAX_RECOMMENDATION_ROUNDS: usize = 8;

/// The slots those evaluations take, one each, held until the evaluation ends.
static PUBLICATION_SLOTS: ::tokio::sync::Semaphore =
    ::tokio::sync::Semaphore::const_new(MAX_CONCURRENT_RECOMMENDATION_PUBLICATIONS);

impl Fleet {
    /// The `AutoScalingMode` this fleet declares, or `None` for a service-managed fleet, whose
    /// scaling is this service's own rather than its owner's.
    #[must_use]
    pub fn auto_scaling_mode(&self) -> Option<&str> {
        match &self.configuration {
            FleetConfiguration::customerManaged(customer_managed) => {
                Some(customer_managed.mode.as_str())
            }
            FleetConfiguration::serviceManagedEc2(_) => None,
        }
    }

    /// Whether this fleet's owner scales it on the recommendations this service publishes.
    #[must_use]
    pub fn scales_on_recommendations(&self) -> bool {
        self.auto_scaling_mode() == Some(AUTO_SCALING_MODE_EVENT_BASED)
    }

    /// How many idle workers this fleet is kept standing by with, which is the part of its
    /// recommended size that no queued task accounts for.
    ///
    /// A negative count is no count at all: the member's own range is `0..` (see
    /// [`DEFAULT_STANDBY_WORKER_COUNT`]).
    #[must_use]
    pub fn standby_worker_count(&self) -> i32 {
        match &self.configuration {
            FleetConfiguration::customerManaged(customer_managed) => customer_managed
                .auto_scaling_configuration
                .as_ref()
                .and_then(|configuration| configuration.standby_worker_count)
                .unwrap_or(DEFAULT_STANDBY_WORKER_COUNT)
                .max(0),
            FleetConfiguration::serviceManagedEc2(_) => DEFAULT_STANDBY_WORKER_COUNT,
        }
    }

    /// The fleet size `pending` waiting tasks recommend for this fleet: one worker per waiting
    /// task plus the standing-by workers, held inside the fleet's own worker-count window.
    #[must_use]
    pub fn recommended_size_for(&self, pending: i32) -> i32 {
        let wanted = pending.saturating_add(self.standby_worker_count());
        // The window is a window: a create and an update each refuse a minimum above the
        // maximum (`crate::state::inverted_worker_count_window`), so the floor never exceeds
        // the ceiling here.
        wanted.clamp(
            self.min_worker_count.min(self.max_worker_count),
            self.max_worker_count,
        )
    }
}

/// One change of a fleet's recommended size, rendered from the stored fleet and waiting to be
/// published.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FleetSizeRecommendation {
    /// The Region the event is published in: the Region of the call the evaluation was made
    /// for, which is the Region every other answer of this service about that fleet is scoped
    /// to.
    pub region: String,
    /// The farm the fleet belongs to, as the `detail` names it.
    pub farm_id: String,
    /// The fleet the recommendation is about, as the `detail` names it.
    pub fleet_id: String,
    /// The size this fleet was last recommended — the workers it is running, where nothing has
    /// been recommended for it yet.
    pub old_fleet_size: i32,
    /// The size it is recommended now.
    pub new_fleet_size: i32,
}

impl FleetSizeRecommendation {
    /// The event's `detail`: which fleet of which farm, and the sizes the recommendation moved
    /// between.
    #[must_use]
    pub fn detail(&self) -> ::serde_json::Value {
        ::serde_json::json!({
            "farmId": self.farm_id,
            "fleetId": self.fleet_id,
            "oldFleetSize": self.old_fleet_size,
            "newFleetSize": self.new_fleet_size,
        })
    }

    /// Publish this recommendation onto the account's default event bus in the fleet's Region.
    ///
    /// Call it with NO store lock held. Nothing about the answer changes what the caller of the
    /// operation is told, for the reason the module docs give.
    pub async fn publish(&self, callback: &EmbeddedEmulator) {
        let client =
            ::service_common::eventbridge_client::eventbridge_client(callback, &self.region);
        let entry = ::aws_sdk_eventbridge::types::PutEventsRequestEntry::builder()
            .event_bus_name(DEFAULT_EVENT_BUS)
            .source(DEADLINE_EVENT_SOURCE)
            .detail_type(FLEET_SIZE_RECOMMENDATION_DETAIL_TYPE)
            .detail(self.detail().to_string())
            .build();
        match client.put_events().entries(entry).send().await {
            Ok(answer) if answer.failed_entry_count() > 0 => {
                ::tracing::warn!(
                    fleet_id = %self.fleet_id,
                    region = %self.region,
                    "a fleet size recommendation was not accepted by the default event bus"
                );
            }
            Ok(_) => {}
            Err(error) => {
                ::tracing::warn!(
                    fleet_id = %self.fleet_id,
                    region = %self.region,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "a fleet size recommendation could not be published"
                );
            }
        }
    }
}

impl ComAmazonawsDeadlineDeadlineState {
    /// How many tasks are waiting for a worker of `fleet_id`.
    ///
    /// The queues counted are the ones whose work this fleet may be given — an association
    /// that is scheduling, for a queue that is handing its work over — and the tasks counted
    /// are those of its jobs that are waiting to run and that this emulator can place at all
    /// ([`super::Job::assignable`]), which is the same reading the scheduler applies when it
    /// hands a worker its next task.
    #[must_use]
    pub fn fleet_pending_task_count(&self, farm_id: &str, fleet_id: &str) -> i32 {
        let Some(farm) = self.farms.get(farm_id) else {
            return 0;
        };
        let mut pending: i32 = 0;
        for queue in farm.queues.values() {
            let scheduling = queue
                .fleet_associations
                .get(fleet_id)
                .is_some_and(|association| {
                    association.status == QUEUE_FLEET_ASSOCIATION_STATUS_ACTIVE
                });
            if !scheduling || farm.reported_queue_status(queue).0 != QUEUE_STATUS_SCHEDULING {
                continue;
            }
            for job in queue.jobs.values().filter(|job| job.assignable()) {
                let waiting = job
                    .tasks()
                    .filter(|task| task.run_status == TASK_RUN_STATUS_READY)
                    .count();
                pending = pending.saturating_add(i32::try_from(waiting).unwrap_or(i32::MAX));
            }
        }
        pending
    }

    /// The fleet size this service recommends for `fleet_id` right now, or `None` for a fleet
    /// nothing is recommended for: one this store does not hold, and one whose owner does not
    /// scale it on these events.
    #[must_use]
    pub fn recommended_fleet_size(&self, farm_id: &str, fleet_id: &str) -> Option<i32> {
        let fleet = self.fleet(farm_id, fleet_id)?;
        if !fleet.scales_on_recommendations() {
            return None;
        }
        Some(fleet.recommended_size_for(self.fleet_pending_task_count(farm_id, fleet_id)))
    }

    /// Every change of a recommended fleet size the fleets of `farm_id` owe, TAKING the change
    /// with it: the recommendation each fleet now carries is recorded, so the same change is
    /// published once however many evaluations run.
    ///
    /// A WRITE of exactly the kind a reporting path makes: the moves the clock already made due
    /// are materialised first (`super::ComAmazonawsDeadlineDeadlineState::settle_farm_jobs` and
    /// the status each fleet and association owes), each of which was owed at this instant
    /// whether or not anybody called, and what is recorded beside that is which recommendation
    /// has been published — bookkeeping that changes no answer this store gives a caller.
    ///
    /// Call it with the store's guard held and publish what it answers with the guard given
    /// back: no lock of this store is ever held across a call to another service.
    pub fn take_fleet_size_recommendations(
        &mut self,
        farm_id: &str,
        region: &str,
    ) -> Vec<FleetSizeRecommendation> {
        self.settle_farm_jobs(farm_id);
        if let Some(farm) = self.farms.get_mut(farm_id) {
            for queue in farm.queues.values_mut() {
                for association in queue.fleet_associations.values_mut() {
                    association.settle_status();
                }
            }
            for fleet in farm.fleets.values_mut() {
                fleet.settle_status();
            }
        }

        // Sorted, so several changes answered by one evaluation are published in an order that
        // does not depend on how the store's map happened to be laid out.
        let mut fleet_ids: Vec<String> = match self.farms.get(farm_id) {
            Some(farm) => farm.fleets.keys().cloned().collect(),
            None => return Vec::new(),
        };
        fleet_ids.sort();

        let mut changes = Vec::new();
        for fleet_id in fleet_ids {
            // Read before the fleet is borrowed mutably: the figure is about the farm's queues
            // and jobs, not about the fleet alone.
            let recommended = self.recommended_fleet_size(farm_id, &fleet_id);
            let Some(fleet) = self
                .farms
                .get_mut(farm_id)
                .and_then(|farm| farm.fleets.get_mut(&fleet_id))
            else {
                continue;
            };
            let Some(new_fleet_size) = recommended else {
                // A fleet whose owner does not scale it on these events is recommended
                // nothing, so a later switch into event-based scaling starts from the workers
                // the fleet is running rather than from a recommendation nobody was sent.
                fleet.recommended_worker_count = None;
                continue;
            };
            let old_fleet_size = fleet
                .recommended_worker_count
                .unwrap_or_else(|| fleet.worker_count());
            fleet.recommended_worker_count = Some(new_fleet_size);
            if new_fleet_size == old_fleet_size {
                continue;
            }
            changes.push(FleetSizeRecommendation {
                region: region.to_string(),
                farm_id: farm_id.to_string(),
                fleet_id,
                old_fleet_size,
                new_fleet_size,
            });
        }
        changes
    }

    /// The next instant at which a move the CLOCK owes this farm could change what its fleets
    /// are recommended, as of `now`.
    ///
    /// The work a created job queues becomes ready on the clock, and an update of a job or a
    /// drain of an association takes work off a fleet the same way, so those due instants are
    /// the instants a further evaluation is owed at. `None` once the farm owes none.
    #[must_use]
    pub fn next_fleet_recommendation_due_instant(
        &self,
        farm_id: &str,
        now: Instant,
    ) -> Option<Instant> {
        let farm = self.farms.get(farm_id)?;
        farm.queues
            .values()
            .flat_map(|queue| {
                queue
                    .jobs
                    .values()
                    .flat_map(|job| {
                        [
                            job.create_complete_due_at,
                            job.reconcile_due_at,
                            job.update_due_at,
                        ]
                    })
                    .chain(
                        queue
                            .fleet_associations
                            .values()
                            .map(|association| association.stopped_due_at),
                    )
            })
            .flatten()
            .filter(|due| *due > now)
            .min()
    }
}

/// Publish every change of a recommended fleet size the fleets of `farm_id` owe, and every
/// change the clock still owes them thereafter, without the call that triggered the evaluation
/// waiting for any of it.
///
/// The work a `CreateJob` queues does not become ready in the instant that call is answered —
/// it becomes ready on this store's own clock ([`super::job_creation_due_instants`]) — so an
/// evaluation made only when the call is answered would recommend the fleet nothing, and no
/// later call of this account can carry the one that matters: a consumer of the bus makes none.
/// The evaluation is therefore made from a task that looks again at each instant this farm owes
/// a move at ([`ComAmazonawsDeadlineDeadlineState::next_fleet_recommendation_due_instant`]),
/// takes the changes under the store's guard and publishes them with the guard given back.
///
/// The tasks in flight are CAPPED at [`MAX_CONCURRENT_RECOMMENDATION_PUBLICATIONS`] and each
/// makes at most [`MAX_RECOMMENDATION_ROUNDS`] rounds, so neither the work nor the in-process
/// calls this makes can grow with the rate calls arrive at. An evaluation that finds no slot is
/// not made, and says so in the log, which is the same best-effort answer as an emulator with
/// no EventBridge to publish to.
///
/// Call it with NO store lock held.
pub fn publish_fleet_size_recommendations(
    state: ::engine::ServiceState<ComAmazonawsDeadlineDeadlineState>,
    callback: EmbeddedEmulator,
    region: String,
    farm_id: String,
) {
    let Ok(slot) = PUBLICATION_SLOTS.try_acquire() else {
        ::tracing::warn!(
            farm_id = %farm_id,
            "this process is already evaluating \
             {MAX_CONCURRENT_RECOMMENDATION_PUBLICATIONS} farms' fleet size recommendations, \
             so this one is not evaluated"
        );
        return;
    };
    ::tokio::spawn(async move {
        // Held for the whole evaluation and given back when this task ends, however it ends, so
        // the cap above counts what is really in flight.
        let _slot = slot;
        for _ in 0..MAX_RECOMMENDATION_ROUNDS {
            let (changes, next) = {
                let mut store = state.lock();
                let changes = store.take_fleet_size_recommendations(&farm_id, &region);
                let next =
                    store.next_fleet_recommendation_due_instant(&farm_id, Instant::now());
                (changes, next)
            };
            for change in changes {
                change.publish(&callback).await;
            }
            let Some(next) = next else {
                return;
            };
            ::tokio::time::sleep(next.saturating_duration_since(Instant::now())).await;
        }
    });
}
