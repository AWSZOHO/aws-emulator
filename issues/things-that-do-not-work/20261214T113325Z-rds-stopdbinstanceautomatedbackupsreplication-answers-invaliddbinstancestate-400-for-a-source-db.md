Issue-Source: trace-sweep-divergence
Issue-Trace: rds-automated-backups-replication-errors
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-automated-backups-replication-errors rds-read-replica-and-instance-promotion
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|StopDBInstanceAutomatedBackupsReplication|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: rds|StopDBInstanceAutomatedBackupsReplication|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|StopDBInstanceAutomatedBackupsReplication|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: d3a71de2edda551351292e5a50116298ee3b965f

# StopDBInstanceAutomatedBackupsReplication answers InvalidDBInstanceState 400 for a source DB instance that does not exist instead of DBInstanceNotFound 404

> _Note: this issue was identified against the code base at commit `d3a71de2edda551351292e5a50116298ee3b965f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopDBInstanceAutomatedBackupsReplication

## Description
Cause 1 of 1: StopDBInstanceAutomatedBackupsReplication misclassifies a SourceDBInstanceArn that names no DB instance, skipping the existence check and falling straight through to its replication-state check.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19) binds StopDBInstanceAutomatedBackupsReplication to errors DBInstanceNotFoundFault (client, httpError 404, awsQueryError code 'DBInstanceNotFound') and InvalidDBInstanceStateFault (client, httpError 400, awsQueryError code 'InvalidDBInstanceState'); the only input member is SourceDBInstanceArn (String, required). When the ARN's DB instance does not exist, AWS resolves the identifier first and refuses with HTTP 404 and ErrorResponse/Error/Code 'DBInstanceNotFound'. Recorded message template (recorded behavior for this error class): the fixed text 'Requested DB Instance ' <identifier> ' not found in source region ' <region> — the identifier is the resource segment of the request's SourceDBInstanceArn and the region is that ARN's region field; nothing else in the sentence varies. In the recording those variable slots were filled with an instance identifier and 'us-east-1', which are request values, not part of the requirement.

Emulator: answers HTTP 400 with Error/Code 'InvalidDBInstanceState' and the emulator-authored sentence 'DB Instance <source arn> is not replicating to the current region.' — i.e. it treats a nonexistent source instance as an existing instance in the wrong replication state, and words the refusal with the whole ARN rather than AWS's identifier+source-region sentence.

Why: a client that distinguishes 'instance is gone' from 'instance is not replicating here' breaks. SDK/Terraform-style code treats DBInstanceNotFound as a terminal, often ignorable, condition (the backup replication is already absent) while InvalidDBInstanceState is a retryable transient state, so callers retry-loop until timeout instead of proceeding, and error-code branching on 404 vs 400 never fires. Any code matching the documented 'not found in source region' sentence also fails.

Fix: the StopDBInstanceAutomatedBackupsReplication handler's validation — resolve SourceDBInstanceArn against the DB-instance state and raise DBInstanceNotFoundFault (404, 'DBInstanceNotFound', the 'Requested DB Instance <identifier> not found in source region <region>' message built from the ARN) BEFORE evaluating whether the instance is replicating into the current region; keep InvalidDBInstanceStateFault only for an instance that does exist.

Traces: rds-automated-backups-replication-errors#task#2 (representative) and rds-read-replica-and-instance-promotion#task#8 — both steps of this cluster reproduce the same misclassification.

## Evidence
Fixture rds-automated-backups-replication-errors, step task#2 (cluster also covers rds-read-replica-and-instance-promotion#task#8), operation StopDBInstanceAutomatedBackupsReplication:
- status: expected 404, got 400
- $.ErrorResponse.Error.Code: expected 'DBInstanceNotFound', got 'InvalidDBInstanceState'
- $.ErrorResponse.Error.Message: expected 'Requested DB Instance nonexistent-db-probe-x9z not found in source region us-east-1', got 'DB Instance arn:aws:rds:us-east-1:000000000000:db:nonexistent-db-probe-x9z is not replicating to the current region.'
Model: StopDBInstanceAutomatedBackupsReplication errors = DBInstanceNotFoundFault (404/DBInstanceNotFound), InvalidDBInstanceStateFault (400/InvalidDBInstanceState).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture rds-automated-backups-replication-errors, step task#2: call StopDBInstanceAutomatedBackupsReplication with a SourceDBInstanceArn whose DB instance identifier exists in no region (e.g. arn:aws:rds:us-east-1:<account>:db:<unknown-id>).
3. Observe HTTP 400 with Error/Code 'InvalidDBInstanceState' and the message 'DB Instance <arn> is not replicating to the current region.' instead of HTTP 404 with Error/Code 'DBInstanceNotFound' and 'Requested DB Instance <identifier> not found in source region <region>'.
4. The same divergence reproduces at rds-read-replica-and-instance-promotion#task#8.
