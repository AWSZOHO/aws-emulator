Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr-serverless.concurrent-job-run-submissions-unique-ids emr-serverless.list-job-runs-filters-by-state emr-serverless.start-job-run-auto-starts-application
Issue-Shape-Id: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Finder-Service: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Trace-Services: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Commit: d1413f9d0686d70d0c4ae7461f0f7219bb4a1568

# EMR Serverless: the concurrent-StartJobRun lifecycle never completes — the flow is killed at the client's budget, with StopApplication refusing runs whose cancel it already accepted

> _Note: this issue was identified against the code base at commit `d1413f9d0686d70d0c4ae7461f0f7219bb4a1568`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopApplication

## Description
One cause (Cause 1 of 1).

Related open issues, named for dedup rather than as coverage: 20261216T174618Z-emr-serverless-the-concurrent-startjobrun-flow-never-completes.md and 20261216T184218Z-emr-serverless-the-cancel-stopapplication-wait-for-stopped.md both describe this same flow and both list emr-serverless.concurrent-job-run-submissions-unique-ids among their Issue-Trace-Ids — but this replay report marks the check NEITHER 'ALREADY FILED' nor 'OWNED by', so it is reported as a live, unowned failure and is filed here; if either of those is still open when this is picked up, close them together. The other open emr-serverless issues explicitly do NOT cover this leg: 20261022T154846Z / 20261024T013257Z / 20261026T072046Z concern the terminal state a job run settles IN, 20261130T134035Z carries only emr-serverless.list-job-runs-failed-filter-reports-raising-spark-script, 20261113T152206Z is about a Content-Length header, and 20261216T201334Z-emr-serverless-4-causes… carries the state-gate refusal-message checks. None is about the application lifecycle failing to converge here. Code inspected in this checkout shows the mechanism is unchanged from those earlier filings.

Cause 1 of 1 — a client that submits several job runs concurrently and then performs AWS's documented teardown never reaches a verdict. Failing check: emr-serverless.concurrent-job-run-submissions-unique-ids.

