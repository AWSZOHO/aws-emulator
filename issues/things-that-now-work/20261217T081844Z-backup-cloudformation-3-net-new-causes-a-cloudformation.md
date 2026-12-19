Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__cloudformation.restore-cloudformation-template-change-set-carries-description-and-stack-parameters backup__cloudformation.restore-cloudformation-template-without-change-set-or-stack-name-rejected backup__cloudformation.deploy-backup-legal-hold-round-trip-then-canceled-on-stack-delete backup__cloudformation.deploy-backup-legal-hold-future-to-date-rejected
Issue-Key: backup__cloudformation.restore-cloudformation-template-change-set-carries-description-and-stack-parameters|_until#17|AssertionError|raise AssertionError(f"{what} did not settle in {cap_s}s; last read {value!r}")
Issue-Key: backup__cloudformation.restore-cloudformation-template-without-change-set-or-stack-name-rejected|_until#17|AssertionError|raise AssertionError(f"{what} did not settle in {cap_s}s; last read {value!r}")
Issue-Key: backup__cloudformation.deploy-backup-legal-hold-round-trip-then-canceled-on-stack-delete|run#14|AssertionError|assert (out["HoldRef"], out["HoldArn"]) == (hold_arn, hold_arn), (
Issue-Key: backup__cloudformation.deploy-backup-legal-hold-future-to-date-rejected|run#21|AssertionError|assert got == _REJECTED, f"handler reason {got!r}, expected {_REJECTED!r}"
Issue-Finder-Service: com.amazonaws.backup#CryoControllerUserManager
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 6992f90482b7d1e8585d3a9d9c6a644a843d1bc9

# backup__cloudformation: 3 net-new causes — a CloudFormation stack backup mints no nested recovery points, AWS::Backup::LegalHold GetAtt Arn names a different hold than Ref, and the CreateLegalHold CREATE_FAILED reason drops AWS's response-body/operation suffix

