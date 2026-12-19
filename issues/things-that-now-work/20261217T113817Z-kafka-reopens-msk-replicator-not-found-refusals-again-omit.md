Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.delete-nonexistent-resources-should-fail kafka.replicator-delete-transition kafka.replicator-read-paths-report-clean-miss kafka.update-replication-info-nonexistent-replicator-rejected
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.delete-nonexistent-resources-should-fail|run#9|AssertionError|assert observed[label] == expected, f"{label}: expected {expected!r}, got {observed[label]!r}"
Issue-Key: kafka.replicator-delete-transition|run#14|AssertionError|assert redelete_message == "Invalid parameter replicatorArn: The requested resource doesn\u2019t exist.", (
Issue-Key: kafka.replicator-read-paths-report-clean-miss|run#8|AssertionError|assert describe_err == expected, f"describe: expected {expected!r}, got {describe_err!r}"
Issue-Key: kafka.update-replication-info-nonexistent-replicator-rejected|run#13|AssertionError|assert code_describe == expected_describe, f"expected {expected_describe!r}, got {code_describe!r}"
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 571a03520c3b2e3eabc02f520ff2af8f9aa2d1be

# REOPENS: MSK replicator not-found refusals again omit the "Invalid parameter replicatorArn: " prefix on the NotFoundException message (DescribeReplicator, DeleteReplicator)

