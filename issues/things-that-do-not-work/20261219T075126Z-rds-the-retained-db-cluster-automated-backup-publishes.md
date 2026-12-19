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
Issue-Commit: 7f39c5873efaa21b1c9b4d36b6b2911dd3882ee2

# rds: the retained DB cluster automated backup publishes a DBClusterAutomatedBackupsArn that does not match AWS's shape

> _Note: this issue was identified against the code base at commit `7f39c5873efaa21b1c9b4d36b6b2911dd3882ee2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBClusterAutomatedBackups

## Description
2 causes, one defect: both envelopes that carry a DB cluster automated backup report a DBClusterAutomatedBackupsArn whose shape diverges from the recording's. The replay reports both clusters as unowned by any open issue.

Cause 1 of 2: DescribeDBClusterAutomatedBackups' DBClusterAutomatedBackupsArn fails the shape the recording asserts.
AWS: Smithy: DescribeDBClusterAutomatedBackups{DbClusterResourceId, DBClusterIdentifier, Filters, MaxRecords, Marker} -> DBClusterAutomatedBackupMessage{DBClusterAutomatedBackups, Marker}, error DBClusterAutomatedBackupNotFoundFault (404). DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn is documented as "The Amazon Resource Name (ARN) for the automated backups", and the structure also carries DbClusterResourceId, "The resource ID for the source DB cluster". Recorded behavior only for the value: this member is non-deterministic per run, so the fixture asserts its SHAPE rather than a literal (expected token '<shaped-not-asserted>'); the requirement is therefore the ARN form AWS publishes for a retained cluster automated backup — arn:<partition>:rds:<region>:<account-id>:cluster-auto-backup:<the source cluster's DbClusterResourceId> — and not any one recorded value.
Emulator: answers 200 and serves 'arn:aws:rds:us-west-2:000000000000:cluster-auto-backup:cluster-BIEDBDMXXDYQPWYGRBN05C30UM', which the replay reports as not conforming to that asserted shape (value_mismatch against '<shaped-not-asserted>'), while every other shaped member of the same envelope (e.g. DbClusterResourceId) conforms.
Why: a client that stores the automated backup's ARN and later passes it to a tagging, Backup-audit or policy call is handed an ARN AWS would not have minted, so the resource it names cannot be resolved and cross-referencing the backup with its source cluster's resource id fails.
Hypothesis (neither the model nor the recording states this): the ARN is composed from an automated-backup identifier minted independently of the source cluster, so its resource-id segment does not correlate with the DbClusterResourceId the same response reports; AWS composes the ARN from that cluster resource id.
Fix: the DescribeDBClusterAutomatedBackups handler's envelope builder / the ARN formatter it shares with the automated-backup state, so the ARN is derived from the source cluster's DbClusterResourceId in the published form.
Traces: rds-aurora-cluster-retained-automated-backup-delete#task#5.

Cause 2 of 2: DeleteDBClusterAutomatedBackup returns the same non-conforming ARN in its result envelope.
AWS: Smithy: DeleteDBClusterAutomatedBackup(DbClusterResourceId required) -> DeleteDBClusterAutomatedBackupResult{DBClusterAutomatedBackup}, errors DBClusterAutomatedBackupNotFoundFault (404) and InvalidDBClusterAutomatedBackupStateFault (400). The deleted backup's envelope carries the same DBClusterAutomatedBackupsArn, again shape-asserted rather than literal-asserted in the fixture.
Emulator: answers 200 with the identical 'arn:aws:rds:us-west-2:000000000000:cluster-auto-backup:cluster-BIEDBDMXXDYQPWYGRBN05C30UM' value, reported as diverging from the asserted shape.
Why: the delete confirmation a client logs or reconciles against carries the same unresolvable ARN, so a delete cannot be tied back to the backup it removed.
Fix: same ARN composition as cause 1, applied to the DeleteDBClusterAutomatedBackup result envelope.
Traces: rds-aurora-cluster-retained-automated-backup-delete#task#6.

## Evidence
Both steps replayed 200 vs 200 (no status divergence) against trace set simparity-wire-aws-v1; both clusters report stub_path empty and owned_by empty.

rds-aurora-cluster-retained-automated-backup-delete#task#5 — DescribeDBClusterAutomatedBackups: $.DescribeDBClusterAutomatedBackupsResponse.DescribeDBClusterAutomatedBackupsResult.DBClusterAutomatedBackups.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:rds:us-west-2:000000000000:cluster-auto-backup:cluster-BIEDBDMXXDYQPWYGRBN05C30UM'). The expected token means the fixture asserts the member's shape, not its literal value — the account id, region and random id in the actual string are environment values, not requirements; the divergence is that the value does not satisfy the asserted shape.

rds-aurora-cluster-retained-automated-backup-delete#task#6 — DeleteDBClusterAutomatedBackup: $.DeleteDBClusterAutomatedBackupResponse.DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn: value_mismatch (expected '<shaped-not-asserted>', got the same ARN string).

## Steps to Reproduce
1. Replay fixture rds-aurora-cluster-retained-automated-backup-delete up to step task#5: create the Aurora cluster, delete it with backups retained, then call DescribeDBClusterAutomatedBackups and compare DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn against the asserted shape — it must be arn:<partition>:rds:<region>:<account-id>:cluster-auto-backup:<the DbClusterResourceId reported in the same envelope>.
2. Continue to step task#6: call DeleteDBClusterAutomatedBackup with that DbClusterResourceId and check the DBClusterAutomatedBackupsArn in DeleteDBClusterAutomatedBackupResult the same way.
