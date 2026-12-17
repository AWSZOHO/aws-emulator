Issue-Source: trace-sweep-divergence
Issue-Trace: glue-partition-index-create-name-length-edges
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-partition-index-create-name-length-edges glue-partition-index-key-name-unknown-column-and-max-length-accepted glue-partition-index-delete-name-length-edges glue-partition-index-list-name-length-edges glue-delete-column-statistics-for-table-name-length-edges glue-delete-connection-name-and-catalog-length-edges schema-version-get-id-length-edge glue-get-catalog-import-status-catalog-id-length-edge glue-get-databases-page-size-and-catalog-id-length-edges glue-schema-name-and-description-pattern-edges
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|CreatePartitionIndex|4xx->4xx|$.Message
Issue-Key: glue|CreatePartitionIndex|4xx->4xx|$.__type
Issue-Key: glue|DeletePartitionIndex|4xx->4xx|$.Message
Issue-Key: glue|DeletePartitionIndex|4xx->4xx|$.__type
Issue-Key: glue|GetPartitionIndexes|4xx->4xx|$.Message
Issue-Key: glue|GetPartitionIndexes|4xx->4xx|$.__type
Issue-Key: glue|DeleteColumnStatisticsForTable|4xx->4xx|$.Message
Issue-Key: glue|DeleteColumnStatisticsForTable|4xx->4xx|$.__type
Issue-Key: glue|DeleteConnection|4xx->4xx|$.Message
Issue-Key: glue|DeleteConnection|4xx->4xx|$.__type
Issue-Key: glue|GetSchemaVersion|4xx->4xx|$.Message
Issue-Key: glue|GetSchemaVersion|4xx->4xx|$.__type
Issue-Key: glue|GetCatalogImportStatus|2xx->4xx|$.ImportStatus
Issue-Key: glue|GetCatalogImportStatus|2xx->4xx|status
Issue-Key: glue|GetDatabases|2xx->4xx|$.DatabaseList
Issue-Key: glue|GetDatabases|2xx->4xx|status
Issue-Key: glue|CreateSchema|2xx->4xx|$.Compatibility
Issue-Key: glue|CreateSchema|2xx->4xx|$.DataFormat
Issue-Key: glue|CreateSchema|2xx->4xx|$.Description
Issue-Key: glue|CreateSchema|2xx->4xx|$.LatestSchemaVersion
Issue-Key: glue|CreateSchema|2xx->4xx|$.NextSchemaVersion
Issue-Key: glue|CreateSchema|2xx->4xx|$.RegistryArn
Issue-Key: glue|CreateSchema|2xx->4xx|$.RegistryName
Issue-Key: glue|CreateSchema|2xx->4xx|$.SchemaArn
Issue-Key: glue|CreateSchema|2xx->4xx|$.SchemaCheckpoint
Issue-Key: glue|CreateSchema|2xx->4xx|$.SchemaName
Issue-Key: glue|CreateSchema|2xx->4xx|$.SchemaStatus
Issue-Key: glue|CreateSchema|2xx->4xx|$.SchemaVersionId
Issue-Key: glue|CreateSchema|2xx->4xx|$.SchemaVersionStatus
Issue-Key: glue|CreateSchema|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c153ed9d85eeee575bb763b69d4d6f848ac6732f

# Glue applies name length limits AWS accepts, refusing valid requests

> _Note: this issue was identified against the code base at commit `c153ed9d85eeee575bb763b69d4d6f848ac6732f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePartitionIndex

## Description
9 causes, one shared fault: the emulator's input validator rejects values that are inside Glue's modelled bounds, so a request AWS serves (or refuses with a lookup error) is turned into a constraint failure. Smithy: com.amazonaws.glue#NameString @length {min 1, max 255} - a name of exactly 255 characters is legal, and a legal-but-absent name must produce EntityNotFoundException, not a validation error.

Cause 1 of 9: CreatePartitionIndex with a 255-character DatabaseName. AWS: HTTP 400 `__type` "EntityNotFoundException", `Message` = `Database <name> not found.` (fixed text around the requested name). Emulator: HTTP 400 `__type` "ValidationException" with no `Message`. Why: the caller cannot tell a name that is too long from a database it has not created yet, so create-then-retry never converges. Fix: the length bound in the CreatePartitionIndex validation (inclusive at 255), then fall through to the catalog lookup. Traces: glue-partition-index-create-name-length-edges#task#3 (also #task#5, #task#6 and glue-partition-index-key-name-unknown-column-and-max-length-accepted#task#3, #task#4).

Cause 2 of 9: DeletePartitionIndex, same divergence. Traces: glue-partition-index-delete-name-length-edges#task#5 (also #task#7, #task#8).

Cause 3 of 9: GetPartitionIndexes, same divergence. Traces: glue-partition-index-list-name-length-edges#task#3 (also #task#5, #task#6, #task#7).

Cause 4 of 9: DeleteColumnStatisticsForTable, same divergence (expected EntityNotFoundException `Database <name> not found.`). Traces: glue-delete-column-statistics-for-table-name-length-edges#task#1 (also #task#3).

Cause 5 of 9: DeleteConnection. Expected EntityNotFoundException with the fixed message `Connection not found`; emulator answers ValidationException with no `Message`. Traces: glue-delete-connection-name-and-catalog-length-edges#task#3.

Cause 6 of 9: GetSchemaVersion. Expected EntityNotFoundException with the fixed message `Schema is not found`; emulator answers ValidationException with no `Message`. Traces: schema-version-get-id-length-edge#task#1.

Cause 7 of 9: GetCatalogImportStatus. AWS answers HTTP 200 with `ImportStatus` = `{"ImportCompleted": true, "ImportedBy": "StatusSetByDefault"}`; the emulator answers HTTP 400. Why: a successful read becomes a hard failure. Traces: glue-get-catalog-import-status-catalog-id-length-edge#task#1 (also #task#2).

Cause 8 of 9: GetDatabases. AWS answers HTTP 200 with the created database in `DatabaseList`; the emulator answers HTTP 400. Traces: glue-get-databases-page-size-and-catalog-id-length-edges#task#2.

Cause 9 of 9: CreateSchema with a schema name containing `$` and `#`, which com.amazonaws.glue#SchemaRegistryNameString's @pattern ^[a-zA-Z0-9-_$#.]+$ permits. AWS answers HTTP 200 with the full created-schema body (SchemaArn, SchemaName, Compatibility, DataFormat, SchemaStatus AVAILABLE, LatestSchemaVersion 1, NextSchemaVersion 2, SchemaCheckpoint 1, SchemaVersionStatus AVAILABLE); the emulator answers HTTP 400 and creates nothing. Why: a legal schema name cannot be registered at all. Fix: the CreateSchema name validation must use the modelled pattern. Traces: glue-schema-name-and-description-pattern-edges#task#4.

## Evidence
Expected: EntityNotFoundException with the per-operation fixed message (causes 1-6), or HTTP 200 with the recorded body (causes 7-9).
Actual: HTTP 400 `__type` "ValidationException" with `Message` absent (causes 1-6); HTTP 400 where 200 was recorded (causes 7-9).
Smithy: com.amazonaws.glue#NameString @length {min 1, max 255}; com.amazonaws.glue#SchemaRegistryNameString @pattern ^[a-zA-Z0-9-_$#.]+$.

## Steps to Reproduce
Replay glue-partition-index-create-name-length-edges step task#3 and each listed fixture#step: send a name at the modelled maximum length (or a name legal under the modelled pattern) and compare status, `__type` and `Message` against the recording.
