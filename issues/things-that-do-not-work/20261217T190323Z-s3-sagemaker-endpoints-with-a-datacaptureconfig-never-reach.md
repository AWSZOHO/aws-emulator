Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative
Issue-Key: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative|_poll_for_objects#25|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sagemaker#SageMaker com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Commit: 5d6a6de3dd493d4e3b11015817ea1243ecf19ccc

# s3__sagemaker: endpoints with a DataCaptureConfig never reach a terminal EndpointStatus, so the capture-permission boundary is never graded

> _Note: this issue was identified against the code base at commit `5d6a6de3dd493d4e3b11015817ea1243ecf19ccc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEndpoint

## Description
One net-new root cause, grounded in the single failing behavioral check listed under `### s3__sagemaker`. (The suite did not mark this check OWNED or ALREADY FILED. The only related open issue, `20261213T135053Z-s3-sagemaker-createprocessingjob-with-an-execution-role-lacking.md`, is about CreateProcessingJob and does not cover CreateEndpoint or data capture; it is named here only so the two can be compared.)

Cause 1 of 1: an endpoint created from an endpoint config carrying a `DataCaptureConfig` never reaches a terminal `EndpointStatus`, so neither the hosting outcome nor the capture-write behaviour is observable.

AWS: Smithy: `SageMaker#EndpointStatus` enum = OutOfService | Creating | Updating | SystemUpdating | RollingBack | InService | Deleting | Failed | UpdateRollbackFailed; DescribeEndpoint's status leaves `Creating` and settles at `InService` (or `Failed`, with FailureReason set). AWS brings the endpoint up regardless of whether the execution role can write the DataCaptureConfig destination — capture permissions do not gate hosting — so an endpoint whose role lacks s3:PutObject on the capture prefix still reaches InService and still answers InvokeEndpoint with HTTP 200, while writing no capture objects; the sibling endpoint whose role does hold s3:PutObject on the capture prefix writes capture objects under `<DestinationS3Uri>` for the same invocations.

Emulator: the check's process is killed by the harness: `Error: Check timed out after 60.0s`. The scenario's blocking step is polling DescribeEndpoint for InService/Failed on the two endpoints, so the emulator does not drive either endpoint out of its non-terminal status inside the budget; InvokeEndpoint is never called and neither the presence of capture objects under the granted prefix nor their absence under the ungranted prefix is ever read back. Nothing here is a runner fault: no tool is missing and no value only a live account produces is asserted.

Why: a client that calls CreateEndpoint and waits (`wait endpoint-in-service`, the SageMaker SDK waiter, the console) blocks forever and can never invoke the endpoint. The entire data-capture contract is unobservable: an operator cannot confirm that capture is being written when the role grants it, nor that a missing s3:PutObject silently suppresses capture while inference keeps answering 200 — the exact signal that distinguishes a permissions gap from a broken model.

Fix: the SageMaker endpoint lifecycle state in the sagemaker service crate (`services/service-com-amazonaws-sagemaker-sagemaker`) — CreateEndpoint must progress the endpoint from Creating to a terminal InService (or Failed with a FailureReason) — together with the DataCaptureConfig delivery path that writes capture objects to DestinationS3Uri under the execution role's S3 authorization.

Traces: failing check `s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative` (verdict: mismatch; detail: the check timed out at 60.0s).

## Evidence
Expected: DescribeEndpoint on both endpoints leaves `Creating` and reports `InService` (Smithy: SageMaker#EndpointStatus); InvokeEndpoint on the endpoint whose execution role lacks s3:PutObject on the capture prefix answers HTTP 200 and writes no objects under `<DestinationS3Uri>`; the sibling endpoint whose role holds s3:PutObject on the capture prefix writes capture objects under its DestinationS3Uri for the same invocations.

Actual: none of these are reached. The suite reports, verbatim: `Error: Check timed out after 60.0s`. Neither endpoint reaches a terminal EndpointStatus, so no inference is sent and no capture object (present or absent) is ever listed.

## Steps to Reproduce
1. Create two IAM execution roles trusting sagemaker.amazonaws.com: one granted only s3:GetObject on the model artifact, the other additionally granted s3:PutObject on the capture prefix.
2. CreateModel for each role, then CreateEndpointConfig for each with DataCaptureConfig {EnableCapture: true, InitialSamplingPercentage: 100, DestinationS3Uri: s3://<capture bucket>/<prefix>/<label>, CaptureOptions: [Input, Output]}.
3. CreateEndpoint for each config and poll DescribeEndpoint for InService or Failed.
4. Observe neither endpoint settles; the behavioral check s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative is killed at its 60s budget before any InvokeEndpoint call or capture-object listing.
