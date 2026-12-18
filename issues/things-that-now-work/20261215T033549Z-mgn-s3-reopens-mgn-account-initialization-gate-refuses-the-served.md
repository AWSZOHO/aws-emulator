Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mgn__s3.exported-inventory-reimport-updates-application-in-place mgn__s3.import-inventory-creates-associated-wave-and-application mgn__s3.start-export-non-csv-key-rejected mgn__s3.start-import-reused-token-other-source-rejected
Issue-Key: mgn|CreateWave|UninitializedAccountException
Issue-Key: mgn__s3|StartImport|UninitializedAccountException
Issue-Key: mgn|StartExport|UninitializedAccountException
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService com.amazonaws.s3#AmazonS3
Issue-Commit: d753be6c1656a6bb1759d37f3cd9695aa047194c

# REOPENS: mgn account-initialization gate refuses the served account again — CreateWave, StartImport and StartExport all answer UninitializedAccountException, so the whole S3 inventory import/export flow is unreachable

> _Note: this issue was identified against the code base at commit `d753be6c1656a6bb1759d37f3cd9695aa047194c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartImport

## Description
REOPENS 20261207T182741Z-mgn-s3-reopens-mgn-account-initialization-gate-again-refuses-the.md: its fix left the call refused. The same four mgn__s3 checks abort on their first gated call with the same refusal, so this is not a new defect — it is that refusal under a new owner. The gate has flipped polarity once more: the later fix of 20261208T184514Z-mgn-account-initialization-gate-never-refuses-the-served--r2.md (which asked the gate to be *able* to refuse) once again refuses the single account this emulator serves, so every gated mgn control-plane operation is refused.

This issue carries 1 root cause.

Cause 1 of 1: the account-initialization gate refuses the account the emulator serves, so CreateWave, StartImport and StartExport are all refused with UninitializedAccountException on their very first call, and nothing behind the gate is ever exercised. Failing check ids for this cause: mgn__s3.exported-inventory-reimport-updates-application-in-place, mgn__s3.import-inventory-creates-associated-wave-and-application, mgn__s3.start-export-non-csv-key-rejected, mgn__s3.start-import-reused-token-other-source-rejected.

AWS: Smithy com.amazonaws.mgn (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json) models UninitializedAccountException with httpError 400 on all three operations, but only as the answer for an account Application Migration Service has NOT been initialized in. CreateWave: POST /CreateWave, success code 201, input name (required, @length 1..256, @pattern ^[^\s\x00]( *[^\s\x00])*$), description (@length 0..600), tags (@length 0..50), accountID (@length 12..12); output waveID (@length 22, @pattern ^wave-[0-9a-zA-Z]{17}$), arn, name, description, isArchived, waveAggregatedStatus, creationDateTime/lastModifiedDateTime (ISO8601DatetimeString), tags; errors ConflictException(409), ServiceQuotaExceededException(402), UninitializedAccountException(400). StartImport: POST /StartImport, success code 202, input clientToken (@idempotencyToken, @length 0..64), s3BucketSource (required), tags (@length 0..50); output importTask; errors ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), UninitializedAccountException(400), ValidationException(400). StartExport: POST /StartExport, success code 202, input s3Bucket (required, @pattern ^[a-zA-Z0-9.\-_]{1,255}$), s3Key (required, @pattern ^[^\x00]{1,1020}\.csv$), s3BucketOwner, tags; output exportTask; errors ServiceQuotaExceededException(402), UninitializedAccountException(400), ValidationException(400). InitializeService: POST /InitializeService, success code 204, errors AccessDeniedException(403), ValidationException(400) — it is the only operation that onboards an account, and all four failing checks carry the harness prerequisite tag requires:mgn-initialized and never call it, i.e. they run against an account that is already onboarded. Recorded behavior on such an account: CreateWave is ACCEPTED (201, minted waveID matching ^wave-[0-9a-zA-Z]{17}$), StartImport is ACCEPTED (202 with an importTask echoing the request's s3BucketSource, settling SUCCEEDED), StartExport is ACCEPTED (202 with an exportTask settling SUCCEEDED) — the gate is never the answer. The refusals those checks then assert are the operations' own: replaying a clientToken with a different s3BucketSource is ConflictException with the fixed message "Arguments on this idempotent request are inconsistent with arguments used in previous request(s).", and a StartExport s3Key that does not end in .csv is BadRequestException with the fixed message "Invalid request body" (recorded behavior only for the wire code of that refusal). In all of these the fixed text is as quoted; the variable parts — bucket name, object key, wave and application names, importID/exportID — come from the request and the emulator's own state, never from any one recording.

Emulator: each of the four checks aborts on its first gated call with HTTP 400, error code UninitializedAccountException and the message "Account not initialized" (that whole message is fixed text, so the divergence is the refusal itself, not its wording). Replay output: "botocore.errorfactory.UninitializedAccountException: An error occurred (UninitializedAccountException) when calling the CreateWave operation: Account not initialized", and the identical refusal when calling StartImport (two checks) and StartExport. Because the gate answers first, nothing downstream is observed at all: no 202 importTask or exportTask, no SUCCEEDED import summary counts, no ListImportErrors read, no wave/application creation or association, and neither the ConflictException idempotency wording nor the BadRequestException .csv-key refusal — which the model's @pattern on s3Key makes an input-validation concern that must be reached before any account check.

Why: a client working in the single account this emulator serves — an account that needs no InitializeService call — is told at its very first call to initialize an account that is already onboarded. The bulk wave/application control plane and the entire documented export / edit / re-import workflow are unreachable, and client error handling that keys on this gate (initialize, then retry) loops forever, because the served account can never satisfy it.

Fix: the account-initialization gate in the mgn crate's state — the default contents of the initialized-accounts set and the is_initialized() predicate every handler that models UninitializedAccountException consults. The one account the emulator serves must pass the gate from the moment the store exists, while an account named by an explicit accountID member that the emulator holds no credentials for must still answer the modeled UninitializedAccountException, and InitializeService must keep being able to conclude in its modeled ValidationException. The CreateWave, StartImport (token replay, quota, sheet read) and StartExport (s3Key pattern validation, task settlement) handlers need only to become reachable; StartExport must additionally apply its s3Key @pattern validation ahead of any account check.

Traces: mgn__s3.import-inventory-creates-associated-wave-and-application and mgn__s3.start-import-reused-token-other-source-rejected both abort on the first StartImport; mgn__s3.exported-inventory-reimport-updates-application-in-place aborts on CreateWave; mgn__s3.start-export-non-csv-key-rejected aborts on the control StartExport. Prior owners of this same refusal, all marked fixed: 20261127T193651Z-mgn-s3-2-net-new-causes-startimport-is.md, 20261130T003255Z-mgn-s3-reopens-mgn-s3-inventory-import-export-flow-still.md, 20261202T102710Z-mgn-s3-reopens-mgn-startimport-still-refuses-the-s3-inventory.md, 20261204T172452Z-mgn-account-initialization-gate-never-refuses-the-served.md, 20261207T182741Z-mgn-s3-reopens-mgn-account-initialization-gate-again-refuses-the.md, 20261208T184514Z-mgn-account-initialization-gate-never-refuses-the-served--r2.md. The still-open 20261023T003710Z-mgn-tag-api-and-createlaunchconfigurationtemplate-answer-501-notimplemented.md describes the opposite polarity (gate never refuses) and does not cover these checks.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading mgn__s3 — 4 failing checks, none marked ALREADY FILED and none marked OWNED, all with the identical refusal.

[error] mgn__s3.exported-inventory-reimport-updates-application-in-place
  botocore.errorfactory.UninitializedAccountException: An error occurred (UninitializedAccountException) when calling the CreateWave operation: Account not initialized
  Expected (AWS, onboarded account): HTTP 201 with a minted waveID matching ^wave-[0-9a-zA-Z]{17}$ and the request's name/description echoed.
  Actual (emulator): HTTP 400, code UninitializedAccountException, message 'Account not initialized'.

[error] mgn__s3.import-inventory-creates-associated-wave-and-application
  botocore.errorfactory.UninitializedAccountException: An error occurred (UninitializedAccountException) when calling the StartImport operation: Account not initialized
  Expected (AWS): HTTP 202 with an importTask echoing the request's s3BucketSource; the task settles SUCCEEDED with summary (created, modified) of waves (1,0), applications (1,0), servers (0,0); ListImportErrors empty; the named wave and application exist and the application carries the wave's waveID.
  Actual (emulator): HTTP 400, code UninitializedAccountException, message 'Account not initialized', on the first StartImport.

[error] mgn__s3.start-import-reused-token-other-source-rejected
  botocore.errorfactory.UninitializedAccountException: An error occurred (UninitializedAccountException) when calling the StartImport operation: Account not initialized
  Expected (AWS): the first StartImport answers 202 and settles SUCCEEDED; the same clientToken with a different s3BucketSource is refused ConflictException 'Arguments on this idempotent request are inconsistent with arguments used in previous request(s).' and starts nothing; the token replayed unchanged returns the first importID.
  Actual (emulator): HTTP 400, code UninitializedAccountException, message 'Account not initialized', on the first StartImport.

[error] mgn__s3.start-export-non-csv-key-rejected
  botocore.errorfactory.UninitializedAccountException: An error occurred (UninitializedAccountException) when calling the StartExport operation: Account not initialized
  Expected (AWS): StartExport(s3Bucket=<bucket>, s3Key='<prefix>/<name>.csv') answers 202 and settles SUCCEEDED; StartExport with the same key ending '.txt' is refused ('BadRequestException', 'Invalid request body'), writes no object and creates no extra export task.
  Actual (emulator): HTTP 400, code UninitializedAccountException, message 'Account not initialized', on the control StartExport.

Model support (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json): CreateWave POST /CreateWave code 201, errors ConflictException(409)/ServiceQuotaExceededException(402)/UninitializedAccountException(400); StartImport POST /StartImport code 202, errors ConflictException(409)/ResourceNotFoundException(404)/ServiceQuotaExceededException(402)/UninitializedAccountException(400)/ValidationException(400); StartExport POST /StartExport code 202 with s3Key @pattern ^[^\x00]{1,1020}\.csv$, errors ServiceQuotaExceededException(402)/UninitializedAccountException(400)/ValidationException(400); InitializeService POST /InitializeService code 204.

All four checks carry the harness tag requires:mgn-initialized and none of them calls InitializeService.

## Steps to Reproduce
1. Clone the mockforge-aws-emulator repo and boot the emulator built from that checkout. Do NOT call mgn InitializeService — these checks model an account that is already onboarded.
2. Call mgn CreateWave(name='<any valid name>'). The emulator answers HTTP 400 / UninitializedAccountException / 'Account not initialized'; AWS answers 201 with a minted waveID matching ^wave-[0-9a-zA-Z]{17}$.
3. Create an S3 bucket, PutObject a one-row inventory CSV (header 'mgn:wave:name,mgn:app:name,mgn:app:description'), and call mgn StartImport(s3BucketSource={s3Bucket,s3Key}). Same HTTP 400 / UninitializedAccountException; AWS answers 202 with an importTask that settles SUCCEEDED and creates the sheet's wave and application.
4. Call StartImport again with the same clientToken but a different s3Key. Behind the gate this is unreachable; AWS refuses it with ConflictException 'Arguments on this idempotent request are inconsistent with arguments used in previous request(s).'
5. Call mgn StartExport(s3Bucket=<bucket>, s3Key='reports/inventory.csv'). Same HTTP 400 / UninitializedAccountException; AWS answers 202 with an exportTask that settles SUCCEEDED. Then call StartExport with s3Key='reports/inventory.txt': AWS refuses it ('BadRequestException', 'Invalid request body') and writes nothing — that refusal is currently unreachable behind the gate.
6. Re-replay mgn__s3.exported-inventory-reimport-updates-application-in-place, mgn__s3.import-inventory-creates-associated-wave-and-application, mgn__s3.start-export-non-csv-key-rejected and mgn__s3.start-import-reused-token-other-source-rejected; ALL FOUR must pass before closing.
