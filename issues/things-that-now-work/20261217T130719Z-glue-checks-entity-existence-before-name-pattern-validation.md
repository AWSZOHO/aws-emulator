Issue-Source: trace-sweep-divergence
Issue-Trace: glue-create-table-control-character-names-refused
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-create-table-control-character-names-refused glue-get-database-catalog-id-and-name-control-character glue-get-table-control-character-names-refused glue-get-tables-control-character-names-refused glue-partitions-list-name-pattern-edges glue-get-catalog-catalog-id-length-edge batch-stop-job-run-job-name-pattern-edge glue-schema-name-and-description-pattern-edges
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|CreateTable|4xx->4xx|$.__type
Issue-Key: glue|CreateTable|4xx->4xx|$.message
Issue-Key: glue|GetDatabase|4xx->4xx|$.__type
Issue-Key: glue|GetDatabase|4xx->4xx|$.message
Issue-Key: glue|GetTable|4xx->4xx|$.__type
Issue-Key: glue|GetTable|4xx->4xx|$.message
Issue-Key: glue|GetTables|4xx->4xx|$.__type
Issue-Key: glue|GetTables|4xx->4xx|$.message
Issue-Key: glue|GetPartitions|4xx->4xx|$.__type
Issue-Key: glue|GetPartitions|4xx->4xx|$.message
Issue-Key: glue|GetCatalog|4xx->4xx|$.message
Issue-Key: glue|BatchStopJobRun|4xx->2xx|$.__type
Issue-Key: glue|BatchStopJobRun|4xx->2xx|$.message
Issue-Key: glue|BatchStopJobRun|4xx->2xx|status
Issue-Key: glue|CreateSchema|4xx->2xx|$.Message
Issue-Key: glue|CreateSchema|4xx->2xx|$.__type
Issue-Key: glue|CreateSchema|4xx->2xx|status
Issue-Related: 20261217T130719Z-glue-enum-and-length-refusals-answer-an-unmodeled.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c153ed9d85eeee575bb763b69d4d6f848ac6732f

# Glue checks entity existence before name pattern validation

> _Note: this issue was identified against the code base at commit `c153ed9d85eeee575bb763b69d4d6f848ac6732f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTable

## Description
8 causes, one shared fault: Glue applies its name @pattern/@length constraints before it looks anything up, so a name containing a control character is refused as a validation error and the lookup never runs. The emulator looks the entity up first and reports whatever the lookup says - or, where it has no pattern check at all, accepts the request.

Cause 1 of 8: CreateTable with a control character (U+0001) in DatabaseName.
AWS: Smithy: DatabaseName targets com.amazonaws.glue#NameString, @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$. Refusal is HTTP 400 `__type` "ValidationException", `message` = `1 validation error detected: Value '<the name as sent>' at 'databaseName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*` - fixed text apart from the value and member name.
Emulator: HTTP 400 `__type` "EntityNotFoundException", `Message` = `Database <name> not found.`.
Why: the caller is told the database is missing when the request is malformed; a client that creates the database and retries loops forever, and the error code it branches on is wrong.
Fix: run the input pattern/length validation in the handler before the catalog lookup.
Traces: glue-create-table-control-character-names-refused#task#2.

Cause 2 of 8: GetDatabase. Expected ValidationException with the same pattern message at `name`; emulator answers EntityNotFoundException `Database <name> not found.`. Traces: glue-get-database-catalog-id-and-name-control-character#task#3.

Cause 3 of 8: GetTable. Expected ValidationException at `databaseName`; emulator answers EntityNotFoundException with the bare message `Entity Not Found`. Traces: glue-get-table-control-character-names-refused#task#3.

Cause 4 of 8: GetTables. Expected ValidationException at `databaseName`; emulator answers EntityNotFoundException `Database <name> not found.`. Traces: glue-get-tables-control-character-names-refused#task#3.

Cause 5 of 8: GetPartitions. Expected ValidationException at `databaseName`; emulator answers EntityNotFoundException `Database <name> not found.`. Traces: glue-partitions-list-name-pattern-edges#task#3.

Cause 6 of 8: GetCatalog with a name past the modelled 64-character limit. Expected ValidationException, `1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 64`; emulator answers EntityNotFoundException `Catalog not found.`. Traces: glue-get-catalog-catalog-id-length-edge#task#3.

Cause 7 of 8: BatchStopJobRun with a newline in the job name - no pattern check at all. AWS refuses HTTP 400 ValidationException with `1 validation error detected: Value '<jobName as sent>' at 'jobName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*`; the emulator answers HTTP 200 with no error members. Why: a malformed name is silently accepted, so the caller believes it stopped runs it never addressed. Traces: batch-stop-job-run-job-name-pattern-edge#task#1 (also #task#2).

Cause 8 of 8: CreateSchema with a control character (BEL, U+0007) in Description - no pattern check. Smithy: com.amazonaws.glue#DescriptionString @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$ (BEL is outside it). AWS refuses HTTP 400 InvalidInputException `The parameter value contains one or more characters that are not valid. Parameter Name: description`; the emulator answers HTTP 200 and stores the value. Traces: glue-schema-name-and-description-pattern-edges#task#3.

## Evidence
Expected: HTTP 400 with `__type` "ValidationException" (or InvalidInputException for CreateSchema) and the pattern/length message quoted per cause, with the offending value and member name taken from the request.
Actual: HTTP 400 with `__type` "EntityNotFoundException" and a lookup message (`Database <name> not found.`, `Entity Not Found`, `Catalog not found.`) for causes 1-6; HTTP 200 with no error for BatchStopJobRun and CreateSchema.
Smithy: com.amazonaws.glue#NameString @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$; com.amazonaws.glue#DescriptionString @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$.

## Steps to Reproduce
Replay glue-create-table-control-character-names-refused step task#2 and each listed fixture#step: send the operation with a control character (or an over-long name) in the name member and compare status, `__type` and the message member.
