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
Issue-Commit: ffc10942db11cc31df19cce1e8ac2730f128e62b

# REOPENS: MSK replicator-keyed NotFoundException message again omits the "Invalid parameter replicatorArn: " prefix (DescribeReplicator, DeleteReplicator)

> _Note: this issue was identified against the code base at commit `ffc10942db11cc31df19cce1e8ac2730f128e62b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReplicator

## Description
REOPENS 20261217T113817Z-kafka-reopens-msk-replicator-not-found-refusals-again-omit.md: its fix left the call refused with the wrong message. The same four behavioral checks that issue carried as its Issue-Trace-Ids fail again on exactly the refusal it claimed to fix, so this is not described as a new defect.

ONE root cause (one shared not-found construction on the replicator-keyed paths), grounded in 4 failing checks. None of the four is marked ALREADY FILED or OWNED by an open issue in this replay report.

Cause 1 of 1: the NotFoundException the replicator-keyed operations raise for a replicator ARN that resolves to nothing carries only the bare sentence, without the 'Invalid parameter replicatorArn: ' prefix AWS puts on this error class.

AWS: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) models DescribeReplicator as GET /replication/v1/replicators/{ReplicatorArn}, DeleteReplicator as DELETE /replication/v1/replicators/{ReplicatorArn} and UpdateReplicationInfo as PUT /replication/v1/replicators/{ReplicatorArn}/replication-info, ReplicatorArn a required @httpLabel on all three; each models NotFoundException (errorKind client, httpError 404), whose members are invalidParameter ('The parameter that caused the error') and message ('The description of the error'). The message TEXT is recorded behavior only: for a well-formed replicator ARN in the caller's own account and region that holds no replicator, MSK answers HTTP 404 / NotFoundException with message 'Invalid parameter replicatorArn: The requested resource doesn’t exist.' FIXED text of that template: 'Invalid parameter ' + ': ' + 'The requested resource doesn’t exist.' (typographic apostrophe U+2019, not ASCII). The ONLY variable part is the offending request member name taken from the request — 'replicatorArn' on these replicator-keyed paths. The ARN itself, the replicator name, the account id, the region and the uuid do NOT appear in the message. By contrast the cluster/topic/channel/vpc-connection-keyed not-found paths answer the BARE sentence 'The requested resource doesn’t exist.' (which these same checks assert and which the emulator already gets right), so the prefix is specific to the replicatorArn-keyed refusals and must not be applied globally; DeleteConfiguration keeps its own BadRequestException 'Configuration ARN does not exist.'

Emulator: the HTTP status (404) and the error class (NotFoundException) are correct, but the message is the bare 'The requested resource doesn’t exist.' on every replicator-keyed path — DescribeReplicator on a never-issued ARN (kafka.replicator-read-paths-report-clean-miss, and the follow-up describe in kafka.update-replication-info-nonexistent-replicator-rejected), DeleteReplicator on a never-issued ARN (kafka.delete-nonexistent-resources-should-fail) and DeleteReplicator on an already-deleted replicator (kafka.replicator-delete-transition) all report the unprefixed sentence.

Why: for a refusal the status, the error code and the error message are all requirements, and here the message is the ONLY discriminator — every replicator, cluster, topic and channel miss shares status 404 and class NotFoundException. A client that distinguishes a replicator miss from a cluster/topic miss by message text (delete-if-exists logic, SDK wrappers, runbooks, log-based alerting, assertion tests against the recorded wire) cannot make the distinction the prefix carries, and sees a sentence real MSK never produces for a replicator ARN.

Fix: the replicator not-found construction in the kafka crate's replicator handlers / shared error layer (the ReplicatorArn resolution path shared by DescribeReplicator, DeleteReplicator and UpdateReplicationInfo), so the replicatorArn-keyed 404 renders 'Invalid parameter replicatorArn: ' + the fixed sentence while the cluster/topic/channel/vpc-connection paths keep the bare sentence.

Conflict a fixer must reconcile (named here, not covered by this issue): the open WIRE issue 20261218T080144Z-kafka-msk-resource-refusals-regress-on-the-wire-updateconnectivity.md re-files the same DescribeReplicator prefix from the wire corpus (its Cause 2) but carries wire replay keys, not these behavioral check ids, which is why these four come back unowned here; and the resolved 20261214T101811Z-kafka-msk-deletereplicator-not-found-message-carries-an-invalid.md asserted the OPPOSITE for DeleteReplicator (bare message, 'replicatorArn' in the modeled invalidParameter member). The two corpora have been flipping this prefix back and forth (see also resolved 20261129T234049Z, 20261213T131546Z-reopens, 20261213T194033Z, 20261217T113817Z-reopens). A fix that satisfies both must populate invalidParameter = 'replicatorArn' AND keep the prefix on the replicator-keyed message — do not resolve it by deleting the prefix again, which is what left these four checks failing.

Traces: kafka.replicator-read-paths-report-clean-miss, kafka.replicator-delete-transition, kafka.delete-nonexistent-resources-should-fail, kafka.update-replication-info-nonexistent-replicator-rejected.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 230/277 passed (83.0%), 44 mismatched, 3 errored, 0 skipped, 0 unloadable; bootstrap_signal false (the emulator serves — the `### kafka` heading answered 226/262 of its checks). Of the 47 failures, 42 are marked ALREADY FILED or OWNED; these four are not.

