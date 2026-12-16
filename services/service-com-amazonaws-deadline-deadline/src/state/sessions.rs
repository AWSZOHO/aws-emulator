// SPDX-License-Identifier: CC0-1.0

//! The sessions a worker runs, and the session actions each one hands it.
//!
//! A session is the service's record of ONE worker working on ONE job: it hangs off that
//! job exactly as the model's paths nest it
//! (`/2023-10-12/farms/{farmId}/queues/{queueId}/jobs/{jobId}/sessions/{sessionId}`), and
//! the actions it holds hang off it in the order the worker is to run them. The ids follow
//! the nesting the modeled label patterns spell: a session is `session-` plus 32 hex
//! characters, and its actions are that same hex with an index appended
//! (`^sessionaction-[0-9a-f]{32}-(0|([1-9][0-9]{0,9}))$`).
//!
//! Only the scheduler creates a session (see `super::scheduling`), and only the worker the
//! session was created for reports what happened to its actions.

use std::time::{Duration, Instant, SystemTime};

use crate::ops::types::{
    AssignedEnvironmentEnterSessionActionDefinition,
    AssignedEnvironmentExitSessionActionDefinition, AssignedSession, AssignedSessionAction,
    AssignedSessionActionDefinition, AssignedSyncInputJobAttachmentsSessionActionDefinition,
    AssignedTaskRunSessionActionDefinition, EnvironmentEnterSessionActionDefinition,
    EnvironmentEnterSessionActionDefinitionSummary, EnvironmentExitSessionActionDefinition,
    EnvironmentExitSessionActionDefinitionSummary, LogConfiguration, SessionActionDefinition,
    SessionActionDefinitionSummary, SessionActionSummary,
    SyncInputJobAttachmentsSessionActionDefinition,
    SyncInputJobAttachmentsSessionActionDefinitionSummary, TaskParameterValue,
    TaskRunSessionActionDefinition, TaskRunSessionActionDefinitionSummary,
};

/// `resourceType` this service reports for a session in `ResourceNotFoundException`.
///
/// Spelled the way the API path spells that resource, like every other type this service
/// refuses — the segment `/sessions/` names it `session`.
pub const RESOURCE_TYPE_SESSION: &str = "session";

/// `resourceType` this service reports for a session action in `ResourceNotFoundException`.
///
/// The resource's own type name, which for a session action is ONE word: the modelled
/// `SessionActionId` pattern spells it `^sessionaction-[0-9a-f]{32}-(0|([1-9][0-9]{0,9}))$`,
/// so `sessionaction` is how the service names the type — not the hyphenated
/// `/session-actions/` URI segment, which is how the path addresses the collection.
pub const RESOURCE_TYPE_SESSION_ACTION: &str = "sessionaction";

/// `SessionLifecycleStatus` a session carries while the worker is working through it.
///
/// From `smithy_query(query="shape", shape="SessionLifecycleStatus")`: `STARTED`,
/// `UPDATE_IN_PROGRESS`, `UPDATE_SUCCEEDED`, `UPDATE_FAILED`, `ENDED`. A session starts the
/// moment the scheduler assigns it, so that is the status it is created in.
pub const SESSION_LIFECYCLE_STARTED: &str = "STARTED";

/// `SessionLifecycleStatus` a session carries once every action it held is finished and the
/// environments it entered have been exited. Also the only `SessionLifecycleTargetStatus`
/// the model spells.
pub const SESSION_LIFECYCLE_ENDED: &str = "ENDED";

/// `SessionLifecycleStatus` a session carries while the lifecycle status a caller asked it
/// for is being worked through it.
///
/// A session is asked for a lifecycle status rather than put in one: the actions its worker
/// holds have to be taken back off that worker before the session can reach the asked-for
/// status, so the session reports the update as in progress from the call that asks for it
/// until that end comes due (see [`SESSION_ENDED_AFTER`]).
pub const SESSION_LIFECYCLE_UPDATE_IN_PROGRESS: &str = "UPDATE_IN_PROGRESS";

/// How long after a session is asked to end that end comes due.
///
/// The span this emulator takes to work an asked-for end through a session: nothing waits
/// for it — the instant it comes due is stored and the end is materialised by the first
/// reader after it ([`Session::end_now`]) — and it is never zero, so a caller reading the
/// session straight after asking sees the update in progress, exactly as one reading a real
/// session does while its worker is still being asked for the actions back.
pub const SESSION_ENDED_AFTER: Duration = Duration::from_secs(3);

/// `SessionActionStatus` an action carries while the service is taking it back off the
/// worker it was handed to.
///
/// From `smithy_query(query="shape", shape="SessionActionStatus")`. An action is taken back
/// when the session holding it is asked to end: it is neither finished nor still the
/// worker's to work on, which is the status between the two.
pub const SESSION_ACTION_STATUS_CANCELING: &str = "CANCELING";

/// `SessionActionStatus` an action carries from the moment it is handed to its worker until
/// that worker reports it started.
///
/// From `smithy_query(query="shape", shape="SessionActionStatus")`: `ASSIGNED`, `RUNNING`,
/// `CANCELING`, `SUCCEEDED`, `FAILED`, `INTERRUPTED`, `CANCELED`, `NEVER_ATTEMPTED`,
/// `SCHEDULED`, `RECLAIMING`, `RECLAIMED`.
pub const SESSION_ACTION_STATUS_ASSIGNED: &str = "ASSIGNED";

