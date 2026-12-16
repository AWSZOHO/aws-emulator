Issue-Source: trace-sweep-divergence
Issue-Trace: backup-start-backup-job-window-lifecycle-index-refusals
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: backup-start-backup-job-window-lifecycle-index-refusals backup-start-restore-job-recovery-point-arn-kind-refusals
Issue-Shape-Id: com.amazonaws.backup#CryoControllerUserManager
Issue-Key: backup|StartBackupJob|4xx->4xx|$.Code
Issue-Key: backup|StartBackupJob|4xx->4xx|$.Context
Issue-Key: backup|StartBackupJob|4xx->4xx|$.Message
Issue-Key: backup|StartBackupJob|4xx->2xx|$.Code
Issue-Key: backup|StartBackupJob|4xx->2xx|$.Message
Issue-Key: backup|StartBackupJob|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: backup|StartBackupJob|4xx->2xx|status
Issue-Key: backup|StartRestoreJob|4xx->4xx|$.Code
Issue-Key: backup|StartRestoreJob|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.backup#CryoControllerUserManager
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager
Issue-Commit: 8b2425fb9ce56669dfcc40aefb51b1699ae096aa

# backup: 4 net-new causes — StartBackupJob window/Index refusals drop Code and Context, CompleteWindowMinutes relative minimum is unchecked, and StartRestoreJob misclassifies an unsupported resource type

