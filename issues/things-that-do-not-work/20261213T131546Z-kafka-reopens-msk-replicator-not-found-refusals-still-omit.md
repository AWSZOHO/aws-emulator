Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.replicator-read-paths-report-clean-miss kafka.update-replication-info-nonexistent-replicator-rejected kafka.delete-nonexistent-resources-should-fail kafka.replicator-delete-transition
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.replicator-read-paths-report-clean-miss|run#8|AssertionError|assert describe_err == expected, f"describe: expected {expected!r}, got {describe_err!r}"
Issue-Key: kafka.update-replication-info-nonexistent-replicator-rejected|run#13|AssertionError|assert code_describe == expected_describe, f"expected {expected_describe!r}, got {code_describe!r}"
Issue-Key: kafka.delete-nonexistent-resources-should-fail|run#9|AssertionError|assert observed[label] == expected, f"{label}: expected {expected!r}, got {observed[label]!r}"
Issue-Key: kafka.replicator-delete-transition|run#14|AssertionError|assert redelete_message == "Invalid parameter replicatorArn: The requested resource doesn\u2019t exist.", (
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: d72ed8d43241da36dc1bb9b27cb9fd8c723795f1

# REOPENS: MSK replicator not-found refusals still omit the "Invalid parameter replicatorArn: " prefix on the NotFoundException message (DescribeReplicator, DeleteReplicator, re-delete)

> _Note: this issue was identified against the code base at commit `d72ed8d43241da36dc1bb9b27cb9fd8c723795f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReplicator

## Description
REOPENS 20261129T234049Z-kafka-msk-replicator-not-found-refusals-omit-the-invalid.md: its fix left the call refused. The same replicator-keyed not-found refusals are still answered with the bare message; the earlier filings 20261202T010141Z-kafka-msk-wire-answers-diverge-compatibility-matrix-rows-updateconnectivity.md (its cause 3), 20261125T153407Z-kafka-msk-refusals-for-absent-cluster-and-replicator-resources.md and 20261123T053238Z-kafka-msk-control-plane-divergences-replicator-not-found-message.md name the same family and are all resolved, so this is a regression of that message, not a new defect.

ONE net-new root cause, grounded in four failing behavioral checks the suite lists under `### kafka` that the report marks neither ALREADY FILED nor OWNED by an open issue.

=== Cause 1 of 1: every replicatorArn-keyed not-found refusal drops the parameter-name prefix AWS puts on the message ===
AWS: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) models DescribeReplicator (GET /replication/v1/replicators/{ReplicatorArn}), DeleteReplicator (DELETE /replication/v1/replicators/{ReplicatorArn}) and UpdateReplicationInfo (PUT /replication/v1/replicators/{ReplicatorArn}/replication-info) each with error NotFoundException, httpError 404, and ReplicatorArn as a required @httpLabel. The model does not state the message text, so this is recorded behavior: for a well-formed replicator ARN in the caller's own account that the service holds no replicator for — including an ARN whose replicator was just deleted — MSK answers HTTP 404, Error.Code `NotFoundException`, and Error.Message exactly `Invalid parameter replicatorArn: The requested resource doesn’t exist.` Every character of that message is fixed text: the parameter-name prefix `Invalid parameter replicatorArn: `, then the sentence `The requested resource doesn’t exist.` whose apostrophe is U+2019 (RIGHT SINGLE QUOTATION MARK), not ASCII `'`. There is no variable part — the offending ARN is NOT interpolated into the message; what varies per request is only which parameter name is named, and for these operations it is always `replicatorArn`. The same recordings show the cluster-keyed operations (DeleteCluster, DeleteTopic, DeleteChannel) answering the UNPREFIXED `The requested resource doesn’t exist.`, so the prefix is specific to the replicatorArn parameter and is not a global wrapper.
Emulator: all three replicator paths answer Error.Code `NotFoundException` (correct class) with Error.Message `The requested resource doesn’t exist.` — the `Invalid parameter replicatorArn: ` prefix is missing. Observed identically for DescribeReplicator on a never-created ARN, for DeleteReplicator on a never-created ARN, and for a second DeleteReplicator on an ARN whose replicator the emulator had already deleted.
Why: a client that distinguishes MSK's parameter-scoped refusals by message — error-string matching in SDK wrappers, operator runbooks, log-based alerting, and any test asserting the recorded wire — reads the generic sentence and cannot tell WHICH parameter the service rejected. On a multi-ARN call surface this is the only signal AWS gives, since the code (NotFoundException) is shared with the cluster and topic paths. Code built and validated here silently diverges on real MSK.
Fix: the replicator operations' not-found construction in the kafka crate's handler/error layer (services/service-com-amazonaws-kafka-kafka) — the shared NotFoundException used by DescribeReplicator, DeleteReplicator and UpdateReplicationInfo must carry the `Invalid parameter replicatorArn: ` prefix, while the cluster/topic/channel paths keep the unprefixed sentence. The already-deleted case must take the same path as the never-created one.
Traces: kafka.replicator-read-paths-report-clean-miss, kafka.update-replication-info-nonexistent-replicator-rejected, kafka.delete-nonexistent-resources-should-fail, kafka.replicator-delete-transition.

## Evidence
Suite simparity-behavioral-aws-v1, overall 211/253 (83.4%); service heading `### kafka` 207/241 (86%).

