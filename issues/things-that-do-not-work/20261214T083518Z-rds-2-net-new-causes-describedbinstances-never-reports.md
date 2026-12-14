Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.ca-certificate-identifier-round-trip rds.modify-instance-pending-engine-version-target-queued-and-withdrawn rds.modify-apply-immediately-false-pending-modified-values rds.modify-apply-immediately-true-clears-a-prior-deferred-class-change rds.modify-instance-weak-master-password-rejected
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.ca-certificate-identifier-round-trip|run#16|AssertionError|assert pending_after.get("CACertificateIdentifier") == candidate, (
Issue-Key: rds.modify-instance-pending-engine-version-target-queued-and-withdrawn|run#13|AssertionError|assert instance.get("PendingModifiedValues", {}).get("EngineVersion") == _MAJOR_TARGET, (
Issue-Key: rds.modify-apply-immediately-false-pending-modified-values|_poll#13|Timeout|time.sleep(interval_s)
Issue-Key: rds.modify-apply-immediately-true-clears-a-prior-deferred-class-change|_poll#13|Timeout|time.sleep(interval_s)
Issue-Key: rds.modify-instance-weak-master-password-rejected|run#17|AssertionError|assert settled["DBInstanceStatus"] == "available", (
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 938af9fa01bea83d3c66b89321fcc15863355bef

# rds: 2 net-new causes — DescribeDBInstances never reports PendingModifiedValues (deferred changes are invisible after the ModifyDBInstance response), and a password-only modify flips DBInstanceStatus to 'modifying'

