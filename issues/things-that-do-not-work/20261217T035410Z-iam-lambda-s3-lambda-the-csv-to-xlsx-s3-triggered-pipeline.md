Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle
Issue-Key: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle|_watch_absent#9|Timeout|return found
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# lambda: the CSV-to-XLSX S3-triggered pipeline never completes within the check budget

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: the end-to-end CSV-to-XLSX pipeline — a bucket notification invoking a Lambda whose execution role reads the CSV and writes the converted workbook back to S3 — never completes within the replay budget.
AWS: recorded behavior only — uploading the CSV triggers the function, the function converts it and writes the XLSX object, and the converted object is readable from the output location; the whole lifecycle finishes well inside the budget.
Emulator: the check timed out after 60 seconds, so the converted object was never observed.
Why: a client that waits on the derived object after an upload waits indefinitely; the notification-to-invoke-to-write chain cannot be confirmed to work at all.
Fix: whichever link of the chain stalls — the S3 ObjectCreated notification delivery to Lambda, the function invocation, or the function's write back to S3.
Traces: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle. Note for the fixer: this is a timeout, not an asserted value — establish on re-replay which link never fires.

## Evidence
`Error: Check timed out after 60.0s`. Expected: the uploaded CSV producing a readable converted XLSX object at the function's output location within the budget.

## Steps to Reproduce
1. Create a bucket, an execution role, and a function that converts a CSV object to XLSX and writes it back.
2. PutBucketNotificationConfiguration with an s3:ObjectCreated:* -> Lambda target.
3. Upload the CSV and poll the output prefix for the converted object.
