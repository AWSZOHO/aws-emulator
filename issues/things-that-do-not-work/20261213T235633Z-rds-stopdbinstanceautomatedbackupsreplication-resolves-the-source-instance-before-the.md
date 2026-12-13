Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.automated-backups-replication-nonexistent-source-instance-rejected
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.automated-backups-replication-nonexistent-source-instance-rejected|run#11|AssertionError|assert err_stop.get("Code") == _ERR_STOP_NOT_REPLICATING, (
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 3d9225d0cfb7491ed9a7b842431f9573bebf87eb

# rds StopDBInstanceAutomatedBackupsReplication resolves the source instance before the destination's replication record, refusing a nonexistent source ARN with 404 DBInstanceNotFound instead of 400 InvalidDBInstanceState

> _Note: this issue was identified against the code base at commit `3d9225d0cfb7491ed9a7b842431f9573bebf87eb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopDBInstanceAutomatedBackupsReplication

## Description
Cause 1 of 1: StopDBInstanceAutomatedBackupsReplication evaluates its two refusal conditions in the wrong order — it resolves the instance named by SourceDBInstanceArn first and refuses an ARN that names no instance as 'not found', instead of first asking whether anything is replicating automated backups INTO the Region the call was made to.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) models StopDBInstanceAutomatedBackupsReplication with exactly two errors — DBInstanceNotFoundFault (awsQueryError code DBInstanceNotFound, HTTP 404) and InvalidDBInstanceStateFault (awsQueryError code InvalidDBInstanceState, HTTP 400) — and one required member, SourceDBInstanceArn. Recorded behavior: for an ARN in the caller's own account and Region that names no DB instance at all, AWS refuses the STOP with HTTP 400, Code InvalidDBInstanceState, Message `DB Instance <SourceDBInstanceArn> is not replicating to the current region.` — the fixed text is `DB Instance ` … ` is not replicating to the current region.` and the only variable part is the ARN copied verbatim from the request. The question the STOP leg asks is about the destination Region's replication record, not about the existence of the source: nothing is replicating into the current Region, so the state, not the lookup, is what is refused. The START leg of the same pair does refuse the identical ARN with DBInstanceNotFound and the Region-qualified sentence `Requested DB Instance <identifier> not found in source region <region>` (that half of the check passes), so the divergence is specific to STOP.

Emulator: STOP answers the same ARN with HTTP 404, Code DBInstanceNotFound, Message `Requested DB Instance sim2real-dbi-<suffix> not found in source region us-west-2` — the START leg's refusal, because the handler checks `store.db_instances.contains_key((source.region, source.identifier))` and returns DBInstanceNotFoundFault before it ever reads the destination Region's replicated-backup record. The InvalidDBInstanceStateFault branch (and its correctly worded `backup_replication_not_to_this_region_message`) is therefore reachable only when the source instance happens to exist.

Why: a client that stops backup replication for an instance that has since been deleted — the normal cleanup path, since the replicated backups are retained after the source goes away — gets a 404 DBInstanceNotFound where AWS gives a 400 InvalidDBInstanceState. Error-handling code keyed on those codes (treat 'not replicating' as idempotent success, treat 'not found' as a caller/ARN bug, or retry/alarm differently per status class) takes the wrong branch, and the HTTP status class differs (404 vs 400).

Fix: the refusal ordering in the operation's handler — services/service-com-amazonaws-rds-amazonrdsv19/src/ops/stop_db_instance_automated_backups_replication.rs. The destination Region's replication record must be consulted before the source instance is resolved, so that an ARN with no replication in force into the Region of the call is refused as InvalidDBInstanceStateFault regardless of whether the source instance still exists; DBInstanceNotFoundFault stays reserved for the START leg's reading. The malformed-ARN parameter refusal ahead of both is unaffected.

Traces: rds.automated-backups-replication-nonexistent-source-instance-rejected.

## Evidence
Check rds.automated-backups-replication-nonexistent-source-instance-rejected, assertion at check_rds_automated_backups_replication_nonexistent_source_instance_rejected.py line 58:

AssertionError: Stop on the same ARN: expected InvalidDBInstanceState, got {'Type': 'Sender', 'Code': 'DBInstanceNotFound', 'Message': 'Requested DB Instance sim2real-dbi-93661ad99940 not found in source region us-west-2'}

Expected (AWS): HTTP 400, Error.Code = InvalidDBInstanceState, Error.Message = `DB Instance arn:aws:rds:<region>:<account>:db:<identifier> is not replicating to the current region.` (fixed text `DB Instance ` + `is not replicating to the current region.`; the ARN is the request's SourceDBInstanceArn).
Actual (emulator): HTTP 404, Error.Code = DBInstanceNotFound, Error.Message = `Requested DB Instance <identifier> not found in source region <region>` (the START leg's sentence; identifier and region come from the ARN).

The same check's earlier assertions pass: StartDBInstanceAutomatedBackupsReplication on that ARN correctly returns DBInstanceNotFound with the `Requested DB Instance … not found in source region …` message, and the unfiltered DescribeDBInstances positive control succeeds — so the emulator is reachable and only the STOP leg's classification diverges.

Handler source showing the ordering: stop_db_instance_automated_backups_replication.rs lines 206-221 return DBInstanceNotFoundFault on a missing `db_instances` entry, ahead of the `replicated_instance_backup_from(&destination, &source)` read at lines 229-244 that produces InvalidDBInstanceStateFault.

## Steps to Reproduce
1. Point an rds client at the emulator in a Region (e.g. us-west-2) for the run's account.
2. DescribeDBInstances(MaxRecords=20) as a positive control — it succeeds.
3. Build an ARN for an instance that does not exist: arn:aws:rds:<region>:<account>:db:<unused-identifier>.
4. Call StartDBInstanceAutomatedBackupsReplication(SourceDBInstanceArn=<that ARN>) — the emulator refuses with DBInstanceNotFound / `Requested DB Instance <identifier> not found in source region <region>`, which matches AWS.
5. Call StopDBInstanceAutomatedBackupsReplication(SourceDBInstanceArn=<the same ARN>). AWS refuses with HTTP 400 InvalidDBInstanceState and `DB Instance <ARN> is not replicating to the current region.`; the emulator instead returns HTTP 404 DBInstanceNotFound with the START leg's message.