/// `SessionActionStatus` an action its worker has reported itself working on carries.
pub const SESSION_ACTION_STATUS_RUNNING: &str = "RUNNING";

/// The `CompletedStatus` a worker reports for an action that ran to completion.
///
/// From `smithy_query(query="shape", shape="CompletedStatus")`: `SUCCEEDED`, `FAILED`,
/// `INTERRUPTED`, `CANCELED`, `NEVER_ATTEMPTED`. Every one of them is also a
/// `SessionActionStatus`, so what the worker reports is what the action then carries.
pub const COMPLETED_STATUS_SUCCEEDED: &str = "SUCCEEDED";
/// The `CompletedStatus` of an action whose work failed.
pub const COMPLETED_STATUS_FAILED: &str = "FAILED";
/// The `CompletedStatus` of an action the worker was interrupted part way through.
pub const COMPLETED_STATUS_INTERRUPTED: &str = "INTERRUPTED";
/// The `CompletedStatus` of an action that was cancelled.
pub const COMPLETED_STATUS_CANCELED: &str = "CANCELED";
/// The `CompletedStatus` of an action the worker never started.
pub const COMPLETED_STATUS_NEVER_ATTEMPTED: &str = "NEVER_ATTEMPTED";

/// Whether `status` is one of the `CompletedStatus` values a worker may report.
pub fn is_completed_status(status: &str) -> bool {
    matches!(
        status,
        COMPLETED_STATUS_SUCCEEDED
            | COMPLETED_STATUS_FAILED
            | COMPLETED_STATUS_INTERRUPTED
            | COMPLETED_STATUS_CANCELED
            | COMPLETED_STATUS_NEVER_ATTEMPTED
    )
}

/// The `logDriver` a session's log configuration names.
///
/// The service's own driver for a session's logs; the options beside it name the group and
/// stream the service derives from the ids of the queue the session runs for and the session
/// itself. See [`Session::log_configuration`].
pub const SESSION_LOG_DRIVER: &str = "awslogs";

/// The `options` key a session's log configuration names its log GROUP under.
///
/// The keys are the driver's own (`LogOptions` is a plain string map,
/// `smithy_query(query="shape", shape="LogConfiguration")`), and these are the two the
/// `awslogs` driver reads: the group the queue's sessions publish to and the stream this one
/// session writes.
pub const LOG_OPTION_GROUP_NAME: &str = "logGroupName";

/// The `options` key a session's log configuration names its log STREAM under. See
/// [`LOG_OPTION_GROUP_NAME`].
pub const LOG_OPTION_STREAM_NAME: &str = "logStreamName";

/// What a session's log configuration states in `error` when the destination it names is not
/// there.
///
/// The group a session publishes to belongs to CloudWatch Logs, and a reader of a group that
/// service does not hold meets its `ResourceNotFoundException` at the first step of the
/// documented path — so that is the failure this configuration reports, under the code of the
/// service that owns the destination. See [`destination_missing`].
pub const SESSION_LOG_DESTINATION_ERROR: &str = "ResourceNotFoundException";

/// Report `log` as the configuration of a destination the service that OWNS it does not hold.
///
/// The options name the group the session belongs to but no stream — no stream can be opened
/// in a group that does not exist — and `error` states the failure a client reading that
/// destination would meet ([`SESSION_LOG_DESTINATION_ERROR`]). One place, for both readers of
/// a session's log destination, and called with this store's guard given up: the question it
/// answers is the owning service's (`super::session_log_groups`).
pub fn destination_missing(log: &mut LogConfiguration) {
    if let Some(options) = log.options.as_mut() {
        options.remove(LOG_OPTION_STREAM_NAME);
    }
    log.error = Some(SESSION_LOG_DESTINATION_ERROR.to_string());
}

/// A CloudWatch Logs destination under [`SESSION_LOG_DRIVER`]: the `group` to write to and
/// the `stream` within it.
///
/// Every destination this service hands a caller is built here — a session's own
/// ([`Session::log_configuration`]) and a worker's ([`super::Worker::log_configuration`]) —
/// so the driver, the option keys and the always-stated empty `parameters` have one source.
pub fn awslogs_destination(group: String, stream: String) -> LogConfiguration {
    LogConfiguration {
        log_driver: SESSION_LOG_DRIVER.to_string(),
        options: Some(
            [
                (LOG_OPTION_GROUP_NAME.to_string(), group),
                (LOG_OPTION_STREAM_NAME.to_string(), stream),
            ]
            .into_iter()
            .collect(),
        ),
        // The driver's own parameters, which this service's driver takes none of: a client
        // reading them needs the empty map rather than an absent member.
        parameters: Some(::std::collections::HashMap::new()),
        error: None,
    }
}

/// How many actions one session holds at once.
///
/// A session grows by one action per task its worker runs in it, and a task a worker keeps
/// reporting failed is run again while the job allows a retry — a count the request chooses
/// (`maxRetriesPerTask, range 0..2147483647`). So the actions one session holds are bounded
/// here: a session that has held this many is ended rather than handed another task, and the
/// worker takes a fresh one. Far above the actions a render session runs.
pub const MAX_SESSION_ACTIONS: usize = 1024;