> _Note: this issue was identified against the code base at commit `938af9fa01bea83d3c66b89321fcc15863355bef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyDBInstance

## Description
Two net-new root causes in the RDS DB-instance modify/pending surface, both grounded in failing behavioral checks of this suite. No open issue covers either: the closest open items (20261207T055639Z-rds-2-net-new-causes-applypendingmaintenanceaction-refuses-an.md, 20261210T024240Z-rds-7-net-new-causes-in-the-parameter.md) are about ApplyPendingMaintenanceAction's refusal and the parameter-group/engine-version catalog, not about where PendingModifiedValues is stored or how a password change moves DBInstanceStatus.

Cause 1 of 2: PendingModifiedValues exists only inside the ModifyDBInstance response, not in the instance's state — every independent DescribeDBInstances reports it as empty.
AWS: Smithy — structure PendingModifiedValues is documented as "This data type is used as a response element in the ModifyDBInstance operation and contains changes that will be applied during the next maintenance window", and it is reachable from DBInstance$PendingModifiedValues, which DescribeDBInstances returns inside DBInstances[]. Smithy: ModifyDBInstanceMessage$ApplyImmediately — "If this parameter is disabled, changes to the DB instance are applied during the next maintenance window." So on real RDS a deferred change (CACertificateIdentifier, EngineVersion, DBInstanceClass, AllocatedStorage, …) is parked on the instance record and is readable by ANY later DescribeDBInstances until it is applied; a change applied immediately clears the entry again. The queued member is the one the request named, carrying the value the request asked for.
Emulator: ModifyDBInstance's own response does carry PendingModifiedValues with the requested member (the check that asserts that in the mutation response passes), but a subsequent, independent DescribeDBInstances for the same identifier returns PendingModifiedValues == {}. Observed: "CACertificateIdentifier not preserved on subsequent describe: {}" (ca-certificate-identifier-round-trip) and "an independent DescribeDBInstances reports PendingModifiedValues {}, expected EngineVersion '14.20'" (modify-instance-pending-engine-version-target-queued-and-withdrawn). The two ApplyImmediately=False class-change checks never reach a verdict for the same reason: they poll DescribeDBInstances for PendingModifiedValues.DBInstanceClass == the requested class and the entry never appears, so the poll runs to its 300 s bound and the check is killed at the per-check cap ("Check timed out after 60.0s") — on a faithful target that poll returns on its first probe.
Why: a client cannot observe, confirm or withdraw a deferred modification. Console/CLI/CDK flows that modify with ApplyImmediately=False and then read back to confirm the change is queued see nothing queued and conclude the request was lost; a client that waits for PendingModifiedValues to clear as its convergence signal (the documented signal for a no-outage change) sees it clear instantly and proceeds against an instance that has not been changed; and re-requesting the current value to withdraw a queued change cannot be verified.
Fix: the ModifyDBInstance handler and the DB-instance state — the pending set must be written onto the stored instance record (and cleared when the change is applied or withdrawn), and the DBInstance serializer used by DescribeDBInstances must emit it, rather than the pending map being synthesized in the mutation response only.
Traces: rds.ca-certificate-identifier-round-trip, rds.modify-instance-pending-engine-version-target-queued-and-withdrawn, rds.modify-apply-immediately-false-pending-modified-values, rds.modify-apply-immediately-true-clears-a-prior-deferred-class-change.

Cause 2 of 2: a password-only ModifyDBInstance moves the instance to DBInstanceStatus 'modifying' instead of leaving it 'available'.
AWS: Smithy — ModifyDBInstanceMessage$MasterUserPassword: "Changing this parameter doesn't result in an outage and the change is asynchronously applied as soon as possible. Between the time of the request and the completion of the request, the MasterUserPassword element exists in the PendingModifiedValues element of the operation response." A password-only change therefore never takes the instance out of 'available'; the only observable transition is MasterUserPassword appearing in, and then leaving, PendingModifiedValues.
Emulator: after ModifyDBInstance(MasterUserPassword=<valid >=8-char password>, ApplyImmediately=True) on an available postgres instance, DescribeDBInstances reports DBInstanceStatus 'modifying' once the pending password entry is gone — "instance was not 'available' once the accepted password change cleared as applied: 'modifying'". (The negative half of the same check passes: the too-short password is correctly refused InvalidParameterValue with "The parameter MasterUserPassword is not a valid password because it is shorter than 8 characters." — fixed text, with the member name MasterUserPassword and the 8-character floor coming from the request and the engine's rule.)
Why: clients gate on DBInstanceStatus == 'available' before connecting or before issuing the next modify. An instance parked in 'modifying' after a routine credential rotation makes every such waiter block until its own timeout, and makes follow-up modifies look like they must be refused with InvalidDBInstanceState.
Fix: the ModifyDBInstance handler's status transition — the set of attributes that cause an outage must not include MasterUserPassword, so a password-only change leaves DBInstanceStatus untouched (and the instance must settle back to 'available' in any case once the change is applied).
Traces: rds.modify-instance-weak-master-password-rejected.

## Evidence
Cause 1 — expected: after ModifyDBInstance(..., ApplyImmediately=False or a deferred attribute), an independent DescribeDBInstances(DBInstanceIdentifier=<id>) returns DBInstances[0].PendingModifiedValues containing the requested member and value (e.g. CACertificateIdentifier=<the requested CA id>, EngineVersion=<the requested target version>, DBInstanceClass=<the requested class>), while the live attribute keeps its old value. Actual: the ModifyDBInstance response echoes the pending member, but DescribeDBInstances returns PendingModifiedValues == {}.
  - rds.ca-certificate-identifier-round-trip: AssertionError "CACertificateIdentifier not preserved on subsequent describe: {}" (the preceding assert on the ModifyDBInstance response's PendingModifiedValues passed).
  - rds.modify-instance-pending-engine-version-target-queued-and-withdrawn: AssertionError "an independent DescribeDBInstances reports PendingModifiedValues {}, expected EngineVersion '14.20'".
  - rds.modify-apply-immediately-false-pending-modified-values and rds.modify-apply-immediately-true-clears-a-prior-deferred-class-change: killed at the per-check cap ("Check timed out after 60.0s") inside the poll `_poll(lambda: _pending(rds, inst_id), lambda p: p.get('DBInstanceClass') == 'db.t3.small', timeout_s=300, interval_s=10)` — the pending entry never appears on describe, so the bounded poll never returns early.

Cause 2 — expected: ModifyDBInstance with only MasterUserPassword (a password meeting the engine's length rule) leaves DBInstanceStatus == 'available' throughout; the password appears in PendingModifiedValues.MasterUserPassword and then disappears. Actual: once the pending entry is gone, DescribeDBInstances reports DBInstanceStatus 'modifying' — AssertionError "instance was not 'available' once the accepted password change cleared as applied: 'modifying'" (rds.modify-instance-weak-master-password-rejected, line 73).

## Steps to Reproduce
Cause 1:
1. CreateDBSubnetGroup over the run's subnets; CreateDBInstance(DBInstanceIdentifier=<id>, Engine=postgres, DBInstanceClass=db.t3.micro, AllocatedStorage=20, MasterUsername/MasterUserPassword set, BackupRetentionPeriod=0, PubliclyAccessible=false) and wait for DBInstanceStatus 'available'.
2. ModifyDBInstance(DBInstanceIdentifier=<id>, CACertificateIdentifier=<an RSA CA id from DescribeCertificates other than the current one>) — note the response's DBInstance.PendingModifiedValues carries CACertificateIdentifier.
3. DescribeDBInstances(DBInstanceIdentifier=<id>) → DBInstances[0].PendingModifiedValues is {} instead of {"CACertificateIdentifier": <the requested id>}.
4. Same with ModifyDBInstance(DBInstanceIdentifier=<id>, EngineVersion=<a newer major version>) or ModifyDBInstance(DBInstanceIdentifier=<id>, DBInstanceClass=db.t3.small, ApplyImmediately=False): the mutation response shows the pending member, every later describe shows {}.

Cause 2:
1. Create an available postgres DB instance as above.
2. ModifyDBInstance(DBInstanceIdentifier=<id>, MasterUserPassword="weak1", ApplyImmediately=True) → correctly refused InvalidParameterValue "The parameter MasterUserPassword is not a valid password because it is shorter than 8 characters."
3. ModifyDBInstance(DBInstanceIdentifier=<id>, MasterUserPassword=<a valid >=8-character password>, ApplyImmediately=True).
4. DescribeDBInstances(DBInstanceIdentifier=<id>) → DBInstanceStatus is 'modifying'; expected 'available' (a password change causes no outage).
