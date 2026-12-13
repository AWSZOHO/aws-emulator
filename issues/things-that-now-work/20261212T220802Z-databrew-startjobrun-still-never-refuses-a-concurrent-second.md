Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: databrew.start-job-run-rejects-second-run-while-first-is-active databrew.start-job-run-while-its-run-is-in-flight-rejected databrew.start-job-run-while-run-active-rejected
Issue-Shape-Id: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Key: databrew.start-job-run-rejects-second-run-while-first-is-active|_rejection#19|AssertionError|raise AssertionError(f"expected a refusal, the call returned {out!r}")
Issue-Key: databrew.start-job-run-while-its-run-is-in-flight-rejected|_refusal#28|AssertionError|raise AssertionError(f"expected a refusal, but the call was accepted: {result!r}")
Issue-Key: databrew.start-job-run-while-run-active-rejected|_refusal#20|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: c62466f31b8038bf34eb3554f35ab000a8992989

# databrew: StartJobRun still never refuses a concurrent second start with ConflictException "Job is already running." — the handler awaits the run's work on the request path, so no run is ever in flight for a client

> _Note: this issue was identified against the code base at commit `c62466f31b8038bf34eb3554f35ab000a8992989`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
One root cause, grounded in three failing behavioral checks.

Cause 1 of 1: StartJobRun on a job that already has a run in flight is ADMITTED (HTTP 200 with a fresh RunId) instead of being refused HTTP 409 / ConflictException / "Job is already running.", because the handler drives the admitted run's work to its terminal state before it answers — so the busy window a client can observe is zero-length and the in-flight check is unreachable.
Failing check ids: databrew.start-job-run-rejects-second-run-while-first-is-active, databrew.start-job-run-while-its-run-is-in-flight-rejected, databrew.start-job-run-while-run-active-rejected

AWS: Smithy (services/service-com-amazonaws-databrew-awsgluedatabrew/smithy-model/com-amazonaws-databrew-awsgluedatabrew.json) models StartJobRun with input Name (JobName, len 1..240, required), output RunId (JobRunId, len 1..255, required), SUCCESS_STATUS 200, and errors ConflictException (@httpError 409, doc "Updating or deleting a resource can cause an inconsistent state."), ResourceNotFoundException (404), ServiceQuotaExceededException (402), ValidationException (400). A DataBrew job runs at most ONE run at a time: while a run of that job is in a non-terminal JobRunState (STARTING, RUNNING, STOPPING) a further StartJobRun on the same job is refused with HTTP 409, Error.Code "ConflictException", Error.Message "Job is already running." — the message is entirely FIXED text with NO variable part (it echoes neither the job name nor the run id; the emulator's own state.rs encodes exactly this sentence as JOB_ALREADY_RUNNING_MESSAGE). The refusal mints and records nothing: the job still lists only the run it had. Once that run reaches a terminal state (SUCCEEDED, FAILED, TIMEOUT, STOPPED) the identical StartJobRun is admitted and mints a NEW, different RunId. Crucially, because a real run takes time, the busy window is observable to the very client that started it: the StartJobRun that returns a RunId returns while that run is still STARTING/RUNNING.

Emulator: the second StartJobRun is accepted. Replay shows HTTP 200 with a second, different RunId (e.g. {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '79', ...}}, 'RunId': 'db_<64 hex>'}) where AWS answers 409 / ConflictException / "Job is already running.". The refusal path itself is present and correctly worded, and the run IS now recorded as STARTING before its work begins — but services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/start_job_run.rs then awaits the performing task on the request path (`let _ = performing.await;`) before returning StartJobRunOutput, and that task calls JobRunRecord::finish, so the run is already terminal the instant the first StartJobRun answers. store.run_in_flight(&name, now) therefore returns None for every subsequent start and the ConflictException branch can never be taken by any client-visible sequence. Note the open issue 20261209T114238Z-databrew-startjobrun-never-refuses-a-second-start-with.md and the resolved issues 20261209T122558Z-databrew-startjobrun-never-refuses-a-concurrent-second-start.md and 20261212T030713Z-databrew-a-profile-job-s-run-is-still.md describe this same area; the three checks here still fail on the current branch, with the acceptance (200) rather than any refusal, so the surviving defect is the request-path await, not a wrongly-worded error.

