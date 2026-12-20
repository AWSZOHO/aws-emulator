Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.compute-environment-tags-over-fifty-rejected
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch.compute-environment-tags-over-fifty-rejected|run#20|AssertionError|assert code == "ClientException", f"51 tags answered {code!r}, expected ClientException"
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: 6a063213873bec9c5bb5d1d4ed680c66ea5f48a7

# batch: CreateComputeEnvironment refuses a 51-entry tags map with BadRequestException instead of Batch's ClientException and message

> _Note: this issue was identified against the code base at commit `6a063213873bec9c5bb5d1d4ed680c66ea5f48a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComputeEnvironment

## Description
Cause 1 of 1: the over-the-limit `tags` map on CreateComputeEnvironment is refused under the wrong error type (and therefore the wrong error shape and message).

AWS: Smithy (services/service-com-amazonaws-batch-awsbatchv20160810) models CreateComputeEnvironmentRequest.tags as TagrisTagsMap with @length {min: 1, max: 50}, and binds exactly two errors to the operation: ClientException (errorKind client, httpError 400) and ServerException (500). There is no BadRequestException anywhere on Batch's error surface. A tags map holding 51 entries is therefore refused as `ClientException`, HTTP 400, whose Message is Batch's own envelope sentence: the fixed text `Error executing request, Exception : Number of tags exceeds 50., RequestId: ` followed by the request id of that very response (the only variable part of the message — the limit `50` is the modelled @length max, the rest is fixed text). The refusal creates nothing: DescribeComputeEnvironments for the requested name returns an empty list.

Emulator: the call IS refused, but with error code `BadRequestException` — a code the Batch model does not define — so the message and status that travel with it cannot be Batch's. Replay detail: `AssertionError: 51 tags answered 'BadRequestException', expected ClientException`.

Why: a client that catches Batch's modelled ClientException (botocore's `batch.exceptions.ClientException`, or a `Code == "ClientException"` branch) does not catch BadRequestException at all — the refusal escapes as a generic/unmodelled ClientError and tag-limit handling (trim-and-retry, or surfacing the limit to the user) never runs. The limit is also invisible: the emulator's envelope does not carry Batch's `Number of tags exceeds 50.` sentence, so nothing tells the caller which constraint was violated.

Fix: the CreateComputeEnvironment handler's input validation and the error-mapping it raises through — the tags-map length check must raise Batch's ClientException (400) carrying the `Error executing request, Exception : Number of tags exceeds 50., RequestId: <request id>` message, not the generic BadRequestException the shared validation layer emits. The accept side of the same boundary (exactly 50 entries) must still create the environment and read the 50 entries back through both DescribeComputeEnvironments.tags and ListTagsForResource.

Traces: behavioral check batch.compute-environment-tags-over-fifty-rejected.

## Evidence
Expected (AWS / Smithy): CreateComputeEnvironment with 51 tag entries -> HTTP 400, Error.Code == "ClientException", Error.Message == "Error executing request, Exception : Number of tags exceeds 50., RequestId: <that response's request id>"; no compute environment left behind.
Actual (emulator): the call is refused with Error.Code == "BadRequestException" (not a modelled Batch error), so the assertion `code == "ClientException"` fails: `AssertionError: 51 tags answered 'BadRequestException', expected ClientException` (check_batch_compute_environment_tags_over_fifty_rejected.py line 125). The message assertion on the fixed text `Error executing request, Exception : Number of tags exceeds 50., RequestId: ...` is never reached.
Model citation: CreateComputeEnvironment.tags -> TagrisTagsMap @length min 1 max 50; errors: ClientException (400), ServerException (500) — no BadRequestException.

## Steps to Reproduce
1. Create a VPC, subnet and security group (EC2) to supply Fargate compute resources.
2. Call batch.CreateComputeEnvironment(computeEnvironmentName=<name>, type="MANAGED", state="ENABLED", computeResources={type: FARGATE, maxvCpus: 1, subnets: [<subnet>], securityGroupIds: [<sg>]}, tags=<map with 51 entries>).
3. Observe the refusal: the emulator answers Error.Code "BadRequestException"; AWS answers ClientException / 400 with message "Error executing request, Exception : Number of tags exceeds 50., RequestId: <request id>".
4. Repeat with exactly 50 entries: the create must succeed and all 50 entries must read back via DescribeComputeEnvironments and ListTagsForResource.