/// How many sessions one job holds at once.
///
/// The bound beneath [`MAX_SESSION_ACTIONS`]: together they cap what the scheduler can store
/// for one job however many times its tasks are run, the way every other level of this store
/// carries a bound of its own (see [`super::MAX_FARMS`]). A job that holds this many sessions
/// is scheduled onto no further worker.
pub const MAX_SESSIONS_PER_JOB: usize = 256;

/// The `EnvironmentId` scope of an environment a whole job runs under: the queue's own
/// environments and the ones its template declares.
///
/// From `smithy_query(query="shape", shape="EnvironmentId")`: the id is
/// `JOB:<jobId>:<name>` or `STEP:<stepId>:<name>`, `len 1..1024`.
pub const ENVIRONMENT_SCOPE_JOB: &str = "JOB";

/// The `EnvironmentId` scope of an environment only one step runs under.
pub const ENVIRONMENT_SCOPE_STEP: &str = "STEP";

/// The longest an `EnvironmentId` may be: the shape is `len 1..1024`.
const MAX_ENVIRONMENT_ID: usize = 1024;

/// The id a session action names one environment by, or `None` for a name that id cannot
/// hold.
///
/// The name is the environment's own, so the id is only as valid as the name: the pattern's
/// trailing `.*` matches no line break, and the whole id is bounded, so a name that is
/// empty, carries one, or is too long for the id is a name no response could name.
pub fn environment_id(scope: &str, owner_id: &str, name: &str) -> Option<String> {
    if name.is_empty() || name.contains('\n') || name.contains('\r') {
        return None;
    }
    let id = format!("{scope}:{owner_id}:{name}");
    (id.len() <= MAX_ENVIRONMENT_ID).then_some(id)
}

/// What one session action tells its worker to do.
///
/// The four kinds are the members of `AssignedSessionActionDefinition`
/// (`smithy_query(query="shape", shape="AssignedSessionActionDefinition")`), in the order a
/// session runs them: the job's attachments are synchronised, the environments are entered,
/// the task runs, and the environments are exited.
#[derive(Debug, Clone)]
pub enum SessionActionKind {
    /// Synchronise the input job attachments, for the whole job or for one step.
    SyncInputJobAttachments { step_id: Option<String> },
    /// Enter the environment the id names.
    EnvironmentEnter { environment_id: String },
    /// Run one task of a step, with the parameters that task carries.
    TaskRun {
        step_id: String,
        task_id: String,
        parameters: ::std::collections::HashMap<String, TaskParameterValue>,
    },
    /// Exit the environment the id names.
    EnvironmentExit { environment_id: String },
}

impl SessionActionKind {
    /// This action as the response hands it to the worker.
    fn assigned(&self) -> AssignedSessionActionDefinition {
        match self {
            Self::SyncInputJobAttachments { step_id } => {
                AssignedSessionActionDefinition::syncInputJobAttachments(
                    AssignedSyncInputJobAttachmentsSessionActionDefinition {
                        step_id: step_id.clone(),
                    },
                )
            }
            Self::EnvironmentEnter { environment_id } => {
                AssignedSessionActionDefinition::envEnter(
                    AssignedEnvironmentEnterSessionActionDefinition {
                        environment_id: environment_id.clone(),
                    },
                )
            }
            Self::TaskRun {
                step_id,
                task_id,
                parameters,
            } => AssignedSessionActionDefinition::taskRun(AssignedTaskRunSessionActionDefinition {
                task_id: Some(task_id.clone()),
                step_id: step_id.clone(),
                parameters: parameters.clone(),
            }),
            Self::EnvironmentExit { environment_id } => AssignedSessionActionDefinition::envExit(
                AssignedEnvironmentExitSessionActionDefinition {
                    environment_id: environment_id.clone(),
                },
            ),
        }
    }

    /// This action as a read of the action itself reports it.
    ///
    /// The same four kinds [`Self::assigned`] hands a worker, in the shapes a reader of one
    /// action carries them (`smithy_query(query="shape",
    /// shape="SessionActionDefinition")`): what the action was told to do is stored once and
    /// reported through whichever of the two unions the operation models.
    pub fn definition(&self) -> SessionActionDefinition {
        match self {
            Self::SyncInputJobAttachments { step_id } => {
                SessionActionDefinition::syncInputJobAttachments(
                    SyncInputJobAttachmentsSessionActionDefinition {
                        step_id: step_id.clone(),
                    },
                )
            }
            Self::EnvironmentEnter { environment_id } => SessionActionDefinition::envEnter(
                EnvironmentEnterSessionActionDefinition {
                    environment_id: environment_id.clone(),
                },
            ),
            Self::TaskRun {
                step_id,
                task_id,
                parameters,
            } => SessionActionDefinition::taskRun(TaskRunSessionActionDefinition {
                task_id: Some(task_id.clone()),
                step_id: step_id.clone(),
                parameters: parameters.clone(),
            }),
            Self::EnvironmentExit { environment_id } => SessionActionDefinition::envExit(
                EnvironmentExitSessionActionDefinition {
                    environment_id: environment_id.clone(),
                },
            ),
        }
    }

