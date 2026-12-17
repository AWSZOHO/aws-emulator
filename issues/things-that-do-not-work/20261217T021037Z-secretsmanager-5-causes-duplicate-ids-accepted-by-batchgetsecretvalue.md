Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: secretsmanager.batch-get-secret-value-name-and-arn-of-one-secret-rejected-as-duplicates secretsmanager.put-resource-policy-non-default-policy-name-rejected secretsmanager.put-resource-policy-under-a-non-default-name-rejected-and-reads-stay-open secretsmanager.delete-resource-policy-under-a-non-default-name-rejected-and-the-deny-holds secretsmanager.delete-secret-force-true-with-recovery-window-rejected-while-force-false-schedules-it secretsmanager.delete-secret-force-with-out-of-range-recovery-window-reports-the-range-error secretsmanager.disassociate-cross-account-replica-on-a-secret-that-is-not-a-cross-account-primary-rejected
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager.batch-get-secret-value-name-and-arn-of-one-secret-rejected-as-duplicates|_refusal#9|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {answer!r}")
Issue-Key: secretsmanager.put-resource-policy-non-default-policy-name-rejected|run#8|AssertionError|assert got == _PUT_REFUSAL, f"PutResourcePolicy({_OTHER_NAME!r}) answered {got!r}"
Issue-Key: secretsmanager.put-resource-policy-under-a-non-default-name-rejected-and-reads-stay-open|run#10|AssertionError|assert refused == want, f"attaching under {OTHER_NAME!r}: expected {want!r}, got {refused!r}"
Issue-Key: secretsmanager.delete-resource-policy-under-a-non-default-name-rejected-and-the-deny-holds|run#12|AssertionError|assert removed == expected, f"deleting under {STRAY!r}: expected {expected!r}, got {removed!r}"
Issue-Key: secrets-manager|DeleteSecret|InvalidParameterException
Issue-Key: secretsmanager.delete-secret-force-with-out-of-range-recovery-window-reports-the-range-error|run#10|AssertionError|assert both == ("InvalidParameterException", _RANGE), (
Issue-Key: secretsmanager.disassociate-cross-account-replica-on-a-secret-that-is-not-a-cross-account-primary-rejected|run#10|AssertionError|assert got == ("InvalidRequestException", _NOT_PRIMARY), f"disassociating from a standalone gave {got!r}"
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 8c51e8625d8880c2e9c63109ee2eba8eda305a6f

# secretsmanager: 5 causes — duplicate ids accepted by BatchGetSecretValue, emulator-authored resource-policy-name refusal, two DeleteSecret recovery-window validation defects, and a mis-classified DisassociateCrossAccountReplica refusal

