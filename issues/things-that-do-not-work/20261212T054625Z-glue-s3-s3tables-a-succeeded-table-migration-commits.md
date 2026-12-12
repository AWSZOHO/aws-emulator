Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__s3__s3tables.sync-table-migration-carries-new-source-objects-into-the-table
Issue-Key: glue__s3__s3tables.sync-table-migration-carries-new-source-objects-into-the-table|run#53|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.s3#AmazonS3 com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: 06ceeeac5e52354f5d4c2d4a152028c359896970

# glue__s3__s3tables: a succeeded table migration commits no data — the destination table never gets an Iceberg metadata location or snapshot rows, so a sync never converges

> _Note: this issue was identified against the code base at commit `06ceeeac5e52354f5d4c2d4a152028c359896970`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SyncTableMigration

## Description
One net-new root cause in the s3tables table-migration data plane, reached through the glue__s3__s3tables suite.

Cause 1 of 1: a table migration (start, then sync) reports terminal success but never commits the migrated rows into the destination table, and the destination table is left with no Iceberg metadata location at all.

AWS: Smithy (services/service-com-amazonaws-s3tables-s3tablebuckets/smithy-model/com-amazonaws-s3tables-s3tablebuckets.json) documents SyncTableMigration as "Migrates the changes in the source table since the previous start or sync, such as added and deleted source objects, into the destination table", and StartTableMigration as creating the destination table during planning and committing data to it as it runs; GetTableMetadataLocation returns `metadataLocation`, the location of the table's current Iceberg metadata document. So after a start migration of a Glue EXTERNAL_TABLE over Parquet objects reaches state `succeeded`, GetTableMetadataLocation for the destination table reports a metadataLocation, and the metadata document that location names has a current snapshot whose summary `total-records` equals the number of rows held by the migrated source objects; after a SyncTableMigration that picks up a newly landed source object also reaches `succeeded`, the current snapshot's `total-records` equals the rows of ALL migrated source objects (the recording's source held one 3-row object and then a second 2-row object, so it expected "5" — the 3/2/5 are values derived from the request's own data, not part of the requirement; the requirement is "the rows of every source object the start and the sync migrated").

Emulator: the migration surface is control-plane only. services/service-com-amazonaws-s3tables-s3tablebuckets/src/state/migrations.rs states it outright in `create_migration_table`: "The table carries no metadata file: the document that describes a table's data is written by the commit that puts data in it, which is the migration's own work and is not something this emulator runs", and the module header says a migration's report objects are not written either. Accordingly GetTableMetadataLocation (src/ops/get_table_metadata_location.rs) answers HTTP 200 with `metadataLocation` absent for the migration-created table even after the migration has advanced to `succeeded`, and no Iceberg snapshot or data object exists for it. The check's poll for a destination snapshot holding the rows of both source objects therefore can never be satisfied, and the check is killed by the suite's per-check timeout: "Check timed out after 60.0s" (no exception, no refusal — the loop simply never converges). Hypothesis (the report gives only the timeout, not the failing statement): the unbounded wait the check is killed inside is the `_total_records` poll, since that is the only assertion in the check whose success depends on the migration having committed data, and the emulator's own source states that commit is not performed; the preceding control-plane assertions (states `succeeded`, type start/sync, hasValidPlan, migrationStats.objectsMigrated, objectsFailedMigration) are all served by the implemented handlers.

Why: a client that migrates a Glue Data Catalog table into an S3 Tables table bucket and gates its cutover on the migration reporting `succeeded` finds an empty destination table: an Iceberg catalog / Athena / Spark read of it has no metadata pointer to resolve and returns no rows, and a sync after new source objects land changes nothing. The migration's own success report is indistinguishable from a migration that moved nothing, which is exactly the signal the cutover depends on.