    /// This action as a LISTING of a job's actions reports it.
    ///
    /// The same four kinds [`Self::definition`] reports, in the shapes the summary union
    /// carries them (`smithy_query(query="shape", shape="SessionActionDefinitionSummary")`):
    /// one stored action, reported through whichever union the operation models, so a listing
    /// and a read of the action itself cannot describe the same work differently.
    pub fn summary(&self) -> SessionActionDefinitionSummary {
        match self {
            Self::SyncInputJobAttachments { step_id } => {
                SessionActionDefinitionSummary::syncInputJobAttachments(
                    SyncInputJobAttachmentsSessionActionDefinitionSummary {
                        step_id: step_id.clone(),
                    },
                )
            }
            Self::EnvironmentEnter { environment_id } => SessionActionDefinitionSummary::envEnter(
                EnvironmentEnterSessionActionDefinitionSummary {
                    environment_id: environment_id.clone(),
                },
            ),
            Self::TaskRun {
                step_id,
                task_id,
                parameters,
            } => SessionActionDefinitionSummary::taskRun(TaskRunSessionActionDefinitionSummary {
                task_id: Some(task_id.clone()),
                step_id: step_id.clone(),
                // The summary's parameters are optional, so a task run of a step whose
                // parameter space is empty carries none rather than an empty map.
                parameters: (!parameters.is_empty()).then(|| parameters.clone()),
            }),
            Self::EnvironmentExit { environment_id } => SessionActionDefinitionSummary::envExit(
                EnvironmentExitSessionActionDefinitionSummary {
                    environment_id: environment_id.clone(),
                },
            ),
        }
    }

    /// The task this action runs, for the kind of action that runs one.
    ///
    /// Only a `taskRun` action is about a task; the attachment synchronisation and the
    /// environment enters and exits of the session around it are not, so they answer `None`.
    pub fn task_id(&self) -> Option<&str> {
        match self {
            Self::TaskRun { task_id, .. } => Some(task_id.as_str()),
            _ => None,
        }
    }
}

/// One action of a session: what the worker was told to do, and what it has reported about
/// doing it.
#[derive(Debug, Clone)]
pub struct SessionAction {
    pub session_action_id: String,
    pub kind: SessionActionKind,
    pub status: String,
    pub started_at: Option<SystemTime>,
    pub ended_at: Option<SystemTime>,
    /// When the worker last reported anything about this action.
    pub worker_updated_at: Option<SystemTime>,
    /// The exit code of the process this action ran, as its worker reported it.
    ///
    /// A session action's record carries this NUMBER from the moment the scheduler creates
    /// the action — nothing has run, so no process has exited any other way — and a worker's
    /// report replaces it. It is not an "absent until reported" member: a run whose process
    /// exited zero is reported as zero, which is how a client decides the run succeeded.
    pub process_exit_code: i32,
    pub progress_message: Option<String>,
    /// How much of this action its worker has reported complete, as a percentage.
    ///
    /// Carried from creation in the same way as [`Self::process_exit_code`]: an action
    /// nothing has run yet is none of the way through it, so the record holds zero and the
    /// read reports that zero rather than omitting the member.
    pub progress_percent: f32,
    pub manifests: Vec<crate::ops::types::TaskRunManifestPropertiesResponse>,
}

impl SessionAction {
    /// Whether the worker has reported a completed status for this action.
    pub fn completed(&self) -> bool {
        is_completed_status(&self.status)
    }

    /// This action as a LISTING of its job's actions reports it.
    ///
    /// Every member is the stored action's, built where the action is stored so a listing and
    /// a read of the action itself cannot drift apart: what the scheduler told the worker to
    /// do, the status the action carries, the completion percentage its record holds, and —
    /// only once the worker has reported them — when it started and ended, when that report
    /// arrived and the manifests of its task run.
    pub fn summary(&self) -> SessionActionSummary {
        SessionActionSummary {
            session_action_id: self.session_action_id.clone(),
            status: self.status.clone(),
            started_at: self.started_at.map(crate::state::timestamp),
            ended_at: self.ended_at.map(crate::state::timestamp),
            worker_updated_at: self.worker_updated_at.map(crate::state::timestamp),
            // The record holds a percentage for every action, so the listing reports one for
            // every action — zero for one nothing has run yet.
            progress_percent: Some(self.progress_percent),
            // The manifests of a task run are the ones the worker reported for this action;
            // an action it reported none for has none to report.
            manifests: (!self.manifests.is_empty()).then(|| self.manifests.clone()),
            definition: self.kind.summary(),
        }
    }
}

/// One worker working on one job: the session the scheduler assigned it.
#[derive(Debug, Clone)]
pub struct Session {
    pub session_id: String,
    pub farm_id: String,
    pub queue_id: String,
    pub job_id: String,
    pub fleet_id: String,
    pub worker_id: String,
    pub lifecycle_status: String,
    pub target_lifecycle_status: Option<String>,
    pub started_at: SystemTime,
    pub ended_at: Option<SystemTime>,
    pub updated_at: Option<SystemTime>,
    pub updated_by: Option<String>,
    /// The actions this session has handed the worker, in the order it is to run them.
    pub actions: Vec<SessionAction>,
    /// The ids of the environments this session has entered and not yet exited, innermost
    /// last: the exits it still owes are these in reverse.
    pub entered_environments: Vec<String>,
    /// The step every task this session has run belongs to: a session keeps the
    /// environments it entered, so the only further work it takes is another task of that
    /// same step.
    pub step_id: Option<String>,
    /// When the end this session was asked for comes due; `None` for a session nothing has
    /// asked to end and once that end has been materialised. See [`SESSION_ENDED_AFTER`].
    pub end_due_at: Option<Instant>,
}

