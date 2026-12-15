Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3tables.approved-glue-migration-commits-the-source-rows s3tables.reviewed-glue-migration-holds-for-review-then-cancels
Issue-Shape-Id: com.amazonaws.s3tables#S3TableBuckets
Issue-Key: s3tables.approved-glue-migration-commits-the-source-rows|run#54|AssertionError|assert migration_report.startswith(f"reports/{migration_id}/"), (
Issue-Key: s3tables.reviewed-glue-migration-holds-for-review-then-cancels|run#55|AssertionError|assert report_key.startswith(f"reports/{migration_id}/"), (
Issue-Finder-Service: com.amazonaws.s3tables#S3TableBuckets
Issue-Trace-Services: com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: 2034a89ce4b43c998c74047df9199249ea3f3520

# s3tables table migration: migrationOutput report ReportOverviews never carry `key` and the report objects are never written to the output bucket

> _Note: this issue was identified against the code base at commit `2034a89ce4b43c998c74047df9199249ea3f3520`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTableMigration

## Description
One net-new root cause in the s3tables table-migration surface, surfaced by two behavioral checks that now get past the previously-filed planningStats/migrationStats omission and fail on the next assertion.

Cause 1 of 1: the ReportOverview structures inside GetTableMigration's migrationOutput are returned without their `key` member, and no report object is written into the migration's output bucket.

AWS: Smithy (s3tables): GetTableMigrationResponse.migrationOutput -> MigrationOutputOverview is @required, documented as "Where a migration writes its reports, and the location of each report once it is written"; its members tableCompatibilityReport, objectCompatibilityReport and objectMigrationReport are each @required and target ReportOverview. ReportOverview is documented as "A report of a migration: the prefix it is written under and, once it is written, its key, its checksum and, for the compatibility reports, the number of blocking findings in each category", and ReportOverview.key (@length 1..1024) is "The key of the report object in the bucket. For the object compatibility and object migration reports, this is the report's manifest; for the table compatibility report, it is the report itself. This value is returned after the migration writes the report. A migration doesn't always write every report. For example, a migration that fails during planning doesn't write the object migration report." MigrationState documents the `planning` state as "checking the source table, its objects and the destination for compatibility, and writing the compatibility reports". StartTableMigration's migrationOutput takes a bucket ARN plus MigrationReportPrefixes (per-report key prefixes, "If not specified, the report's keys start at the root of the bucket"). So: once planning finishes (state pendingReview, hasValidPlan true) the table compatibility report has been written, and GetTableMigration's migrationOutput.tableCompatibilityReport carries a `key` that begins with the caller-supplied tableCompatibilityReport prefix and continues with a migration-scoped path (the recordings show <prefix><migrationId>/table-compatibility-report/...; the migration id is a per-run value, the "prefix then migration id" structure is the requirement). Once the migration ends succeeded, migrationOutput.objectMigrationReport likewise carries a `key` under its own prefix. In both cases the object that `key` names exists in the general purpose bucket named by migrationOutput.bucket and is non-empty (HeadObject returns 200 with ContentLength > 0).

Emulator: GetTableMigration answers 200 and the rest of the migration view is intact (state, type, sourceType, hasValidPlan, tableARN, dataMigration defaults, migrationOutput.bucket, and — now — planningStats/migrationStats), but every ReportOverview inside migrationOutput is serialized with no `key` member at all: the client reads migrationOutput.tableCompatibilityReport.get("key", "") and migrationOutput.objectMigrationReport.get("key", "") as '' (AssertionError: "table compatibility report key '' is not under the prefix and migration id" / "object migration report key '' is not under the prefix and migration id"). Correspondingly no report object is ever put into the output bucket, so the HeadObject that follows cannot succeed either.

Why: the compatibility reports are the only artifact AWS gives a caller to review before approving a migration held in pendingReview, and the object migration report is the only per-object record of what moved and what was transformed or skipped. A client is told only the prefix it supplied; without `key` it cannot locate or fetch any report, so the reviewMigrationPlan hold is unusable programmatically and a succeeded migration cannot be audited object-by-object. Code that fetches the report by the returned key fails with a missing-member error or a NoSuchKey against the bucket.

Fix: the migration engine's report-generation step (planning must render and PutObject the table/object compatibility reports under the caller-supplied prefixes, and the migrating step the object migration report) together with the per-report output state it records (key, and the checksumCRC64NVME that accompanies it), plus the GetTableMigration serializer that must emit the populated ReportOverview members.

