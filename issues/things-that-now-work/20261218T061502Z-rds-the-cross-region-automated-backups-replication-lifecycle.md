Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.cross-region-automated-backups-replication-start-list-stop
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 395ecf43d0b54c381acbcc4f7416cfdc1f1941bf

# rds: the cross-Region automated-backups replication lifecycle never settles — Start/list/Stop/Delete reaches no verdict within the check budget

> _Note: this issue was identified against the code base at commit `395ecf43d0b54c381acbcc4f7416cfdc1f1941bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDBInstanceAutomatedBackupsReplication

## Description
Cause 1 of 1: the cross-Region automated-backups replication lifecycle (create an unencrypted instance, StartDBInstanceAutomatedBackupsReplication in a second Region, read the replicated backup there, see the source list the replication, Stop it, refuse the second Stop, delete the retained backup) never reaches a verdict — the check's process is killed at its budget while polling, so not one of these steps is observed to settle. Failing check id: rds.cross-region-automated-backups-replication-start-list-stop.

AWS: Smithy (com.amazonaws.rds#AmazonRDSv19) — StartDBInstanceAutomatedBackupsReplication takes required SourceDBInstanceArn plus BackupRetentionPeriod/KmsKeyId/Tags and returns DBInstanceAutomatedBackup; it models DBInstanceNotFoundFault (client, HTTP 404, awsQueryError DBInstanceNotFound), InvalidDBInstanceStateFault (client, HTTP 400, awsQueryError InvalidDBInstanceState), InvalidDBInstanceAutomatedBackupStateFault, DBInstanceAutomatedBackupQuotaExceededFault, KMSKeyNotAccessibleFault and StorageTypeNotSupportedFault. StopDBInstanceAutomatedBackupsReplication takes required SourceDBInstanceArn, returns DBInstanceAutomatedBackup and models only DBInstanceNotFoundFault (404) and InvalidDBInstanceStateFault (400). DescribeDBInstanceAutomatedBackups is paginated on Marker/DBInstanceAutomatedBackups and models DBInstanceAutomatedBackupNotFoundFault (404). Recorded behavior for the rest: the source instance reaches DBInstanceStatus 'available' and initially lists DBInstanceAutomatedBackupsReplications as empty; Start answers a backup whose Status is 'pending' or 'replicating', whose DBInstanceArn and DbiResourceId are the source's, whose Region is the SOURCE Region and whose ARN has the destination-Region auto-backup form; the replicated backup then reaches Status 'replicating' and is listed once in the destination's unfiltered listing; the source lists exactly that replication ARN until Stop empties it; a second Stop is refused InvalidDBInstanceState with the message 'DB Instance <arn> is not replicating to the current region.' (that sentence is the fixed text; <arn> is the SourceDBInstanceArn from the request); the stopped backup survives Stop and only DeleteDBInstanceAutomatedBackup makes it read DBInstanceAutomatedBackupNotFound. Each of those transitions settles in bounded time.

Emulator: the replay reports exactly 'the check timed out: its process outlived its 60s budget and was killed'. Every wait in this scenario exits as soon as its condition holds (no fixed sleeps), so the kill means some stage never converged: the process was still polling when it was terminated and no assertion was reached — neither the Start response's shape, nor the destination listing, nor the source's replication list, nor the second Stop's refusal was graded. Hypothesis: either the source instance never reaches 'available', or the replicated backup never leaves its initial status / is not visible to a client in the destination Region, so the poll loops never finish.

Why: a client that replicates an instance's automated backups to a second Region and waits on the documented states — the source becoming 'available', the replicated backup becoming 'replicating', the source listing then emptying its DBInstanceAutomatedBackupsReplications, the backup disappearing after DeleteDBInstanceAutomatedBackup — never observes any of them and hangs; its disaster-recovery setup can neither be confirmed nor torn down, and the refusal AWS gives for a second Stop is never seen.

Fix: the cross-Region automated-backup lifecycle behind StartDBInstanceAutomatedBackupsReplication / StopDBInstanceAutomatedBackupsReplication / DescribeDBInstanceAutomatedBackups / DeleteDBInstanceAutomatedBackup — the state machine that advances a replicated backup to 'replicating' and makes it readable from the destination Region, the projection of DBInstanceAutomatedBackupsReplications onto the source instance, and the DB-instance lifecycle that must reach 'available' before any of it runs.

Traces: rds.cross-region-automated-backups-replication-start-list-stop (killed at its 60 s budget, no assertion reached). The open issue 20261217T020504Z-rds-6-net-new-refusal-causes-the-non.md covers the NEGATIVE Stop case (its code) and the absent-source refusal, but carries no replay key for this happy-path lifecycle, so this failure is filed here and that issue is named rather than assumed to cover it.

## Evidence
Expected (AWS): the source instance reaches 'available' with DBInstanceAutomatedBackupsReplications == []; StartDBInstanceAutomatedBackupsReplication in the second Region returns a DBInstanceAutomatedBackup with Status pending|replicating, Region = the source Region, the source's DBInstanceArn/DbiResourceId, the requested BackupRetentionPeriod and an auto-backup ARN in the destination Region; the backup reaches Status 'replicating' and appears exactly once in the destination's DescribeDBInstanceAutomatedBackups listing; the source lists that replication ARN and then empties it after Stop; a second Stop is refused InvalidDBInstanceState / 'DB Instance <arn> is not replicating to the current region.'; the retained backup reads DBInstanceAutomatedBackupNotFound only after DeleteDBInstanceAutomatedBackup.
Actual (emulator): 'Error: the check timed out: its process outlived its 60s budget and was killed' — the scenario was still polling for one of those states when killed, so no Start/list/Stop/Delete behavior was observed at all.

## Steps to Reproduce
1. CreateDBInstance (postgres, db.t4g.micro, StorageEncrypted=false, BackupRetentionPeriod=1) on a DB subnet group and poll DescribeDBInstances until DBInstanceStatus is 'available'.
2. With an RDS client in a second Region, call StartDBInstanceAutomatedBackupsReplication(SourceDBInstanceArn=<the instance ARN>, BackupRetentionPeriod=3).
3. Poll DescribeDBInstanceAutomatedBackups(DBInstanceAutomatedBackupsArn=<returned ARN>) in that Region until Status is 'replicating', and DescribeDBInstances on the source until DBInstanceAutomatedBackupsReplications lists that ARN.
4. Call StopDBInstanceAutomatedBackupsReplication(SourceDBInstanceArn=<the instance ARN>), poll until the source's replication list is empty, then call it a second time, then DeleteDBInstanceAutomatedBackup and poll until the backup reads DBInstanceAutomatedBackupNotFound.
Observed: the polling never completes — the process is killed at the check budget, so steps 2-4 are never graded. Expected: each transition settles in bounded time and the second Stop is refused with InvalidDBInstanceState.