/// The prefix every log group this service names lives under, followed by the farm and the
/// resource whose logs the group holds.
///
/// One constant for both destinations ([`session_log_group_name`] and
/// [`super::worker_log_group_name`]), so the prefix cannot change on only one of them.
pub const LOG_GROUP_PREFIX: &str = "/aws/deadline";

/// Where this service's agent writes the logs of the sessions a queue's jobs run in: one log
/// group per queue.
///
/// Computed from the ids of the farm and the queue, and nothing else — every reader of a
/// session's log destination derives it here, so a session's `logConfiguration` and the
/// `logGroupName` a worker is told to write its job's logs to are the same group.
pub fn session_log_group_name(farm_id: &str, queue_id: &str) -> String {
    format!("{LOG_GROUP_PREFIX}/{farm_id}/{queue_id}")
}

impl Session {
    /// A fresh session of `worker_id` on `job_id`, holding no action yet.
    pub fn new(
        session_id: String,
        farm_id: &str,
        queue_id: &str,
        job_id: &str,
        fleet_id: &str,
        worker_id: &str,
    ) -> Self {
        Self {
            session_id,
            farm_id: farm_id.to_string(),
            queue_id: queue_id.to_string(),
            job_id: job_id.to_string(),
            fleet_id: fleet_id.to_string(),
            worker_id: worker_id.to_string(),
            lifecycle_status: SESSION_LIFECYCLE_STARTED.to_string(),
            target_lifecycle_status: None,
            started_at: SystemTime::now(),
            ended_at: None,
            updated_at: None,
            updated_by: None,
            actions: Vec::new(),
            entered_environments: Vec::new(),
            step_id: None,
            end_due_at: None,
        }
    }

    /// Hand `kind` to this session's worker as its next action, and answer that action's id.
    ///
    /// The id is this session's hex with the index of the action appended, which is what the
    /// modeled `SessionActionId` pattern spells; the index counts every action the session
    /// has ever held, so an id is never reused.
    pub fn push_action(&mut self, kind: SessionActionKind) -> String {
        let hex = self
            .session_id
            .strip_prefix("session-")
            .unwrap_or(&self.session_id);
        let session_action_id = format!("sessionaction-{hex}-{}", self.actions.len());
        self.actions.push(SessionAction {
            session_action_id: session_action_id.clone(),
            kind,
            status: SESSION_ACTION_STATUS_ASSIGNED.to_string(),
            started_at: None,
            ended_at: None,
            worker_updated_at: None,
            process_exit_code: 0,
            progress_message: None,
            progress_percent: 0.0,
            manifests: Vec::new(),
        });
        session_action_id
    }

    /// Whether this session is still the worker's to work on.
    pub fn open(&self) -> bool {
        self.lifecycle_status != SESSION_LIFECYCLE_ENDED
    }

    /// Whether a caller has asked this session for a lifecycle status.
    ///
    /// `ENDED` is the only `SessionLifecycleTargetStatus` the model spells, so a session
    /// carrying a target at all is one that was asked to end: it takes no further work, the
    /// actions it holds are asked back off its worker, and it ends.
    pub fn asked_to_end(&self) -> bool {
        self.target_lifecycle_status.as_deref() == Some(SESSION_LIFECYCLE_ENDED)
    }

    /// Record that `by` asked this session to end, at `at`.
    ///
    /// The ask is not the end: the actions the worker holds have to come back off it first,
    /// so each one it has not finished is recorded as being taken back
    /// ([`SESSION_ACTION_STATUS_CANCELING`]), the session reports the update as in progress,
    /// and the end itself comes due a span later ([`SESSION_ENDED_AFTER`]) whether or not the
    /// worker reports anything in between.
    pub fn ask_to_end(&mut self, by: &str, at: SystemTime) {
        self.target_lifecycle_status = Some(SESSION_LIFECYCLE_ENDED.to_string());
        self.lifecycle_status = SESSION_LIFECYCLE_UPDATE_IN_PROGRESS.to_string();
        self.updated_at = Some(at);
        self.updated_by = Some(by.to_string());
        for action in self.actions.iter_mut().filter(|action| !action.completed()) {
            action.status = SESSION_ACTION_STATUS_CANCELING.to_string();
        }
        self.end_due_at = Some(Instant::now() + SESSION_ENDED_AFTER);
    }

