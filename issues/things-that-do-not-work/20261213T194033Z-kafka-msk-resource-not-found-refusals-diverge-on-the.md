Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-update-connectivity-server-enforced
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-update-connectivity-server-enforced kafka-replicator-not-found-and-validation-errors kafka-replicator-notfound-errors kafka-replicator-notfound-paths
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|UpdateConnectivity|4xx->4xx|$.invalidParameter
Issue-Key: kafka|UpdateConnectivity|4xx->4xx|$.message
Issue-Key: kafka|UpdateConnectivity|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kafka|UpdateConnectivity|4xx->4xx|status
Issue-Key: kafka|DescribeReplicator|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 66610038b89a4b8c521227ac6794172f847cda8c

# MSK resource-not-found refusals diverge on the wire: UpdateConnectivity answers 403 AccessDeniedException, DescribeReplicator prefixes the message

> _Note: this issue was identified against the code base at commit `66610038b89a4b8c521227ac6794172f847cda8c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateConnectivity

## Description
TWO net-new root causes from the wire replay of simparity-wire-aws-v1 (65 fixtures, 300 steps, 293 passed). Both are kafka, both are the same family of defect: the NotFoundException a resource-keyed MSK control-plane operation must answer for a well-formed, own-account ARN the service holds no resource for is not reproduced on the wire. Neither divergence is marked ALREADY FILED (no stub_path) nor OWNED by an open issue (empty owned_by) by the replay report.

Related open issues, named for the fixer but NOT covering these: 20261213T131546Z-kafka-reopens-updateconnectivity-on-an-absent-cluster-in-the.md and 20261213T131546Z-kafka-reopens-msk-replicator-not-found-refusals-still-omit.md are BEHAVIORAL filings (Issue-Corpus: simparity-behavioral-aws-v1) carrying behavioral check keys only; neither carries a wire replay key, so neither gates a re-replay of the fixture steps below. Note in particular that the replicator filing asserts the OPPOSITE direction of cause 2 (it asks for the prefix to be ADDED to the message); the recorded wire shows the bare sentence in `message`, so the two must be reconciled rather than flipped again — see the Hypothesis in cause 2.

=== Cause 1 of 2: the absent-cluster refusal for UpdateConnectivity is pre-empted by an authorization denial, answering 403 AccessDeniedException instead of 404 NotFoundException ===
AWS: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) models UpdateConnectivity as PUT /v1/clusters/{ClusterArn}/connectivity, ClusterArn a required @httpLabel, CurrentVersion required; its error set is exactly BadRequestException (400), ForbiddenException (403), InternalServerErrorException (500), NotFoundException (404), ServiceUnavailableException (503), UnauthorizedException (401) — AccessDeniedException is NOT a modeled error of this operation. NotFoundException models two members: `invalidParameter` ("The parameter that caused the error") and `message` ("The description of the error"). The message text is recorded behavior only: for a well-formed cluster ARN in the caller's OWN account and region that the service holds no cluster for, MSK answers HTTP 404 with body `invalidParameter` = `clusterArn` and `message` = `The requested resource doesn’t exist.` The whole message is fixed text (the apostrophe is U+2019 RIGHT SINGLE QUOTATION MARK, not ASCII '); the offending ARN is NOT interpolated into it, and the parameter name is carried in the `invalidParameter` FIELD, whose value is the request member that could not be resolved (`clusterArn` for the cluster-keyed operations).
Emulator: the step is answered with HTTP 403, header x-amzn-errortype `AccessDeniedException`, no `invalidParameter` member at all, and message `User: <principal-arn> is not authorized to perform: kafka:UpdateConnectivity on resource: <cluster-arn> because no resource-based policy allows the kafka:UpdateConnectivity action`. An authorization/resource-policy gate runs ahead of — and instead of — the resource-existence check, so the existence check that would produce the modeled 404 is never reached. (In the recorded run the principal was `arn:aws:iam::000000000000:user/emulator` and the ARN `arn:aws:kafka:us-west-2:000000000000:cluster/<generated-name>/<uuid>-1`; those are per-run values, not requirements.)
Why: a fully-authorized caller reads a permissions failure for what is really a typo'd or already-deleted cluster ARN. Clients branch on this: NotFoundException means "create it / treat as gone", while an access-denied class means "stop and fix IAM", and SDK wrappers commonly page an operator or stop retrying on the latter. Because AccessDeniedException is outside the operation's modeled error set, strongly-typed SDKs cannot map it to a known exception type and surface a generic/unknown service error, so the not-found branch is unreachable in generated code.
Fix: the UpdateConnectivity handler's ordering in the kafka crate — resolve ClusterArn against cluster state and answer the modeled 404 NotFoundException (with `invalidParameter`=`clusterArn` and the fixed message) for an own-account ARN with no cluster, BEFORE any authorization/resource-policy evaluation, and never emit an error class outside the operation's modeled set.
Traces: kafka-update-connectivity-server-enforced#task#1 (expected 404, got 403).

=== Cause 2 of 2: DescribeReplicator's not-found message carries an `Invalid parameter replicatorArn: ` prefix the recorded response does not have ===
AWS: Smithy models DescribeReplicator as GET /replication/v1/replicators/{ReplicatorArn} with ReplicatorArn a required @httpLabel and NotFoundException (404) among its errors; NotFoundException carries `invalidParameter` and `message`. The message text is recorded behavior only: for a well-formed replicator ARN the service holds no replicator for, the recorded response is HTTP 404 with `message` exactly `The requested resource doesn’t exist.` — the sentence alone, apostrophe U+2019. All of it is fixed text; nothing from the request is interpolated.
Emulator: status and error class are right (404 / NotFoundException), but `message` is `Invalid parameter replicatorArn: The requested resource doesn’t exist.` — the emulator prepends the literal `Invalid parameter ` + the request member name + `: ` to the fixed sentence. Reproduced identically on three independent fixtures.
Hypothesis: the parameter name belongs in the modeled `invalidParameter` member (which the recorded UpdateConnectivity 404 in cause 1 populates with `clusterArn`), not glued onto `message`; the emulator appears to render it into the message instead. This is also why the behavioral filing above and this wire recording disagree, and a fix should satisfy both by putting the parameter name in `invalidParameter` and leaving `message` as the bare sentence.
Why: the message is a requirement of the wire contract. A client matching MSK's not-found refusal by message text — SDK wrappers, runbooks, log-based alerting, and any test asserting the recorded wire — sees a string that no real MSK response produces, so code validated here diverges against real MSK.
Fix: the replicator not-found construction in the kafka crate's handler/error layer — emit the fixed sentence in `message` and put the offending request member in the modeled `invalidParameter` member; do not concatenate the two.
Traces: kafka-replicator-not-found-and-validation-errors#task#1, and its cluster members kafka-replicator-notfound-errors#task#1 and kafka-replicator-notfound-paths#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true (/__admin/health answered 200, data listener accepts), 65 fixtures replayed, 300 steps, 293 passed, 7 mismatched, 0 blocked, 0 errored, score 97.7%. 4 divergence clusters; 2 are owned by open issue 20261209T105328Z-kafka-msk-read-responses-omit-server-side-defaults-and.md and are skipped here.

[mismatch] kafka|UpdateConnectivity|status=404->403 — fixture kafka-update-connectivity-server-enforced, step task#1 (affected_count 1)
  status: expected 404, got 403
  $.invalidParameter: missing (expected 'clusterArn', got None)
  $.message: value_mismatch (expected 'The requested resource doesn’t exist.', got 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: kafka:UpdateConnectivity on resource: arn:aws:kafka:us-west-2:000000000000:cluster/sim2real-conv-kafka-ghostcluster-ec50fa1c/00000000-0000-0000-0000-000000000000-1 because no resource-based policy allows the kafka:UpdateConnectivity action')
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'AccessDeniedException')
  Requirement vs per-run values: required are HTTP 404, error type NotFoundException, body invalidParameter='clusterArn' and the message's fixed text 'The requested resource doesn’t exist.' (U+2019). NOT requirements: the account id 000000000000, the principal user/emulator, the region us-west-2, the generated cluster name sim2real-conv-kafka-ghostcluster-ec50fa1c, the uuid/-1 ARN suffix and the request id.

[mismatch] kafka|DescribeReplicator|status=404->404 — fixture kafka-replicator-not-found-and-validation-errors, step task#1 (affected_count 3)
  $.message: value_mismatch (expected 'The requested resource doesn’t exist.', got 'Invalid parameter replicatorArn: The requested resource doesn’t exist.')
  Same divergence on kafka-replicator-notfound-errors#task#1 and kafka-replicator-notfound-paths#task#1.
  Requirement vs per-run values: required are HTTP 404, NotFoundException, and the message's fixed text 'The requested resource doesn’t exist.' with no prefix. NOT requirements: the replicator name/account/region/uuid in the request ARN — none of them appear in the recorded message.

Model evidence (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json): UpdateConnectivity PUT /v1/clusters/{ClusterArn}/connectivity, errors = BadRequestException 400, ForbiddenException 403, InternalServerErrorException 500, NotFoundException 404, ServiceUnavailableException 503, UnauthorizedException 401 (no AccessDeniedException). DescribeReplicator GET /replication/v1/replicators/{ReplicatorArn}, errors include NotFoundException 404. NotFoundException members: invalidParameter (jsonName invalidParameter, 'The parameter that caused the error'), message (jsonName message).

## Steps to Reproduce
1. Build and boot the emulator from this checkout with kafka (and sts) mounted; confirm /__admin/health answers 200.
2. Cause 1: build a well-formed MSK cluster ARN in the caller's own account/region that no cluster exists for (arn:aws:kafka:<region>:<account>:cluster/<name>/<uuid>-1) and call UpdateConnectivity(ClusterArn=<that ARN>, CurrentVersion="1", ConnectivityInfo={...}). Assert HTTP 404, x-amzn-errortype NotFoundException, body invalidParameter='clusterArn' and message exactly 'The requested resource doesn’t exist.' (U+2019) — and that no AccessDeniedException is returned, since it is not in the operation's modeled error set.
3. Cause 2: build a well-formed replicator ARN in the caller's own account/region that no replicator exists for and call DescribeReplicator on it. Assert HTTP 404, NotFoundException, and message exactly 'The requested resource doesn’t exist.' with NO 'Invalid parameter replicatorArn: ' prefix; the parameter name belongs in the invalidParameter member.
4. Re-replay the wire corpus and confirm these steps pass: kafka-update-connectivity-server-enforced#task#1, kafka-replicator-not-found-and-validation-errors#task#1, kafka-replicator-notfound-errors#task#1, kafka-replicator-notfound-paths#task#1.
5. Confirm no regression on the cluster/topic/channel not-found paths that already answer the unprefixed sentence.
