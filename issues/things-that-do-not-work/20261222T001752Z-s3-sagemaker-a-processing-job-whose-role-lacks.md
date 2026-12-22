Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative
Issue-Key: s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative|_create_processing_job_with_retry#11|Timeout|time.sleep(5)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sagemaker#SageMaker
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# s3__sagemaker: a processing job whose role lacks s3:ListBucket never reaches a terminal ProcessingJobStatus, so the permission-boundary negative reaches no verdict

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProcessingJob

## Description
Cause 1 of 1: the SageMaker processing-job permission-boundary scenario is killed at the 60s replay budget — the accepted job never reaches a terminal status, so the expected S3-list denial is never observable.

AWS: Smithy (com.amazonaws.sagemaker) — ProcessingJobStatus is an enum over InProgress, Completed, Failed, Stopping, Stopped, so every accepted CreateProcessingJob walks to a terminal value that DescribeProcessingJob reports. A job whose execution role cannot s3:ListBucket the input location ends Failed with a FailureReason naming the S3 access failure, and writes no output objects to its S3 output location.

Emulator: "Check timed out after 60.0s" — DescribeProcessingJob never leaves its non-terminal state inside the budget, so neither the Failed status, nor its FailureReason, nor the absence of output objects is ever graded.

Why: a client that submits a processing job and polls DescribeProcessingJob for a terminal ProcessingJobStatus hangs forever instead of learning that its role is missing an S3 permission; the failure that AWS surfaces promptly is indistinguishable from a job still running.

Fix: the SageMaker CreateProcessingJob handler and the processing-job state machine that must evaluate the execution role's S3 access and carry the job to Failed with a FailureReason (service-com-amazonaws-sagemaker-sagemaker).

Traces: s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative (verdict: mismatch, "Check timed out after 60.0s"). Open issue 20261024T160943Z-sagemaker-runs-no-job-work-processing-pipeline-step.md describes processing executions never running, but it does not carry this check's replay key and is not gated by it.

## Evidence
Expected (AWS): the accepted processing job reaches ProcessingJobStatus=Failed with a FailureReason naming the denied S3 access for the input location, and no objects are written to the output prefix.
Actual (emulator): "Check timed out after 60.0s" — the job never reaches any terminal ProcessingJobStatus inside the replay budget, so no FailureReason and no output-absence assertion is ever evaluated.

## Steps to Reproduce
1. Create an input and an output bucket and upload the processing input object.
2. Create a SageMaker execution role that trusts sagemaker.amazonaws.com but has no s3:ListBucket on the input bucket.
3. Call CreateProcessingJob with that role, the sklearn processing image for the region, the input S3Uri and an S3 output location.
4. Poll DescribeProcessingJob: on AWS it reaches Failed with an S3-access FailureReason; on the emulator it never reaches a terminal ProcessingJobStatus and the check is killed at 60s.
