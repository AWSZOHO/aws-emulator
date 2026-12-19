Issue-Source: trace-sweep-divergence
Issue-Trace: athena-get-database-catalog-and-workgroup-pattern-rejected
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-get-database-catalog-and-workgroup-pattern-rejected athena-list-databases-catalog-and-workgroup-pattern-edges athena-update-data-catalog-name-pattern-rejected athena-get-resource-dashboard-arn-length-ceiling athena-resource-dashboard-arn-length-edge import-notebook-s3-location-uri-length-bound athena-update-work-group-state-outside-enum
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|GetDatabase|4xx->4xx|$.Message
Issue-Key: athena|ListDatabases|4xx->4xx|$.Message
Issue-Key: athena|UpdateDataCatalog|4xx->4xx|$.Message
Issue-Key: athena|GetResourceDashboard|4xx->4xx|$.Message
Issue-Key: athena|ImportNotebook|4xx->4xx|$.Message
Issue-Key: athena|UpdateWorkGroup|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 010d2af7ae1110510c581d4d84df721f692c88cb

# athena: validation messages drop the rejected value, drop a failing constraint, unanchor the pattern and omit an enum member

> _Note: this issue was identified against the code base at commit `010d2af7ae1110510c581d4d84df721f692c88cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDatabase

## Description
Six net-new causes. Each request is refused with the right status (400) and the right exception, but the rendered constraint message is not AWS's: three drop the rejected value, one drops a whole failing constraint, one prints the pattern without its anchors, and one prints an enum value set that is missing a member.

Cause 1 of 6: GetDatabase.CatalogName — the rejected value is dropped from the message.
AWS (Smithy: GetDatabase.CatalogName targets CatalogNameString @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$, @length 1..256; error InvalidRequestException, HTTP 400): a catalog name containing a newline is refused with "1 validation error detected: Value '<the rejected value>' at 'catalogName' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Fixed text: "1 validation error detected: Value ", " at 'catalogName' failed to satisfy constraint: Member must satisfy regular expression pattern: "; the quoted value is echoed verbatim from the request (newline included) and the pattern comes from the model.
Emulator: the same sentence with "Value '<value>' " collapsed to "Value " — the offending input is never echoed.
Why: callers and operators identify WHICH value was rejected from this message; without it a multi-valued request gives no clue.
Fix: the constraint-message renderer for pattern failures must interpolate the rejected value.
Traces: athena-get-database-catalog-and-workgroup-pattern-rejected#task#1

Cause 2 of 6: ListDatabases.CatalogName — identical value omission on the same pattern.
Traces: athena-list-databases-catalog-and-workgroup-pattern-edges#task#2

Cause 3 of 6: UpdateDataCatalog.Name — identical value omission, member 'name'.
Traces: athena-update-data-catalog-name-pattern-rejected#task#1

Cause 4 of 6: GetResourceDashboard.ResourceARN — only one of two failing constraints is reported.
AWS (recorded behavior; Smithy models AmazonResourceName @length 1..1011 only, the ARN @pattern is service-side): an over-long, non-ARN resourceARN is refused with TWO clauses — "2 validation errors detected: Value at 'resourceARN' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:(aws[a-zA-Z0-9-]*):athena:[a-zA-Z0-9-]+:\\d{12}:(workgroup|datacatalog|capacity-reservation|system-table)/[a-zA-Z0-9+=,.@_-]+(/session/s-[a-z0-9]+)?$; Value at 'resourceARN' failed to satisfy constraint: Member must have length less than or equal to 1011" — pattern clause first, then length.
Emulator: "1 validation error detected: ... Member must have length less than or equal to 1011" — the ARN-shape constraint is not evaluated at all, so a malformed ARN within the length limit would be admitted.
Why: the count and the missing clause tell the caller the value is also not a well-formed Athena resource ARN.
Fix: GetResourceDashboard's input validation — add the resource-ARN pattern check and render both clauses in AWS's order.
Traces: athena-get-resource-dashboard-arn-length-ceiling#task#1, athena-resource-dashboard-arn-length-edge#task#2

Cause 5 of 6: ImportNotebook.NotebookS3LocationUri — the pattern is printed without its anchors.
AWS (Smithy: ImportNotebook.NotebookS3LocationUri targets S3Uri @pattern ^(https|s3|S3)://([^/]+)/?(.*)$): the refusal prints the pattern exactly as modelled, anchors included: "1 validation error detected: Value at 'notebookS3LocationUri' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(https|s3|S3)://([^/]+)/?(.*)$".
Emulator: prints "(https|s3|S3)://([^/]+)/?(.*)" — leading ^ and trailing $ stripped.
Why: the pattern in the message is what a client echoes to its user; an unanchored pattern describes a different (weaker) rule than the one enforced.
Fix: the message renderer must emit the model's pattern string verbatim rather than a re-serialized regex.
Traces: import-notebook-s3-location-uri-length-bound#task#9

Cause 6 of 6: UpdateWorkGroup.State — the enum value set in the message omits PENDING.
AWS (recorded behavior; the on-disk Smithy model's WorkGroupState lists only ENABLED, DISABLED, so the live service's accepted set is wider): a state outside the enum is refused with "1 validation error detected: Value at 'state' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, PENDING, DISABLED]" — fixed text with the members in that order.
Emulator: "... enum value set: [ENABLED, DISABLED]".
Why: the message advertises which states exist; a client told PENDING is not a state mis-handles a workgroup that reports it.
Fix: the WorkGroupState enum used by UpdateWorkGroup's validation (and the message it renders) must carry PENDING.
Traces: athena-update-work-group-state-outside-enum#task#2

The open behavioral issue 20261216T203440Z-athena-refusal-and-query-failure-messages-are-emulator records the same value-omission defect for StartCalculationExecution.CodeBlock, but carries none of these fixtures or operations.

## Evidence
1. GetDatabase: expected "1 validation error detected: Value 'absent\ncatalog' at 'catalogName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*" | got the same sentence with "Value at 'catalogName'" (value dropped).
2. ListDatabases: expected "... Value 'no\nsuch-catalog' at 'catalogName' ..." | got "... Value at 'catalogName' ...".
3. UpdateDataCatalog: expected "... Value 'absent\ncatalog' at 'name' ..." | got "... Value at 'name' ...".
4. GetResourceDashboard: expected "2 validation errors detected: Value at 'resourceARN' ... regular expression pattern: ^arn:(aws[a-zA-Z0-9-]*):athena:... ; Value at 'resourceARN' ... length less than or equal to 1011" | got "1 validation error detected: Value at 'resourceARN' ... length less than or equal to 1011".
5. ImportNotebook: expected pattern "^(https|s3|S3)://([^/]+)/?(.*)$" | got "(https|s3|S3)://([^/]+)/?(.*)".
6. UpdateWorkGroup: expected "enum value set: [ENABLED, PENDING, DISABLED]" | got "enum value set: [ENABLED, DISABLED]". All six answered HTTP 400 as expected; only $.Message diverges.

## Steps to Reproduce
1. GetDatabase(CatalogName='absent\ncatalog', DatabaseName=<any>) and ListDatabases(CatalogName='no\nsuch-catalog'); read $.Message.
2. UpdateDataCatalog(Name='absent\ncatalog', Type='GLUE'); read $.Message.
3. GetResourceDashboard(ResourceARN=<1012+ characters that are not an Athena ARN>); count the clauses in $.Message.
4. ImportNotebook(WorkGroup=<spark wg>, Name=<valid>, Type='IPYNB', NotebookS3LocationUri=<not an s3/https URI>); read the pattern printed in $.Message.
5. UpdateWorkGroup(WorkGroup=<existing>, State='SUSPENDED'); read the enum value set printed in $.Message.