Why: the whole busy/negative class disappears and the job's one-run-at-a-time invariant becomes undecidable. A client that serialises runs by catching ConflictException and backing off (exactly the retry loop these checks implement around code == "ConflictException") never sees the refusal, so the emulator records N concurrent runs where AWS records one: after the refused start the checks assert ListJobRuns reports exactly the first run id, and the emulator reports two. Schedulers, idempotency guards and "is this job busy?" probes built on the 409 silently double-run jobs and duplicate profile/recipe output objects under the same output location. Symmetrically, a client polling DescribeJobRun to watch STARTING -> RUNNING -> SUCCEEDED never observes a non-terminal state.

Fix: the StartJobRun handler (services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/start_job_run.rs) must answer with the minted RunId while the admitted run is still in a non-terminal state — the run's work and its terminal transition must not both complete on the request path ahead of the response. The in-flight window must be derived from the run record (state.rs run_in_flight over TERMINAL_RUN_STATES / JobRunRecord::finish) and must be non-empty for a client, so the existing refusal branch (ConflictException, JOB_ALREADY_RUNNING_MESSAGE, HTTP 409, minting and recording nothing) becomes reachable; that branch needs no change in itself.

Traces: databrew.start-job-run-rejects-second-run-while-first-is-active, databrew.start-job-run-while-its-run-is-in-flight-rejected, databrew.start-job-run-while-run-active-rejected. The concrete run ids, byte counts and dates in the replay output are per-run values, not part of the requirement.

## Evidence
Suite: 16/26 passed. Per-service: databrew 16/19 (84%), 3 failed (all three clustered here); cloudformation__databrew 0/7, all 7 OWNED by existing issues and skipped.

databrew.start-job-run-rejects-second-run-while-first-is-active [mismatch]:
  first = StartJobRun(Name=<job>) -> 200, RunId within 1..255 chars (ok)
  then StartJobRun(Name=<job>) with that run not yet observed to end
  Expected (AWS): HTTP 409, ("ConflictException", "Job is already running.") — the check's _BUSY tuple
  Actual (emulator): AssertionError: expected a refusal, the call returned {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '79', 'date': '...'}, 'RetryAttempts': 0}, 'RunId': 'db_7d68fd205eccb3c6fcabd2a271d33fa9961098c046d70704875b6f70b783be91'}

databrew.start-job-run-while-its-run-is-in-flight-rejected [mismatch]:
  assert got == ("ConflictException", "Job is already running.")
  Actual: AssertionError: expected a refusal, but the call was accepted: {... 'HTTPStatusCode': 200 ..., 'RunId': 'db_5782ef2a99c1137d4a9308d98dec1955ebc864ef0930a6930e687ae49974992d'}
  (the check then asserts ListJobRuns reports only the first run id — unreachable because the second run was recorded)

databrew.start-job-run-while-run-active-rejected [mismatch]:
  assert got == ("ConflictException", "Job is already running.")
  Actual: AssertionError: the call was expected to be refused but returned {... 'HTTPStatusCode': 200 ..., 'RunId': 'db_a13634f9d43720b942f53599d1bcc1d8a2f7450758eb63acebf8e0ef84356768'}

Message anatomy: HTTP 409; Error.Code "ConflictException"; Error.Message fixed text "Job is already running." in full — no variable part taken from the request or from state (no job name, no run id).

Code grounding (current branch): services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/start_job_run.rs lines 209-218 refuse on store.run_in_flight(&input.name, started_on); line 223 records the run as STARTING (admitted_run, line 277); lines 234-244 hand the work to its own task; line 250 `let _ = performing.await;` blocks the response until that task has called JobRunRecord::finish, after which line 252 returns the RunId — so every client-visible start sees no run in flight.

## Steps to Reproduce
1. Create an S3 bucket, upload a small CSV, and create an IAM role DataBrew can assume with read/write on that bucket.
2. databrew.CreateDataset(Name=<ds>, Format=CSV, Input.S3InputDefinition={Bucket:<b>, Key:<k>}).
3. databrew.CreateProfileJob(Name=<job>, DatasetName=<ds>, RoleArn=<role>, OutputLocation={Bucket:<b>, Key:<prefix>}) — a recipe job reproduces it identically.
4. first = databrew.StartJobRun(Name=<job>)["RunId"] -> HTTP 200.
5. Immediately call databrew.StartJobRun(Name=<job>) again, without waiting and without stopping the first run.
   Expected: HTTP 409, Error.Code "ConflictException", Error.Message "Job is already running.", and nothing recorded.
   Actual: HTTP 200 with a second, different RunId.
6. databrew.ListJobRuns(Name=<job>) across all pages: AWS reports exactly one run (the id from step 4); the emulator reports two.