Related: open issue 20261209T151932Z-s3tables-wire-replay-table-migration-responses-omit-statistics.md reports the same missing ReportOverview key/checksum members from the WIRE corpus (fixture s3tables-glue-table-migration-review-cancel) and does not carry either of these behavioral checks' replay keys, nor the fact that the report object itself is absent from the output bucket. Open issue 20261209T112132Z-s3tables-table-migration-gettablemigration-omits-planningstats-migrationstats-and.md names these two checks in its trace ids but owns only the planningStats/migrationStats KeyError assertions, which both checks now pass.

Traces: s3tables.reviewed-glue-migration-holds-for-review-then-cancels (tableCompatibilityReport.key at pendingReview), s3tables.approved-glue-migration-commits-the-source-rows (objectMigrationReport.key after succeeded).

## Evidence
Check s3tables.reviewed-glue-migration-holds-for-review-then-cancels, [mismatch]:
  File "check_s3tables_reviewed_glue_migration_holds_for_review_then_cancels.py", line 286, in run
    assert report_key.startswith(f"reports/{migration_id}/"), (
  AssertionError: table compatibility report key '' is not under the prefix and migration id
The check had already passed, on the same GetTableMigration response, state == 'pendingReview', hasValidPlan, type == 'start', planningStats.objectsPlanned, migrationOutput.bucket == 'arn:<partition>:s3:::<source bucket>' and the dataMigration defaults; it then read held["migrationOutput"]["tableCompatibilityReport"].get("key", "") and got '' (member absent). StartTableMigration had been called with migrationOutput.prefixes = {tableCompatibilityReport: 'reports/', objectCompatibilityReport: 'reports/', objectMigrationReport: 'reports/'}. Expected: a key starting with the supplied prefix followed by the migration's own id segment ('reports/' + <migrationId> + '/...'); the migration id is a per-run value, the prefix-then-migration-id structure is the requirement. The next assertion, s3.head_object(Bucket=<output bucket>, Key=report_key)["ContentLength"] > 0, is therefore unreachable and cannot hold: no report object exists in the bucket.

Check s3tables.approved-glue-migration-commits-the-source-rows, [mismatch]:
  File "check_s3tables_approved_glue_migration_commits_the_source_rows.py", line 380, in run
    assert migration_report.startswith(f"reports/{migration_id}/"), (
  AssertionError: object migration report key '' is not under the prefix and migration id
Here the migration was approved via UpdateTableMigration(tableARN=..., requestedState='queued') and polled to state 'succeeded'; migrationStats (objectsMigrated, objectsFailedMigration, objectsPendingMigration) asserted clean, and then done["migrationOutput"]["objectMigrationReport"].get("key", "") returned '' (member absent). Expected a non-empty key under the supplied 'reports/' prefix, naming a non-empty object in the output bucket.

Both responses are HTTP 200 — the divergence is purely the omitted @required-structure member `key` and the missing report object, not a status or error-code difference.

## Steps to Reproduce
1. Build and boot the emulator from this checkout, then replay the behavioral suite (run_behavioral_suite) and look at the s3tables group: checks `reviewed-glue-migration-holds-for-review-then-cancels` and `approved-glue-migration-commits-the-source-rows`.
2. Setup both checks perform: an S3 general purpose bucket holding one Parquet object under a rows/ prefix and an empty reports/ prefix; a Glue database and an EXTERNAL_TABLE over that prefix; an S3 Tables table bucket and a namespace; an IAM role trusted by migration.s3tables.amazonaws.com with s3:PutObject on arn:<partition>:s3:::<bucket>/reports/*.
3. Call s3tables StartTableMigration(roleARN, sourceType='glueTable', source.glueTable={catalogId, databaseName, tableName}, destinationTable={tableBucketARN, namespace, name=<new table>}, reviewMigrationPlan=true, migrationOutput={bucket: 'arn:<partition>:s3:::<bucket>', prefixes: {tableCompatibilityReport: 'reports/', objectCompatibilityReport: 'reports/', objectMigrationReport: 'reports/'}}).
4. Poll GetTableMigration(migrationId=<id>) until state == 'pendingReview' and read migrationOutput.tableCompatibilityReport — the `key` member is absent (and so is checksumCRC64NVME). Expected a key under 'reports/' containing the migration id.
5. s3 ListObjectsV2(Bucket=<bucket>, Prefix='reports/') — no report object was written. Expected at least the table compatibility report (and the object compatibility report manifest), non-empty.
6. Approve with UpdateTableMigration(tableARN=<migration's tableARN>, requestedState='queued'), poll GetTableMigration until state == 'succeeded', then read migrationOutput.objectMigrationReport — `key` is again absent, and nothing under 'reports/' exists to HeadObject.
