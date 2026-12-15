Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-application-archive-and-delete
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-application-archive-and-delete mgn-application-create-update-archive-delete mgn-associate-source-servers-unknown-server-rejected mgn-disassociate-source-servers-unknown-server-rejected mgn-inventory-import-of-own-application-succeeds mgn-application-unarchive-returns-to-active-listing mgn-application-wave-associate-disassociate mgn-list-applications-archive-filter-and-paging mgn-source-servers-of-new-application-none mgn-wave-archive-and-delete mgn-wave-archive-unarchive-lifecycle mgn-disconnect-from-service-absent-source-server-rejected mgn-finalize-cutover-absent-source-server-rejected mgn-retry-data-replication-absent-source-server-rejected mgn-inventory-export-to-own-bucket
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|CreateApplication|2xx->4xx|$.applicationAggregatedStatus
Issue-Key: mgn|CreateApplication|2xx->4xx|$.applicationID
Issue-Key: mgn|CreateApplication|2xx->4xx|$.arn
Issue-Key: mgn|CreateApplication|2xx->4xx|$.creationDateTime
Issue-Key: mgn|CreateApplication|2xx->4xx|$.description
Issue-Key: mgn|CreateApplication|2xx->4xx|$.lastModifiedDateTime
Issue-Key: mgn|CreateApplication|2xx->4xx|$.name
Issue-Key: mgn|CreateApplication|2xx->4xx|$.tags
Issue-Key: mgn|CreateApplication|2xx->4xx|status
Issue-Key: mgn|CreateWave|2xx->4xx|status
Issue-Key: mgn|CreateWave|2xx->4xx|$.arn
Issue-Key: mgn|CreateWave|2xx->4xx|$.creationDateTime
Issue-Key: mgn|CreateWave|2xx->4xx|$.description
Issue-Key: mgn|CreateWave|2xx->4xx|$.lastModifiedDateTime
Issue-Key: mgn|CreateWave|2xx->4xx|$.name
Issue-Key: mgn|CreateWave|2xx->4xx|$.tags
Issue-Key: mgn|CreateWave|2xx->4xx|$.waveAggregatedStatus
Issue-Key: mgn|CreateWave|2xx->4xx|$.waveID
Issue-Key: mgn|DescribeSourceServers|2xx->4xx|$.items
Issue-Key: mgn|DescribeSourceServers|2xx->4xx|status
Issue-Key: mgn|StartExport|2xx->4xx|$.exportTask
Issue-Key: mgn|StartExport|2xx->4xx|status
Issue-Key: mgn|StartImport|2xx->4xx|$.importTask
Issue-Key: mgn|StartImport|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: d753be6c1656a6bb1759d37f3cd9695aa047194c

# mgn account-initialization gate wrongly refuses valid creates and reads with 400 UninitializedAccountException (7 causes)