> _Note: this issue was identified against the code base at commit `8c51e8625d8880c2e9c63109ee2eba8eda305a6f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteSecret

## Description
Five net-new root causes behind the seven failing secretsmanager checks (none marked ALREADY FILED or OWNED). The open secretsmanager issues on file all concern rotation (20261027T052624Z, 20261028T061500Z, 20261030T010250Z) and cover none of these.

Cause 1 of 5: BatchGetSecretValue accepts one secret named twice.
AWS: Smithy BatchGetSecretValue declares InvalidRequestException (400) and takes SecretIdList (1-20 entries). A list naming the same secret by its name and by its ARN, in either order, is refused with InvalidRequestException whose message begins "Duplicate secret ID" and ends "secret ID list.", naming the later of the two ids in the request as the duplicate (the fixed text is the sentence frame; the id inside it comes from the request); nothing is served and the secret's versions are untouched. A name beside a *different* secret's ARN is served normally.
Emulator: the call answers HTTP 200 and serves the one secret twice — two identical SecretValues entries (same ARN, Name, VersionId, SecretString) and Errors [].
Why: a client that relies on a one-entry-per-secret answer silently gets duplicates and never sees the refusal AWS raises for a malformed batch.
Fix: BatchGetSecretValue's request validation (resolve each SecretIdList entry to its secret and refuse a repeated resolution before any value is read).
Traces: secretsmanager.batch-get-secret-value-name-and-arn-of-one-secret-rejected-as-duplicates.

Cause 2 of 5: the non-default PolicyName refusal is emulator-authored and not per-operation.
AWS: Smithy PutResourcePolicy and DeleteResourcePolicy both take an optional PolicyName and declare InvalidParameterException (400). A PolicyName other than "default" is refused with InvalidParameterException and a message naming the operation: "Resource policy name is not valid for PutResourcePolicy." from PutResourcePolicy and "Resource policy name is not valid for DeleteResourcePolicy." from DeleteResourcePolicy (both entirely fixed text — the rejected name does not appear). Nothing is attached or removed, and GetResourcePolicy for that name is ResourceNotFoundException "Secrets Manager can't find the specified policy for PolicyName: <name>".
Emulator: both operations answer InvalidParameterException with one shared sentence of its own, "Invalid PolicyName. You can only attach, modify or delete the default resource policy."
Why: a client matching on AWS's message (or distinguishing which call refused) does not recognise the refusal, and the two operations become indistinguishable in logs.
Fix: the PolicyName validation in the PutResourcePolicy and DeleteResourcePolicy handlers — each must emit its own AWS sentence.
Traces: secretsmanager.put-resource-policy-non-default-policy-name-rejected, secretsmanager.put-resource-policy-under-a-non-default-name-rejected-and-reads-stay-open, secretsmanager.delete-resource-policy-under-a-non-default-name-rejected-and-the-deny-holds.

Cause 3 of 5: DeleteSecret treats ForceDeleteWithoutRecovery=false as a conflict with RecoveryWindowInDays.
AWS: Smithy DeleteSecret takes RecoveryWindowInDays and ForceDeleteWithoutRecovery, both optional with no default. Only a *true* force conflicts with a stated window; ForceDeleteWithoutRecovery=false beside RecoveryWindowInDays=9 is no conflict at all — the secret is scheduled, DescribeSecret reports DeletedDate, and the response's DeletionDate falls that many days after it.
Emulator: that call is refused InvalidParameterException "You can't use ForceDeleteWithoutRecovery in conjunction with RecoveryWindowInDays." — the conflict sentence, raised on the presence of the member rather than on its value.
Why: a client that passes the flag explicitly as false (as SDK wrappers and IaC layers often do) cannot schedule a deletion with a recovery window at all.
Fix: DeleteSecret's parameter validation — branch on the boolean's value, not on whether it was sent.
Traces: secretsmanager.delete-secret-force-true-with-recovery-window-rejected-while-force-false-schedules-it.

Cause 4 of 5: DeleteSecret reports the losing refusal when force and an out-of-range window are both wrong.
AWS: with ForceDeleteWithoutRecovery=true and RecoveryWindowInDays=3, the range check wins: InvalidParameterException "The RecoveryWindowInDays value must be between 7 and 30 days (inclusive)." (fixed text; the 7 and 30 are the documented bounds, not request values). The conflict sentence is reserved for force=true beside an in-range window.
Emulator: that request is refused with the conflict message "You can't use ForceDeleteWithoutRecovery in conjunction with RecoveryWindowInDays." instead.
Why: the caller is told to drop the force flag when the actual defect is the window value, so the obvious fix still fails.
Fix: the validation order inside DeleteSecret — range-check RecoveryWindowInDays before the force/window conflict.
Traces: secretsmanager.delete-secret-force-with-out-of-range-recovery-window-reports-the-range-error.

Cause 5 of 5: DisassociateCrossAccountReplica mis-classifies a standalone secret.
AWS: Smithy DisassociateCrossAccountReplica declares InvalidRequestException and ResourceNotFoundException (both 400) and takes SecretId plus CrossAccountReplicaARN. Called with an existing secret that is not a cross-account primary, it is refused InvalidRequestException "Current secret is not a cross-account primary secret." (fixed text); ResourceNotFoundException "Secrets Manager can't find the specified secret." is reserved for a SecretId that does not exist.
Emulator: the standalone-primary case answers ResourceNotFoundException "Secrets Manager can't find the specified cross-account replica." — the wrong error class and a sentence AWS does not use here, blaming the replica argument for the primary's state.
Why: a client cannot tell "this secret has no cross-account replication" from "this secret does not exist", and retry/branching logic keyed on ResourceNotFoundException takes the wrong path.
Fix: the precondition order in the DisassociateCrossAccountReplica handler — check the named secret's cross-account-primary state before resolving the replica ARN.
Traces: secretsmanager.disassociate-cross-account-replica-on-a-secret-that-is-not-a-cross-account-primary-rejected.

## Evidence
Cause 1: AssertionError: the call was expected to be refused but answered {'SecretValues': [{'ARN': 'arn:aws:secretsmanager:us-west-2:…:secret:sim2real-bgsv-dup-one-…', 'Name': 'sim2real-bgsv-dup-one-…', 'VersionId': 'e78a6606-…', 'SecretString': '[REDACTED]', 'VersionStages': ['AWSCURRENT'], …}, {…the identical entry again…}], 'Errors': [], 'ResponseMetadata': {'HTTPStatusCode': 200, …}} for SecretIdList=[name, ARN of the same secret].
Cause 2: AssertionError: PutResourcePolicy('secondary') answered ('InvalidParameterException', 'Invalid PolicyName. You can only attach, modify or delete the default resource policy.'); attaching under 'reader-lock': expected ('InvalidParameterException', 'Resource policy name is not valid for PutResourcePolicy.'); deleting under 'audit_copy': expected ('InvalidParameterException', 'Resource policy name is not valid for DeleteResourcePolicy.'), got ('InvalidParameterException', 'Invalid PolicyName. You can only attach, modify or delete the default resource policy.').
Cause 3: botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the DeleteSecret operation: You can't use ForceDeleteWithoutRecovery in conjunction with RecoveryWindowInDays. — raised by delete_secret(SecretId=arn, ForceDeleteWithoutRecovery=False, RecoveryWindowInDays=9), which must be accepted.
Cause 4: AssertionError: force beside an out-of-range window gave ('InvalidParameterException', "You can't use ForceDeleteWithoutRecovery in conjunction with RecoveryWindowInDays."); the range refusal wins — expected ('InvalidParameterException', 'The RecoveryWindowInDays value must be between 7 and 30 days (inclusive).').
Cause 5: AssertionError: disassociating from a standalone gave ('ResourceNotFoundException', "Secrets Manager can't find the specified cross-account replica.") — expected ('InvalidRequestException', 'Current secret is not a cross-account primary secret.').

## Steps to Reproduce
Cause 1: CreateSecret two secrets; BatchGetSecretValue(SecretIdList=[nameA, arnA]) and [arnA, nameA] — both answer 200 with two copies instead of InvalidRequestException.
Cause 2: CreateSecret, then PutResourcePolicy(SecretId, ResourcePolicy=<any valid doc>, PolicyName="secondary") and DeleteResourcePolicy(SecretId, PolicyName="audit_copy") — both return the shared emulator sentence.
Cause 3: CreateSecret, then DeleteSecret(SecretId, ForceDeleteWithoutRecovery=False, RecoveryWindowInDays=9) — refused instead of scheduling.
Cause 4: CreateSecret, then DeleteSecret(SecretId, ForceDeleteWithoutRecovery=True, RecoveryWindowInDays=3) — the conflict message is returned instead of the 7-30 range message.
Cause 5: CreateSecret two standalone secrets, then DisassociateCrossAccountReplica(SecretId=<first ARN>, CrossAccountReplicaARN=<second ARN>) — ResourceNotFoundException instead of InvalidRequestException.
