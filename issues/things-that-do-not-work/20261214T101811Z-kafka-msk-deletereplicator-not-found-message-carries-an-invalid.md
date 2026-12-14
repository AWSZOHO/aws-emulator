Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-operate-on-nonexistent-replicator
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-operate-on-nonexistent-replicator kafka-replicator-crud-notfound-error-paths
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|DeleteReplicator|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 66d9f7f749f6e1cdebee8aa80e93bf509a538672

# MSK DeleteReplicator not-found message carries an Invalid parameter replicatorArn prefix

> _Note: this issue was identified against the code base at commit `66d9f7f749f6e1cdebee8aa80e93bf509a538672`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteReplicator

## Description
ONE net-new root cause from the wire replay of simparity-wire-aws-v1 (65 fixtures, 300 steps, 290 passed, 5 divergence clusters). The replay report marks this cluster neither ALREADY FILED (stub_path empty) nor OWNED by an open issue (owned_by empty), so it is net-new.

Related open issue, named for the fixer but NOT covering this: 20261213T194033Z-kafka-msk-resource-not-found-refusals-diverge-on-the.md carries the SAME defect for DescribeReplicator (and owns that cluster's replay key), but its keys are kafka|DescribeReplicator|... and kafka|UpdateConnectivity|... only; DeleteReplicator is a separate handler path with its own cluster and is not gated by that issue. The fixer should expect a single shared not-found construction to resolve both, but must re-replay the DeleteReplicator steps named below to confirm it.

=== Cause 1 of 1: DeleteReplicator's not-found message is prefixed with 'Invalid parameter replicatorArn: ' instead of carrying the bare sentence, and the parameter name is not put in the modeled invalidParameter member ===
AWS: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) models DeleteReplicator as DELETE /replication/v1/replicators/{ReplicatorArn}, ReplicatorArn a required @httpLabel, CurrentVersion an @httpQuery; its modeled errors are BadRequestException 400, ForbiddenException 403, InternalServerErrorException 500, NotFoundException 404, ServiceUnavailableException 503, TooManyRequestsException 429, UnauthorizedException 401. NotFoundException models exactly two members: invalidParameter (jsonName invalidParameter, doc 'The parameter that caused the error') and message (jsonName message, doc 'The description of the error'). The message TEXT is recorded behavior only: for a well-formed replicator ARN in the caller's own account and region that the service holds no replicator for, MSK answers HTTP 404 NotFoundException with message exactly 'The requested resource doesn’t exist.' All of that sentence is FIXED text (the apostrophe is U+2019 RIGHT SINGLE QUOTATION MARK, not ASCII '); NO part of it is interpolated from the request — the offending ARN, the replicator name, the account id and the region do not appear in it. The request member that could not be resolved belongs in the separate invalidParameter FIELD, which is the variable part of this error class (the recorded cluster-keyed 404s populate it with 'clusterArn'; for the replicator-keyed operations it is 'replicatorArn').
Emulator: the HTTP status (404) and the error class are correct, but the body's message is 'Invalid parameter replicatorArn: The requested resource doesn’t exist.' — the emulator prepends the literal 'Invalid parameter ' + the unresolved request member name + ': ' to the fixed sentence, rendering into message what the model carries in invalidParameter. Reproduced identically on both fixtures in the cluster.
Why: for this error class the status, the error code and the error message are all requirements of the wire contract. A client that matches MSK's not-found refusal by message text — SDK wrappers, runbooks, log-based alerting, idempotent delete-if-exists logic, and any test asserting the recorded wire — sees a string no real MSK response produces, so code validated against this emulator diverges against real MSK. A client reading the parameter name out of the modeled invalidParameter member gets nothing at all.
Fix: the replicator not-found construction in the kafka crate's DeleteReplicator handler / error layer — emit the fixed sentence alone in message and put the offending request member name in the modeled invalidParameter member; do not concatenate the two.
Traces: kafka-operate-on-nonexistent-replicator#task#3 (representative) and its cluster member kafka-replicator-crud-notfound-error-paths#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true (/__admin/health answered 200, the data listener accepts), 65 fixtures replayed, 300 steps, 290 passed, 10 mismatched, 0 blocked, 0 errored, score 96.7%. 5 divergence clusters; 4 are already owned by open issues (20261213T194033Z-kafka-msk-resource-not-found-refusals-diverge-on-the.md and 20261209T105328Z-kafka-msk-read-responses-omit-server-side-defaults-and.md) and are skipped here. This is the only cluster with an empty owned_by.

[mismatch] kafka|DeleteReplicator|status=404->404|keys=$.message — fixture kafka-operate-on-nonexistent-replicator, step task#3 (affected_count 2)
  $.message: value_mismatch (expected 'The requested resource doesn’t exist.', got 'Invalid parameter replicatorArn: The requested resource doesn’t exist.')
  Same divergence on cluster member kafka-replicator-crud-notfound-error-paths#task#4.

Requirement vs per-run values: REQUIRED are HTTP 404, the NotFoundException error class, the message's fixed text 'The requested resource doesn’t exist.' with NO prefix, and the unresolved request member name carried in the invalidParameter member ('replicatorArn' for this operation). NOT requirements: the replicator name, account id, region and uuid inside the request ARN (none of them appear in the recorded message), the request id, and the host/port of the run.

Model evidence (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json): DeleteReplicator DELETE /replication/v1/replicators/{ReplicatorArn}, success code 200, errors include NotFoundException (client, httpError 404). com.amazonaws.kafka#NotFoundException members: InvalidParameter (jsonName invalidParameter, 'The parameter that caused the error'), Message (jsonName message, 'The description of the error').

## Steps to Reproduce
1. Build and boot the emulator from this checkout with kafka (and sts) mounted; confirm /__admin/health answers 200.
2. Build a well-formed MSK replicator ARN in the caller's own account and region that no replicator exists for (arn:aws:kafka:<region>:<account>:replicator/<name>/<uuid>) and call DeleteReplicator on it.
3. Assert HTTP 404 with error class NotFoundException, body message exactly 'The requested resource doesn’t exist.' (apostrophe U+2019) with NO 'Invalid parameter replicatorArn: ' prefix, and body invalidParameter = 'replicatorArn'.
4. Re-replay the wire corpus and confirm these steps pass: kafka-operate-on-nonexistent-replicator#task#3 and kafka-replicator-crud-notfound-error-paths#task#4.
5. Confirm no regression on the cluster/topic/channel not-found paths that already answer the unprefixed sentence, and on the DescribeReplicator paths owned by 20261213T194033Z-kafka-msk-resource-not-found-refusals-diverge-on-the.md.
