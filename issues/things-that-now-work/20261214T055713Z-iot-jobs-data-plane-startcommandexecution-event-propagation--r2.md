Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Finder-Service: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Commit: 4c9e1e8e2134622d5b3d543c513400294534f66d

# StartCommandExecution materialises the TIMED_OUT transitions of the target device but never settles the job rollout they owe

_Filed: 2026-12-14T05:57:13Z_
_Operation: StartCommandExecution | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `4c9e1e8e2134622d5b3d543c513400294534f66d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every other handler of this crate discharges the job-rollout settlement that a clock-materialised `TIMED_OUT` owes by calling `crate::state::settle_due_timeouts` before (or, for `UpdateJobExecution`, immediately after) it takes the execution store. `StartCommandExecution` is the one handler that does not — yet it DOES materialise those transitions: its admission check `state.try_admit_command_execution(&thing_name, now)` calls `JobExecutionStore::time_out_due_executions` internally, which moves every due execution of that thing to `TIMED_OUT` and, for an execution a JOB created, sets `rollout_settlement_due = true` on the record.

So a command start for a device whose job execution's deadline has already passed writes the terminal failure and then returns with the settlement that failure owes still undischarged: the job's `jobExecutionsRetryConfig` does not hand the device a further attempt and its `abortConfig` criterion is not weighed, until some LATER call of one of the four jobs-plane operations happens to pass through `settle_due_timeouts`. The start then publishes `$aws/things/{thingName}/jobs/notify-next` (start_command_execution.rs:673), so the device is woken and polls — and is handed only the command execution, never the retry attempt its job already owes it. The crate's own state module states the opposite rule: the settlement is to be made by every handler of this plane that materialises such a move.

## Evidence

The rule the crate states for itself — `services/service-com-amazonaws-iotjobsdataplane-iotlaserthingjobmanagerexternalservice/src/state.rs:374-377`:
```
/// ([`service_common::iot_job_rollout::settle_due_timeouts`]). Every handler of this plane
/// materialises those transitions, and each of them holds only the execution store, so the
/// settlement is made HERE: before the handler takes that store, in the documented lock
/// order (the jobs store first), and with nothing of this service's own held.
```
The four siblings that obey it: `src/ops/describe_job_execution.rs:224`, `src/ops/get_pending_job_executions.rs:181`, `src/ops/start_next_pending_job_execution.rs:232`, `src/ops/update_job_execution.rs:577` — each `crate::state::settle_due_timeouts(&*self.engine, now);`.

The handler that materialises and never settles — `src/ops/start_command_execution.rs:615` (grep for `settle_due_timeouts` in this crate returns no hit in this file):
```
        if let Err(limit) = state.try_admit_command_execution(&thing_name, now) {
```
which materialises the transitions — `services/common/src/iot_job_executions.rs:1448-1454`:
```
    pub fn try_admit_command_execution(
        &mut self,
        thing_name: &str,
        now: i64,
    ) -> Result<(), String> {
        self.time_out_due_executions(thing_name, now);
```
and each such move records a settlement nobody here discharges — `services/common/src/iot_job_executions.rs:865-869`:
```
                if self.is_command_execution() {
                    self.command_status_reason = Some(CommandStatusReason::no_device_response());
                } else {
                    self.rollout_settlement_due = true;
                }
```
Test coverage: `tests/all/timed_out_execution_settles_the_rollout.rs:11` says the suites drive the rule "for EVERY operation of this plane that materialises such a deadline", and its `Called` enum (lines 141-151, documented "Every one of them materialises the `TIMED_OUT` transition the clock made due, so every one of them settles what that transition owes") lists only `Update`, `Pending`, `Describe`, `StartNext` — `StartCommandExecution` is covered by no row, which is why the gap is unpinned.

## Steps to Reproduce

1. Through the IoT control plane, create a job targeting thing `laser-1` with `jobExecutionsRetryConfig = [{failureType: "TIMED_OUT", numberOfRetries: 1}]`, and register a command `arn:aws:iot:us-east-1:111122223333:command/reboot` in the shared command index.
2. PUT /things/laser-1/jobs/$next with {"stepTimeoutInMinutes":1} -> the execution is IN_PROGRESS with a step deadline one minute out.
3. Let the deadline pass (or set the stored record's `step_timeout_expires_at` into the past).
4. POST /command-executions with {"targetArn":"arn:aws:iot:us-east-1:111122223333:thing/laser-1","commandArn":"arn:aws:iot:us-east-1:111122223333:command/reboot"} -> 200 with an executionId; `try_admit_command_execution` has moved the job execution to TIMED_OUT and flagged `rollout_settlement_due`.
5. Inspect the stored executions of `laser-1`: attempt 1 is TIMED_OUT and NO attempt 2 was queued, although the job's retry criterion names TIMED_OUT — the start published notify-next but the retry the job owes is not there.
6. Contrast: perform the same three first steps and then call GET /things/laser-1/jobs (or any other operation of this plane) instead -> attempt 2 is queued, because that handler calls `crate::state::settle_due_timeouts`.
