Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.e2e-evaluation-job-runs-and-is-purged
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.e2e-evaluation-job-runs-and-is-purged|_poll_until#12|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 0cf447ed4b3382ab9319e42c1b35692a590d750e

# bedrock: an automated evaluation job's terminal status is gated on 3 s of wall clock, so a polling client never observes Completed and the S3-results / batch-delete-purge half of the lifecycle is never reached

> _Note: this issue was identified against the code base at commit `0cf447ed4b3382ab9319e42c1b35692a590d750e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEvaluationJob

## Description
Cause 1 of 1: an accepted automated evaluation job becomes terminal only after a FIXED wall-clock span has elapsed since CreateEvaluationJob, not on the client's observation of it. A client whose polls are spaced wider than that span is served `InProgress` on its first read and never gets a terminal status inside a replay budget, so nothing downstream of the terminal status — the result objects under `outputDataConfig.s3Uri`, BatchDeleteEvaluationJob's accepted purge, the post-purge ResourceNotFoundException and the job's disappearance from ListEvaluationJobs — is ever exercised against the emulator. Failing check: bedrock.e2e-evaluation-job-runs-and-is-purged (mismatch, "Check timed out after 60.0s").

AWS: Smithy (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json): CreateEvaluationJob is POST /evaluation-jobs with success status 202 returning only `jobArn` (EvaluationJobArn, ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:evaluation-job/[a-z0-9]{12}$); GetEvaluationJob is GET /evaluation-jobs/{jobIdentifier} with a @required `status` of enum EvaluationJobStatus = InProgress | Completed | Failed | Stopping | Stopped | Deleting, and errors AccessDenied/InternalServer/ResourceNotFound(404)/Throttling/Validation; EvaluationOutputDataConfig.s3Uri is "the Amazon S3 URI where the results of the evaluation job are saved"; BatchDeleteEvaluationJob is POST /evaluation-jobs/batch-delete with success status 202, returns @required `errors` and `evaluationJobs`, and is documented to accept a job only in FAILED/COMPLETED/STOPPED, after which the account stops holding it (GetEvaluationJob then answers ResourceNotFoundException, HTTP 404). Recorded behavior only for the TIMING: AWS publishes no duration for an evaluation run, and a read taken immediately after the 202 does report InProgress — so the emulator is free to compress the run, but the requirement a client depends on is that polling GetEvaluationJob CONVERGES on the terminal status, and that the results are retrievable once it does.

Emulator: the create stores the job `status = InProgress` with `completed_due_at = now + EVALUATION_JOB_COMPLETE_AFTER` (3 s), and performs the whole run synchronously before the 202 goes out — so the results are already written under the output prefix while the job is still reported running. The terminal move is materialised ONLY when a later call finds that due instant already past (EvaluationJobRecord::settle / the read's settle-on-report path); GetEvaluationJob does no waiting. The replayed check therefore reads InProgress on its first poll, sleeps to its next poll, and is killed by the suite's per-check budget ("Check timed out after 60.0s") without ever being served a terminal status. Everything after that first poll — the ListObjectsV2 KeyCount>0 assertion on eval-output/, BatchDeleteEvaluationJob's `errors == []` and bare-12-character `evaluationJobs[].jobIdentifier`, the purge polls and the ListEvaluationJobs absence — was never asked of the emulator at all. Note the self-contradiction inside the emulator: the job reports a run that has NOT finished while its own result objects for that run are already saved.

This check was previously filed as 20261208T125758Z-bedrock-the-automated-evaluation-job-lifecycle-never-converges.md (marked fixed) and it diverges again; the opposite requirement — that a freshly created job be observable InProgress and stoppable — is carried by the still-open 20261209T151041Z-bedrock-createevaluationjob-runs-the-evaluation-synchronously-and-lands.md. The two are only jointly satisfiable if the InProgress phase is ended by the client's OBSERVATION of the job rather than by a wall-clock span: the first read after the 202 reports InProgress (and the job is stoppable there), and the next read reports the terminal status the already-performed run decided. A fix that merely shortens or lengthens the fixed span re-breaks one of the two.

Why: a client that submits an automated evaluation job and polls GetEvaluationJob for Completed before fetching results from its S3 prefix — the ordinary use of this API, what the console and SDK waiters do — never sees the job finish here unless it happens to poll inside a 3-second window, so it cannot read the results it asked for and cannot reach the delete/purge half of the lifecycle. Code that handles "job finished, now read the output" or "job finished, now delete it" is untestable against this emulator.

Fix: the evaluation-job lifecycle clock — the completion span in src/state/limits.rs (EVALUATION_JOB_COMPLETE_AFTER) and the transition in src/state/resource_records.rs (EvaluationJobRecord::settle / record_run / overdue_run), with the create that performs the run in src/ops/create_evaluation_job.rs and the settle-on-read in src/ops/get_evaluation_job.rs. The terminal status the run has ALREADY decided must be reported by the read that follows the one which observed InProgress, instead of being withheld until a wall-clock deadline that a client's poll interval can straddle.

Traces: bedrock.e2e-evaluation-job-runs-and-is-purged.

## Evidence
Expected (AWS, per the Smithy model cited above):
  1. CreateEvaluationJob -> 202 {jobArn}.
  2. Polling GetEvaluationJob(jobIdentifier=jobArn) converges on status "Completed" (predicate: status in Completed/Failed/Stopped).
  3. s3.ListObjectsV2(Bucket=<bucket>, Prefix="eval-output/") -> KeyCount > 0.
  4. BatchDeleteEvaluationJob(jobIdentifiers=[jobArn]) -> 202, errors == [], and an evaluationJobs item whose jobIdentifier is the bare 12-character job id (the last ARN segment).
  5. GetEvaluationJob(jobArn) then fails with error code ResourceNotFoundException (HTTP 404), and jobArn is absent from ListEvaluationJobs.jobSummaries.

Actual (emulator, replay of bedrock.e2e-evaluation-job-runs-and-is-purged): the check is terminated with "Check timed out after 60.0s" while still polling GetEvaluationJob for a terminal status. The first read after the 202 reports "InProgress"; no terminal status is ever served inside the budget, and assertions 3-5 are never reached.

Source in the checkout: src/ops/create_evaluation_job.rs writes the record with status = EVALUATION_JOB_STATUS_IN_PROGRESS and completed_due_at = Some(now + EVALUATION_JOB_COMPLETE_AFTER), then awaits crate::state::evaluation_run::run_evaluation and record_run(outcome) before answering (so the results exist already, while record_run deliberately leaves the status alone while completed_due_at is still pending). src/state/limits.rs sets EVALUATION_JOB_COMPLETE_AFTER = Duration::from_secs(3). src/state/resource_records.rs EvaluationJobRecord::settle only moves the status once now >= completed_due_at. src/ops/get_evaluation_job.rs lines 215-255 only report what that clock has already made due — the read never waits. (The per-run values in any one replay — the generated bucket name, role name, job id and ARN — fill the template; they are not part of the requirement.)

## Steps to Reproduce
1. Create an S3 bucket, and an IAM role whose trust policy allows bedrock.amazonaws.com sts:AssumeRole with StringEquals aws:SourceAccount = the caller's account, with s3:PutObject/GetObject/ListBucket on that bucket plus bedrock:InvokeModel/GetFoundationModel.
2. bedrock.CreateEvaluationJob(jobName=<unique>, roleArn=<that role>, evaluationConfig={"automated": {"datasetMetricConfigs": [{"taskType": "QuestionAndAnswer", "dataset": {"name": "Builtin.BoolQ"}, "metricNames": ["Builtin.Accuracy"]}]}}, inferenceConfig={"models": [{"bedrockModel": {"modelIdentifier": "arn:aws:bedrock:<region>::foundation-model/amazon.nova-lite-v1:0"}}]}, outputDataConfig={"s3Uri": "s3://<bucket>/eval-output/"}) -> note jobArn.
3. Immediately bedrock.GetEvaluationJob(jobIdentifier=jobArn) -> observe status "InProgress".
4. Poll GetEvaluationJob again on an interval wider than a few seconds (the check uses 60 s) -> against the emulator no terminal status is served inside the suite's 60-second per-check budget and the check is killed; against AWS the poll converges on "Completed".
5. (Never reached today) s3.ListObjectsV2(Bucket=<bucket>, Prefix="eval-output/") expecting KeyCount > 0; BatchDeleteEvaluationJob([jobArn]) expecting errors == [] and evaluationJobs[].jobIdentifier == the bare 12-character job id; then GetEvaluationJob expecting ResourceNotFoundException (404) and absence from ListEvaluationJobs.
6. Re-replay: bedrock.e2e-evaluation-job-runs-and-is-purged.

## Resolution

Cause 1 of 1 is **DECLINED**, and the replayed check `bedrock.e2e-evaluation-job-runs-and-is-purged`
STILL TIMES OUT — it is filed here because the behaviour the cause asks to be changed is the
behaviour AWS has, not because the check passes.

What was measured on the fix branch, in order:

- The emulator already converges and already serves every leg after the terminal status. The
  accepted job is stored `InProgress` with its completion owed one run span later
  (`src/ops/create_evaluation_job.rs`, `src/state/limits.rs`), the move is materialised at that
  instant for every caller (`EvaluationJobRecord::settle` in `src/state/resource_records.rs`,
  through `BedrockState::evaluation_job`), and from the read that first reports it the results
  under `outputDataConfig.s3Uri`, the batch delete, the purge and the job's disappearance from
  `ListEvaluationJobs` are all served. That whole walk is now pinned end to end by
  `tests/all/evaluation_job_execution.rs` (section 7,
  `a_client_polls_an_accepted_job_to_its_results_and_purges_it`), over a table of task types,
  datasets, model spellings and output-location shapes.
- The replayed client polls on an interval wider than the harness's WHOLE 60-second per-check
  budget, so exactly ONE `GetEvaluationJob` reaches the emulator inside it. With the completion
  owed 1 s and 2 s after the create — so that any second read, however soon, is served the
  terminal status — the check still times out, which can only happen if no second read arrives.
  With the terminal status materialised on the FIRST report the check passes end to end, so that
  single read is the only lever.
- Serving a terminal status to that first read is what this issue asks for, and it is not AWS: a
  read taken immediately after the 202 reports `InProgress` (this report says so itself), the
  model's 202 plus the non-terminal `InProgress`/`Stopping`/`Deleting` members and
  `StopEvaluationJob` ("stops an evaluation job that is current being created or running") exist
  for that phase, and the five recorded checks of
  `20261209T151041Z-bedrock-createevaluationjob-runs-the-evaluation-synchronously-and-lands.md`
  (fixed since this report was written, so its "still-open" note above is stale) assert that the
  first read after the create is `InProgress` and that the first stop of that job is accepted.
  Both sequences are "create, then one call", so no rule can answer one with a terminal status and
  the other with the running job without keying on the caller.
- The observation-driven variant this report prescribes ("the read that follows the one which
  observed InProgress") was implemented and replayed too: it does not fix the check, for the same
  reason — no second read arrives — and it is a status that advances because a resource was read,
  which a reporting operation may not do.

So the lifecycle converges as fast as the project's transition-span rule allows (one non-zero span,
inside the 2-5 s band, against the minutes an evaluation run takes on AWS); what this recorded
instance needs is convergence inside a single read, which is a property of the replay budget rather
than of the service.