Fix: the migration engine's data-commit step — services/service-com-amazonaws-s3tables-s3tablebuckets/src/state/migrations.rs (`create_migration_table` and the clock-driven advance that ends a migration), together with the Iceberg metadata writer in src/state/iceberg.rs. A migration that reaches `succeeded` must write the destination table's Iceberg metadata document and set the table's `metadata_location`/`warehouse_location` so GetTableMetadataLocation reports it, with a current snapshot whose summary `total-records` is the row count of the source objects the plan covered; a sync must append the newly scanned source objects' rows as a further snapshot rather than leaving the table untouched.

Traces: glue__s3__s3tables.sync-table-migration-carries-new-source-objects-into-the-table.

Related, and NOT covering this cause: fixed issue 20261209T082855Z-glue-s3-s3tables-gettablemigration-omits-migrationstats-on-a.md and open issue 20261209T112132Z-s3tables-table-migration-gettablemigration-omits-planningstats-migrationstats-and.md both concern the migration's reported statistics (control plane), and open issue 20261209T151932Z-s3tables-wire-replay-table-migration-responses-omit-statistics.md concerns response members and UpdateTableMigration classification. None of them carries this check's replay key, and none of them asks the migration to commit data into the destination table. This is not a reopening of the migrationStats fix: the check no longer fails on migrationStats and no call is refused.

## Evidence
Failing check: [mismatch] glue__s3__s3tables.sync-table-migration-carries-new-source-objects-into-the-table — "Error: Check timed out after 60.0s".

Expected (AWS): after StartTableMigration(sourceType='glueTable', source.glueTable={catalogId, databaseName, tableName}, destinationTable={tableBucketARN, namespace, name}) reaches state 'succeeded' and a subsequent SyncTableMigration(roleARN, tableARN, migrationOutput) also reaches 'succeeded', GetTableMetadataLocation(tableBucketARN, namespace, name) returns a `metadataLocation`; the Iceberg metadata JSON at that location has a snapshot with `snapshot-id` == `current-snapshot-id` whose `summary["total-records"]` equals the rows of both migrated source objects ("5" in the recording: a 3-row and a 2-row Parquet object).

Actual (emulator): the destination table carries no metadata file. GetTableMetadataLocation answers 200 with `metadataLocation` absent (src/ops/get_table_metadata_location.rs returns `table.metadata_location.clone()`, which the migration-created table leaves as None — src/state/migrations.rs `create_migration_table`), so the check's helper returns None on every poll, the `while total != "5"` loop never exits, and the check is terminated by the 60 s per-check timeout instead of reaching its final ListTableMigrations assertion. No HTTP error and no non-2xx is involved: every control-plane call succeeds, the migrated data simply does not exist.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite (run_behavioral_suite) and look at the glue__s3__s3tables group.
2. Create an S3 general purpose bucket and put a Parquet object with 3 rows (columns item_id bigint, label string) under `data/part-00000.parquet`.
3. Create a Glue database and an EXTERNAL_TABLE over `s3://<bucket>/data/` with classification=parquet and the Parquet input/output formats and SerDe.
4. s3tables CreateTableBucket, then CreateNamespace(['inventory']).
5. iam CreateRole trusted by migration.s3tables.amazonaws.com with a policy allowing glue:GetTable/GetPartitions, s3:ListBucket/GetObject on the source prefix, s3:PutObject on the report prefix and the s3tables table read/write actions.
6. s3tables StartTableMigration(roleARN, sourceType='glueTable', source.glueTable={catalogId, databaseName, tableName}, destinationTable={tableBucketARN, namespace='inventory', name='parts'}, migrationOutput={bucket, prefixes}); poll GetTableMigration(migrationId) until state == 'succeeded'.
7. Put a second Parquet object with 2 more rows under `data/part-00001.parquet`, then call SyncTableMigration(roleARN, tableARN=<the migration's tableARN>, migrationOutput=<same>) and poll GetTableMigration(migrationId) until state == 'succeeded'.
8. Call GetTableMetadataLocation(tableBucketARN, namespace='inventory', name='parts'): observe no `metadataLocation` member, so there is no Iceberg metadata document to read and no current snapshot reporting total-records == 5. In AWS the member is present and the current snapshot holds the rows of both source objects.
