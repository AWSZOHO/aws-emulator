// SPDX-License-Identifier: CC0-1.0

//! Where a worker's own agent writes the logs it produces.
//!
//! A worker runs the agent that reports it to this service, and that agent publishes its
//! logs to CloudWatch Logs: one log group per FLEET, under a stream named for the worker
//! itself. That destination is what every read of a worker reports as its `log`
//! ([`super::Worker::log_configuration`]) and what a read of a SESSION reports as its
//! `workerLog` ([`super::Session::worker_log_configuration`]), and it is derived from the
//! ids and nothing else, so a worker's log destination has one source the way a session's
//! does ([`super::Session::log_configuration`]).
//!
//! The group is opened where CloudWatch Logs holds every log group the moment the fleet
//! exists, exactly as a queue's session group is (`super::session_log_groups`), and the
//! worker's own STREAM in it the moment the worker is registered ([`open_worker_log_stream`]):
//! a destination this service advertises and that service does not hold would fail a reader —
//! or the worker's own agent, writing with the credentials this service vends it — at the
//! first step of the documented path. Nothing is WRITTEN into it — this emulator runs no
//! worker agent, so a worker reports where its logs go and never that any were collected by
//! anything other than a writer of that stream.

use ::std::time::SystemTime;

/// Where the agent of a worker of the fleet `fleet_id` of the farm `farm_id` writes its
/// logs: one log group per fleet.
///
/// Computed from the ids of the farm and the fleet, and nothing else — the same shape the
/// group of a queue's session logs carries ([`super::session_log_group_name`]), with the
/// fleet in place of the queue, because it is the same service naming both.
pub fn worker_log_group_name(farm_id: &str, fleet_id: &str) -> String {
    format!("{}/{farm_id}/{fleet_id}", super::LOG_GROUP_PREFIX)
}

/// Open the log group the workers of the fleet `fleet_id` of the farm `farm_id` write to,
/// in `region`, as of `at` — the side effect creating that fleet owes.
///
/// `true` once CloudWatch Logs holds the group, including when it already held it.
/// `false` when no group could be opened, and nothing is claimed in that case. See
/// [`super::open_log_group`], which this and the queue's own group share.
pub fn open_fleet_log_group<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    farm_id: &str,
    fleet_id: &str,
    at: SystemTime,
) -> bool {
    super::open_log_group(
        engine,
        region,
        &worker_log_group_name(farm_id, fleet_id),
        at,
    )
}

/// Open the log STREAM the worker `worker_id` of the fleet `fleet_id` of the farm `farm_id`
/// writes to, in `region`, as of `at` — the side effect registering that worker owes.
///
/// A worker's `log` names a stream a CLIENT then reads, and the worker's own agent writes,
/// through CloudWatch Logs with the credentials this service vends it
/// (`AssumeFleetRoleForWorker`), so the stream has to BE there from the moment the worker is
/// registered, exactly as the group has to be there from the moment the fleet is created
/// ([`open_fleet_log_group`]) and for the same reason: a destination this service advertises
/// and CloudWatch Logs does not hold leaves that writer and that reader with
/// `ResourceNotFoundException` at the first step of the documented path. Nothing is WRITTEN
/// into it — this emulator runs no worker agent, so the events it holds are what the agent
/// or a client puts there.
///
/// Idempotent, through the one stream opener this service creates every stream with
/// ([`super::open_log_stream`]): a worker that stopped and started again is still the worker
/// that was given this destination, so re-opening it keeps the one stream and every event
/// already in it rather than minting a second.
///
/// `true` once the fleet's group holds the stream, including when it already held it, and
/// for an emulator with no CloudWatch Logs store to open one in; `false` when the group is
/// not there or holds as many streams as that service may, and nothing is claimed in that
/// case.
pub fn open_worker_log_stream<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    farm_id: &str,
    fleet_id: &str,
    worker_id: &str,
    at: SystemTime,
) -> bool {
    super::open_log_stream(
        engine,
        region,
        &worker_log_group_name(farm_id, fleet_id),
        worker_id,
        at,
    )
}

impl super::Worker {
    /// Where this worker's agent writes its logs, as a read of the worker reports it.
    ///
    /// The group is the worker's own fleet's and the stream the worker itself, under the
    /// one destination constructor this service builds every log configuration with
    /// ([`super::awslogs_destination`]). Derived from the stored ids, so `GetWorker`,
    /// `ListWorkers` and `UpdateWorker` all report one destination.
    pub fn log_configuration(&self) -> crate::ops::types::LogConfiguration {
        super::awslogs_destination(
            worker_log_group_name(&self.farm_id, &self.fleet_id),
            self.worker_id.clone(),
        )
    }
}

impl super::Session {
    /// Where the agent of the worker that runs this session writes ITS own logs, as a read
    /// of the session reports it (`workerLog`, "the worker log for the session").
    ///
    /// A session is run by one worker of one fleet, so the worker-side destination of a
    /// session is that worker's own ([`super::Worker::log_configuration`]): the fleet's log
    /// group and the stream named for the worker. Derived here from the ids the session is
    /// stored under — the same ids every read of the worker derives it from — so the
    /// destination a reader of a session is handed is the one a reader of that worker is
    /// handed, and it stays reportable for a worker the fleet no longer holds.
    ///
    /// This is the worker's stream, NOT the session's own ([`super::Session::log_configuration`]):
    /// the session's is one stream per session in the QUEUE's group, and a read reports both.
    pub fn worker_log_configuration(&self) -> crate::ops::types::LogConfiguration {
        super::awslogs_destination(
            worker_log_group_name(&self.farm_id, &self.fleet_id),
            self.worker_id.clone(),
        )
    }
}
