Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-application-archive-and-delete
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-application-archive-and-delete mgn-application-unarchive-returns-to-active-listing mgn-wave-archive-and-delete mgn-inventory-export-import-request-validation-rejected mgn-source-server-config-error-paths mgn-application-create-update-archive-delete mgn-connector-name-and-settings-refusals
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ArchiveApplication|4xx->4xx|$.__type
Issue-Key: mgn|ArchiveApplication|4xx->4xx|$.message
Issue-Key: mgn|ArchiveApplication|4xx->4xx|$.resourceId
Issue-Key: mgn|ArchiveApplication|4xx->4xx|$.resourceType
Issue-Key: mgn|ArchiveApplication|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|ArchiveApplication|4xx->4xx|status
Issue-Key: mgn|UnarchiveApplication|4xx->4xx|$.__type
Issue-Key: mgn|UnarchiveApplication|4xx->4xx|$.message
Issue-Key: mgn|UnarchiveApplication|4xx->4xx|$.resourceId
Issue-Key: mgn|UnarchiveApplication|4xx->4xx|$.resourceType
Issue-Key: mgn|UnarchiveApplication|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|UnarchiveApplication|4xx->4xx|status
Issue-Key: mgn|ArchiveWave|4xx->4xx|$.__type
Issue-Key: mgn|ArchiveWave|4xx->4xx|$.message
Issue-Key: mgn|ArchiveWave|4xx->4xx|$.resourceId
Issue-Key: mgn|ArchiveWave|4xx->4xx|$.resourceType
Issue-Key: mgn|ArchiveWave|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|ArchiveWave|4xx->4xx|status
Issue-Key: mgn|ListExportErrors|4xx->4xx|$.__type
Issue-Key: mgn|ListExportErrors|4xx->4xx|$.message
Issue-Key: mgn|ListExportErrors|4xx->4xx|$.resourceId
Issue-Key: mgn|ListExportErrors|4xx->4xx|$.resourceType
Issue-Key: mgn|ListExportErrors|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|ListExportErrors|4xx->4xx|status
Issue-Key: mgn|ListImportErrors|4xx->4xx|$.__type
Issue-Key: mgn|ListImportErrors|4xx->4xx|$.message
Issue-Key: mgn|ListImportErrors|4xx->4xx|$.resourceId
Issue-Key: mgn|ListImportErrors|4xx->4xx|$.resourceType
Issue-Key: mgn|ListImportErrors|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|ListImportErrors|4xx->4xx|status
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|$.__type
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|$.message
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|$.resourceId
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|$.resourceType
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|status
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$.__type
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$.message
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$.resourceId
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$.resourceType
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|status
Issue-Key: mgn|CreateApplication|4xx->4xx|$.__type
Issue-Key: mgn|CreateApplication|4xx->4xx|$.message
Issue-Key: mgn|CreateApplication|4xx->4xx|$.resourceId
Issue-Key: mgn|CreateApplication|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|CreateApplication|4xx->4xx|status
Issue-Key: mgn|CreateConnector|4xx->4xx|$.__type
Issue-Key: mgn|CreateConnector|4xx->4xx|$.code
Issue-Key: mgn|CreateConnector|4xx->4xx|$.message
Issue-Key: mgn|CreateConnector|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|CreateConnector|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: d753be6c1656a6bb1759d37f3cd9695aa047194c

# mgn uninitialized-account refusal masks modeled 404 and 409 errors on nine operations (9 causes)

