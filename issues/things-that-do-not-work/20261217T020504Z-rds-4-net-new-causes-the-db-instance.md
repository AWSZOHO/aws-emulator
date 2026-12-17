Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.publicly-accessible-instance-endpoint-resolves-private-in-vpc-public-outside-and-has-no-aaaa-answer rds.point-in-time-restore-data-query-round-trip rds.mysql-autocommit-off-update-without-start-transaction-is-undone-by-rollback rds.cross-region-automated-backups-replication-start-list-stop rds.cloudwatch-logs-export-delivers-only-while-enabled
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.publicly-accessible-instance-endpoint-resolves-private-in-vpc-public-outside-and-has-no-aaaa-answer|run#24|AssertionError|assert host.startswith(f"{ident}."), f"endpoint name {host!r} does not begin with the identifier label"
Issue-Key: rds.point-in-time-restore-data-query-round-trip|run#30|AssertionError|assert early_msg == expected_early, (
Issue-Key: rds.mysql-autocommit-off-update-without-start-transaction-is-undone-by-rollback|run#51|AssertionError|assert own_kept == "committed", f"under autocommit=1 ROLLBACK left {own_kept!r}, expected 'committed'"
Issue-Key: rds.cloudwatch-logs-export-delivers-only-while-enabled|run#27|Timeout|conn.close()
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: ac99f90b8f7e21ade2b771a3e552926632cf4b6c

# rds: 4 net-new causes — the DB instance endpoint is published as 127.0.0.1, the PITR earliest-restorable bound ignores the retention period, a MySQL ROLLBACK undoes an autocommitted UPDATE, and two long-running control flows never settle

