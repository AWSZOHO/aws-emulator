Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.update-connectivity-server-enforced
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.update-connectivity-server-enforced|run#4|AssertionError|assert err == _NOT_FOUND, f"expected {_NOT_FOUND!r}, got {err!r}"
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: d72ed8d43241da36dc1bb9b27cb9fd8c723795f1

# REOPENS: UpdateConnectivity on an absent cluster in the caller's own account answers AccessDeniedException (an error the operation does not even model) instead of 404 NotFoundException

> _Note: this issue was identified against the code base at commit `d72ed8d43241da36dc1bb9b27cb9fd8c723795f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateConnectivity

## Description
REOPENS 20261206T173328Z-kafka-msk-absent-resource-refusals-diverge-again-updateconnectivity-on.md: its fix left the call refused. The same operation on the same input is still refused with AccessDeniedException. This refusal class has oscillated across resolved filings (20261122T185638Z-kafka-updateconnectivity-on-an-absent-cluster-of-the-caller.md, 20261124T122109Z-kafka-updateconnectivity-on-a-well-formed-cluster-arn-this.md, 20261129T090242Z-kafka-msk-absent-resource-refusals-diverge-from-the-recorded.md, 20261202T010141Z-kafka-msk-wire-answers-diverge-compatibility-matrix-rows-updateconnectivity.md), so the fix must settle on the recorded answer rather than flip the class again. The open issue 20261209T211753Z-kafka-msk-describecluster-v1-answers-notfoundexception-for-a-serverless.md owns a DIFFERENT UpdateConnectivity defect (its out-of-enum NetworkType refusal) and does not carry this check's replay key.

ONE net-new root cause, grounded in one failing behavioral check the suite lists under `### kafka` that the report marks neither ALREADY FILED nor OWNED.

=== Cause 1 of 1: the absent-cluster refusal is pre-empted by an authorization denial ===
AWS: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) models UpdateConnectivity as PUT /v1/clusters/{ClusterArn}/connectivity with ClusterArn a required @httpLabel and CurrentVersion required, and its error set is exactly BadRequestException (400), ForbiddenException (403), InternalServerErrorException (500), NotFoundException (404), ServiceUnavailableException (503) and UnauthorizedException (401) — AccessDeniedException is NOT a modeled error of this operation at all. Recorded behavior for a well-formed MSK cluster ARN in the caller's OWN account and region that the service holds no cluster for: HTTP 404, Error.Code `NotFoundException`, Error.Message exactly `The requested resource doesn’t exist.` (apostrophe U+2019, not ASCII), and an independent DescribeCluster (GET /v1/clusters/{ClusterArn}) on the same ARN answers the same 404/NotFoundException/message. The whole message is fixed text; the ARN is not interpolated.
Emulator: the call is refused with Error.Code `AccessDeniedException` and the message `User: arn:aws:iam::<account>:user/<principal> is not authorized to perform: kafka:UpdateConnectivity on resource: <cluster-arn> because no resource-based policy allows the kafka:UpdateConnectivity action` — i.e. an authorization gate runs ahead of (and instead of) the resource-existence check, and it emits a code the operation does not model. The existence check that would produce NotFoundException is never reached.
Why: a caller that is fully authorized reads a permissions failure for what is really a typo'd or already-deleted cluster ARN. Clients branch on this: `NotFoundException` means "create it / treat as gone", while an access-denied class means "stop and fix IAM", and many SDK wrappers retry or page an operator on the latter. Because AccessDeniedException is not in the operation's modeled error set, strongly-typed SDKs cannot even map it to a known exception type and surface it as a generic/unknown service error, so the branch is unreachable in generated code.
Fix: the UpdateConnectivity handler's ordering in the kafka crate (services/service-com-amazonaws-kafka-kafka) — resolve ClusterArn against cluster state and answer the modeled 404 NotFoundException for an own-account ARN the service holds no cluster for, before any authorization/resource-policy evaluation, and never emit an error class outside the operation's modeled set. DescribeCluster on the same ARN must agree.
Traces: kafka.update-connectivity-server-enforced.

## Evidence
Suite simparity-behavioral-aws-v1, overall 211/253 (83.4%); service heading `### kafka` 207/241 (86%).

[mismatch] kafka.update-connectivity-server-enforced
  Sequence driven: UpdateConnectivity(ClusterArn=<well-formed own-account cluster ARN that cannot exist>, CurrentVersion="1", ConnectivityInfo={"PublicAccess": {"Type": "SERVICE_PROVIDED_EIPS"}}), then DescribeCluster on the same ARN.
  Expected: ('NotFoundException', 'The requested resource doesn’t exist.')
  Actual: AssertionError: expected ('NotFoundException', 'The requested resource doesn’t exist.'), got ('AccessDeniedException', 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: kafka:UpdateConnectivity on resource: arn:aws:kafka:us-west-2:000000000000:cluster/sim2real-behav-nonexistent-046694e67483/00000000-0000-0000-0000-000000000000-1 because no resource-based policy allows the kafka:UpdateConnectivity action')
  The second assertion (DescribeCluster must also answer NotFoundException) was never reached.

Message breakdown: the required message is entirely fixed text — `The requested resource doesn’t exist.` with U+2019. In the emulator's message, the account id `000000000000`, the principal `user/emulator`, the generated cluster name `sim2real-behav-nonexistent-046694e67483`, the region `us-west-2` and the `00000000-0000-0000-0000-000000000000-1` suffix are per-run values and are NOT part of any requirement — the defect is the error CLASS and status, plus emitting a code outside the modeled error set.

Model evidence: com-amazonaws-kafka-kafka.json — UpdateConnectivity: PUT /v1/clusters/{ClusterArn}/connectivity, errors = BadRequestException 400, ForbiddenException 403, InternalServerErrorException 500, NotFoundException 404, ServiceUnavailableException 503, UnauthorizedException 401 (no AccessDeniedException). DescribeCluster: GET /v1/clusters/{ClusterArn}, errors include NotFoundException 404.

## Steps to Reproduce
1. Boot the emulator with kafka and sts mounted.
2. Build a well-formed MSK cluster ARN in the caller's own account and region that no cluster exists for: arn:aws:kafka:<region>:<account>:cluster/<name>/00000000-0000-0000-0000-000000000000-1.
3. Call UpdateConnectivity(ClusterArn=<that ARN>, CurrentVersion="1", ConnectivityInfo={"PublicAccess": {"Type": "SERVICE_PROVIDED_EIPS"}}).
4. Assert HTTP 404, Error.Code `NotFoundException` and Error.Message exactly `The requested resource doesn’t exist.` (U+2019) — and that no AccessDeniedException is returned, since that code is not in the operation's modeled error set.
5. Call DescribeCluster on the same ARN and assert the identical 404/NotFoundException/message.
6. Re-replay kafka.update-connectivity-server-enforced.