> _Note: this issue was identified against the code base at commit `6992f90482b7d1e8585d3a9d9c6a644a843d1bc9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBackupJob

## Description
Three net-new causes where AWS Backup and CloudFormation meet. All three must be closed before this issue is submitted.

Cause 1 of 3: a backup of a CloudFormation stack completes but mints no nested (child) recovery points, so the stack's CloudFormation template recovery point never exists.
AWS: Smithy — StartBackupJob (PUT /backup-jobs) returns RecoveryPointArn and IsParent (Boolean2, default false). Backing up a stack resource ARN is a composite backup: the parent recovery point is composite (IsParent true) and AWS additionally mints nested recovery points in the same vault, each carrying ParentRecoveryPointArn equal to the parent's ARN, one of which has ResourceType "CloudFormation" and holds the saved template; the structure is documented at https://docs.aws.amazon.com/aws-backup/latest/devguide/restore-application-stacks.html, and the exact set is recorded behavior only. That CloudFormation-typed child is the recovery point a restore is started from, and GetRecoveryPointRestoreMetadata on it returns StackParameters (the parameter values captured at backup time).
Emulator: the stack backup job reaches State COMPLETED and reports a parent RecoveryPointArn, but ListRecoveryPointsByBackupVault never returns any recovery point whose ParentRecoveryPointArn is that parent — the list of children stays empty for the whole settle budget (120 s). No CloudFormation-typed child recovery point is ever created.
Why: every stack-restore path is unreachable. A client following AWS's documented flow (back up a stack, find the CloudFormation child point, StartRestoreJob with StackName/ChangeSetName metadata) has nothing to restore from, and GetRecoveryPointRestoreMetadata's StackParameters can never be read. Both nested-recovery-point checks stop here, so everything downstream of them (change-set description/parameters, the required-metadata refusal) is untested.
Fix: the StartBackupJob handler and its backup-job state machine for a CloudFormation stack resource — mint the composite parent's child recovery points (including the ResourceType "CloudFormation" template point with its StackParameters restore metadata) and link them by ParentRecoveryPointArn, so they appear in ListRecoveryPointsByBackupVault.
Traces: backup__cloudformation.restore-cloudformation-template-change-set-carries-description-and-stack-parameters, backup__cloudformation.restore-cloudformation-template-without-change-set-or-stack-name-rejected.

Cause 2 of 3: AWS::Backup::LegalHold's GetAtt "Arn" returns an ARN that names a different legal hold than Ref and than the stack's own HoldId output.
AWS: recorded behavior only (a CloudFormation resource attribute, not in the Backup Smithy model): for AWS::Backup::LegalHold, Ref and Fn::GetAtt "Arn" both resolve to the created hold's ARN, arn:<partition>:backup:<region>:<account-id>:legal-hold:<legal-hold-id>, where <legal-hold-id> is the id the same hold reports through GetLegalHold/ListLegalHolds. The two outputs are the same string, and that string is the ARN ListTags and GetLegalHold answer for.
Emulator: Ref resolves to the ARN built from the created hold's id, while GetAtt "Arn" resolves to an ARN with an unrelated, freshly generated identifier in the legal-hold position — the two outputs of one resource name two different holds.
Why: a template that passes !GetAtt Hold.Arn to a tagging call, a policy document or another stack addresses a legal hold that does not exist; the check's subsequent reads (ListLegalHolds, GetLegalHold, ListTags on the hold ARN) cannot be reconciled, and a stack consuming the attribute silently wires up a dangling ARN.
Fix: the CloudFormation resource provider for AWS::Backup::LegalHold — resolve the "Arn" attribute from the created hold's stored ARN (the same value Ref returns) instead of minting a new identifier at attribute-resolution time.
Traces: backup__cloudformation.deploy-backup-legal-hold-round-trip-then-canceled-on-stack-delete.

Cause 3 of 3: the CREATE_FAILED ResourceStatusReason for a refused AWS::Backup::LegalHold drops AWS's response-body and operation/error-code suffix.
AWS: recorded behavior only: when the underlying Backup call is refused, CloudFormation's ResourceStatusReason is the service's message followed by the serialized refusal and a parenthesised SDK suffix — "<service message> Response body: {\"Code\":\"<code>\",\"Context\":\"<context>\",\"Type\":null} (Service: Backup; Operation: <OperationName>; Status Code: <status>; Error Code: <ErrorShapeName>; Request ID: <request-id>)", with the resource's ResourceStatusReason-bearing event classified InvalidRequest. The fixed parts are the "Response body: " literal, the semicolon-separated "Service: ... ; Operation: ... ; Status Code: ... ; Error Code: ... ; Request ID: ..." frame and the field names inside the body; the variable parts are the service message (here "Date Range Selection is invalid: To date can not be future date."), the refusal's Code/Context values, the operation name (CreateLegalHold), the HTTP status (400), the error shape name (InvalidParameterValueException) and the per-run request id.
Emulator: renders "<service message> (Service: Backup, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" — comma-separated instead of semicolon-separated, with no "Response body: {...}" segment at all, no "Operation: CreateLegalHold", no "Error Code: InvalidParameterValueException", and an extra "(SDK Attempt Count: <n>)" trailer AWS does not emit.
Why: a deployer that parses the CREATE_FAILED reason to recover the failing operation and the Backup error code (the documented discriminator for Backup's numbered refusals) finds neither, so an automated rollback/diagnosis path cannot classify the failure.
Fix: the CloudFormation resource provider's error-reason rendering for Backup-backed resources — carry the refusal body and the Operation/Error Code fields into the ResourceStatusReason in AWS's frame, and drop the SDK-attempt trailer. Note the already-fixed issue 20261117T184012Z-backup-cloudformation-the-create-failed-reason-for-a-rejected-aws.md made this correction for AWS::Backup::BackupPlan; the same rendering is still wrong for AWS::Backup::LegalHold.
Traces: backup__cloudformation.deploy-backup-legal-hold-future-to-date-rejected.

No open issue covers these: the open cloudformation entry concerns ContinueUpdateRollback's wrong-state refusal, and the open backup entries concern job-start refusals, events delivery, RAM/EFS/KMS interactions and the gateway/external crates.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; emulator serving, bootstrap_signal false. Per-service line: backup__cloudformation 8/12 (67%) 4 failed.

Cause 1 — checks backup__cloudformation.restore-cloudformation-template-change-set-carries-description-and-stack-parameters and backup__cloudformation.restore-cloudformation-template-without-change-set-or-stack-name-rejected, both verdict mismatch, identical failure:
  "AssertionError: nested recovery points did not settle in 120s; last read []"
  The poll is: [p for p in ListRecoveryPointsByBackupVault(vault) if p.get('ParentRecoveryPointArn') == <parent rp arn>], waiting for any p with p['ResourceType'] == 'CloudFormation'. The preceding assertion (backup job State == 'COMPLETED') passed, so the parent job completes and only the children are absent.

Cause 2 — check backup__cloudformation.deploy-backup-legal-hold-round-trip-then-canceled-on-stack-delete, verdict mismatch:
  "AssertionError: Ref 'arn:aws:backup:<region>:<account>:legal-hold:18f1fc14-0f06-8985-0000-000000000001' and GetAtt Arn 'arn:aws:backup:<region>:<account>:legal-hold:738765e3-0d01-4ee6-bd79-e088b697976d', expected 'arn:aws:backup:<region>:<account>:legal-hold:18f1fc14-0f06-8985-0000-000000000001'"
  (the expected value is built from the stack's own HoldId output; the identifiers themselves are per-run, the divergence is that the two attributes disagree).

Cause 3 — check backup__cloudformation.deploy-backup-legal-hold-future-to-date-rejected, verdict mismatch:
  expected handler reason: ('Date Range Selection is invalid: To date can not be future date. Response body: {"Code":"ERROR_4124","Context":"To date can not be future date","Type":null} (Service: Backup; Operation: CreateLegalHold; Status Code: 400; Error Code: InvalidParameterValueException; Request ID: <id>)', 'InvalidRequest')
  actual handler reason:   ('Date Range Selection is invalid: To date can not be future date. (Service: Backup, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'InvalidRequest')

Model evidence (services/service-com-amazonaws-backup-cryocontrollerusermanager/smithy-model/com-amazonaws-backup-cryocontrollerusermanager.json):
  StartBackupJob -> PUT /backup-jobs; output members BackupJobId, RecoveryPointArn (ARN), CreationDate, IsParent (Boolean2, default false) — the composite/parent notion is modeled, the child set is recorded behavior.
  InvalidParameterValueException members: Code, Message, Type, Context (HTTP 400, client).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the behavioral suite simparity-behavioral-aws-v1.
3. Cause 1: either restore-cloudformation-template check — create a CloudFormation stack, StartBackupJob with the stack's StackId as ResourceArn and a Backup service role, wait for the job to reach COMPLETED, then poll ListRecoveryPointsByBackupVault for recovery points whose ParentRecoveryPointArn equals the job's RecoveryPointArn. Expect at least one child with ResourceType 'CloudFormation' whose GetRecoveryPointRestoreMetadata holds StackParameters; observe an empty child list for the full 120 s budget.
4. Cause 2: check backup__cloudformation.deploy-backup-legal-hold-round-trip-then-canceled-on-stack-delete — deploy a stack containing an AWS::Backup::LegalHold and output both !Ref Hold and !GetAtt Hold.Arn. Expect the two outputs to be the same legal-hold ARN (built from the hold id GetLegalHold reports); observe two ARNs with different legal-hold identifiers.
5. Cause 3: check backup__cloudformation.deploy-backup-legal-hold-future-to-date-rejected — deploy a stack whose AWS::Backup::LegalHold has a future ToDate so CreateLegalHold is refused, then read the CREATE_FAILED event's ResourceStatusReason. Expect AWS's 'Response body: {"Code":...} (Service: Backup; Operation: CreateLegalHold; Status Code: 400; Error Code: InvalidParameterValueException; Request ID: ...)' frame; observe the comma-separated '(Service: Backup, Status Code: 400, Request ID: ...) (SDK Attempt Count: ...)' form with no response body, operation or error code.