    /// End this session at `at`, taking back every action its worker has not finished.
    ///
    /// An action taken back off a worker was cancelled rather than run, which is the
    /// `CompletedStatus` the worker itself would report for it, so that is the status it
    /// carries and `at` is when it ended. The session keeps no environment it entered: it is
    /// off the worker, so nothing further is handed to it.
    ///
    /// Answers the step and task of every task run it took back, which is work nothing
    /// decided — the caller ended the session, not the job's work — so each of those tasks
    /// goes back to waiting for a worker (see
    /// [`Job::settle_sessions`](crate::state::Job::settle_sessions)).
    pub fn end_now(&mut self, at: SystemTime) -> Vec<(String, String)> {
        let mut taken_back = Vec::new();
        for action in self.actions.iter_mut().filter(|action| !action.completed()) {
            action.status = COMPLETED_STATUS_CANCELED.to_string();
            action.ended_at = Some(at);
            if let SessionActionKind::TaskRun {
                step_id, task_id, ..
            } = &action.kind
            {
                taken_back.push((step_id.clone(), task_id.clone()));
            }
        }
        self.entered_environments.clear();
        self.lifecycle_status = SESSION_LIFECYCLE_ENDED.to_string();
        self.ended_at = Some(at);
        self.end_due_at = None;
        taken_back
    }

    /// Whether this session has held as many actions as it may hold, so the next task its
    /// worker runs belongs in a session of its own. See [`MAX_SESSION_ACTIONS`].
    pub fn full(&self) -> bool {
        self.actions.len() >= MAX_SESSION_ACTIONS
    }

    /// Whether this session has an action the worker has not finished.
    pub fn working(&self) -> bool {
        self.actions.iter().any(|action| !action.completed())
    }

    /// The action `session_action_id` names, mutably.
    pub fn action_mut(&mut self, session_action_id: &str) -> Option<&mut SessionAction> {
        self.actions
            .iter_mut()
            .find(|action| action.session_action_id == session_action_id)
    }

    /// Where the service's agent is to write this session's logs.
    ///
    /// The driver is the service's own, and the options name the destination it derives from
    /// the ids: one log group per queue and one stream per session. The names are computed
    /// here, from stored state, and nothing else: this emulator runs no agent and stores no
    /// log event, so a session reports where its logs would go and never that any were
    /// collected.
    ///
    /// `parameters` is always stated, empty: the member is the log driver's own parameters
    /// (`smithy_query(query="shape", shape="LogConfiguration")`), this service's driver takes
    /// none, and a client reading them needs the empty map rather than an absent member.
    ///
    /// What this states is the destination this service DERIVES. Whether the service that owns
    /// that destination holds it is a question only a handler can put — reaching another
    /// service's store needs the engine — so a handler asks it with this store's guard GIVEN
    /// UP and reports the answer through [`destination_missing`]
    /// (`super::session_log_groups`).
    pub fn log_configuration(&self) -> LogConfiguration {
        awslogs_destination(
            session_log_group_name(&self.farm_id, &self.queue_id),
            self.session_id.clone(),
        )
    }

    /// This session as `UpdateWorkerSchedule` reports it to the worker it belongs to: the
    /// actions it has not finished, in order.
    pub fn assigned(&self) -> AssignedSession {
        AssignedSession {
            queue_id: self.queue_id.clone(),
            job_id: self.job_id.clone(),
            session_actions: self
                .actions
                .iter()
                .filter(|action| !action.completed())
                .map(|action| AssignedSessionAction {
                    session_action_id: action.session_action_id.clone(),
                    definition: action.kind.assigned(),
                })
                .collect(),
            log_configuration: self.log_configuration(),
            // `SessionMetadata` is what the service attaches to a session for its own
            // agent; this emulator attaches nothing, so the member is left out rather than
            // sent empty.
            metadata: None,
        }
    }

    /// This session as a listing of ONE WORKER's sessions reports it.
    ///
    /// Every member is the stored session's, built where the session is stored so a listing
    /// and a read of the session itself cannot drift apart: the session's own id, the queue
    /// and the job it runs for, when it started, where its lifecycle stands, and — only once
    /// they hold — when it ended and the lifecycle it was asked to reach.
    pub fn worker_summary(&self) -> crate::ops::types::WorkerSessionSummary {
        crate::ops::types::WorkerSessionSummary {
            session_id: self.session_id.clone(),
            queue_id: self.queue_id.clone(),
            job_id: self.job_id.clone(),
            started_at: crate::state::timestamp(self.started_at),
            lifecycle_status: self.lifecycle_status.clone(),
            ended_at: self.ended_at.map(crate::state::timestamp),
            target_lifecycle_status: self.target_lifecycle_status.clone(),
        }
    }

    /// This session as a listing of ONE JOB's sessions reports it.
    ///
    /// The companion of [`Self::worker_summary`] for the other listing of sessions this
    /// service serves: every member is the stored session's, built where the session is
    /// stored so a listing and a read of the session itself cannot drift apart — the
    /// session's own id, the fleet and worker running it, when it started, where its
    /// lifecycle stands, and, only once they hold, when it ended, the lifecycle it was asked
    /// to reach and the update it last recorded.
    pub fn summary(&self) -> crate::ops::types::SessionSummary {
        crate::ops::types::SessionSummary {
            session_id: self.session_id.clone(),
            fleet_id: self.fleet_id.clone(),
            worker_id: self.worker_id.clone(),
            started_at: crate::state::timestamp(self.started_at),
            lifecycle_status: self.lifecycle_status.clone(),
            ended_at: self.ended_at.map(crate::state::timestamp),
            target_lifecycle_status: self.target_lifecycle_status.clone(),
            updated_at: self.updated_at.map(crate::state::timestamp),
            updated_by: self.updated_by.clone(),
        }
    }

