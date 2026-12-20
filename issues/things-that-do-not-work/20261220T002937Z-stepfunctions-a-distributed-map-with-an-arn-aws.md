Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.distributed-map-item-reader-input-file-over-10gb-rejected
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.distributed-map-item-reader-input-file-over-10gb-rejected|_run_to_terminal#12|Timeout|time.sleep(3.0)
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: d5cc7b2d092eb4b58cf48fa0b659dc2e39efc931

# stepfunctions: a DISTRIBUTED Map with an arn:aws:states:::s3:getObject CSV ItemReader never reaches a terminal status, so the 10 GB ItemReader input-file quota (States.ItemReaderFailed) is never enforced

> _Note: this issue was identified against the code base at commit `d5cc7b2d092eb4b58cf48fa0b659dc2e39efc931`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
One net-new root cause behind 1 failing check.

Cause 1 of 1: an execution of a STANDARD state machine whose single state is a Map with ProcessorConfig.Mode=DISTRIBUTED / ExecutionType=EXPRESS and an ItemReader of arn:aws:states:::s3:getObject (ReaderConfig InputType=CSV, CSVHeaderLocation=GIVEN, CSVHeaders) makes no observable terminal progress, so neither the in-quota positive control nor the over-quota rejection is ever reached. Failing check: stepfunctions.distributed-map-item-reader-input-file-over-10gb-rejected.

AWS: a Distributed Map whose ItemReader names a small CSV object reads every data row, runs one child execution per row, and the parent execution ends SUCCEEDED; DescribeMapRun for the run's single Map Run then reports itemCounts.total == itemCounts.succeeded == the number of data rows and itemCounts.failed == 0. Smithy (com-amazonaws-sfn-awsstepfunctions): DescribeMapRun -> {mapRunArn, executionArn, status: MapRunStatus, startDate, maxConcurrency, toleratedFailurePercentage, toleratedFailureCount, itemCounts: MapRunItemCounts, executionCounts} with all of those required; DescribeExecution -> {status: ExecutionStatus (required), error: SensitiveError (max 256), cause: SensitiveCause (max 32768)}. When the SAME machine is pointed at an S3 object past the documented 10 GB 'Maximum input file size for ItemReader' quota (https://docs.aws.amazon.com/step-functions/latest/dg/service-quotas.html), AWS refuses to read it: DescribeExecution reports status='FAILED' with error='States.ItemReaderFailed' — that ASL error name is the fixed, required text; the accompanying cause is prose naming the reader and the source, whose bucket and key are values taken from the request, never part of the template — and DescribeMapRun reports itemCounts total=succeeded=failed=0 because no item was ever read. The ItemReader/ReaderConfig ASL members themselves are recorded behavior only (they are not Smithy-modelled); the quota and the States.ItemReaderFailed name are AWS-documented.

Emulator: nothing terminal is ever returned. The replay verdict is '[mismatch] stepfunctions.distributed-map-item-reader-input-file-over-10gb-rejected — Error: Check timed out after 60.0s': the DescribeExecution poll loop never observes any of SUCCEEDED/FAILED/TIMED_OUT/ABORTED, so no status, no error code and no cause is produced, and ListMapRuns/DescribeMapRun are never answered for the run. The emulator serves every call in this scenario (S3, IAM, STS and Step Functions are all answering — the sweep passes 992/1047 stepfunctions checks), so the stall is the emulator's, not the runner's.

Related-but-not-covering: open issue 20261118T223438Z-stepfunctions-a-distributed-map-with-an-s3-csv.md describes the same family of non-settling Distributed Map runs, but the replay did not mark this check as owned by it — its recorded replay key pins the timeout to a different frame (_put_giant_object, the UploadPartCopy fan-out) than the one this sweep reproduced, so it does not carry this failure's key. Open issue 20261217T075200Z-stepfunctions-8-causes-in-map-distributed-map-retried.md covers retried Map Runs and tolerated-failure validation, not the ItemReader input-file quota.

