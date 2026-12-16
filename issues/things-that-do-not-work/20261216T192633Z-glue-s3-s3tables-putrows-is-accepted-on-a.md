Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__s3__s3tables.complete-table-migration-unlocks-writes-and-refuses-further-syncs
Issue-Key: glue__s3__s3tables.complete-table-migration-unlocks-writes-and-refuses-further-syncs|_refusal#45|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.s3tables#S3TableBuckets
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.s3#AmazonS3 com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: 13c2401b214af345850673f5aff6c95fe05295cb

# glue__s3__s3tables: PutRows is accepted on a migrated table whose migration is not complete, instead of being refused AccessDeniedException

> _Note: this issue was identified against the code base at commit `13c2401b214af345850673f5aff6c95fe05295cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRows

## Description
One root cause, grounded in the single failing glue__s3__s3tables check.

Cause 1 of 1: a table created by a table migration must refuse writes until CompleteTableMigration is called; the emulator accepts them. Failing check id: glue__s3__s3tables.complete-table-migration-unlocks-writes-and-refuses-further-syncs.
AWS: Smithy: PutRows (POST /tables/rows; output acceptedRows @required) models AccessDeniedException at HTTP 403, documented as "The action cannot be performed because you do not have the required permission.", and CompleteTableMigration (POST /complete-table-migration, success 204) models ConflictException 409 and BadRequestException 400. The model does not state the lock itself, so that part is recorded behavior only: while a table's migration is still open (state succeeded but not completed), a write to it is refused with HTTP 403, Code AccessDeniedException, Message "The action cannot be performed because you do not have the required permission." — fixed text in its entirety for this error class, with no value taken from the request. Only after CompleteTableMigration(tableARN=...) does PutRows start answering 200 with acceptedRows equal to the rows written, and the table's records then grow from the migrated 3 to 4.
Emulator: with the start migration in state 'succeeded' and CompleteTableMigration not yet called, PutRows(tableARN=<migrated table>, payloadFormat=JSON, payload=one JSON row) answers HTTP 200 with {'acceptedRows': 1}. The PutRows handler (services/service-com-amazonaws-s3tables-s3tablebuckets/src/ops/put_rows.rs, handle()) checks only the channel id, the payload size, the payload format, the table's existence and its schema columns — it never consults the table's migration state, so there is no write lock at all and AccessDeniedException is never returned for this case.
Why: the migration contract is inverted. A client that writes to a migrated table before completing its migration gets its rows accepted into a table the migration is still filling, which in AWS is exactly what the 403 prevents; conversely, code written to probe the lock (write → expect AccessDeniedException → call CompleteTableMigration → retry) concludes the migration is already complete and skips the completion step, leaving the migration open. Rows written during an open migration can also race the migration's own commit.
Fix: the PutRows handler's authorisation/validation step together with the s3tables migration state — before a write is accepted, the table's open-migration flag must be consulted and the write refused with AccessDeniedException (403) and the documented sentence until CompleteTableMigration has run for that table.
Traces: glue__s3__s3tables.complete-table-migration-unlocks-writes-and-refuses-further-syncs (the first PutRows, issued after the start migration reaches state 'succeeded' with migrationStats.objectsMigrated=1 and before CompleteTableMigration). Emulator code: services/service-com-amazonaws-s3tables-s3tablebuckets/src/ops/put_rows.rs lines 323-449.

## Evidence
Expected (AWS): PutRows(tableARN=<table created by the start migration>, payloadFormat="JSON", payload=b'{"item_id": 9, "label": "gusset"}\n') while that migration is not complete → HTTP 403, Code AccessDeniedException, Message "The action cannot be performed because you do not have the required permission."

Actual (emulator): HTTP 200 with body {'acceptedRows': 1} —
  AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'acceptedRows': 1}
The check reaches this point having already confirmed the start migration ended state='succeeded', type='start', hasValidPlan=True and migrationStats.objectsMigrated=1.

## Steps to Reproduce
1. Create an S3 bucket and put a Parquet object under data/ holding columns item_id:bigint, label:string (3 rows).
2. Create a Glue database and an EXTERNAL_TABLE 'parts' whose StorageDescriptor.Location is s3://<bucket>/data/ with the Parquet input/output formats and those columns.
3. s3tables CreateTableBucket and CreateNamespace("inventory"); create an IAM role trusted by migration.s3tables.amazonaws.com with the Glue read and S3 read/write permissions for the source.
4. StartTableMigration(roleARN=<role>, sourceType="glueTable", source.glueTable={catalogId, databaseName, tableName="parts"}, destinationTable={tableBucketARN, namespace="inventory", name="parts"}, migrationOutput=<report prefixes>).
5. Poll GetTableMigration(migrationId=<id>) until state="succeeded" and note tableARN.
6. Without calling CompleteTableMigration, call PutRows(tableARN=<tableARN>, payloadFormat="JSON", payload=b'{"item_id": 9, "label": "gusset"}\n'). The emulator answers 200 acceptedRows=1; AWS refuses with 403 AccessDeniedException "The action cannot be performed because you do not have the required permission."