    /// The ids of the actions this session is still waiting on, which is what a
    /// cancellation names.
    pub fn unfinished_action_ids(&self) -> Vec<String> {
        self.actions
            .iter()
            .filter(|action| !action.completed())
            .map(|action| action.session_action_id.clone())
            .collect()
    }
}

/// The 409 this service answers when a session is asked for a lifecycle status from one it
/// cannot leave.
///
/// A session that has ENDED is at the end of its life — its worker holds nothing of it and
/// nothing moves it again — so no later ask of it is accepted: the session itself is the
/// resource in conflict and the status it is in is the one value the message varies on, read
/// from the store and never from the request. Worded the way this crate words the same class
/// for the other resource whose own end refuses an update of it
/// (`super::job_archived`), and classified the way every refusal a resource's own status
/// makes is: 409, `STATUS_CONFLICT`, the session as the resource in conflict.
pub fn session_not_updatable(
    session_id: &str,
    status: &str,
) -> crate::ops::types::ConflictException {
    crate::ops::types::ConflictException {
        message: format!("Session is in {status} status and cannot be updated."),
        reason: "STATUS_CONFLICT".to_string(),
        resource_id: session_id.to_string(),
        resource_type: RESOURCE_TYPE_SESSION.to_string(),
        context: None,
    }
}

impl crate::state::Job {
    /// Materialise the end every session of this job was asked for and the clock now owes.
    ///
    /// Each end was owed at this instant whether or not anybody called, so a read that
    /// applies it is reporting rather than mutating; a session nothing asked to end, and one
    /// whose end is not due yet, is left exactly as it stands. Called from
    /// [`Job::settle`](crate::state::Job::settle), so every reader that settles a job settles
    /// the sessions hanging off it too.
    ///
    /// A task run an end took back is work nothing decided, so the task goes back to waiting
    /// for a worker, charging no retry — the same place a run its worker never finished goes
    /// (`super::scheduling`) — and the job reports what its tasks then aggregate to.
    pub fn settle_sessions(&mut self) {
        let now = Instant::now();
        let due: Vec<String> = self
            .sessions
            .values()
            .filter(|session| session.end_due_at.is_some_and(|due| now >= due))
            .map(|session| session.session_id.clone())
            .collect();
        if due.is_empty() {
            return;
        }
        let at = SystemTime::now();
        for session_id in due {
            let Some(session) = self.sessions.get_mut(&session_id) else {
                continue;
            };
            for (step_id, task_id) in session.end_now(at) {
                let Some(step) = self.step_mut(&step_id) else {
                    continue;
                };
                // The service took the run back off the worker, so the move it made is dated
                // and attributed to the service itself — on the task, and on the step that
                // holds it.
                step.stamp_update(crate::state::SERVICE_PRINCIPAL, at);
                if let Some(task) = step.tasks.iter_mut().find(|task| task.task_id == task_id) {
                    task.record_run_status(
                        crate::state::TASK_RUN_STATUS_READY,
                        crate::state::SERVICE_PRINCIPAL,
                        at,
                    );
                }
            }
        }
        self.settle_run_status_from_tasks();
    }
}

impl crate::state::ComAmazonawsDeadlineDeadlineState {
    /// Ask the session `session_id` of `farm_id`/`queue_id`/`job_id` to end, on behalf of
    /// `by`.
    ///
    /// A session is reached only through its own job, queue and farm, so each missing level
    /// of that path is refused as that level and nothing is written. The job's own clock-owed
    /// moves, and the ends its sessions were already owed, are materialised FIRST: the ask is
    /// made of the session as it stands now, so one whose life is already over is refused
    /// rather than re-started ([`session_not_updatable`]).
    ///
    /// Asking again for the status a session is already working towards changes nothing: the
    /// target is recorded, the end it owes keeps the instant it was first asked for, and the
    /// call answers as the first one did.
    pub fn ask_session_to_end(
        &mut self,
        farm_id: &str,
        queue_id: &str,
        job_id: &str,
        session_id: &str,
        by: &str,
    ) -> Result<(), crate::state::UpdateRefusal> {
        if self.farm(farm_id).is_none() {
            return Err(crate::state::UpdateRefusal::not_found(
                crate::state::RESOURCE_TYPE_FARM,
                farm_id,
            ));
        }
        if self.queue(farm_id, queue_id).is_none() {
            return Err(crate::state::UpdateRefusal::not_found(
                crate::state::RESOURCE_TYPE_QUEUE,
                queue_id,
            ));
        }
        let Some(job) = self.settled_job_mut(farm_id, queue_id, job_id) else {
            return Err(crate::state::UpdateRefusal::not_found(
                crate::state::RESOURCE_TYPE_JOB,
                job_id,
            ));
        };
        let Some(session) = job.sessions.get_mut(session_id) else {
            return Err(crate::state::UpdateRefusal::not_found(
                RESOURCE_TYPE_SESSION,
                session_id,
            ));
        };
        if !session.open() {
            return Err(crate::state::UpdateRefusal::Conflict(Box::new(
                session_not_updatable(session_id, &session.lifecycle_status),
            )));
        }
        if !session.asked_to_end() {
            session.ask_to_end(by, SystemTime::now());
        }
        Ok(())
    }

