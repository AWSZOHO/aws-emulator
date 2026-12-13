Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative
Issue-Key: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative|_poll_for_objects#25|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sagemaker#SageMaker com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Commit: 40fe90adf792742b13cc49928526afc48e5597b6

# s3__sagemaker: the DataCaptureConfig permission boundary reaches no verdict — an endpoint whose execution role lacks s3:PutObject on the capture destination produces no answer at all

> _Note: this issue was identified against the code base at commit `40fe90adf792742b13cc49928526afc48e5597b6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEndpoint

## Description
One root cause, under the suite's `### s3__sagemaker` heading. The failing check carries neither an ALREADY FILED nor an OWNED by marker in this replay report.

Cause 1 of 1: the SageMaker real-time inference endpoint lifecycle with data capture enabled never reaches a terminal, gradeable state, so the capture permission boundary is never observable. Failing check: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative.

AWS: Smithy (com.amazonaws.sagemaker#SageMaker) models DataCaptureConfig with required InitialSamplingPercentage (@range 0..100), required DestinationS3Uri (@length 0..512, @pattern ^(https|s3)://([^/])/?(.*)$) and required CaptureOptions (@length 1..32), plus optional EnableCapture (documented "defaults to enabled") and KmsKeyId; EndpointStatus is an enum whose terminal values here are `InService` and `Failed`. AWS's recorded behavior for this scenario: capture is a best-effort side channel, so an endpoint config carrying DataCaptureConfig comes up `InService` whether or not the execution role can write to DestinationS3Uri; sagemaker-runtime InvokeEndpoint answers HTTP 200 for every request either way; and capture objects appear under the DestinationS3Uri prefix only for the endpoint whose execution role holds s3:PutObject on that prefix — the endpoint whose role holds no grant on the capture bucket writes none, while hosting and inference are unaffected. There is no error code or message in this class on AWS: the divergence is in state transitions and in which objects are written.

Emulator: no answer at all on this path. The replay records only `Error: Check timed out after 60.0s` — no DescribeEndpoint status, no InvokeEndpoint status and no listing of the capture prefix was produced. The check's own waits are generous (DescribeEndpoint polled to a terminal status for up to 900 s, capture-object polling up to 240 s, and the absence window is calibrated off the positive control's own measured latency), so nothing in the check pins a short deadline; the emulator simply produced nothing gradeable before the suite's budget expired. The two sibling endpoints (one role with s3:PutObject on the capture prefix, one with no grant on the capture bucket) therefore never reach `InService` or `Failed`, and no capture object — present or absent — can be attributed.

Why: a client cannot tell whether a mis-scoped execution role silently disables Model Monitor capture or breaks hosting outright. On AWS, hosting and inference stay healthy and only the capture objects go missing, which is exactly the failure mode operators must detect; against the emulator the endpoint never becomes serviceable at all, so monitoring set-up, capture-gap alarms and least-privilege reviews built on this behavior all reach the wrong conclusion.

Fix: the CreateEndpoint handler and the endpoint state machine that must drive EndpointStatus to a terminal `InService` (independently of any capture-destination grant), the DataCaptureConfig capture-writer that must attempt the PutObject under the endpoint's execution role and skip the write when it is denied, and the sagemaker-runtime InvokeEndpoint path that must answer 200 regardless of capture outcome.

Traces: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative. A sibling open issue describes the same no-verdict shape for a different SageMaker permission boundary and does not cover this check: 20261213T135053Z-s3-sagemaker-createprocessingjob-with-an-execution-role-lacking.md.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 3097/3434 passed (90.2%); 276 mismatched, 61 errored. Listed under `### s3__sagemaker`, unmarked.

[mismatch] s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative
  Error: Check timed out after 60.0s

Expected (as the check grades it): both endpoints reach EndpointStatus 'InService' (the assertion message states the requirement outright — "capture permission should not affect hosting"); three InvokeEndpoint calls against the no-grant endpoint each answer HTTPStatusCode 200; the positive-control prefix under the capture bucket lists at least one capture object; the no-grant prefix lists none within a window of max(60 s, 3x the positive control's own measured delivery latency).
Actual: no endpoint status, no invoke status and no listing were produced inside the budget — the divergence is the absence of any answer. Bucket, role, model, endpoint-config and endpoint names are per-run values and are not requirements; the graded parts are the terminal 'InService' status for both endpoints, the HTTP 200 on inference, the presence of capture objects under the granted prefix and their absence under the ungranted one.

## Steps to Reproduce
1. CreateBucket an artifact bucket and a capture bucket; PutObject a model tarball under 'model/xgboost-model.tar.gz' in the artifact bucket.
2. iam CreateRole twice with a trust policy for sagemaker.amazonaws.com, then PutRolePolicy: role A gets s3:GetObject on the model artifact plus logs:* ; role B gets the same plus s3:PutObject on arn:aws:s3:::<capture-bucket>/capture/* .
3. For each role, sagemaker CreateModel (PrimaryContainer.Image = the region's built-in XGBoost image, ModelDataUrl = the artifact), then CreateEndpointConfig with ProductionVariants (ml.m5.large, InitialInstanceCount 1) and DataCaptureConfig {EnableCapture: true, InitialSamplingPercentage: 100, DestinationS3Uri: s3://<capture-bucket>/capture/<label>, CaptureOptions: [Input, Output]}, then CreateEndpoint.
4. Poll DescribeEndpoint until EndpointStatus is 'InService' or 'Failed': both endpoints must reach 'InService'.
5. sagemaker-runtime InvokeEndpoint three times against each endpoint with ContentType text/csv: every call must answer HTTP 200.
6. ListObjectsV2 under 'capture/withwrite/': capture objects must appear. ListObjectsV2 under 'capture/nowrite/': no object may appear within max(60 s, 3x the positive control's measured latency).
7. Re-replay: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative.