[mismatch] kafka.replicator-read-paths-report-clean-miss
  AssertionError: describe: expected ('NotFoundException', 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'), got ('NotFoundException', 'The requested resource doesn’t exist.')
  Positive control in the same check passed first: ListReplicators returned a `Replicators` key, so the replicator surface is reachable and this is not an unimplemented-operation failure.

[mismatch] kafka.update-replication-info-nonexistent-replicator-rejected
  AssertionError: expected ('NotFoundException', 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'), got ('NotFoundException', 'The requested resource doesn’t exist.')
  The preceding assertion in the same check PASSED: UpdateReplicationInfo on the same ghost ARN correctly answered ('BadRequestException', 'Must specify either sourceKafkaClusterArn or sourceKafkaClusterId for the source cluster.'). Only the DescribeReplicator message diverges.

[mismatch] kafka.delete-nonexistent-resources-should-fail
  AssertionError: DeleteReplicator: expected ('NotFoundException', 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'), got ('NotFoundException', 'The requested resource doesn’t exist.')
  The sibling cases in the same check (DeleteCluster, DeleteTopic, DeleteChannel -> the unprefixed 'The requested resource doesn’t exist.'; DeleteConfiguration -> ('BadRequestException', 'Configuration ARN does not exist.')) were satisfied, which pins the divergence to the replicatorArn prefix alone.

[mismatch] kafka.replicator-delete-transition
  AssertionError: delete on an already-deleted replicator: message 'The requested resource doesn’t exist.' (expected 'Invalid parameter replicatorArn: The requested resource doesn’t exist.')

Requirement vs per-run values: the requirements are HTTP 404, Error.Code `NotFoundException`, and the message's fixed text `Invalid parameter replicatorArn: The requested resource doesn’t exist.` with U+2019. NOT requirements: the generated replicator names (`sim2real-behav-nonexistent-repl-*`, `nonexistent-replicator-*`), the account id, region, the uuid/`...-1` ARN suffixes, and request ids — none of these appear in the message AWS returns.

Model evidence: com-amazonaws-kafka-kafka.json — DescribeReplicator GET /replication/v1/replicators/{ReplicatorArn}, DeleteReplicator DELETE /replication/v1/replicators/{ReplicatorArn}, UpdateReplicationInfo PUT /replication/v1/replicators/{ReplicatorArn}/replication-info; each declares NotFoundException with httpError 404. The message text is not modeled, hence recorded behavior.

## Steps to Reproduce
1. Boot the emulator with kafka (and sts) mounted.
2. Build a well-formed replicator ARN in the caller's own account/region that no replicator exists for: arn:aws:kafka:<region>:<account>:replicator/<name>/<uuid>.
3. Call ListReplicators as a positive control and confirm it returns a `Replicators` key.
4. Call DescribeReplicator with that ARN; assert HTTP 404, Error.Code NotFoundException and Error.Message exactly `Invalid parameter replicatorArn: The requested resource doesn’t exist.` (apostrophe U+2019).
5. Call DeleteReplicator with the same ARN; assert the same status, code and message.
6. CreateReplicator a real replicator, DeleteReplicator it, wait until it is gone, then DeleteReplicator/DescribeReplicator the same ARN again and assert the same prefixed message.
7. Confirm DeleteCluster/DeleteTopic/DeleteChannel on never-issued ARNs still answer the UNPREFIXED `The requested resource doesn’t exist.`
8. Re-replay kafka.replicator-read-paths-report-clean-miss, kafka.update-replication-info-nonexistent-replicator-rejected, kafka.delete-nonexistent-resources-should-fail and kafka.replicator-delete-transition.