AWS: Smithy model services/service-com-amazonaws-emrserverless-awstoledowebservice/smithy-model/com-amazonaws-emrserverless-awstoledowebservice.json (com.amazonaws.emrserverless#AwsToledoWebService). StopApplication — POST /applications/{applicationId}/stop, success 200 with an empty body, @idempotent, errors InternalServerException 500 / ResourceNotFoundException 404 / ValidationException 400 — documents "Stops a specified application and releases initial capacity if configured. All scheduled and running jobs must be completed or cancelled before stopping an application." CancelJobRun — DELETE /applications/{applicationId}/jobruns/{jobRunId}, 200, @idempotent — is the call that satisfies that precondition, and JobRunState enumerates the in-flight CANCELLING before the terminal CANCELLED, so a run whose cancel AWS has ACCEPTED is a run that has been "cancelled" for the purpose of that sentence. StartJobRun (POST /applications/{applicationId}/jobruns, 200) answers each distinct clientToken with its own jobRunId, and GetApplication / ListJobRuns are the reads a client observes the result through. Recorded behavior only for the pace of each leg — nothing in the model states a wall-clock duration — but the recorded flow (CreateApplication with autoStartConfiguration.enabled=true → poll GetApplication to CREATED → N concurrent StartJobRun with distinct clientTokens → ListJobRuns reporting all N → CancelJobRun per run → StopApplication → poll GetApplication until application.state == 'STOPPED' → DeleteApplication) completes against AWS well inside the client's budget, each call answering promptly.

Emulator: the check is reported '[mismatch] emr-serverless.concurrent-job-run-submissions-unique-ids — Error: the check timed out: its process outlived its 60s budget and was killed'. No single call was reported answering a wrong status or body; the flow simply never reaches its end, so the client hangs and is killed. Two mechanisms in this checkout account for the lost time, both labelled Hypothesis because the recording shows only the timeout. Hypothesis A (teardown cannot resolve): ops/stop_application.rs refuses the stop with ValidationException, HTTP 400, message "Application has job runs that are not completed or cancelled: <job-run ids>" — fixed text that sentence, variable part the comma-joined ids taken from the application's own state — whenever ApplicationRecord::unfinished_job_run_ids() is non-empty, and src/state.rs defines unfinished as every run whose state is not in TERMINAL_JOB_RUN_STATES = ["SUCCESS", "FAILED", "CANCELLED"]; ops/cancel_job_run.rs puts an accepted cancel in CANCELLING with CANCELLED only owed LIFECYCLE_TRANSITION later, so a client that cancels and immediately stops is refused, and with the stop refused the only remaining route to STOPPED is the idle auto-stop (ApplicationRecord::auto_stop_due in src/state.rs, suppressed while any run is unfinished and otherwise falling due only after the default idle timeout), which no client poll budget covers. Hypothesis B (the foreground legs cost seconds each): every operation pumps the clock through state::job_run_logs::publish_due → state::spark_job_run::perform_owed, which starts up to MAX_WORKLOAD_RUNS_PER_CALL = 8 owed workloads over up to WORKLOAD_CALL_CEILING = 5 s of that call's own time (src/state/spark_job_run.rs), so a flow that submits 6 runs concurrently and then polls, lists, cancels and stops can spend tens of seconds of the client's time inside the emulator's own calls.

Why: a client that follows AWS's documented lifecycle — submit N runs, list them, cancel them, StopApplication, poll GetApplication until STOPPED, DeleteApplication — never gets a verdict at all. The stop is refused for runs the client has already cancelled, with nothing telling it how long to wait before retrying, and the application then sits non-terminal past any deadline. Every teardown built on this (a test fixture, a CloudFormation/Terraform destroy, a CI job that must not leak a billable application) blocks until its own timeout and reports a timeout instead of the application's state, leaking the application in a non-terminal state; and the concurrency guarantee the flow exists to check (N distinct jobRunIds, all N visible in ListJobRuns) is never observable.

Fix: the application-lifecycle leg of the emr-serverless ops layer — StopApplication's unfinished-job-run precondition and the state machine it reads (the StopApplication handler together with ApplicationRecord::unfinished_job_run_ids / settled_mut in the service state): a run whose CancelJobRun has been accepted must not keep its application unstoppable, and an accepted stop must carry the application to STOPPED within a span a polling client can observe. Beside it, the per-call synchronous hand-off of owed job-run workloads in the job-run workload module must not let a flow of a handful of calls spend tens of seconds of the client's time.

Traces: emr-serverless.concurrent-job-run-submissions-unique-ids (killed at its 60 s budget; the assertions on N distinct jobRunIds and on ListJobRuns reporting all N were never reached).

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout: 56/77 passed (72.7%), 16 mismatched, 5 errored, 0 skipped, 0 unloadable. Per-service: emr-serverless 54/62 (87%) 8 failed; athena__emr-serverless__glue__s3 1/2 (50%); cloudformation__emr-serverless 0/5 (0%); ec2__emr-serverless 1/5 (20%); emr-serverless__glue 0/3 (0%).

### emr-serverless
[mismatch] emr-serverless.concurrent-job-run-submissions-unique-ids
  Error: the check timed out: its process outlived its 60s budget and was killed
(the report marks this check neither 'ALREADY FILED' nor 'OWNED by' any open issue)

Check body (from the replayed source): iam CreateRole trusted by emr-serverless.amazonaws.com → emr-serverless CreateApplication(releaseLabel='emr-7.0.0', type='SPARK', clientToken=..., autoStartConfiguration={'enabled': True}) → poll GetApplication until application.state == 'CREATED' → 6 concurrent StartJobRun calls with distinct clientTokens and jobDriver={'sparkSubmit': {'entryPoint': 's3://<nonexistent-bucket>/racer-<i>.py'}} → assert 6 distinct jobRunIds → ListJobRuns must report all 6. Registered teardown: CancelJobRun per run, StopApplication, wait (up to 300 s) for GetApplication to report 'STOPPED', DeleteApplication.

Expected (AWS): every StartJobRun answers 200 with a distinct jobRunId, ListJobRuns reports all 6, each CancelJobRun is accepted, StopApplication is then accepted (HTTP 200, empty body), GetApplication reports application.state == 'STOPPED' and the application is deletable — the whole flow finishing inside the client's budget.
Actual (emulator): the process never finished and was killed at 60 s; no individual call was reported returning a wrong status or body.

Grounded in this checkout:
- services/service-com-amazonaws-emrserverless-awstoledowebservice/src/ops/stop_application.rs lines 170-184: returns ValidationException, HTTP 400, message "Application has job runs that are not completed or cancelled: {ids}" whenever record.unfinished_job_run_ids() is non-empty.
- src/state.rs line 442: TERMINAL_JOB_RUN_STATES = ["SUCCESS", "FAILED", "CANCELLED"]; lines 1373-1380: unfinished_job_run_ids() filters on !is_terminal_job_run_state(...) — so a run in CANCELLING counts as unfinished.
- src/ops/cancel_job_run.rs lines 207-225: an accepted cancel sets state = "CANCELLING" and only OWES "CANCELLED" at due_at(now, LIFECYCLE_TRANSITION), so a stop issued straight after a cancel is refused.
- src/state/spark_job_run.rs lines 217 and 226: MAX_WORKLOAD_RUNS_PER_CALL = 8, WORKLOAD_CALL_CEILING = 5 s — the per-call synchronous workload hand-off every operation runs (job_run_logs::publish_due → perform_owed, spark_job_run.rs line 765).

The generated application id, the job-run ids, the bucket/entry-point names and the 60 s budget itself are per-run values and are not part of the requirement; the requirement is that the documented cancel → stop → STOPPED → delete sequence resolves and that no call holds a client for seconds.

## Steps to Reproduce
1. Boot the emulator from this checkout, point botocore at it, and replay check emr-serverless.concurrent-job-run-submissions-unique-ids. By hand:
2. iam CreateRole trusted by emr-serverless.amazonaws.com, attach a read-only S3 policy, note the role ARN.
3. emr-serverless CreateApplication(name=..., releaseLabel='emr-7.0.0', type='SPARK', clientToken=..., autoStartConfiguration={'enabled': True}); poll GetApplication until application.state == 'CREATED'.
4. Issue 6 StartJobRun calls concurrently, each with a distinct clientToken, that role ARN, and jobDriver={'sparkSubmit': {'entryPoint': 's3://<nonexistent-bucket>/racer-<i>.py'}}. Time each call: no call should spend seconds of the client's time performing owed job-run workloads. Collect the 6 jobRunIds and confirm ListJobRuns(applicationId) reports all 6.
5. CancelJobRun(applicationId, jobRunId) for each of the 6 runs; each answers 200 and the run reads back CANCELLING.
6. Immediately call StopApplication(applicationId). Observe HTTP 400 ValidationException "Application has job runs that are not completed or cancelled: <ids>" instead of the accepted 200 stop.
7. Poll GetApplication(applicationId) for application.state == 'STOPPED'. Observe it never arrives inside any client budget (the stop was refused and the idle auto-stop is suppressed while a run is unfinished), so the wait never resolves and the client's process is killed at its own deadline. Expected: StopApplication accepted after the cancels, GetApplication reporting 'STOPPED', then DeleteApplication succeeding — the whole flow inside the client's budget.