> _Note: this issue was identified against the code base at commit `d753be6c1656a6bb1759d37f3cd9695aa047194c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ArchiveApplication

## Description
Nine net-new root causes in the mgn (ApplicationMigrationService) crate. Each is a different operation whose ERROR path is wrong: the emulator answers HTTP 400 UninitializedAccountException (message 'Account not initialized', __type 'com.amazon.mgn#UninitializedAccountException', header x-amzn-errortype: UninitializedAccountException) where AWS answers the operation's own modeled refusal - a 404 ResourceNotFoundException for a resource id that names nothing, or a 409 ConflictException for a duplicate name. Each cause lives in its own handler and must be closed separately.

The refusal's precedence is also wrong, not just its code: the emulator's account-initialization gate fires AHEAD of the resource lookup and the name-conflict check, so no not-found or conflict verdict is ever reached. This is the error-path half of the same latched gate reported in the companion issue 'mgn account-initialization gate wrongly refuses valid creates and reads...' filed in this same sweep; fixing the gate is necessary but NOT sufficient here, because each handler must then still produce its own modeled 404/409 with the right body members.

RELATED OPEN ISSUES (none cover these causes): 20261022T132055Z-mgn-initializeservice-returns-204-success-instead-of-modeled.md and 20261210T124145Z-mgn-initializeservice-answers-204-with-no-body-instead.md own the InitializeService divergence (that cluster was marked owned and is not re-filed). 20261213T202711Z-mgn-unarchiveapplication-404s-on-an-archived-application-and.md reports UnarchiveApplication 404-ing on an application that EXISTS - the inverse of cause 2 here, which is about an application that does NOT exist. 20261213T142403Z-mgn-createconnector-refuses-a-valid-create-with-409.md owns CreateConnector refusing a VALID create; cause 9 here is the opposite - a duplicate-name create that must be refused with 409 and is not.

AWS error-message shape, common to causes 1-7: the recorded ResourceNotFoundException message is the fixed template "<ResourceType> with Id: '<id>' was not found", where the leading resource-type word is fixed per operation ('Application', 'Wave', 'Export', 'Import', 'Source server') and <id> is the id taken verbatim from the request; the response also carries resourceId (the request's id) and resourceType (the fixed type word), per Smithy com.amazonaws.mgn#ResourceNotFoundException {message, code, resourceId, resourceType}, httpError 404. The ids quoted in the traces below are the probe values from one recording and fill the template; they are not part of it.

Cause 1 of 9: ArchiveApplication does not answer 404 ResourceNotFoundException for an unknown applicationID.
AWS: Smithy com.amazonaws.mgn#ArchiveApplication binds POST /ArchiveApplication (success 200) and models ResourceNotFoundException (404), ConflictException (409), ServiceQuotaExceededException (402), UninitializedAccountException (400). Recorded: 404 with message "Application with Id: '<applicationID>' was not found", resourceId = the request's applicationID, resourceType = 'Application', __type 'com.amazon.mgn#ResourceNotFoundException', x-amzn-errortype ResourceNotFoundException.
Emulator: 400 with message 'Account not initialized', __type 'com.amazon.mgn#UninitializedAccountException', x-amzn-errortype 'UninitializedAccountException'; resourceId and resourceType absent.
Why: a client cannot distinguish 'this application id does not exist' from 'your account is not set up'. Retry logic keyed on UninitializedAccountException will loop on initialization forever for what is really a permanent 404.
Fix: the ArchiveApplication handler - look the applicationID up in application state and refuse with the modeled 404 (message template, resourceId, resourceType 'Application') when it is absent; run the account gate only when the account really is uninitialized.
Traces: mgn-application-archive-and-delete#task#6.

Cause 2 of 9: UnarchiveApplication does not answer 404 ResourceNotFoundException for an unknown applicationID.
AWS: Smithy com.amazonaws.mgn#UnarchiveApplication binds POST /UnarchiveApplication (success 200) and models ResourceNotFoundException (404), ServiceQuotaExceededException (402), UninitializedAccountException (400). Recorded: 404, message "Application with Id: '<applicationID>' was not found", resourceId = request id, resourceType 'Application'.
Emulator: 400 'Account not initialized' / UninitializedAccountException; resourceId and resourceType absent.
Why: same as cause 1 on the unarchive path - a permanent not-found is reported as a transient account problem.
Fix: the UnarchiveApplication handler's lookup and error path.
Traces: mgn-application-unarchive-returns-to-active-listing#task#9.

Cause 3 of 9: ArchiveWave does not answer 404 ResourceNotFoundException for an unknown waveID.
AWS: Smithy com.amazonaws.mgn#ArchiveWave binds POST /ArchiveWave (success 200) and models ResourceNotFoundException (404), ConflictException (409), ServiceQuotaExceededException (402), UninitializedAccountException (400). Recorded: 404, message "Wave with Id: '<waveID>' was not found", resourceId = request id, resourceType 'Wave'.
Emulator: 400 'Account not initialized' / UninitializedAccountException; resourceId and resourceType absent.
Why: wave-level cleanup code cannot tell a stale wave id from an account fault, so it cannot decide whether to skip or retry.
Fix: the ArchiveWave handler's lookup and error path (resourceType 'Wave').
Traces: mgn-wave-archive-and-delete#task#6.

Cause 4 of 9: ListExportErrors does not answer 404 ResourceNotFoundException for an unknown exportID.
AWS: Smithy com.amazonaws.mgn#ListExportErrors binds POST /ListExportErrors (success 200, paginated items/nextToken) and models UninitializedAccountException (400) and ValidationException (400). The model does not list ResourceNotFoundException, so for the not-found verdict this is recorded behavior only: AWS answers 404 with message "Export with Id: '<exportID>' was not found", resourceId = the request's exportID, resourceType 'Export', __type 'com.amazon.mgn#ResourceNotFoundException'.
Emulator: 400 'Account not initialized' / UninitializedAccountException; resourceId and resourceType absent.
Why: a caller polling an export's errors by id gets a 400 that reads as an account problem, so it never learns the export id is wrong.
Fix: the ListExportErrors handler - resolve exportID against export state and refuse with the recorded 404 (resourceType 'Export') when it resolves to nothing.
Traces: mgn-inventory-export-import-request-validation-rejected#task#3.

Cause 5 of 9: ListImportErrors does not answer 404 ResourceNotFoundException for an unknown importID.
AWS: Smithy com.amazonaws.mgn#ListImportErrors binds POST /ListImportErrors (success 200, paginated) and models UninitializedAccountException (400) and ValidationException (400); the 404 is recorded behavior only - message "Import with Id: '<importID>' was not found", resourceId = the request's importID, resourceType 'Import'.
Emulator: 400 'Account not initialized' / UninitializedAccountException; resourceId and resourceType absent.
Why: same as cause 4 on the import path; import-error polling cannot terminate on a bad id.
Fix: the ListImportErrors handler's lookup and error path (resourceType 'Import').
Traces: mgn-inventory-export-import-request-validation-rejected#task#4.

Cause 6 of 9: PutSourceServerAction does not answer 404 ResourceNotFoundException for an unknown sourceServerID.
AWS: Smithy com.amazonaws.mgn#PutSourceServerAction binds POST /PutSourceServerAction (success 200) and models ConflictException (409), ResourceNotFoundException (404), UninitializedAccountException (400), ValidationException (400). Recorded: 404, message "Source server with Id: '<sourceServerID>' was not found", resourceId = request id, resourceType 'Source server', x-amzn-errortype 'ResourceNotFoundException'.
Emulator: 400 'Account not initialized' / UninitializedAccountException, x-amzn-errortype 'UninitializedAccountException'; resourceId and resourceType absent.
Why: post-launch action configuration is written per source server; a wrong server id is reported as an account fault, so automation retries a write that can never succeed.
Fix: the PutSourceServerAction handler - validate sourceServerID against source-server state before writing, and refuse with the modeled 404 (resourceType 'Source server').
Traces: mgn-source-server-config-error-paths#task#16.

Cause 7 of 9: ListSourceServerActions does not answer 404 ResourceNotFoundException for an unknown sourceServerID.
AWS: Smithy com.amazonaws.mgn#ListSourceServerActions binds POST /ListSourceServerActions (success 200, paginated) and models ResourceNotFoundException (404) and UninitializedAccountException (400). Recorded: 404, message "Source server with Id: '<sourceServerID>' was not found", resourceId = request id, resourceType 'Source server'.
Emulator: 400 'Account not initialized' / UninitializedAccountException; resourceId and resourceType absent.
Why: the read side of the same action model; a client enumerating actions for a stale server id cannot tell it to stop.
Fix: the ListSourceServerActions handler's lookup and error path.
Traces: mgn-source-server-config-error-paths#task#17.

Cause 8 of 9: CreateApplication does not answer 409 ConflictException for a duplicate application name.
AWS: Smithy com.amazonaws.mgn#CreateApplication models ConflictException (409) with members {message, code, resourceId, resourceType, errors}. Recorded: 409 with message 'Application with name <name> already exists' - fixed text 'Application with name ' + the request's name + ' already exists' - plus resourceId naming the existing application's id and __type 'com.amazon.mgn#ConflictException'.
Emulator: 400 'Account not initialized' / UninitializedAccountException; resourceId absent.
Why: name uniqueness is part of the application contract. Without the 409 a client cannot implement create-or-reuse, and it is told the account is broken instead of that the name is taken.
Fix: the CreateApplication handler's name-conflict check - compare against existing (non-deleted) application names and refuse with the modeled 409 carrying the conflicting name in the message and the existing application's id in resourceId; the check must run after input validation and not be pre-empted by the account gate.
Traces: mgn-application-create-update-archive-delete#task#5.

Cause 9 of 9: CreateConnector does not answer 409 ConflictException for a duplicate connector name.
AWS: Smithy com.amazonaws.mgn#CreateConnector binds POST /CreateConnector (success 201) and models UninitializedAccountException (400) and ValidationException (400); the conflict verdict is recorded behavior only - 409 with the fixed message 'Connector with the same name already exists.' (no interpolated values), code 'ConnectorNameAlreadyExists' and __type 'com.amazon.mgn#ConflictException'.
Emulator: 400 'Account not initialized' / UninitializedAccountException; the code member is absent.
Why: a client reusing a connector name is told its account is uninitialized rather than that the name collides, so it cannot fall back to looking the existing connector up.
Fix: the CreateConnector handler's name-conflict check - refuse a name already held by an existing connector with the recorded 409, including the code member 'ConnectorNameAlreadyExists'.
Traces: mgn-connector-name-and-settings-refusals#task#2 (also #task#8).

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (emulator up; /__admin/health 200, data listener :40015 accepting). 343 steps, 131 passed, 96 mismatched, score 38.2%.

Every cause below shows the identical emulator refusal: HTTP 400, body {"message": "Account not initialized", "__type": "com.amazon.mgn#UninitializedAccountException"}, header x-amzn-errortype: UninitializedAccountException.

[cause 1] ArchiveApplication - mgn-application-archive-and-delete#task#6
  Expected (recorded AWS): 404; message "Application with Id: 'app-00000000000000000' was not found"; resourceId 'app-00000000000000000'; resourceType 'Application'; __type 'com.amazon.mgn#ResourceNotFoundException'.
  Actual: 400; message 'Account not initialized'; __type 'com.amazon.mgn#UninitializedAccountException'; resourceId/resourceType missing.

[cause 2] UnarchiveApplication - mgn-application-unarchive-returns-to-active-listing#task#9
  Expected: 404; message "Application with Id: 'app-f531010979f3201b6' was not found"; resourceId 'app-f531010979f3201b6'; resourceType 'Application'. Actual: 400 as above.

[cause 3] ArchiveWave - mgn-wave-archive-and-delete#task#6
  Expected: 404; message "Wave with Id: 'wave-00000000000000000' was not found"; resourceId 'wave-00000000000000000'; resourceType 'Wave'. Actual: 400 as above.

[cause 4] ListExportErrors - mgn-inventory-export-import-request-validation-rejected#task#3
  Expected: 404; message "Export with Id: 'export-00000000000000000' was not found"; resourceId 'export-00000000000000000'; resourceType 'Export'. Actual: 400 as above.

[cause 5] ListImportErrors - mgn-inventory-export-import-request-validation-rejected#task#4
  Expected: 404; message "Import with Id: 'import-00000000000000000' was not found"; resourceId 'import-00000000000000000'; resourceType 'Import'. Actual: 400 as above.

[cause 6] PutSourceServerAction - mgn-source-server-config-error-paths#task#16
  Expected: 404; message "Source server with Id: 's-0123456789abcdef0' was not found"; resourceId 's-0123456789abcdef0'; resourceType 'Source server'; x-amzn-errortype 'ResourceNotFoundException'.
  Actual: 400; x-amzn-errortype 'UninitializedAccountException'.

[cause 7] ListSourceServerActions - mgn-source-server-config-error-paths#task#17
  Expected: 404; message "Source server with Id: 's-0123456789abcdef0' was not found"; resourceId 's-0123456789abcdef0'; resourceType 'Source server'; x-amzn-errortype 'ResourceNotFoundException'. Actual: 400 as above.

[cause 8] CreateApplication (duplicate name) - mgn-application-create-update-archive-delete#task#5
  Expected: 409; message 'Application with name SIM2REAL-PROBE-MGN-APP-rf2d1e31118-RENAMED already exists' (fixed text 'Application with name ' / ' already exists'; the name is the request's); resourceId = the existing application's id; __type 'com.amazon.mgn#ConflictException'.
  Actual: 400 'Account not initialized'; resourceId missing.

[cause 9] CreateConnector (duplicate name) - mgn-connector-name-and-settings-refusals#task#2 (also #task#8)
  Expected: 409; message 'Connector with the same name already exists.' (entirely fixed text); code 'ConnectorNameAlreadyExists'; __type 'com.amazon.mgn#ConflictException'.
  Actual: 400 'Account not initialized'; code missing.

Model support (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json):
  ResourceNotFoundException: client error, httpError 404, members {message, code, resourceId, resourceType}.
  ConflictException: client error, httpError 409, members {message, code, resourceId, resourceType, errors}.
  UninitializedAccountException: client error, httpError 400, members {message, code}.
  ArchiveApplication / ArchiveWave: errors ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), UninitializedAccountException(400).
  UnarchiveApplication: ResourceNotFoundException(404), ServiceQuotaExceededException(402), UninitializedAccountException(400).
  PutSourceServerAction: ConflictException(409), ResourceNotFoundException(404), UninitializedAccountException(400), ValidationException(400).
  ListSourceServerActions: ResourceNotFoundException(404), UninitializedAccountException(400).
  ListExportErrors / ListImportErrors: UninitializedAccountException(400), ValidationException(400) only - their 404 is recorded behavior.
  CreateApplication: ConflictException(409), ServiceQuotaExceededException(402), UninitializedAccountException(400).
  CreateConnector: UninitializedAccountException(400), ValidationException(400) - its 409 is recorded behavior.

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1, or just the fixtures below.
3. Cause 1: mgn-application-archive-and-delete step task#6 - POST /ArchiveApplication with an applicationID that exists nowhere. Emulator: 400 'Account not initialized'. AWS: 404 "Application with Id: '<id>' was not found" with resourceId/resourceType.
4. Cause 2: mgn-application-unarchive-returns-to-active-listing step task#9 - POST /UnarchiveApplication with an unknown applicationID; same 400 instead of 404.
5. Cause 3: mgn-wave-archive-and-delete step task#6 - POST /ArchiveWave with an unknown waveID; 400 instead of 404 resourceType 'Wave'.
6. Cause 4: mgn-inventory-export-import-request-validation-rejected step task#3 - POST /ListExportErrors with an unknown exportID; 400 instead of 404 resourceType 'Export'.
7. Cause 5: same fixture step task#4 - POST /ListImportErrors with an unknown importID; 400 instead of 404 resourceType 'Import'.
8. Cause 6: mgn-source-server-config-error-paths step task#16 - POST /PutSourceServerAction with an unknown sourceServerID; 400 instead of 404 resourceType 'Source server'.
9. Cause 7: same fixture step task#17 - POST /ListSourceServerActions with an unknown sourceServerID; 400 instead of 404.
10. Cause 8: mgn-application-create-update-archive-delete step task#5 - POST /CreateApplication reusing an existing application name; 400 instead of 409 'Application with name <name> already exists'.
11. Cause 9: mgn-connector-name-and-settings-refusals step task#2 - POST /CreateConnector reusing an existing connector name; 400 instead of 409 'Connector with the same name already exists.' with code 'ConnectorNameAlreadyExists'.
12. Re-replay all nine fixture steps after the fix; ALL NINE must pass before closing this issue.
