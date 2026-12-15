Issue-Source: trace-sweep-divergence
Issue-Trace: rds-aurora-cluster-retained-automated-backup-delete
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-aurora-cluster-retained-automated-backup-delete
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeDBClusterAutomatedBackups|2xx->2xx|$.DescribeDBClusterAutomatedBackupsResponse.DescribeDBClusterAutomatedBackupsResult.DBClusterAutomatedBackups.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn
Issue-Key: rds|DeleteDBClusterAutomatedBackup|2xx->2xx|$.DeleteDBClusterAutomatedBackupResponse.DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 50836b9ded7375e914e1fe12bed3fb814b45b860

# rds: the DBClusterAutomatedBackupsArn both cluster-automated-backup operations publish does not match the recorded ARN

> _Note: this issue was identified against the code base at commit `50836b9ded7375e914e1fe12bed3fb814b45b860`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBClusterAutomatedBackups

## Description
Both operations of the DB-cluster automated-backup plane publish a `DBClusterAutomatedBackup$DBClusterAutomatedBackupsArn` that the corpus's recorded value for that member does not match. The two causes below are the SAME fault seen through the two envelopes that carry the shape (the report and the delete acknowledgement), and both are reached from the one projection `RetainedClusterBackupRecord::to_wire` / `to_wire_deleted`.