> _Note: this issue was identified against the code base at commit `d753be6c1656a6bb1759d37f3cd9695aa047194c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
Seven net-new root causes in the mgn (ApplicationMigrationService) crate, all of them the SAME underlying fault seen on seven different operations: the emulator's account-initialization gate is latched closed, so every gated control-plane operation is refused with HTTP 400 UninitializedAccountException (message 'Account not initialized', x-amzn-errortype: UninitializedAccountException) instead of doing its work. Each cause below is a distinct operation/handler and must be closed separately; closing one does not close the others, because the replay shows the gate is applied per-handler (mgn network-migration operations in the same corpus are NOT gated and answer 200/201 normally, so this is not one single shared check).

RELATED OPEN ISSUES (none of these cover the causes below; they are named so a fixer does not double-file): 20261022T132055Z-mgn-initializeservice-returns-204-success-instead-of-modeled.md and 20261210T124145Z-mgn-initializeservice-answers-204-with-no-body-instead.md own the InitializeService 204-vs-400 divergence itself (replay marked that cluster owned, and it is NOT re-filed here). 20261023T003710Z-mgn-tag-api-and-createlaunchconfigurationtemplate-answer-501-notimplemented.md (cause 3) reports the OPPOSITE direction from the behavioral suite - that the gate does not exist at all and never refuses. The wire corpus shows the gate refusing requests AWS serves, so the two must be reconciled together: InitializeService must be able to establish the initialized state, and the gate must only refuse while the account is genuinely uninitialized.

Cause 1 of 7: CreateApplication is refused with 400 UninitializedAccountException instead of creating the application.
AWS: Smithy com.amazonaws.mgn#CreateApplication binds POST /CreateApplication with success code 201 and output shape Application (applicationID ^app-[0-9a-zA-Z]{17}$, arn, name, description, isArchived, applicationAggregatedStatus, creationDateTime/lastModifiedDateTime ISO8601DatetimeString, tags). Its modeled errors are ConflictException (409), ServiceQuotaExceededException (402) and UninitializedAccountException (400). The recorded response for a well-formed create on an initialized account is 201 with the full Application body (the recording shows name, description, tags echoed from the request and applicationAggregatedStatus {healthStatus: HEALTHY, progressStatus: NOT_STARTED, totalSourceServers: 0}).
Emulator: HTTP 400 with body {message: 'Account not initialized', __type: 'com.amazon.mgn#UninitializedAccountException'} and header x-amzn-errortype: UninitializedAccountException; the whole Application body is absent (applicationID, arn, name, description, applicationAggregatedStatus, creationDateTime, lastModifiedDateTime, tags all missing).
Why: CreateApplication is the entry point of the MGN application model. A client gets a modeled-but-wrong 400 refusal for a request AWS accepts, so no application can be created at all and every downstream step (associate, archive, export) is unreachable. This single cause blocks five fixture steps in the cluster.
Fix: the CreateApplication handler and the account-initialization state it consults - the gate must not refuse an account the corpus treats as initialized, and on the success path the handler must mint the id and serialize the full Application body with 201.
Traces: mgn-application-archive-and-delete#setup#1 (also mgn-application-create-update-archive-delete#task#1, mgn-associate-source-servers-unknown-server-rejected#task#1, mgn-disassociate-source-servers-unknown-server-rejected#task#1, mgn-inventory-import-of-own-application-succeeds#task#2).

Cause 2 of 7: CreateApplication is refused with the same 400 on the status-only cluster, i.e. the refusal is not confined to one request shape.
AWS: as cause 1 - POST /CreateApplication, success 201.
Emulator: HTTP 400 instead of 201 (status-only divergence; same UninitializedAccountException refusal).
Why: the refusal reproduces across unrelated fixtures and request bodies, so no caller can create an application by any route; this cluster alone blocks five more setup steps.
Fix: same handler as cause 1; confirm the fix across both clusters rather than only the body-bearing one.
Traces: mgn-application-unarchive-returns-to-active-listing#setup#1 (also mgn-application-wave-associate-disassociate#setup#3, mgn-list-applications-archive-filter-and-paging#setup#1 and #setup#2, mgn-source-servers-of-new-application-none#setup#1).

Cause 3 of 7: CreateWave is refused with 400 UninitializedAccountException.
AWS: Smithy com.amazonaws.mgn#CreateWave binds POST /CreateWave with success code 201 and output shape Wave; modeled errors ConflictException (409), ServiceQuotaExceededException (402), UninitializedAccountException (400). The recorded success is 201.
Emulator: HTTP 400 'Account not initialized' / com.amazon.mgn#UninitializedAccountException.
Why: waves are the grouping layer above applications; with CreateWave refused, wave/application association and the whole cutover grouping model are unusable.
Fix: the CreateWave handler and its account-initialization gate.
Traces: mgn-application-wave-associate-disassociate#setup#1 (also #setup#2).

Cause 4 of 7: CreateWave is refused with the same 400 on the body-bearing cluster, dropping the entire Wave response.
AWS: as cause 3; the recorded 201 body carries waveID (^wave-[0-9a-zA-Z]{17}$), arn, name, description, waveAggregatedStatus {healthStatus HEALTHY, progressStatus NOT_STARTED, totalApplications 0}, creationDateTime, lastModifiedDateTime and tags.
Emulator: HTTP 400; waveID, arn, name, description, waveAggregatedStatus, creationDateTime, lastModifiedDateTime and tags are all missing.
Why: a client cannot obtain a wave id, so archive/unarchive/delete flows keyed on it never start.
Fix: same handler as cause 3, plus the Wave serializer on the success path.
Traces: mgn-wave-archive-and-delete#setup#1 (also mgn-wave-archive-unarchive-lifecycle#task#1).

Cause 5 of 7: DescribeSourceServers is refused with 400 UninitializedAccountException instead of returning an empty page.
AWS: Smithy com.amazonaws.mgn#DescribeSourceServers binds POST /DescribeSourceServers with success code 200, output {items: SourceServersList, nextToken}; modeled errors UninitializedAccountException (400) and ValidationException (400). The recording shows 200 with items: [] when the account has no source servers - an empty result is a success, not an error.
Emulator: HTTP 400 'Account not initialized'; items is absent.
Why: DescribeSourceServers is the paginated read every MGN client uses to discover servers. Refusing it with a modeled 400 makes 'no source servers' indistinguishable from 'account broken', and SDK paginators abort instead of yielding an empty page.
Fix: the DescribeSourceServers handler and its account-initialization gate; an account with no source servers must answer 200 with an empty items list.
Traces: mgn-disconnect-from-service-absent-source-server-rejected#task#1 (also mgn-finalize-cutover-absent-source-server-rejected#task#1, mgn-retry-data-replication-absent-source-server-rejected#task#1, mgn-source-servers-of-new-application-none#task#3).

Cause 6 of 7: StartExport is refused with 400 UninitializedAccountException instead of starting the export task.
AWS: Smithy com.amazonaws.mgn#StartExport binds POST /StartExport with success code 202 and output {exportTask: ExportTask}; modeled errors ServiceQuotaExceededException (402), UninitializedAccountException (400), ValidationException (400). The recording shows 202 with an exportTask carrying exportID, arn, the request's s3Bucket/s3Key/s3BucketOwner, status, progressPercentage and the request's tags.
Emulator: HTTP 400 'Account not initialized'; exportTask is absent.
Why: inventory export is how a caller gets its migration plan out of MGN; the 202-with-task contract is what clients poll on, and a 400 ends the flow before any export id exists.
Fix: the StartExport handler and its account-initialization gate, plus the ExportTask serializer on the 202 path.
Traces: mgn-inventory-export-to-own-bucket#task#2.

Cause 7 of 7: StartImport is refused with 400 UninitializedAccountException instead of starting the import task.
AWS: Smithy com.amazonaws.mgn#StartImport binds POST /StartImport with success code 202 and output {importTask: ImportTask}; modeled errors ConflictException (409), ResourceNotFoundException (404), ServiceQuotaExceededException (402), UninitializedAccountException (400), ValidationException (400). The recording shows 202 with an importTask carrying importID, arn, the request's s3BucketSource (s3Bucket/s3Key/s3BucketOwner), creationDateTime, a null endDateTime, status, progressPercentage, a null summary and an empty tags map.
Emulator: HTTP 400 'Account not initialized'; importTask is absent.
Why: inventory import is the bulk entry path for applications and waves; a modeled 400 means a client can never obtain an importID to poll, so no import can be tracked or its errors listed.
Fix: the StartImport handler and its account-initialization gate, plus the ImportTask serializer on the 202 path.
Traces: mgn-inventory-import-of-own-application-succeeds#task#4.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (emulator up: /__admin/health 200, data listener :40015 accepting). 343 steps, 131 passed, 96 mismatched, score 38.2%.

In every cause below the emulator's refusal is byte-identical in shape: HTTP 400, body {"message": "Account not initialized", "__type": "com.amazon.mgn#UninitializedAccountException"}, header x-amzn-errortype: UninitializedAccountException. 'Account not initialized' is the emulator's own fixed text; AWS serves no error at all for these requests.

[cause 1] CreateApplication - mgn-application-archive-and-delete#setup#1 (4 further steps in cluster)
  Expected (recorded AWS): 201 with Application body - applicationID '<shaped>', arn '<shaped>', name (from request), description (from request), applicationAggregatedStatus {lastUpdateDateTime '<shaped>', healthStatus 'HEALTHY', progressStatus 'NOT_STARTED', totalSourceServers 0}, creationDateTime '<shaped>', lastModifiedDateTime '<shaped>', tags (from request).
  Actual (emulator):       400; all of the above members missing.

[cause 2] CreateApplication - mgn-application-unarchive-returns-to-active-listing#setup#1 (4 further steps)
  Expected: 201. Actual: 400.

[cause 3] CreateWave - mgn-application-wave-associate-disassociate#setup#1 (1 further step)
  Expected: 201. Actual: 400.

[cause 4] CreateWave - mgn-wave-archive-and-delete#setup#1 (1 further step)
  Expected: 201 with Wave body - waveID, arn, name, description, waveAggregatedStatus {healthStatus 'HEALTHY', progressStatus 'NOT_STARTED', totalApplications 0}, creationDateTime, lastModifiedDateTime, tags.
  Actual: 400; all missing.

[cause 5] DescribeSourceServers - mgn-disconnect-from-service-absent-source-server-rejected#task#1 (3 further steps)
  Expected: 200 with items: []. Actual: 400; items missing.

[cause 6] StartExport - mgn-inventory-export-to-own-bucket#task#2
  Expected: 202 with exportTask {exportID, arn, s3Bucket, s3Key, s3BucketOwner, status, progressPercentage, tags}.
  Actual: 400; exportTask missing.

[cause 7] StartImport - mgn-inventory-import-of-own-application-succeeds#task#4
  Expected: 202 with importTask {importID, arn, s3BucketSource{...}, creationDateTime, endDateTime null, status, progressPercentage, summary null, tags {}}.
  Actual: 400; importTask missing.

Model support (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json):
  CreateApplication POST /CreateApplication code 201; errors ConflictException(409), ServiceQuotaExceededException(402), UninitializedAccountException(400).
  CreateWave POST /CreateWave code 201; same error set.
  DescribeSourceServers POST /DescribeSourceServers code 200; errors UninitializedAccountException(400), ValidationException(400).
  StartExport POST /StartExport code 202; errors ServiceQuotaExceededException(402), UninitializedAccountException(400), ValidationException(400).
  StartImport POST /StartImport code 202; errors ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), UninitializedAccountException(400), ValidationException(400).
  UninitializedAccountException: structure, client error, httpError 400, members {message, code}.

Contrast inside the same replay: mgn CreateNetworkMigrationDefinition answered 201 and ListNetworkMigrationMappings answered 200 on the same emulator instance, so the account-initialization gate is engaged on some handlers and not others - it is not one global switch.

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout (health: GET /__admin/health, data listener :40015).
2. Replay the wire corpus simparity-wire-aws-v1, or just the fixtures named below.
3. Cause 1: replay mgn-application-archive-and-delete step setup#1 - POST /CreateApplication with a name, description and tags. The emulator answers 400 {"message":"Account not initialized","__type":"com.amazon.mgn#UninitializedAccountException"}; AWS answers 201 with the full Application body.
4. Cause 2: replay mgn-application-unarchive-returns-to-active-listing step setup#1 - same 400 instead of 201.
5. Cause 3: replay mgn-application-wave-associate-disassociate step setup#1 - POST /CreateWave answers 400 instead of 201.
6. Cause 4: replay mgn-wave-archive-and-delete step setup#1 - POST /CreateWave answers 400; the whole Wave body (waveID, arn, waveAggregatedStatus, timestamps, tags) is missing.
7. Cause 5: replay mgn-disconnect-from-service-absent-source-server-rejected step task#1 - POST /DescribeSourceServers answers 400 instead of 200 with items: [].
8. Cause 6: replay mgn-inventory-export-to-own-bucket step task#2 - POST /StartExport answers 400 instead of 202 with exportTask.
9. Cause 7: replay mgn-inventory-import-of-own-application-succeeds step task#4 - POST /StartImport answers 400 instead of 202 with importTask.
10. Re-replay all seven fixture steps after the fix; ALL SEVEN must pass before closing this issue.