> _Note: this issue was identified against the code base at commit `8b2425fb9ce56669dfcc40aefb51b1699ae096aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBackupJob

## Description
Four net-new causes in the backup crate's job-start refusal path. They share one fault: when StartBackupJob / StartRestoreJob refuse a request, the emulator either answers a refusal body that is not the one AWS Backup words for that condition (wrong/absent Code, wrong/absent Message, absent Context), or does not refuse at all. All four must be closed before this issue is submitted.

Cause 1 of 4: StartWindowMinutes below the documented minimum is refused with emulator-authored text and no Code/Context.
AWS: Smithy — StartBackupJob.StartWindowMinutes targets WindowMinutes (long); its model doc states "If this value is included, it must be at least 60 minutes to avoid errors" and "a maximum value of 100 years (52,560,000 minutes)". The modeled refusal InvalidParameterValueException (HTTP 400) declares members Code, Message, Type and Context. For a below-minimum start window AWS populates all three of Code, Message and Context: Code is the fixed token "ERROR_3006"; Message is the fixed two-sentence form "StartWindowMinutes parameter is below minimum value. StartWindowMinutes minimum value is: <minimum> minutes", where only <minimum> is variable (it is the service's minimum for that member, 60); Context carries that same minimum as a bare string ("60"). Recorded behavior confirms the triple at HTTP 400.
Emulator: answers HTTP 400 (correct status) but the body carries NO Code and NO Context at all, and the Message reads "StartWindowMinutes must be between 60 and 52560000 minutes" — a range sentence the emulator composes itself, not AWS's below-minimum sentence.
Why: a client that branches on the refusal's Code (the documented, stable discriminator for Backup's numbered refusals) sees a null and cannot tell a below-minimum window from any other InvalidParameterValueException; a client that reads Context to surface the violated limit gets nothing; and a client that string-matches the message sees text AWS never emits.
Fix: the StartBackupJob handler's window validation — crate::state::rejected_window_minutes, as called from the (member, minutes, minimum) loop in the handler — must build the below-minimum InvalidParameterValueException with Code/Message/Context populated as above, rather than a single range sentence.
Traces: backup-start-backup-job-window-lifecycle-index-refusals#task#3.

Cause 2 of 4: CompleteWindowMinutes is accepted when it is not at least 60 minutes greater than StartWindowMinutes — the job is created instead of refused.
AWS: Smithy — StartBackupJob.CompleteWindowMinutes (WindowMinutes, long); the model doc ties it to StartWindowMinutes ("It does not add additional time for StartWindowMinutes") and gives the same 52,560,000-minute ceiling, but states no relative floor, so the relative rule is recorded behavior only: AWS refuses the call with HTTP 400 InvalidParameterValueException whose Code is the fixed token "ERROR_3007" and whose Message is wholly fixed text, "CompleteWindowMinutes must be at least 60 minutes greater than StartWindowMinutes" (no variable parts), and sets the x-amzn-errortype header to the modeled error shape. Nothing is created.
Emulator: answers HTTP 200 and returns a StartBackupJobOutput — the request succeeds. No Code, no Message, no x-amzn-errortype header, because no refusal is raised: the handler validates CompleteWindowMinutes only against an absolute minimum of 0, so no relative check against StartWindowMinutes exists.
Why: the strongest cause in this bundle. A client that relies on AWS rejecting an unsatisfiable completion window gets a job id and a recovery point for a job AWS would never have started, so emulator state diverges from AWS state for every subsequent read (DescribeBackupJob, ListRecoveryPointsByBackupVault, DescribeBackupVault), and negative tests that assert the refusal pass vacuously.
Fix: the StartBackupJob handler's window validation — add the relative gate alongside the absolute range checks in the (member, minutes, minimum) loop, refusing before anything is minted.
Traces: backup-start-backup-job-window-lifecycle-index-refusals#task#4.

Cause 3 of 4: an out-of-range Index value is refused at the constraint boundary instead of with Backup's own numbered refusal.
AWS: Smithy — StartBackupJob.Index targets the Index enum with values ENABLED | DISABLED. A value outside that set is refused at HTTP 400 with the modeled InvalidParameterValueException populated as Backup words it: Code is the fixed token "ERROR_3409" and Message is the wholly fixed sentence "Invalid Index value" (no variable parts). Recorded behavior confirms both fields at HTTP 400.
Emulator: answers HTTP 400 — the status is right — but the body carries NO Code and NO Message, because the unknown enum value is rejected by the shared constraint walk at the request boundary and serialized as the boundary's own violation shape, which has no Code/Message members. The handler itself never classifies the value: it only pattern-matches Some("ENABLED") and treats every other value, valid or not, as the default arm.
Why: a client cannot distinguish an invalid Index from any other boundary violation, and gets neither of the two fields Backup documents for this refusal; error-code-driven retry/branch logic reads a null Code.
Fix: StartBackupJob's validation — classify an unknown Index value in the operation's own validation (or map the boundary violation for that member) into InvalidParameterValueException with Code "ERROR_3409" and Message "Invalid Index value", instead of letting the generic constraint violation serialize.
Traces: backup-start-backup-job-window-lifecycle-index-refusals#task#6.

Cause 4 of 4: StartRestoreJob reports "recovery point not found" for a recovery-point ARN whose resource type is unsupported.
AWS: Smithy — StartRestoreJob.RecoveryPointArn (ARN) @required, and the modeled refusal class carries Code/Message. Which refusal applies is recorded behavior only: AWS decides the ARN's resource-type KIND before it looks the recovery point up, so an ARN naming a resource type Backup does not support is refused at HTTP 400 with Code "ERROR_3807" and the fixed sentence "Invalid resource type. The resource type is not supported" (no variable parts). The not-found classification — Code "ERROR_3806", "Cannot find recovery point" — is reserved for an ARN of a SUPPORTED type that names no stored recovery point.
Emulator: answers HTTP 400 with Code "ERROR_3806" and Message "Cannot find recovery point" — the not-found classification — for an ARN of an unsupported resource type. The unsupported-type gate is missing, so the request falls through to the recovery-point lookup, which naturally misses.
Why: the two conditions are remediated differently — an unsupported type is a permanent, request-shaped error, while a missing recovery point is a state error a caller may fix by creating or waiting for the point. A client branching on Code retries forever against a resource type Backup will never restore.
Fix: StartRestoreJob's validation — gate the recovery-point ARN's resource-type kind ahead of the store lookup in the handler, answering ERROR_3807 for an unsupported type and leaving ERROR_3806 for a supported type that is absent.
Traces: backup-start-restore-job-recovery-point-arn-kind-refusals#task#2.

No open issue covers any of these four: the open backup entries concern BackupSearch refusal fidelity, GetBackupPlan's post-delete 200, backup__events delivery, unimplemented CreateLegalHold/CreateTieringConfiguration/TagResource stubs, and the backup-gateway crate — none touch StartBackupJob or StartRestoreJob.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, bootstrap_signal=false):

Cause 1 — fixture backup-start-backup-job-window-lifecycle-index-refusals, step task#3, verdict mismatch, expected 400 / actual 400:
  $.Code: missing (expected 'ERROR_3006', got None)
  $.Context: missing (expected '60', got None)
  $.Message: value_mismatch (expected 'StartWindowMinutes parameter is below minimum value. StartWindowMinutes minimum value is: 60 minutes', got 'StartWindowMinutes must be between 60 and 52560000 minutes')

Cause 2 — same fixture, step task#4, verdict mismatch, expected 400 / actual 200:
  status: expected 400, got 200
  $.Code: missing (expected 'ERROR_3007', got None)
  $.Message: missing (expected 'CompleteWindowMinutes must be at least 60 minutes greater than StartWindowMinutes', got None)
  $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)

Cause 3 — same fixture, step task#6, verdict mismatch, expected 400 / actual 400:
  $.Code: missing (expected 'ERROR_3409', got None)
  $.Message: missing (expected 'Invalid Index value', got None)

Cause 4 — fixture backup-start-restore-job-recovery-point-arn-kind-refusals, step task#2, verdict mismatch, expected 400 / actual 400:
  $.Code: value_mismatch (expected 'ERROR_3807', got 'ERROR_3806')
  $.Message: value_mismatch (expected 'Invalid resource type. The resource type is not supported', got 'Cannot find recovery point')

Model evidence (services/service-com-amazonaws-backup-cryocontrollerusermanager/smithy-model/com-amazonaws-backup-cryocontrollerusermanager.json):
  StartBackupJob -> PUT /backup-jobs, errors include InvalidParameterValueException (client, HTTP 400) whose members are Code, Message, Type, Context.
  StartBackupJobInput.StartWindowMinutes doc: "it must be at least 60 minutes to avoid errors" / "maximum value of 100 years (52,560,000 minutes)".
  StartBackupJobInput.CompleteWindowMinutes doc: "Like StartWindowMinutes, this parameter has a maximum value of 100 years (52,560,000 minutes)" — no relative floor stated, so the 60-minute relative rule is recorded behavior only.
  Index enum values: [ENABLED, DISABLED].
  StartRestoreJob -> PUT /restore-jobs, RecoveryPointArn @required, errors include InvalidParameterValueException and ResourceNotFoundException (both client, HTTP 400).

Code evidence:
  services/service-com-amazonaws-backup-cryocontrollerusermanager/src/ops/start_backup_job.rs:457-473 — both windows go through one loop, ("StartWindowMinutes", input.start_window_minutes, crate::state::MIN_START_WINDOW_MINUTES) and ("CompleteWindowMinutes", input.complete_window_minutes, 0), each handed to crate::state::rejected_window_minutes(member, minutes, minimum): an absolute range check only, with no Code/Context on the refusal it builds and no comparison of CompleteWindowMinutes against StartWindowMinutes.
  services/service-com-amazonaws-backup-cryocontrollerusermanager/src/ops/start_backup_job.rs:657-661 — Index is consumed as match input.index.as_deref() { Some("ENABLED") => ..., _ => None }, so the handler never classifies an out-of-set value.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Cause 1: replay fixture backup-start-backup-job-window-lifecycle-index-refusals step task#3 — StartBackupJob (PUT /backup-jobs) with a valid vault, resource ARN and IAM role ARN and StartWindowMinutes below 60. Expect HTTP 400 with Code 'ERROR_3006', Context '60' and Message 'StartWindowMinutes parameter is below minimum value. StartWindowMinutes minimum value is: 60 minutes'; observe 400 with no Code, no Context and the message 'StartWindowMinutes must be between 60 and 52560000 minutes'.
4. Cause 2: same fixture step task#4 — StartBackupJob with CompleteWindowMinutes less than StartWindowMinutes + 60. Expect HTTP 400 with Code 'ERROR_3007', Message 'CompleteWindowMinutes must be at least 60 minutes greater than StartWindowMinutes' and an x-amzn-errortype header; observe HTTP 200 and a created backup job.
5. Cause 3: same fixture step task#6 — StartBackupJob with an Index value outside {ENABLED, DISABLED}. Expect HTTP 400 with Code 'ERROR_3409' and Message 'Invalid Index value'; observe HTTP 400 with neither field set.
6. Cause 4: fixture backup-start-restore-job-recovery-point-arn-kind-refusals step task#2 — StartRestoreJob (PUT /restore-jobs) with a RecoveryPointArn whose resource type Backup does not support. Expect HTTP 400 with Code 'ERROR_3807' and Message 'Invalid resource type. The resource type is not supported'; observe Code 'ERROR_3806' and Message 'Cannot find recovery point'.
