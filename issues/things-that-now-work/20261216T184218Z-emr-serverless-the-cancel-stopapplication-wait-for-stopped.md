Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr-serverless.concurrent-job-run-submissions-unique-ids emr-serverless.list-job-runs-filters-by-state emr-serverless.start-job-run-auto-starts-application
Issue-Shape-Id: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Finder-Service: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Trace-Services: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Commit: 15731d5f1c731544b14279ca6ec0c56073ac53a9

# EMR Serverless: the cancel → StopApplication → wait-for-STOPPED teardown never completes, so a concurrent-submission flow hangs until the client's budget is killed

> _Note: this issue was identified against the code base at commit `15731d5f1c731544b14279ca6ec0c56073ac53a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopApplication

## Description
One cause (Cause 1 of 1).

Related open issue, named for dedup rather than as coverage: 20261216T174618Z-emr-serverless-the-concurrent-startjobrun-flow-never-completes.md describes the same flow and even lists emr-serverless.concurrent-job-run-submissions-unique-ids among its Issue-Trace-Ids, but the replay report does NOT mark this check as OWNED by it (nor as ALREADY FILED), so the check is reported as a live, unowned failure and is filed here; if that issue is still open when this is picked up, close the two together. Other open emr-serverless issues explicitly do NOT cover this leg: 20261022T154846Z / 20261024T013257Z / 20261026T072046Z are all about the terminal state a job run settles IN, and 20261130T134035Z carries only emr-serverless.list-job-runs-failed-filter-reports-raising-spark-script (a run stuck in SUBMITTED). None of them is about the application-lifecycle teardown failing here.

Cause 1 of 1 — the documented teardown of an application that has job runs never resolves. Failing check: emr-serverless.concurrent-job-run-submissions-unique-ids.

AWS: Smithy model services/service-com-amazonaws-emrserverless-awstoledowebservice/smithy-model/com-amazonaws-emrserverless-awstoledowebservice.json. StopApplication — POST /applications/{applicationId}/stop, success 200, @idempotent, errors InternalServerException 500 / ResourceNotFoundException 404 / ValidationException 400 — "Stops a specified application and releases initial capacity if configured. All scheduled and running jobs must be completed or cancelled before stopping an application." CancelJobRun — DELETE /applications/{applicationId}/jobruns/{jobRunId}, 200, @idempotent — is the call that satisfies that precondition; JobRunState enumerates the in-flight CANCELLING before the terminal CANCELLED, so a run whose cancel AWS has already accepted is a run that has been "cancelled" for the purpose of that sentence. GetApplication — GET /applications/{applicationId}, 200, readonly — is the only way a client observes the result. Recorded behavior only for the pace of each leg: nothing in the model states a wall-clock duration, but the recorded flow (CreateApplication with autoStartConfiguration.enabled=true → poll to CREATED → 6 concurrent StartJobRun with distinct clientTokens → ListJobRuns → CancelJobRun per run → StopApplication → poll GetApplication until application.state == 'STOPPED' → DeleteApplication) completes against AWS well inside the check's budget, with StopApplication accepted after the cancels and the application then reporting STOPPED and being deletable.

Emulator: the check is reported '[mismatch] ... Error: the check timed out: its process outlived its 60s budget and was killed'. No individual call answered a wrong body — the flow simply never reaches its end, so the client hangs. Grounded in this checkout: services/service-com-amazonaws-emrserverless-awstoledowebservice/src/ops/stop_application.rs refuses the stop with ValidationException, HTTP 400, message "Application has job runs that are not completed or cancelled: <job run ids>" (fixed text: that sentence; variable part: the comma-joined ids taken from the application's own state) whenever ApplicationRecord::unfinished_job_run_ids() is non-empty, and src/state.rs defines that as every run whose state is not in TERMINAL_JOB_RUN_STATES = [SUCCESS, FAILED, CANCELLED] — which includes a run that has just been accepted for cancellation and is still CANCELLING. Hypothesis (from the checkout, not from the recording): with the stop refused, the only remaining route to STOPPED is the autoStopConfiguration idle auto-stop (ApplicationRecord::auto_stop_due in src/state.rs, which itself returns None while any job run is unfinished and otherwise falls due only after the default idle timeout), so the client's poll for STOPPED cannot resolve inside any realistic budget and the process is killed.

Why: a client that follows AWS's documented teardown — cancel the job runs, then StopApplication, then poll GetApplication until STOPPED, then DeleteApplication — never gets a verdict. Either the stop is refused for runs the client has already cancelled (with nothing telling it how long to wait before retrying), or the application sits in STARTED past any client deadline. Every teardown built on this (a test fixture, a CloudFormation/Terraform destroy, a CI job that must not leak a billable application) blocks until its own timeout and then reports a timeout instead of the application's state, and the application is leaked in a non-terminal state.

Fix: the application-lifecycle leg of the emr-serverless ops layer — StopApplication's unfinished-job-run precondition and the state machine it reads (ops/stop_application.rs together with ApplicationRecord::unfinished_job_run_ids / settled_mut in src/state.rs): a run whose CancelJobRun has been accepted must not keep the application unstoppable, and an accepted stop must carry the application to STOPPED within a span a polling client can observe. Beside it, the per-call hand-off of owed job-run workloads in src/state/spark_job_run.rs (MAX_WORKLOAD_RUNS_PER_CALL / WORKLOAD_CALL_CEILING) must not make a flow of a handful of calls spend tens of seconds of the client's time.

Traces: emr-serverless.concurrent-job-run-submissions-unique-ids (killed at its 60 s budget; the per-call assertions on distinct jobRunIds and on ListJobRuns reporting all N runs were never reached).

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout: 49/56 passed (87.5%), 6 mismatched, 1 errored, 0 skipped, 0 unloadable. Per-service: emr-serverless 48/52 (92%) 4 failed; athena__emr-serverless__glue__s3 1/2 (50%); cloudformation__emr-serverless 0/2 (0%).

### emr-serverless
[mismatch] emr-serverless.concurrent-job-run-submissions-unique-ids
  Error: the check timed out: its process outlived its 60s budget and was killed

Check body (from the replayed source): CreateApplication(releaseLabel='emr-7.0.0', type='SPARK', autoStartConfiguration={'enabled': True}, clientToken=...) → poll GetApplication until application.state == 'CREATED' → 6 concurrent StartJobRun calls with distinct clientTokens → assert 6 distinct jobRunIds → ListJobRuns must report all 6. Registered teardown: CancelJobRun for each run, StopApplication, wait (up to 300 s) for GetApplication to report 'STOPPED', DeleteApplication.

Expected (AWS): the whole flow, teardown included, completes inside the client's budget — StopApplication accepted (HTTP 200, empty body) after the runs were cancelled, GetApplication then reporting application.state == 'STOPPED', and the application deletable.
Actual (emulator): the process never finished and was killed at 60 s; no individual call was recorded returning a wrong status or body. In this checkout StopApplication (src/ops/stop_application.rs lines 170-184) answers ValidationException, HTTP 400, message "Application has job runs that are not completed or cancelled: <comma-separated job-run ids>" for any run not in src/state.rs TERMINAL_JOB_RUN_STATES = ["SUCCESS", "FAILED", "CANCELLED"] (state.rs lines 437-442, unfinished_job_run_ids lines 1373-1380) — and a run accepted for cancellation is CANCELLING, not yet CANCELLED, when the stop arrives. The message's fixed text is that sentence; its variable part is the id list taken from the application's own state. With the stop refused, auto_stop_due (state.rs lines 1278-1289) returns None while any run is unfinished, so no route to STOPPED remains for the poll to observe.

The generated application id, the job-run ids and the 60 s budget itself are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout, point botocore at it, and replay check emr-serverless.concurrent-job-run-submissions-unique-ids. By hand:
2. iam CreateRole trusted by emr-serverless.amazonaws.com, attach a read-only S3 policy, note the role ARN.
3. emr-serverless CreateApplication(name=..., releaseLabel='emr-7.0.0', type='SPARK', clientToken=..., autoStartConfiguration={'enabled': True}); poll GetApplication until application.state == 'CREATED'.
4. Issue 6 StartJobRun calls concurrently, each with a distinct clientToken, that role ARN, and jobDriver={'sparkSubmit': {'entryPoint': 's3://<nonexistent-bucket>/racer-<i>.py'}}; collect the 6 jobRunIds and confirm ListJobRuns(applicationId) reports all 6.
5. CancelJobRun(applicationId, jobRunId) for each of the 6 runs; each answers 200 and the run reads back CANCELLING.
6. Immediately call StopApplication(applicationId). Observe HTTP 400 ValidationException "Application has job runs that are not completed or cancelled: <ids>" instead of the accepted 200 stop.
7. Poll GetApplication(applicationId) for application.state == 'STOPPED'. Observe the application does not reach STOPPED within any client budget (it stays STARTED; the idle auto-stop is suppressed while a run is unfinished), so the wait never resolves and the client's process is killed at its own deadline. Expected: StopApplication accepted after the cancels and GetApplication reporting 'STOPPED', after which DeleteApplication succeeds.
8. Separately, time each call in steps 4-7 and confirm no single call spends seconds of the client's time performing owed job-run workloads (MAX_WORKLOAD_RUNS_PER_CALL / WORKLOAD_CALL_CEILING in src/state/spark_job_run.rs).