    /// The session `session_id` names UNDER `farm_id`/`queue_id`/`job_id`: a session of
    /// another job is not found here, because the model reaches a session only through its
    /// own job's path.
    pub fn session(
        &self,
        farm_id: &str,
        queue_id: &str,
        job_id: &str,
        session_id: &str,
    ) -> Option<&Session> {
        self.queue(farm_id, queue_id)?
            .jobs
            .get(job_id)?
            .sessions
            .get(session_id)
    }

    /// The session action `session_action_id` names UNDER `farm_id`/`queue_id`/`job_id`,
    /// with the session that holds it.
    ///
    /// An action is reached only through its own job's path, exactly as its session is: the
    /// model names an action by the three ids above and the action's own id, and an action id
    /// is unique within the job because it carries the hex of the session that minted it (see
    /// [`Session::push_action`]).
    pub fn session_action(
        &self,
        farm_id: &str,
        queue_id: &str,
        job_id: &str,
        session_action_id: &str,
    ) -> Option<(&Session, &SessionAction)> {
        self.queue(farm_id, queue_id)?
            .jobs
            .get(job_id)?
            .sessions
            .values()
            .find_map(|session| {
                session
                    .actions
                    .iter()
                    .find(|action| action.session_action_id == session_action_id)
                    .map(|action| (session, action))
            })
    }

    /// Every session stored under the job `job_id` names in `farm_id`/`queue_id`: oldest
    /// first with the session's own id breaking a tie, so paging over them is stable.
    ///
    /// A session hangs off the job it runs (see [`Session`]), exactly as the model's path
    /// nests it, so the sessions of one job are the ones that job holds and no other's.
    /// `None` when this emulator holds no such job under that path.
    pub fn job_sessions(
        &self,
        farm_id: &str,
        queue_id: &str,
        job_id: &str,
    ) -> Option<Vec<&Session>> {
        let mut sessions: Vec<&Session> =
            self.job(farm_id, queue_id, job_id)?.sessions.values().collect();
        sessions.sort_by(|left, right| {
            (left.started_at, &left.session_id).cmp(&(right.started_at, &right.session_id))
        });
        Some(sessions)
    }

    /// Every session action of the job `job_id` names UNDER `farm_id`/`queue_id`, with the
    /// session that holds each one: oldest session first with the session's own id breaking a
    /// tie, and within a session the order it hands its worker the actions.
    ///
    /// One order on every call, which is what lets a token name one place in the list. `None`
    /// when this emulator holds no such farm, queue or job — the three levels the model
    /// reaches a job's actions through.
    pub fn job_session_actions(
        &self,
        farm_id: &str,
        queue_id: &str,
        job_id: &str,
    ) -> Option<Vec<(&Session, &SessionAction)>> {
        Some(
            self.job_sessions(farm_id, queue_id, job_id)?
                .into_iter()
                .flat_map(|session| {
                    session
                        .actions
                        .iter()
                        .map(move |action| (session, action))
                })
                .collect(),
        )
    }

    /// Every session `worker_id` of `farm_id`/`fleet_id` has ever been handed, wherever in
    /// that farm it hangs: oldest first with the session's own id breaking a tie, so paging
    /// over them is stable.
    ///
    /// A session is one worker working on one job of one queue (see [`Session`]), and it is
    /// stored under that job — so the sessions of one worker are gathered by walking the
    /// farm's jobs rather than looked up on the worker. Both the worker's own id and the
    /// fleet the session was assigned under are matched, because a worker is reached only
    /// through its own fleet's path: a worker of another fleet is a different worker.
    /// `None` when this emulator holds no such farm.
    pub fn worker_sessions_in_fleet(
        &self,
        farm_id: &str,
        fleet_id: &str,
        worker_id: &str,
    ) -> Option<Vec<&Session>> {
        let mut sessions: Vec<&Session> = self
            .farm(farm_id)?
            .queues
            .values()
            .flat_map(|queue| queue.jobs.values())
            .flat_map(|job| job.sessions.values())
            .filter(|session| session.worker_id == worker_id && session.fleet_id == fleet_id)
            .collect();
        sessions.sort_by(|left, right| {
            (left.started_at, &left.session_id).cmp(&(right.started_at, &right.session_id))
        });
        Some(sessions)
    }

    /// Whether the scheduler is holding `worker_id` on work of `queue_id` right now: the
    /// worker has a session of one of that queue's jobs that has not ended.
    ///
    /// A session is one worker working on one job of one queue (see [`Session`]), and it is
    /// the worker's until it ends, so this is the question "is this worker working on that
    /// queue" asked of stored state alone. A session of ANOTHER queue says nothing about this
    /// one, which is what makes the answer per queue rather than per worker.
    pub fn worker_works_on_queue(&self, farm_id: &str, queue_id: &str, worker_id: &str) -> bool {
        self.queue(farm_id, queue_id).is_some_and(|queue| {
            queue
                .jobs
                .values()
                .flat_map(|job| job.sessions.values())
                .any(|session| session.worker_id == worker_id && session.open())
        })
    }
}