[mismatch] kafka.replicator-read-paths-report-clean-miss
  AssertionError: describe: expected ('NotFoundException', 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'), got ('NotFoundException', 'The requested resource doesn’t exist.')

[mismatch] kafka.update-replication-info-nonexistent-replicator-rejected
  AssertionError: expected ('NotFoundException', 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'), got ('NotFoundException', 'The requested resource doesn’t exist.')
  (the UpdateReplicationInfo BadRequestException assertion in that check PASSES; only the follow-up DescribeReplicator message diverges)

[mismatch] kafka.delete-nonexistent-resources-should-fail
  AssertionError: DeleteReplicator: expected ('NotFoundException', 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'), got ('NotFoundException', 'The requested resource doesn’t exist.')
  (the same check's DeleteCluster/DeleteTopic/DeleteChannel/DeleteVpcConnection bare-sentence expectations pass, and DeleteConfiguration's BadRequestException 'Configuration ARN does not exist.' passes — so only the replicator-keyed construction is wrong)

[mismatch] kafka.replicator-delete-transition
  AssertionError: delete on an already-deleted replicator: message 'The requested resource doesn’t exist.' (assertion expected "Invalid parameter replicatorArn: The requested resource doesn’t exist.")

Requirement vs per-run values: REQUIRED are HTTP 404, error class NotFoundException, and the message whose fixed text is 'Invalid parameter <member>: The requested resource doesn’t exist.' with <member> taken from the request ('replicatorArn'), apostrophe U+2019. NOT requirements: the replicator name, account id, region or uuid inside the ARN under test, the request id, or the host and port of the run.

Model evidence (smithy_query on services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json): DescribeReplicator GET /replication/v1/replicators/{ReplicatorArn}; DeleteReplicator DELETE /replication/v1/replicators/{ReplicatorArn} (CurrentVersion is an httpQuery, ReplicatorArn the required label); UpdateReplicationInfo PUT /replication/v1/replicators/{ReplicatorArn}/replication-info — all three list NotFoundException (client, httpError 404) among their errors, members invalidParameter + message.

## Steps to Reproduce
1. Build and boot the emulator from this checkout with kafka and sts mounted.
2. Build a well-formed replicator ARN in the caller's own account and region for which no replicator exists: arn:aws:kafka:<region>:<account>:replicator/<name>/<uuid>.
3. Call DescribeReplicator on it. Assert HTTP 404, Error.Code NotFoundException, Error.Message exactly 'Invalid parameter replicatorArn: The requested resource doesn’t exist.' (apostrophe U+2019), with the modeled invalidParameter member set to 'replicatorArn'.
4. Call DeleteReplicator on the same ARN and assert the identical code and message. Then create a replicator, delete it, wait until it is gone, and delete it again — assert the same code and message.
5. Call UpdateReplicationInfo on that absent ARN with a valid body and assert its BadRequestException is unchanged, then DescribeReplicator on the same ARN and assert the prefixed message.
6. Confirm no regression on the neighbours: DeleteCluster / DeleteTopic / DeleteChannel / DeleteVpcConnection on never-issued ARNs must still answer the BARE 'The requested resource doesn’t exist.', and DeleteConfiguration must still answer BadRequestException 'Configuration ARN does not exist.'
7. Re-replay these checks: kafka.replicator-read-paths-report-clean-miss, kafka.replicator-delete-transition, kafka.delete-nonexistent-resources-should-fail, kafka.update-replication-info-nonexistent-replicator-rejected.
8. Also re-replay the wire steps named in the open issue 20261218T080144Z (kafka-create-replicator-nonexistent-clusters#task#5, kafka-operate-on-nonexistent-replicator#task#1/#task#3, kafka-replicator-create-describe-delete-lifecycle#task#7, kafka-replicator-crud-notfound-error-paths#task#2/#task#4) so the fix satisfies both corpora instead of flipping the prefix again.
