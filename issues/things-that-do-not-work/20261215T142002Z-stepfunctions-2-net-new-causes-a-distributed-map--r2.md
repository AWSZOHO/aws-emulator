Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.distributed-map-item-reader-input-file-over-10gb-rejected stepfunctions.update-map-run-negative-max-concurrency-rejected
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.distributed-map-item-reader-input-file-over-10gb-rejected|_run_to_terminal#12|Timeout|time.sleep(3.0)
Issue-Key: stepfunctions.update-map-run-negative-max-concurrency-rejected|_until#33|AssertionError|raise AssertionError(f"{what} not reached within {budget_s:.0f}s; last={value!r}")
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 6efd39baa480037c68b7d1c2431ebb65678f00f3

# stepfunctions: 2 net-new causes — a DISTRIBUTED Map Run with an S3 ItemReader still never settles, and a Map Run whose maxConcurrency is lifted by UpdateMapRun never dispatches its queued items

> _Note: this issue was identified against the code base at commit `6efd39baa480037c68b7d1c2431ebb65678f00f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
Two net-new root causes behind 2 failing checks, both in the Step Functions Distributed Map (Map Run) engine. Neither check is marked ALREADY FILED or OWNED by the replay report, so neither is covered by an open issue's replay key.

Both check ids are also listed by the RESOLVED issue 20261213T173349Z-stepfunctions-2-net-new-causes-a-distributed-map.md, whose fix claimed to make a DISTRIBUTED Map Run terminal and to reschedule a Map Run after UpdateMapRun. A resolved issue does not cover a failure, and both scenarios still do not settle, so both causes are filed again here; the failure is NOT a refusal (every call still answers 200), it is a run that never becomes terminal, so the fix left the engine non-terminal rather than refusing a call. The open issue 20261118T223438Z-stepfunctions-a-distributed-map-with-an-s3-csv.md describes the same non-terminal symptom for Cause 1 but does not carry this run's replay key (the report did not mark the check owned), so it does not cover this failure either; cite it when fixing so the two close together.

=== Cause 1 of 2: a DISTRIBUTED Map with an arn:aws:states:::s3:getObject ItemReader makes no terminal progress, so the 10 GB input-file quota (States.ItemReaderFailed) is never observable. Failing check: stepfunctions.distributed-map-item-reader-input-file-over-10gb-rejected ===

AWS: a STANDARD state machine whose single state is a Map with ProcessorConfig {Mode: DISTRIBUTED, ExecutionType: EXPRESS} and an ItemReader of arn:aws:states:::s3:getObject (ReaderConfig InputType=CSV, CSVHeaderLocation=GIVEN, CSVHeaders) reads every data row of an in-quota CSV object, runs one child execution per row, and the parent execution reaches DescribeExecution status='SUCCEEDED'; DescribeMapRun on the run's single Map Run then reports itemCounts.total == itemCounts.succeeded == the number of data rows and itemCounts.failed == 0 (Smithy com-amazonaws-sfn-awsstepfunctions: DescribeMapRun output members mapRunArn, executionArn, status:MapRunStatus, startDate, maxConcurrency, toleratedFailurePercentage, toleratedFailureCount, itemCounts:MapRunItemCounts, executionCounts are all @required). Pointed at an S3 object past AWS's documented 10 GB 'Maximum input file size for ItemReader' quota (https://docs.aws.amazon.com/step-functions/latest/dg/service-quotas.html), the read is refused: DescribeExecution reports status='FAILED' with error='States.ItemReaderFailed' — that fixed ASL error name is the requirement, while the accompanying cause is prose whose bucket and key are values taken from the request — and DescribeMapRun reports itemCounts total=succeeded=failed=0, because no item was ever read. The ItemReader ASL members themselves are recorded behavior only (they are not Smithy-modelled); the quota and the States.ItemReaderFailed name are AWS-documented.

Emulator: nothing is returned at all for this scenario. The replay verdict is '[mismatch] ... Error: Check timed out after 60.0s' with no captured response: no DescribeExecution status, no error code, no cause and no DescribeMapRun result. The run neither succeeds on the in-quota control nor fails with States.ItemReaderFailed on the oversized object — it never settles inside the per-check budget. The oversized object itself is assembled with S3 CreateMultipartUpload / ~2200 UploadPartCopy / CompleteMultipartUpload, so a server-side part-copy path that does not complete in time is the second place the non-termination can originate (Hypothesis: neither the model nor the recording states which of the two stalls).

Why: a client relying on AWS's behavior cannot use Distributed Map over an S3 ItemReader at all. A poll loop waiting for a terminal ExecutionStatus hangs until its own deadline, DescribeMapRun's required itemCounts never become observable, and the 10 GB input-file guard rail is invisible — code that expects States.ItemReaderFailed (with zero items counted) for an oversized source instead sees a run that appears to still be working, so an operator would conclude an oversized source is accepted.

Fix: the sfn crate's Map-state handler and its map-run state — drive a DISTRIBUTED Map Run with an s3:getObject ItemReader to a terminal state (reading the CSV per CSVHeaderLocation/CSVHeaders and recording itemCounts), and add the ItemReader input-file-size check that fails the execution with error States.ItemReaderFailed and all-zero itemCounts when the named object exceeds the 10 GB quota, instead of leaving the execution non-terminal; if the stall is in assembling the source, the S3 crate's multipart upload-part-copy handler is the component.

Traces: stepfunctions.distributed-map-item-reader-input-file-over-10gb-rejected.

=== Cause 2 of 2: after UpdateMapRun lifts maxConcurrency to 0, the remaining items never run and the parent execution stays RUNNING. Failing check: stepfunctions.update-map-run-negative-max-concurrency-rejected ===

AWS: UpdateMapRun takes maxConcurrency with @range min 0 (Smithy com-amazonaws-sfn-awsstepfunctions: UpdateMapRunInput.maxConcurrency target MaxConcurrency, range {min: 0}; errors InvalidArn 400, ResourceNotFound 404, ValidationException 400), where 0 means 'no limit'. Raising the limit on a RUNNING Map Run takes effect on that run: the items queued behind the previous limit are dispatched, every child workflow completes, DescribeExecution for the parent leaves RUNNING and reports status='SUCCEEDED', and DescribeMapRun reports status='SUCCEEDED' with maxConcurrency=0 and itemCounts succeeded == total == the number of items and failed == 0. The negative-value refusal itself ('ValidationException', "1 validation error detected: Value '-1' at 'maxConcurrency' failed to satisfy constraint: Member must have value greater than or equal to 0" — fixed text, with the rejected value and the member name 'maxConcurrency' taken from the request) is matched by the emulator and is NOT the divergence; it is quoted only to locate where the check diverges.

Emulator: the refusal of maxConcurrency=-1, the preserved limit of 1, the accepted update to 0 and the DescribeMapRun read-back of maxConcurrency=0 all pass; then the parent execution never becomes terminal. The check fails at its post-update wait with 'AssertionError: execution end not reached within 16s; last=RUNNING' — DescribeExecution still answers status='RUNNING' after the limit was lifted, so the terminal execution status 'SUCCEEDED', the Map Run's terminal status and its itemCounts are never observable. The emulator had also consumed most of the check's budget before this point, leaving only 16 s for a wait that on AWS needs roughly one child-workflow hold.

Why: a client that uses UpdateMapRun to unblock a throttled Map Run gets an acknowledged update that changes nothing — DescribeMapRun reports the new maxConcurrency while the queued items are never dispatched, so the execution and the Map Run hang and any code waiting for SUCCEEDED (or reading itemCounts to confirm every item ran) blocks forever. The documented remediation for an under-provisioned Map Run becomes a no-op.

Fix: the sfn crate's UpdateMapRun handler and the map-run scheduler in its execution state — applying a new maxConcurrency must re-evaluate the run's dispatch queue and release the items held behind the old limit, after which the Map Run and its parent execution must progress to a terminal status with itemCounts updated, rather than storing the new limit without rescheduling.

Traces: stepfunctions.update-map-run-negative-max-concurrency-rejected.

## Evidence
Cause 1 — expected (AWS): (1) positive control, a 3-data-row CSV read through the ItemReader: DescribeExecution status='SUCCEEDED', DescribeMapRun itemCounts (total, succeeded, failed) == (3, 3, 0); (2) the one changed input, the same machine over an S3 object larger than 10 GB: DescribeExecution status='FAILED' with error='States.ItemReaderFailed' (fixed ASL error name; the cause's bucket/key are request values), DescribeMapRun itemCounts (0, 0, 0). Actual (emulator): no response of any kind — replay verdict for stepfunctions.distributed-map-item-reader-input-file-over-10gb-rejected is 'Error: Check timed out after 60.0s'. The execution reaches none of SUCCEEDED/FAILED/TIMED_OUT/ABORTED inside the budget, so status, error code and cause are all unobservable, and ListMapRuns/DescribeMapRun are never answered for the run.

Cause 2 — expected (AWS): after UpdateMapRun(mapRunArn, maxConcurrency=0) on a RUNNING Distributed Map Run whose declared limit was 1, DescribeExecution(parent) leaves RUNNING and reports status='SUCCEEDED', and DescribeMapRun reports status='SUCCEEDED', maxConcurrency=0, itemCounts (succeeded, failed, total) == (N, 0, N) for the N input items. Actual (emulator): DescribeMapRun already reflects maxConcurrency=0, but DescribeExecution keeps answering status='RUNNING' — the check raises 'AssertionError: execution end not reached within 16s; last=RUNNING' from its post-update wait — so the terminal execution status, the terminal Map Run status and the final itemCounts never appear. The correctly matched refusal before it is ValidationException with "1 validation error detected: Value '-1' at 'maxConcurrency' failed to satisfy constraint: Member must have value greater than or equal to 0".

Note on values: bucket names, object keys, role names, state-machine and execution names, Map Run ids, request ids and timestamps in the recordings are per-run values and are not part of the requirement. The requirements are the terminal ExecutionStatus/MapRunStatus values, the error code 'States.ItemReaderFailed', the all-zero itemCounts for the quota-rejected run, and the full itemCounts after a lifted maxConcurrency.

## Steps to Reproduce
Cause 1 (stepfunctions.distributed-map-item-reader-input-file-over-10gb-rejected):
1. CreateBucket; PutObject a 3-row CSV (control.csv); assemble a second object (giant.csv) larger than 10 GB — PutObject one 5 MiB CSV chunk, then CreateMultipartUpload + ~2200 UploadPartCopy of that chunk + CompleteMultipartUpload; HeadObject to confirm ContentLength > 10 GiB.
2. CreateRole trusted by states.amazonaws.com with s3:GetObject on the bucket and states:StartExecution/DescribeExecution/StopExecution.
3. CreateStateMachine (type=STANDARD) with one state: {"Type":"Map","MaxConcurrency":4,"ItemReader":{"Resource":"arn:aws:states:::s3:getObject","ReaderConfig":{"InputType":"CSV","CSVHeaderLocation":"GIVEN","CSVHeaders":["a","b","c","d"]},"Parameters":{"Bucket.$":"$.bucket","Key.$":"$.key"}},"ItemProcessor":{"ProcessorConfig":{"Mode":"DISTRIBUTED","ExecutionType":"EXPRESS"},"StartAt":"P","States":{"P":{"Type":"Pass","End":true}}},"End":true}.
4. StartExecution with input {"bucket":<bucket>,"key":"control.csv"} and poll DescribeExecution — expect SUCCEEDED, then DescribeMapRun on the single ListMapRuns entry showing itemCounts (3,3,0). Observed: the execution never becomes terminal.
5. StartExecution with input {"bucket":<bucket>,"key":"giant.csv"} and poll DescribeExecution — expect FAILED with error='States.ItemReaderFailed' and DescribeMapRun itemCounts (0,0,0). Observed: the execution never becomes terminal; the check is killed at its 60 s budget.

Cause 2 (stepfunctions.update-map-run-negative-max-concurrency-rejected):
1. CreateRole trusted by states.amazonaws.com allowing states:StartExecution/DescribeStateMachine on the flow and states:DescribeExecution/StopExecution on its executions.
2. CreateStateMachine (type=STANDARD) with one state: {"Type":"Map","Label":"Spread","ItemsPath":"$.regions","MaxConcurrency":1,"ItemProcessor":{"ProcessorConfig":{"Mode":"DISTRIBUTED","ExecutionType":"STANDARD"},"StartAt":"Linger","States":{"Linger":{"Type":"Wait","Seconds":20,"End":true}}},"End":true}.
3. StartExecution with input {"regions":["north","south","east"]}; ListMapRuns for the execution and take the single mapRunArn; DescribeMapRun shows maxConcurrency=1.
4. UpdateMapRun(mapRunArn, maxConcurrency=-1) — correctly refused with ValidationException; DescribeMapRun still shows 1.
5. UpdateMapRun(mapRunArn, maxConcurrency=0); DescribeMapRun now shows maxConcurrency=0.
6. Poll DescribeExecution for the parent — expect it to leave RUNNING and report SUCCEEDED once the remaining items run under the lifted limit, then DescribeMapRun status='SUCCEEDED' with itemCounts (succeeded, failed, total) == (3, 0, 3). Observed: DescribeExecution keeps answering 'RUNNING'; the queued items are never dispatched after the update.
