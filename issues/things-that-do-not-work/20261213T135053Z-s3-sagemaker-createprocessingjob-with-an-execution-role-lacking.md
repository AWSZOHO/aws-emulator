Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative
Issue-Key: s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative|_create_processing_job_with_retry#11|Timeout|time.sleep(5)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sagemaker#SageMaker
Issue-Commit: 26d8f306ef15a8a490d5047bf973c0f8ebf5657a

# s3__sagemaker: CreateProcessingJob with an execution role lacking s3:ListBucket on its S3Prefix input bucket reaches no verdict — the permission-boundary check times out with no refusal and no terminal job

> _Note: this issue was identified against the code base at commit `26d8f306ef15a8a490d5047bf973c0f8ebf5657a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProcessingJob

## Description
Cause 1 of 1: SageMaker's synchronous input-enumeration check at CreateProcessingJob is not served, so neither the documented refusal for a role without s3:ListBucket nor the positive control's completed job is observable.

AWS: SageMaker enumerates an S3Input whose S3DataType is S3Prefix with the execution role at CreateProcessingJob time, so a role that holds s3:GetObject on `<input-bucket>/*` but NOT s3:ListBucket on `arn:aws:s3:::<input-bucket>` makes the control-plane call itself fail. CreateProcessingJob answers HTTP 400 with error code ValidationException and the message:
  No S3 objects found under S3 URL "s3://<input-bucket>/input/" given in input data source. Please ensure that the bucket exists in the selected region (<region>), that objects exist under that S3 prefix, and that the role "<role-arn>" has "s3:ListBucket" permissions on bucket "<input-bucket>". Error message from S3: User: arn:aws:sts::<account>:assumed-role/<role-name>/AnalyticsValidation is not authorized to perform: s3:ListBucket on resource: "arn:aws:s3:::<input-bucket>" because no identity-based policy allows the s3:ListBucket action
Fixed text of that message: everything outside the angle-bracketed slots, including the literal session name `AnalyticsValidation` and the two sentences "Please ensure that the bucket exists in the selected region (...), that objects exist under that S3 prefix, and that the role ... has \"s3:ListBucket\" permissions on bucket ..." and "Error message from S3: ...". Variable parts taken from the request and state: the S3 URL (the request's ProcessingInputs[].S3Input.S3Uri), the region, the RoleArn and its bare role name, the account id, and the input bucket name. The otherwise-identical positive-control role that DOES hold s3:ListBucket is accepted, its job reaches ProcessingJobStatus "Completed", and the container's copy lands the input bytes at `s3://<output-bucket>/output/data.txt`; the refused negative job leaves its output prefix empty. Beyond the error code and this message, recorded behavior only.

Emulator: the check reaches no verdict at all — `Error: Check timed out after 60.0s`. No ValidationException was observed and no assertion fired: had CreateProcessingJob simply been ACCEPTED for the negative role, the check would have failed immediately on its `CreateProcessingJob accepted a role that cannot s3:ListBucket its input prefix` assertion instead of hanging. The only blocking waits reachable before that assertion are (a) the create-with-retry window, which re-sends CreateProcessingJob every 5 s for up to 90 s while the service keeps answering ValidationException containing "is not authorized" or "Could not assume role", and (b) the terminal-state wait on the positive-control job. Hypothesis: the emulator keeps answering CreateProcessingJob with a retryable "Could not assume role"/"is not authorized" ValidationException for the sagemaker.amazonaws.com-trusting execution role, or accepts the job and never drives it to a terminal ProcessingJobStatus — the latter matching open issue 20261024T160943Z-sagemaker-runs-no-job-work-processing-pipeline-step.md (processing/pipeline-step/HPO/AutoML executions never execute). That issue does not carry this check's replay key, and neither does 20261103T082051Z-s3-sagemaker-createtrainingjob-with-a-role-that-does.md (the training-job role-trust analogue) or 20261211T190634Z-s3-sagemaker-the-endpoint-data-capture-permission-boundary--r2.md.

Why: a client that relies on SageMaker refusing a processing job whose execution role cannot enumerate its input prefix gets no refusal and no completed job — it hangs. The whole permission boundary is unobservable: an under-privileged role is neither rejected at create time with the message that tells an operator exactly which action to add, nor surfaced later as a Failed job, and the positive control never proves that a correctly privileged role actually moves the input bytes.

Fix: the SageMaker CreateProcessingJob handler — its execution-role assumption and its synchronous S3Prefix input enumeration/validation (which must emit the ValidationException above), plus the processing-job state machine that must carry an accepted job to Completed/Failed and write the declared outputs.

Traces: s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative.

## Evidence
Expected (AWS): CreateProcessingJob for the negative role is refused synchronously with ("ValidationException", 'No S3 objects found under S3 URL "s3://<input-bucket>/input/" given in input data source. Please ensure that the bucket exists in the selected region (<region>), that objects exist under that S3 prefix, and that the role "<role-arn>" has "s3:ListBucket" permissions on bucket "<input-bucket>". Error message from S3: User: arn:aws:sts::<account>:assumed-role/<role-name>/AnalyticsValidation is not authorized to perform: s3:ListBucket on resource: "arn:aws:s3:::<input-bucket>" because no identity-based policy allows the s3:ListBucket action'); the positive-control job reaches ProcessingJobStatus "Completed"; GetObject on <output-bucket>/output/data.txt returns the input bytes; ListObjectsV2 on the negative output bucket under prefix "output/" returns no Contents.

Actual (emulator): `Error: Check timed out after 60.0s` — the check never completed CreateProcessingJob handling. No ValidationException and no acceptance-assertion were reported, so the call neither returned the documented refusal nor returned an acceptance the check could assert on; it blocked in the create-retry/terminal-state wait path.

## Steps to Reproduce
1. Create four S3 buckets in the check's region (positive input/output, negative input/output) and PutObject `input/data.txt` into each input bucket.
2. Create two IAM roles trusting sagemaker.amazonaws.com. Positive role: s3:GetObject on <pos-input>/*, s3:ListBucket on <pos-input>, s3:PutObject on <pos-output>/*, s3:ListBucket on <pos-output>, plus the standard logs:* statement. Negative role: identical EXCEPT no s3:ListBucket on <neg-input>.
3. CreateProcessingJob with the positive role: AppSpecification.ImageUri = the region's sklearn processing image, ContainerEntrypoint ["/bin/sh","-c"], ContainerArguments ["cp /opt/ml/processing/input/data.txt /opt/ml/processing/output/data.txt"], ProcessingInputs with S3Input.S3Uri s3://<pos-input>/input/ and S3DataType S3Prefix, ProcessingOutputConfig with S3Output.S3Uri s3://<pos-output>/output/ and S3UploadMode EndOfJob, ClusterConfig ml.m5.large x1 / 5 GiB. Observe whether the call is accepted promptly.
4. CreateProcessingJob with the negative role and the negative buckets, same shape. Expect an immediate HTTP 400 ValidationException with the "No S3 objects found under S3 URL ... s3:ListBucket ..." message; observe instead that the call neither refuses with that message nor returns an acceptance within the client's budget.
5. DescribeProcessingJob on the positive job until a terminal ProcessingJobStatus and assert "Completed"; GetObject <pos-output>/output/data.txt and assert the input bytes.
6. ListObjectsV2 on <neg-output> under prefix "output/" and assert it is empty.