Cause 1 of 2: DescribeDBClusterAutomatedBackups reports a retained backup whose DBClusterAutomatedBackupsArn is not the recorded ARN (fixture rds-aurora-cluster-retained-automated-backup-delete, step task#5).
  AWS: recorded behavior only. The Smithy model constrains nothing here — `DBClusterAutomatedBackup$DBClusterAutomatedBackupsArn` targets plain `String` with no @pattern/@length, and its documentation is only "The Amazon Resource Name (ARN) for the automated backups" (Smithy: shape com.amazonaws.rds#DBClusterAutomatedBackup, member DBClusterAutomatedBackupsArn; operation DescribeDBClusterAutomatedBackups -> DBClusterAutomatedBackupMessage). So the requirement for this member is the recording: the replayed step carries a recorded ARN for it whose value the corpus asserts by SHAPE rather than literally, and the emulator's value is not of that shape. The recorded status for the step is 200 and the emulator also answers 200, so the divergence is purely the value of this member. AWS's own contract does tie the ARN to the backup it names: DeleteDBClusterAutomatedBackup documents that it "Deletes automated backups using the DbClusterResourceId value of the source DB cluster or the Amazon Resource Name (ARN) of the automated backups", so whatever ARN this member reports must be an identifier that call accepts back.
  Emulator: it does not carry a recorded/minted identifier for the backup at all. `cluster_automated_backup_arn(region, resource_id)` DERIVES the ARN from the source cluster, as `arn:aws:rds:<region>:<account>:cluster-auto-backup:<DbClusterResourceId>` — the resource-id segment is literally the source cluster's `DbClusterResourceId`, the same value the envelope reports beside the ARN. On this replay that produced `arn:aws:rds:us-west-2:000000000000:cluster-auto-backup:cluster-ZTPQM5DB3G5YANZSSIB44BWZR6` where the step's recorded value is a shaped ARN the comparator refused to match (replay detail: `$.DescribeDBClusterAutomatedBackupsResponse.DescribeDBClusterAutomatedBackupsResult.DBClusterAutomatedBackups.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:rds:us-west-2:000000000000:cluster-auto-backup:cluster-ZTPQM5DB3G5YANZSSIB44BWZR6')`). Of that produced value only `arn:aws:rds:` and `:cluster-auto-backup:` are fixed text the emulator authors; the region, the account id and the resource-id segment are values taken from the request's credential scope, the emulator's ambient account and the stored cluster record, so no part of the quoted string is itself the requirement — the TEMPLATE is.
  Hypothesis: AWS names a cluster automated backup by an identifier of the backup's own, minted when the delete retains it, rather than by re-using the source cluster's `DbClusterResourceId` — the way the DB INSTANCE plane does, where the automated backup's ARN carries its own `ab-…` id and not the instance's `db-…` resource id. The emulator's source comment at services/service-com-amazonaws-rds-amazonrdsv19/src/state/cluster_automated_backups.rs:212-228 states the opposite as a deliberate choice ("It is NOT the separate `ab-` automated-backup id of the DB INSTANCE plane"), and the recording is what contradicts it. The fixer should read the recorded ARN for this step and make the emulator publish an identifier of that form instead of a function of the cluster's resource id.
  Why: the ARN is the handle AWS documents for this resource — DeleteDBClusterAutomatedBackup accepts it in place of `DbClusterResourceId`, and tagging/IAM policies are written against it. A client that reads the ARN out of a describe and matches it against the ARN AWS would have returned, stores it, or asserts on its form, gets a value no AWS account ever produces; a policy or an audit record keyed on it names a resource that does not exist.
  Fix: the `DBClusterAutomatedBackup` projection in this service's state — `RetainedClusterBackupRecord::to_wire` and the `cluster_automated_backup_arn` helper it calls — together with whatever mints the backup's identity when `DeleteDBCluster` retains the backup (and the matching live-cluster projection `DbClusterRecord::automated_backup_arn`, so both sources keep agreeing). `cluster_resource_id_named_by`, which reads the id back OUT of the ARN for DeleteDBClusterAutomatedBackup's input, has to be changed with it so minting and parsing stay one rule.
  Traces: rds-aurora-cluster-retained-automated-backup-delete#task#5 (cluster 1 of 1 in this cluster). Source: services/service-com-amazonaws-rds-amazonrdsv19/src/state/cluster_automated_backups.rs:128-130, :143-191, :229-235, :238, :242, :257-262.

Cause 2 of 2: DeleteDBClusterAutomatedBackup acknowledges the removal with the same non-matching DBClusterAutomatedBackupsArn (fixture rds-aurora-cluster-retained-automated-backup-delete, step task#6).
  AWS: recorded behavior only, same member and same model facts (Smithy: operation DeleteDBClusterAutomatedBackup, input DbClusterResourceId required, output DBClusterAutomatedBackup; errors DBClusterAutomatedBackupNotFoundFault 404, InvalidDBClusterAutomatedBackupStateFault 400). The recorded step is a 200 whose `DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn` is a shaped ARN; the emulator answers 200 as well, so again only this member diverges.
  Emulator: `to_wire_deleted` overrides only `Status` and `RestoreWindow` and otherwise reuses `to_wire`, so it republishes the identical derived ARN `arn:aws:rds:<region>:<account>:cluster-auto-backup:<DbClusterResourceId>` — on this replay `arn:aws:rds:us-west-2:000000000000:cluster-auto-backup:cluster-ZTPQM5DB3G5YANZSSIB44BWZR6` (replay detail: `$.DeleteDBClusterAutomatedBackupResponse.DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:rds:us-west-2:000000000000:cluster-auto-backup:cluster-ZTPQM5DB3G5YANZSSIB44BWZR6')`).
  Why: a client that deletes a retained backup and records the ARN of what it deleted — the usual way an inventory or an audit trail is kept — records an identifier AWS never issued, and cannot correlate it with the ARN the earlier describe should have shown.
  Fix: the same projection and ARN helper as cause 1; this envelope needs no second rule once `to_wire` publishes the right identifier, which is why the two are one bundle rather than two issues.
  Traces: rds-aurora-cluster-retained-automated-backup-delete#task#6 (cluster 1 of 1 in this cluster). Source: services/service-com-amazonaws-rds-amazonrdsv19/src/state/cluster_automated_backups.rs:203-209; handler services/service-com-amazonaws-rds-amazonrdsv19/src/ops/delete_db_cluster_automated_backup.rs:226-228.

No open issue covers this member. The nearest open rds issues are about other members of the cluster envelopes — '20261108T233943Z-rds-db-cluster-envelopes-report-the-emulator-s-random.md' and '20261216T000000Z-rds-a-served-engines-published-port-is-the-core-listeners.md' both concern DBCluster.Port, and '20261214T113325Z-rds-stopdbinstanceautomatedbackupsreplication-answers-invaliddbinstancestate-400-for-a-source-db.md' concerns the DB INSTANCE backup-replication refusal — none of them carries a replay key for these two steps, and the replay report lists both clusters with an empty `owned_by`.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 141 fixtures replayed, 1447 steps, 1164 passed, 61 divergence clusters; these are the only two clusters with empty `stub_path` AND empty `owned_by`).

Cause 1 — fixture `rds-aurora-cluster-retained-automated-backup-delete`, step `task#5`, operation DescribeDBClusterAutomatedBackups, verdict mismatch:
  expected_status 200, actual_status 200
  detail: $.DescribeDBClusterAutomatedBackupsResponse.DescribeDBClusterAutomatedBackupsResult.DBClusterAutomatedBackups.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:rds:us-west-2:000000000000:cluster-auto-backup:cluster-ZTPQM5DB3G5YANZSSIB44BWZR6')
  divergence_key: service=rds|DescribeDBClusterAutomatedBackups|status=200->200|keys=$.DescribeDBClusterAutomatedBackupsResponse.DescribeDBClusterAutomatedBackupsResult.DBClusterAutomatedBackups.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn
  affected_count: 1 (['rds-aurora-cluster-retained-automated-backup-delete#task#5'])

Cause 2 — fixture `rds-aurora-cluster-retained-automated-backup-delete`, step `task#6`, operation DeleteDBClusterAutomatedBackup, verdict mismatch:
  expected_status 200, actual_status 200
  detail: $.DeleteDBClusterAutomatedBackupResponse.DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:rds:us-west-2:000000000000:cluster-auto-backup:cluster-ZTPQM5DB3G5YANZSSIB44BWZR6')
  divergence_key: service=rds|DeleteDBClusterAutomatedBackup|status=200->200|keys=$.DeleteDBClusterAutomatedBackupResponse.DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn
  affected_count: 1 (['rds-aurora-cluster-retained-automated-backup-delete#task#6'])

Expected (both causes): the `DBClusterAutomatedBackupsArn` the recording carries for the retained backup — an ARN of the form the real service issues for this resource, which DeleteDBClusterAutomatedBackup also accepts in place of `DbClusterResourceId`.
Actual (both causes): an ARN the emulator DERIVES from the source cluster, `arn:aws:rds:<region>:<account>:cluster-auto-backup:<DbClusterResourceId>`. The fixed text it authors is `arn:aws:rds:` and `:cluster-auto-backup:`; `us-west-2` comes from the request's credential scope, `000000000000` is the emulator's ambient account id and `cluster-ZTPQM5DB3G5YANZSSIB44BWZR6` is the stored cluster's resource id — per-run values, not part of the requirement.

Model evidence (smithy_query, model_path services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json):
  shape DBClusterAutomatedBackup -> member DBClusterAutomatedBackupsArn: {"target": "String", "doc": "<p>The Amazon Resource Name (ARN) for the automated backups.</p>"} — no pattern, length or format trait, hence "recorded behavior only".
  operation DeleteDBClusterAutomatedBackup -> input {"DbClusterResourceId": required}, output {"DBClusterAutomatedBackup"}; operation DescribeDBClusterAutomatedBackups -> output {"Marker", "DBClusterAutomatedBackups"}.

Source evidence (the single origin of both causes):
  services/service-com-amazonaws-rds-amazonrdsv19/src/state/cluster_automated_backups.rs:229-235 — `cluster_automated_backup_arn` builds `emulator_arn(ARN_NAMESPACE, region, "cluster-auto-backup:<resource_id>")`.
  :238 — `CLUSTER_AUTOMATED_BACKUP_RESOURCE = "cluster-auto-backup"`; :242 — `CLUSTER_AUTOMATED_BACKUP_ARN_SEGMENT = ":cluster-auto-backup:"`.
  :128-130 — `RetainedClusterBackupRecord::automated_backup_arn` is that function of `region` + `resource_id`.
  :147 — `to_wire` sets `db_cluster_automated_backups_arn: Some(self.automated_backup_arn())` (cause 1).
  :203-209 — `to_wire_deleted` reuses `to_wire` unchanged for this member (cause 2).
  :257-262 — `cluster_resource_id_named_by` parses the id back out of that same segment, so the mint and the parse must change together.
  services/service-com-amazonaws-rds-amazonrdsv19/src/ops/delete_db_cluster_automated_backup.rs:226-228 — the delete handler answers `removed.to_wire_deleted()`.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from the checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1). Both causes live in fixture `rds-aurora-cluster-retained-automated-backup-delete`, which creates an Aurora DB cluster, deletes it with `DeleteAutomatedBackups` turned off so the automated backup is RETAINED, then reads and reclaims that backup.
3. Cause 1 — step `task#5`: DescribeDBClusterAutomatedBackups for the deleted cluster's `DbClusterResourceId`. The step answers 200 and the single `DBClusterAutomatedBackup` member `DBClusterAutomatedBackupsArn` diverges from the recorded ARN; the emulator serves `arn:aws:rds:<request-region>:<ambient-account>:cluster-auto-backup:<the cluster's DbClusterResourceId>`.
4. Cause 2 — step `task#6`: DeleteDBClusterAutomatedBackup with that same `DbClusterResourceId`. The step also answers 200 and republishes the identical derived ARN in `DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn`.
5. To confirm a fix, re-replay `rds-aurora-cluster-retained-automated-backup-delete#task#5` AND `rds-aurora-cluster-retained-automated-backup-delete#task#6`; both must pass. Re-replay the rest of the fixture too, since `cluster_resource_id_named_by` resolves the ARN spelling of the input and the live-cluster projection publishes the same ARN.