> _Note: this issue was identified against the code base at commit `571a03520c3b2e3eabc02f520ff2af8f9aa2d1be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReplicator

## Description
REOPENS 20261213T131546Z-kafka-reopens-msk-replicator-not-found-refusals-still-omit.md: its fix left the call refused with the wrong message. Four behavioral checks fail again on exactly the refusal that issue claimed to fix, so this is not described as a new defect.

ONE net-new root cause (one shared not-found construction on the replicator-keyed paths), grounded in 4 failing checks. None of these checks is marked ALREADY FILED or OWNED by an open issue in the replay report.

Cause 1 of 1: the NotFoundException raised by the replicator-keyed operations (DescribeReplicator, DeleteReplicator, and the describe behind the Delete* sweep) carries only the bare sentence, without the 'Invalid parameter replicatorArn: ' prefix AWS puts on this error class.

AWS: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) models DescribeReplicator as GET /replication/v1/replicators/{ReplicatorArn} and DeleteReplicator as DELETE /replication/v1/replicators/{ReplicatorArn}, with ReplicatorArn a required @httpLabel; both model NotFoundException (client, httpError 404), whose members are invalidParameter ('The parameter that caused the error') and message ('The description of the error'). The message TEXT is recorded behavior only: for a well-formed replicator ARN in the caller's own account and region that holds no replicator, MSK answers HTTP 404 / NotFoundException with message exactly 'Invalid parameter replicatorArn: The requested resource doesn’t exist.' (apostrophe U+2019, not ASCII). FIXED text of that message: 'Invalid parameter ' + ': ' + 'The requested resource doesn’t exist.'; the only VARIABLE part is the offending request member name taken from the request ('replicatorArn' for these operations) — the ARN itself, the replicator name, the account id, the region and the uuid do NOT appear. By contrast the cluster/topic/channel-keyed not-found paths answer the bare sentence 'The requested resource doesn’t exist.', which these same checks assert and which the emulator already gets right; so the prefix is specific to the replicatorArn-keyed refusals and must not be applied globally.

Emulator: HTTP status (404) and error class (NotFoundException) are correct, but the message is the bare 'The requested resource doesn’t exist.' on every replicator-keyed path — DescribeReplicator (replicator-read-paths-report-clean-miss, update-replication-info-nonexistent-replicator-rejected), DeleteReplicator on a never-issued ARN (delete-nonexistent-resources-should-fail) and DeleteReplicator on an already-deleted replicator (replicator-delete-transition) all report the unprefixed sentence.

Conflict a fixer must reconcile (named here, not covered by this issue): the open wire issue 20261214T101811Z-kafka-msk-deletereplicator-not-found-message-carries-an-invalid.md asserts the OPPOSITE for DeleteReplicator (bare sentence in message, 'replicatorArn' carried in the modeled invalidParameter member). The two corpora have been flipping this prefix back and forth (see also fixed 20261129T234049Z, 20261213T194033Z). A fix that satisfies both must populate invalidParameter = 'replicatorArn' AND keep the prefix on the replicator-keyed message exactly where the behavioral corpus records it; do not resolve it by deleting the prefix again, which is what left these four checks failing.

Why: for a refusal the status, the error code and the error message are all requirements. A client that matches MSK's replicator not-found by message text — delete-if-exists logic, SDK wrappers, runbooks, log-based alerting, and tests asserting the recorded wire — sees a sentence real MSK does not produce for a replicator ARN, and cannot tell a replicator miss from a cluster/topic miss, which is precisely the distinction the prefix carries.

Fix: the replicator not-found construction in the kafka crate's replicator handlers / shared error layer (the DescribeReplicator and DeleteReplicator ARN-resolution path), so the replicatorArn-keyed 404 renders 'Invalid parameter replicatorArn: ' + the fixed sentence while the cluster/topic/channel paths keep the bare sentence.

Traces: kafka.replicator-read-paths-report-clean-miss, kafka.replicator-delete-transition, kafka.delete-nonexistent-resources-should-fail, kafka.update-replication-info-nonexistent-replicator-rejected.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 225/277 passed (81.2%), 49 mismatched, 3 errored, 0 skipped, 0 unloadable; bootstrap_signal false (the emulator serves — kafka answered 221/262 of its checks).

[mismatch] kafka.replicator-read-paths-report-clean-miss
  AssertionError: describe: expected ('NotFoundException', 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'), got ('NotFoundException', 'The requested resource doesn’t exist.')

[mismatch] kafka.update-replication-info-nonexistent-replicator-rejected
  AssertionError: expected ('NotFoundException', 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'), got ('NotFoundException', 'The requested resource doesn’t exist.')
  (the UpdateReplicationInfo BadRequestException assertion in that check PASSES; only the follow-up DescribeReplicator message diverges)

[mismatch] kafka.delete-nonexistent-resources-should-fail
  AssertionError: DeleteReplicator: expected ('NotFoundException', 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'), got ('NotFoundException', 'The requested resource doesn’t exist.')
  (the same check's DeleteCluster/DeleteTopic/DeleteChannel/DeleteVpcConnection bare-sentence expectations pass, and DeleteConfiguration's BadRequestException 'Configuration ARN does not exist.' passes)

[mismatch] kafka.replicator-delete-transition
  AssertionError: delete on an already-deleted replicator: message 'The requested resource doesn’t exist.'

Requirement vs per-run values: REQUIRED are HTTP 404, error class NotFoundException, and the message 'Invalid parameter replicatorArn: The requested resource doesn’t exist.' whose fixed text is 'Invalid parameter <member>: The requested resource doesn’t exist.' with <member> taken from the request ('replicatorArn'). NOT requirements: the replicator name / account id / region / uuid inside the ARN under test, the request id, the host and port of the run.

Model evidence: DescribeReplicator GET /replication/v1/replicators/{ReplicatorArn} and DeleteReplicator DELETE /replication/v1/replicators/{ReplicatorArn}, both with NotFoundException (client, httpError 404); NotFoundException members invalidParameter + message.

## Steps to Reproduce
1. Build and boot the emulator from this checkout with kafka and sts mounted.
2. Build a well-formed replicator ARN in the caller's own account and region for which no replicator exists: arn:aws:kafka:<region>:<account>:replicator/<name>/<uuid>.
3. Call DescribeReplicator on it. Assert HTTP 404, Error.Code NotFoundException, Error.Message exactly 'Invalid parameter replicatorArn: The requested resource doesn’t exist.' (apostrophe U+2019).
4. Call DeleteReplicator on the same ARN and assert the identical code and message; then create a replicator, delete it, wait until it is gone and delete it again — assert the same code and message.
5. Confirm no regression: DeleteCluster / DeleteTopic / DeleteChannel / DeleteVpcConnection on never-issued ARNs must still answer the BARE 'The requested resource doesn’t exist.', and DeleteConfiguration must still answer BadRequestException 'Configuration ARN does not exist.'
6. Re-replay these checks: kafka.replicator-read-paths-report-clean-miss, kafka.replicator-delete-transition, kafka.delete-nonexistent-resources-should-fail, kafka.update-replication-info-nonexistent-replicator-rejected.
7. Also re-replay the wire steps named in the open issue 20261214T101811Z (kafka-operate-on-nonexistent-replicator#task#3, kafka-replicator-crud-notfound-error-paths#task#4) so the fix satisfies both corpora rather than flipping the prefix again.
