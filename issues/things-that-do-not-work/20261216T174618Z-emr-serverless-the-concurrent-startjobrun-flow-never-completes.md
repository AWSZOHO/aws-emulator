Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr-serverless.concurrent-job-run-submissions-unique-ids emr-serverless.list-job-runs-filters-by-state emr-serverless.start-job-run-auto-starts-application
Issue-Shape-Id: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Finder-Service: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Trace-Services: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Commit: 75d3526384c1a2aa9a14f5e77208c627638e798c

# EMR Serverless: the concurrent-StartJobRun flow never completes — after its runs are cancelled the application never reaches STOPPED, so the client's lifecycle wait never ends

> _Note: this issue was identified against the code base at commit `75d3526384c1a2aa9a14f5e77208c627638e798c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopApplication

## Description
One cause (Cause 1 of 1). Related open issues that do NOT cover it: 20261130T134035Z-emr-serverless-a-job-run-submitted-alongside-another.md carries only the replay key emr-serverless.list-job-runs-failed-filter-reports-raising-spark-script (a run stuck in SUBMITTED), and 20261022T154846Z / 20261024T013257Z / 20261026T072046Z are all about the terminal state a run settles IN. None of them covers the application-lifecycle leg failing here, and none carries this check.

Cause 1 of 1: the whole concurrent-submission flow (CreateApplication with autoStartConfiguration.enabled=true -> N concurrent StartJobRun -> ListJobRuns -> CancelJobRun per run -> StopApplication -> poll GetApplication for STOPPED -> DeleteApplication) never completes against the emulator: the check's process outlived its 60 s budget and was killed, with no divergent response reported for any individual call. Failing check: emr-serverless.concurrent-job-run-submissions-unique-ids

AWS: Smithy model services/service-com-amazonaws-emrserverless-awstoledowebservice/smithy-model/com-amazonaws-emrserverless-awstoledowebservice.json (com.amazonaws.emrserverless#AwsToledoWebService). StopApplication (POST /applications/{applicationId}/stop, 200, @idempotent, errors InternalServerException 500 / ResourceNotFoundException 404 / ValidationException 400) "Stops a specified application and releases initial capacity if configured. All scheduled and running jobs must be completed or cancelled before stopping an application." CancelJobRun (DELETE /applications/{applicationId}/jobruns/{jobRunId}, 200, @idempotent) is the call that satisfies that precondition, and JobRunState enumerates CANCELLING then the terminal CANCELLED. Against AWS the recorded flow completes well inside the check's budget: every StartJobRun answers 200 with a distinct jobRunId, every cancelled run settles, StopApplication is accepted, and GetApplication reports application.state == 'STOPPED' so the application can then be deleted. Recorded behavior only for the pace of each leg; nothing in the model states a wall-clock duration.

Emulator: the check is reported as '[mismatch] ... Error: the check timed out: its process outlived its 60s budget and was killed'. No call returned a wrong body — the flow simply never reaches its end, so a client driving the documented application lifecycle hangs. Hypothesis (from this checkout, not from the recording): services/service-com-amazonaws-emrserverless-awstoledowebservice/src/ops/stop_application.rs refuses the stop with ValidationException 400, message "Application has job runs that are not completed or cancelled: <ids>", for ANY job run whose state is not in state.rs TERMINAL_JOB_RUN_STATES = [SUCCESS, FAILED, CANCELLED] — which includes a run that has just been accepted for cancellation and is CANCELLING with its CANCELLED transition only LIFECYCLE_TRANSITION (500 ms) away (ops/cancel_job_run.rs). A client that cancels its runs and immediately stops the application therefore gets the stop refused; the application stays STARTED and the only other path to STOPPED is the autoStopConfiguration idle timeout, which defaults to 15 minutes (state.rs IDLE_MINUTE_SPAN / DEFAULT_IDLE_TIMEOUT_MINUTES), far past any client's poll budget. A second candidate for the lost time in the same flow: each request synchronously performs owed job-run workloads for up to WORKLOAD_CALL_CEILING = 5 s (state/spark_job_run.rs), so every call in a flow that submits several runs can cost seconds.

Why: a client that follows AWS's documented teardown — cancel the job runs, then StopApplication, then poll GetApplication until STOPPED, then DeleteApplication — never gets a verdict. Either the stop is refused for runs the client already cancelled (and nothing tells the client how long to wait before retrying), or the application sits in STARTED until an idle timeout no client budget covers. Every teardown built on this (a test fixture, a Terraform/CloudFormation destroy, a CI job that must not leak a billable application) blocks until its own deadline and then reports a timeout rather than the application's state, and the application is leaked STARTED.

Fix: the application-lifecycle leg of the emr-serverless ops layer — StopApplication's unfinished-job-run precondition and the state machine it reads (ops/stop_application.rs together with ApplicationRecord::unfinished_job_run_ids / settled_mut in src/state.rs): a run whose cancel has been accepted must not keep the application unstoppable, and an accepted stop must carry the application to STOPPED within a span a polling client can observe. Beside it, the per-call synchronous workload hand-off in src/state/spark_job_run.rs must not make a flow of a handful of calls spend tens of seconds.

Traces: emr-serverless.concurrent-job-run-submissions-unique-ids (killed at its 60 s budget; the per-call assertions on distinct jobRunIds and on ListJobRuns reporting all N runs were never reached).

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout: 49/56 passed (87.5%), 6 mismatched, 1 errored, 0 skipped. Per-service: emr-serverless 48/52 (92%), 4 failed; athena__emr-serverless__glue__s3 1/2; cloudformation__emr-serverless 0/2.

[mismatch] emr-serverless.concurrent-job-run-submissions-unique-ids
  Error: the check timed out: its process outlived its 60s budget and was killed

The check body: CreateApplication(releaseLabel='emr-7.0.0', type='SPARK', autoStartConfiguration={'enabled': True}) -> poll GetApplication until CREATED -> 6 concurrent StartJobRun calls with distinct clientTokens -> assert 6 distinct jobRunIds -> ListJobRuns must report all 6. Its registered teardown then cancels each run, calls StopApplication, waits (up to 300 s) for GetApplication to report 'STOPPED', and deletes the application.

Expected (AWS): the whole flow — including the cancel / stop / wait-for-STOPPED / delete teardown — completes inside the check's budget, with StopApplication accepted after the runs were cancelled and GetApplication then reporting application.state == 'STOPPED'.
Actual (emulator): the process never finished and was killed at 60 s; no individual call was recorded as returning a wrong status or body. In this checkout StopApplication answers ValidationException (HTTP 400) with the message "Application has job runs that are not completed or cancelled: <comma-separated job run ids>" for any run not in SUCCESS/FAILED/CANCELLED — the fixed text is that sentence, the variable part is the list of job-run ids taken from the application's own state — and a run accepted for cancellation is CANCELLING, not yet CANCELLED, when the stop arrives. With the stop refused, the application's only remaining route to STOPPED is the 15-minute default idle auto-stop, so the poll for STOPPED cannot resolve. The generated application id, job-run ids and the 60 s budget itself are per-run values, not part of the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout, point botocore at it, and replay check emr-serverless.concurrent-job-run-submissions-unique-ids. By hand:
2. iam CreateRole trusted by emr-serverless.amazonaws.com and attach a read-only S3 policy; note the role ARN.
3. emr-serverless CreateApplication(name=..., releaseLabel='emr-7.0.0', type='SPARK', clientToken=..., autoStartConfiguration={'enabled': True}); poll GetApplication until application.state == 'CREATED'.
4. Issue 6 StartJobRun calls concurrently, each with a distinct clientToken, the role ARN above and jobDriver={'sparkSubmit': {'entryPoint': 's3://<nonexistent-bucket>/racer-<i>.py'}}; collect the 6 jobRunIds and confirm ListJobRuns(applicationId) reports all 6.
5. CancelJobRun(applicationId, jobRunId) for each of the 6 runs (each answers 200 and the run reads back CANCELLING).
6. Immediately call StopApplication(applicationId). Observe HTTP 400 ValidationException "Application has job runs that are not completed or cancelled: ..." instead of the accepted stop.
7. Poll GetApplication(applicationId) for application.state == 'STOPPED'. Observe the application stays 'STARTED' indefinitely (the next route to STOPPED is the 15-minute default idle auto-stop), so the wait never resolves and the client's budget is consumed; expected the application to reach 'STOPPED' and then be deletable, with the whole flow finishing inside the client's budget.
8. Separately, time each call in step 4-7: a call that performs owed job-run workloads can spend up to 5 s of the client's time (WORKLOAD_CALL_CEILING), which compounds across the flow.