Why: a client relying on AWS's behavior cannot use a Distributed Map over an S3 ItemReader at all against the emulator. DescribeExecution never leaves its non-terminal status, so any poll loop waiting for a terminal ExecutionStatus hangs until its own deadline; DescribeMapRun's required itemCounts are never observable; and the 10 GB input-file guard rail is invisible, so code that expects error='States.ItemReaderFailed' with all-zero itemCounts for an oversized source instead sees a run that appears to still be working, and an operator would conclude an oversized source was accepted.

Fix: the sfn service crate's Map-state handler and its map-run state — drive a DISTRIBUTED Map Run whose ItemReader is arn:aws:states:::s3:getObject to a terminal state (reading the CSV per CSVHeaderLocation=GIVEN/CSVHeaders and recording itemCounts/executionCounts), and add the ItemReader input-file-size check that fails the execution with error States.ItemReaderFailed and itemCounts all zero when the named object exceeds the 10 GB quota, instead of leaving the execution non-terminal.

Traces: stepfunctions.distributed-map-item-reader-input-file-over-10gb-rejected.

## Evidence
Expected (AWS):
(1) positive control — a 3-data-row CSV read by the ItemReader: DescribeExecution status='SUCCEEDED'; ListMapRuns returns exactly one Map Run; DescribeMapRun itemCounts (total, succeeded, failed) == (3, 3, 0).
(2) the one changed input — the same state machine over an S3 object larger than 10 GB: DescribeExecution status='FAILED', error='States.ItemReaderFailed' (fixed ASL error name), cause prose naming the reader with the request's bucket/key substituted; DescribeMapRun itemCounts (total, succeeded, failed) == (0, 0, 0).

Actual (emulator): no terminal response of any kind. Replay verdict for stepfunctions.distributed-map-item-reader-input-file-over-10gb-rejected is '[mismatch] ... Error: Check timed out after 60.0s'. The execution reaches none of SUCCEEDED/FAILED/TIMED_OUT/ABORTED inside the budget, so status, error code and cause are all unobservable, and DescribeMapRun is never reached.

Note on values: the bucket name, object keys (control.csv/giant.csv), role name, state-machine name, execution name and the exact assembled byte count are per-run values and are not part of the requirement. The requirements are the terminal ExecutionStatus values, the error code 'States.ItemReaderFailed', and the all-zero itemCounts for the quota-rejected run.

## Steps to Reproduce
1. CreateBucket; PutObject a 3-row CSV (control.csv) and assemble a second object (giant.csv) larger than 10 GB — PutObject one 5 MiB CSV chunk, then CreateMultipartUpload + ~2200 UploadPartCopy of that chunk + CompleteMultipartUpload; HeadObject to confirm ContentLength > 10 GiB.
2. CreateRole trusted by states.amazonaws.com with s3:GetObject on the bucket and states:StartExecution/DescribeExecution/StopExecution.
3. CreateStateMachine (type=STANDARD) with one state: {"Type":"Map","MaxConcurrency":4,"ItemReader":{"Resource":"arn:aws:states:::s3:getObject","ReaderConfig":{"InputType":"CSV","CSVHeaderLocation":"GIVEN","CSVHeaders":["a","b","c","d"]},"Parameters":{"Bucket.$":"$.bucket","Key.$":"$.key"}},"ItemProcessor":{"ProcessorConfig":{"Mode":"DISTRIBUTED","ExecutionType":"EXPRESS"},"StartAt":"P","States":{"P":{"Type":"Pass","End":true}}},"End":true}.
4. StartExecution with input {"bucket":<bucket>,"key":"control.csv"} and poll DescribeExecution. Expected: SUCCEEDED, then ListMapRuns returns one Map Run and DescribeMapRun reports itemCounts (3,3,0). Observed: the execution never becomes terminal.
5. StartExecution with input {"bucket":<bucket>,"key":"giant.csv"} and poll DescribeExecution. Expected: FAILED with error='States.ItemReaderFailed' and DescribeMapRun itemCounts (0,0,0). Observed: the execution never becomes terminal; the check is killed at the 60 s replay budget.