> _Note: this issue was identified against the code base at commit `ac99f90b8f7e21ade2b771a3e552926632cf4b6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBInstances

## Description
Four net-new root causes spanning endpoint publication, point-in-time-restore bounds, the MySQL data plane and two flows that never reach a verdict.

Cause 1 of 4: DBInstance.Endpoint.Address is a bare loopback IP rather than a DNS name.
AWS: recorded behavior only — DBInstance.Endpoint.Address is a DNS name whose leading label is the DBInstanceIdentifier, followed by an account-scoped label, the region and the rds domain. A publicly accessible instance's name resolves to a private address inside the VPC and a public one outside, and has no AAAA answer.
Emulator: Endpoint.Address is '127.0.0.1' — not a name at all, so it does not begin with the identifier label and nothing about it can be resolved or split-horizon tested.
Why: every client that resolves the endpoint, applies a split-horizon expectation, or validates a TLS name against it is broken; a loopback literal is also indistinguishable between instances. (Open issues 20261105T090000Z-rds-a-db-instance-publishes-the-listeners-port-not-the-requested-port and 20261123T132332Z-rds-a-served-engine-s-dbinstance-endpoint-address describe this publication family from other checks; neither owns this check's replay key.)
Fix: the DBInstance endpoint serializer/state that builds Endpoint.Address, and the name publication behind it.
Traces: rds.publicly-accessible-instance-endpoint-resolves-private-in-vpc-public-outside-and-has-no-aaaa-answer.

Cause 2 of 4: the point-in-time-restore lower bound is computed as LatestRestorableTime, not LatestRestorableTime minus the retention period.
AWS: recorded behavior only — restoring to a time before the window is refused with 'The specified instance cannot be restored to a time earlier than <lower-bound> because its backup retention period is set to <n> days.' The fixed text is 'The specified instance cannot be restored to a time earlier than ' and ' because its backup retention period is set to ' / ' days.'; the lower bound is LatestRestorableTime minus the instance's BackupRetentionPeriod in days, and <n> is that retention period.
Emulator: the message names a lower bound equal to the instance's LatestRestorableTime (same day), while still claiming a retention period of 1 day — so the stated bound contradicts the stated retention.
Why: the bound in the message is what a client uses to pick a legal RestoreToTime. Naming today's timestamp while declaring a one-day retention makes the whole restorable window unreachable and the message self-inconsistent.
Fix: the RestoreDBInstanceToPointInTime handler's window computation and its refusal message.
Traces: rds.point-in-time-restore-data-query-round-trip.

Cause 3 of 4: under MySQL autocommit=1, an explicit ROLLBACK undoes an already-committed UPDATE.
AWS: recorded behavior only — on an RDS MySQL instance with autocommit=1 and no START TRANSACTION, each UPDATE commits on its own; a following ROLLBACK is a no-op and the row keeps the updated value.
Emulator: after the ROLLBACK the row reads its pre-update value — the autocommitted write was reverted.
Why: this is the default transaction mode of MySQL. A client whose writes are autocommitted loses them whenever anything later issues a ROLLBACK, which is silent data loss rather than a protocol error.
Fix: the MySQL engine's transaction handling in the served data plane — a ROLLBACK must not span statements that already committed under autocommit.
Traces: rds.mysql-autocommit-off-update-without-start-transaction-is-undone-by-rollback.

Cause 4 of 4: two long-running RDS flows never settle, so they are killed at the per-check cap and reach no verdict.
AWS: recorded behavior only — both flows complete against AWS. The cross-Region automated-backups flow is Start in a second Region, the replicated backup reaching Status 'replicating' and being listed there, the source listing the replication, Stop emptying it and the retained backup deleting to not found. The CloudWatch log-export flow is an instance whose log export is enabled, a statement executed on the engine, the marker delivered to /aws/rds/instance/<id>/postgresql, then export disabled and delivery stopping.
Emulator: each check is killed at its budget with no assertion having fired — the flow never advances to a state the client can observe, so no step can be graded.
Why: a client driving either flow waits indefinitely on a state the emulator never publishes; from outside, the operation simply never finishes. (Open issues 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to and 20261215T180538Z-pi-a-pi-enabled-rds-db-instance-is record the same 'never settles' shape on other RDS chains; neither owns these replay keys.)
Fix: whichever of the DBInstanceAutomatedBackupsReplication state machine and the CloudWatch log-delivery pipeline stalls — each must advance its resource to the terminal state its own describe surface reports.
Traces: rds.cross-region-automated-backups-replication-start-list-stop, rds.cloudwatch-logs-export-delivers-only-while-enabled.

## Evidence
rds.publicly-accessible-instance-endpoint-resolves-private-in-vpc-public-outside-and-has-no-aaaa-answer — AssertionError: endpoint name '127.0.0.1' does not begin with the identifier label.

rds.point-in-time-restore-data-query-round-trip — AssertionError: the refusal must state the window's lower bound (LatestRestorableTime minus the 1-day retention) and attribute it to the retention period; expected 'The specified instance cannot be restored to a time earlier than 2026-12-16T01:30:40Z because its backup retention period is set to 1 days.', got 'The specified instance cannot be restored to a time earlier than 2026-12-17T01:29:56Z because its backup retention period is set to 1 days.' (the two timestamps are a day apart — the emulator used LatestRestorableTime itself as the bound).

rds.mysql-autocommit-off-update-without-start-transaction-is-undone-by-rollback — AssertionError: under autocommit=1 ROLLBACK left 'original', expected 'committed'.

rds.cross-region-automated-backups-replication-start-list-stop — Error: the check timed out: its process outlived its 60s budget and was killed.
rds.cloudwatch-logs-export-delivers-only-while-enabled — Error: Check timed out after 60.0s.

## Steps to Reproduce
1. Create a publicly accessible DB instance and read DescribeDBInstances — Endpoint.Address is '127.0.0.1' instead of '<DBInstanceIdentifier>.<...>.<region>.rds.amazonaws.com'.
2. Create a DB instance with BackupRetentionPeriod=1, wait for a LatestRestorableTime, then RestoreDBInstanceToPointInTime with a RestoreToTime before the window and compare the lower bound the refusal names with LatestRestorableTime minus 1 day.
3. On a served MySQL instance: SET autocommit=1; UPDATE a row; ROLLBACK; SELECT the row — it reads its pre-update value.
4. Drive StartDBInstanceAutomatedBackupsReplication in a second Region and poll the replicated backup for Status 'replicating'; separately, enable a CloudWatch log export, execute a marker statement and poll FilterLogEvents — neither flow ever reaches the state it must.
