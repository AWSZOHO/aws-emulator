Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr-serverless.start-job-run-on-deleted-application-rejected emr-serverless.start-session-on-deleted-application-rejected emr-serverless.update-application-on-terminated-application-rejected emr-serverless.job-run-id-scoped-to-its-application-rejected
Issue-Shape-Id: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Key: emr-serverless.start-job-run-on-deleted-application-rejected|run#29|AssertionError|assert (code, message) == (
Issue-Key: emr-serverless.start-session-on-deleted-application-rejected|run#18|AssertionError|assert refusal == (
Issue-Key: emr-serverless.update-application-on-terminated-application-rejected|run#17|AssertionError|assert listed and {listed.group(1), listed.group(2)} == {"STOPPED", "CREATED"}, (
Issue-Key: emr-serverless.job-run-id-scoped-to-its-application-rejected|run#16|AssertionError|assert run_id not in (owner, other), "the job run id equals an application id"
Issue-Finder-Service: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Trace-Services: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Commit: cb1af06f728102bbfed03ae0d38c7c7d491922d5

# emr-serverless: 4 causes — state-gate refusal messages for StartJobRun/StartSession/UpdateApplication are emulator-worded, and job-run ids are minted from the same sequence as application ids

> _Note: this issue was identified against the code base at commit `cb1af06f728102bbfed03ae0d38c7c7d491922d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
Four net-new root causes in the emr-serverless crate (Cause 1 of 4 .. Cause 4 of 4). Causes 1-3 are each a distinct operation's state-gate refusal message; cause 4 is id minting. None of them is covered by the open emr-serverless issues 20261022T154846Z / 20261024T013257Z / 20261026T072046Z / 20261130T134035Z (all about the terminal state a job run settles IN) nor by 20261216T174618Z / 20261216T184218Z (the StopApplication teardown that never completes) — they are named here only for dedup, not as coverage.

Cause 1 of 4 — StartJobRun on a TERMINATED application is refused with the emulator's own sentence. Failing check: emr-serverless.start-job-run-on-deleted-application-rejected.
AWS: Smithy model services/service-com-amazonaws-emrserverless-awstoledowebservice/smithy-model/com-amazonaws-emrserverless-awstoledowebservice.json — StartJobRun POST /applications/{applicationId}/jobruns, success 200, errors ConflictException 409 / InternalServerException 500 / ResourceNotFoundException 404 / ValidationException 400. The model classifies the error but does not word it; the recorded AWS response for a run submitted to an application that reads TERMINATED is HTTP 400 ValidationException with message "Job run cannot be started as Application is in TERMINATED state" — that whole sentence is fixed text, with only the state name taken from the application's own state.
Emulator: answers ValidationException with "Application 0000000000000001 is in TERMINATED state and cannot run jobs" — a different sentence that additionally interpolates the application id (a per-run value), so no wording a client can match survives.
Why: a client that distinguishes a lifecycle refusal from any other ValidationException does so on the message, because the error code is shared by every input-validation failure of the operation. Matching, logging or translating AWS's sentence fails, and the id spliced into the emulator's wording makes even a substring match per-run unstable.
Fix: the StartJobRun handler's application-state precondition in the emr-serverless ops layer — the refusal it raises must carry AWS's sentence, not an id-interpolated one.

Cause 2 of 4 — StartSession on a TERMINATED application is refused with the emulator's own sentence. Failing check: emr-serverless.start-session-on-deleted-application-rejected.
AWS: Smithy: StartSession POST /applications/{applicationId}/sessions, success 200, errors ConflictException 409 / InternalServerException 500 / ResourceNotFoundException 404 / ServiceQuotaExceededException 402 / ValidationException 400. Recorded behavior: HTTP 400 ValidationException, message "Session cannot be started as Application is in TERMINATED state" (whole sentence fixed text; only the state name comes from the application's state).
Emulator: ValidationException "Application 0000000000000001 is in TERMINATED state and cannot run sessions".
Why: same as cause 1, for the interactive-session path: a client cannot recognise the documented refusal, and the emulator's variant embeds a per-run application id in text AWS keeps fixed.
Fix: the StartSession handler's application-state precondition in the emr-serverless ops layer.

Cause 3 of 4 — UpdateApplication on a TERMINATED application is refused with a sentence that never names the updatable statuses. Failing check: emr-serverless.update-application-on-terminated-application-rejected.
AWS: Smithy: UpdateApplication PATCH /applications/{applicationId}, success 200, errors InternalServerException 500 / ResourceNotFoundException 404 / ValidationException 400. Recorded behavior: HTTP 400 ValidationException, message "Application <applicationId> must be in one of the statuses to be updated: [STOPPED, CREATED]. Current status: TERMINATED". Fixed text: "Application ", " must be in one of the statuses to be updated: ", ". Current status: "; variable parts: the applicationId from the request, the bracketed list of the two updatable statuses STOPPED and CREATED (named in no fixed order), and the application's current status read from state.
Emulator: ValidationException "Application is in TERMINATED state; an application has to be in CREATED or STOPPED state in order to be updated" — it names no applicationId and carries no bracketed status list at all, so a client parsing the allowed statuses out of the refusal extracts nothing.
Why: the refusal is the only place the API tells a client which statuses accept an update; a client that reads the bracketed list to decide whether to retry after a stop/start gets an empty match and cannot act on the answer.
Fix: the UpdateApplication handler's application-state precondition in the emr-serverless ops layer — build the message from the request's applicationId, the updatable-status set and the current status.

Cause 4 of 4 — a job run id is minted from the same monotonic sequence as application ids, so a jobRunId equals an existing applicationId. Failing check: emr-serverless.job-run-id-scoped-to-its-application-rejected.
AWS: Smithy: ApplicationId and JobRunId are distinct shapes, both length 1-64 pattern ^[0-9a-z]+$, and StartJobRun's output returns both applicationId and jobRunId plus an arn of the form .../applications/<app>/jobruns/<run>. Recorded behavior: AWS mints ids per resource kind from independent id space, and the run id of a freshly started run is never equal to the id of any application in the account.
Emulator: application ids and job run ids come out of one shared counter formatted the same way (the applications in this check read 0000000000000001/0000000000000002, and the run started on the first of them was handed an id equal to one of those application ids), so the check's assertion that the job run id is neither the owning nor the other application's id fails.
Why: ids that collide across resource kinds break every client that keys a map, a log index or a dedup table by bare id, and make a mis-targeted request (a job-run id passed where an application id is expected) resolve to a real resource instead of being refused — a silently wrong success rather than ResourceNotFoundException.
Fix: id minting in the emr-serverless state layer — job-run (and session) ids must be drawn from an id space disjoint from application ids rather than from one shared sequence.

Traces: the four failing check ids listed above, as examples.

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout: 56/77 passed (72.7%), 16 mismatched, 5 errored. Per-service: emr-serverless 54/62 (87%) 8 failed.

### emr-serverless
[mismatch] emr-serverless.start-job-run-on-deleted-application-rejected
  AssertionError: StartJobRun on the deleted application answered ('ValidationException', 'Application 0000000000000001 is in TERMINATED state and cannot run jobs')
  Expected: ('ValidationException', 'Job run cannot be started as Application is in TERMINATED state')

[mismatch] emr-serverless.start-session-on-deleted-application-rejected
  AssertionError: StartSession on the deleted application answered ('ValidationException', 'Application 0000000000000001 is in TERMINATED state and cannot run sessions')
  Expected: ('ValidationException', 'Session cannot be started as Application is in TERMINATED state')

[mismatch] emr-serverless.update-application-on-terminated-application-rejected
  AssertionError: refusal names updatable statuses '', expected STOPPED and CREATED: 'Application is in TERMINATED state; an application has to be in CREATED or STOPPED state in order to be updated'
  Expected: ('ValidationException', 'Application <applicationId> must be in one of the statuses to be updated: [STOPPED, CREATED]. Current status: TERMINATED')

[mismatch] emr-serverless.job-run-id-scoped-to-its-application-rejected
  AssertionError: the job run id equals an application id  (check line: assert run_id not in (owner, other))
  Expected: StartJobRun's jobRunId is distinct from every applicationId; GetJobRun/CancelJobRun under the other application still answer ResourceNotFoundException 'Job Run with given ID doesn't exist'.

The generated application ids (0000000000000001 ...), job-run ids and timestamps in the above are per-run values and are not part of the requirement; the HTTP status (400), the error code (ValidationException) and the fixed text of each message are.

## Steps to Reproduce
1. Boot the emulator from this checkout and point botocore at it.
2. Causes 1-3: emr-serverless CreateApplication(type='SPARK'/'HIVE', a valid releaseLabel, clientToken=...); poll GetApplication until application.state == 'CREATED'; DeleteApplication; poll until application.state == 'TERMINATED'.
3. Cause 1: StartJobRun(applicationId, clientToken, executionRoleArn, jobDriver={'sparkSubmit': {'entryPoint': 's3://<bucket>/wait.py'}}). Observe HTTP 400 ValidationException 'Application <id> is in TERMINATED state and cannot run jobs'; expected 'Job run cannot be started as Application is in TERMINATED state'.
4. Cause 2: StartSession(applicationId, clientToken, executionRoleArn) on the same TERMINATED application. Observe 'Application <id> is in TERMINATED state and cannot run sessions'; expected 'Session cannot be started as Application is in TERMINATED state'.
5. Cause 3: UpdateApplication(applicationId, maximumCapacity={'cpu': ..., 'memory': ...}) on the TERMINATED application. Observe 'Application is in TERMINATED state; an application has to be in CREATED or STOPPED state in order to be updated'; expected 'Application <applicationId> must be in one of the statuses to be updated: [STOPPED, CREATED]. Current status: TERMINATED' (status list in either order).
6. Cause 4: CreateApplication twice (two applications, both CREATED), then StartJobRun on the first one. Compare the returned jobRunId with both applicationIds: observe it equals one of them. Expected: the run id is drawn from an id space disjoint from application ids, and GetJobRun/CancelJobRun for that run under the OTHER application answer ResourceNotFoundException 'Job Run with given ID doesn't exist'.
