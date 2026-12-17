Issue-Source: trace-sweep-divergence
Issue-Trace: secretsmanager-custom-stage-only-put-update-token-replay-and-byte-limit
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: secretsmanager-custom-stage-only-put-update-token-replay-and-byte-limit secretsmanager-update-secret-metadata-only-mints-no-version secretsmanager-create-secret-name-and-rotation-rule-refusals secretsmanager-tag-name-rotation-rule-and-principal-edge-values secretsmanager-delete-secret-refusal-precedence secretsmanager-put-secret-value-refusal-precedence
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager|UpdateSecret|4xx->2xx|$.Message
Issue-Key: secretsmanager|UpdateSecret|4xx->2xx|$.__type
Issue-Key: secretsmanager|UpdateSecret|4xx->2xx|status
Issue-Key: secretsmanager|RotateSecret|4xx->4xx|$.__type
Issue-Key: secretsmanager|DeleteSecret|4xx->4xx|$.Message
Issue-Key: secretsmanager|DeleteSecret|2xx->4xx|$.ARN
Issue-Key: secretsmanager|DeleteSecret|2xx->4xx|$.DeletionDate
Issue-Key: secretsmanager|DeleteSecret|2xx->4xx|$.Name
Issue-Key: secretsmanager|DeleteSecret|2xx->4xx|status
Issue-Key: secretsmanager|PutSecretValue|4xx->4xx|$.Message
Issue-Key: secretsmanager|PutSecretValue|4xx->4xx|$.__type
Issue-Related: 20261217T030607Z-secretsmanager-input-validation-modeled-refusals-replaced-by-generic.md
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07

# secretsmanager write operations: missing ClientRequestToken checks and inverted refusal precedence

> _Note: this issue was identified against the code base at commit `cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateSecret

## Description
Six net-new root causes: secretsmanager's write operations skip the ClientRequestToken check entirely and evaluate their remaining preconditions in the wrong order, so the refusal a caller receives names the wrong defect. Causes 3 and 4 are the wire-side counterparts of Causes 3/4 of the open behavioral issue 20261217T021037Z-secretsmanager-5-causes-duplicate-ids-accepted-by-batchgetsecretvalue.md, which carries no replay key for these fixture steps; no divergence here was marked OWNED.

Cause 1 of 6: UpdateSecret does not require ClientRequestToken when it mints a version.
AWS: Smithy UpdateSecret declares InvalidRequestException (client, HTTP 400). An UpdateSecret that would create a new version without a ClientRequestToken is refused HTTP 400 with {"__type": "InvalidRequestException", "Message": "You must provide a ClientRequestToken value. We recommend a UUID-type value."} — entirely fixed text. No version is created.
Emulator: the call answers HTTP 200 with neither member and the update is applied.
Why: the idempotency token AWS requires is optional in the emulator, so a client built against it omits the token and every such write fails in production; the modeled InvalidRequestException is never produced.
Fix: the ClientRequestToken validation in the UpdateSecret handler, ahead of any version being minted.
Traces: secretsmanager-custom-stage-only-put-update-token-replay-and-byte-limit#task#7 (cluster also covers secretsmanager-update-secret-metadata-only-mints-no-version#task#2, task#6).

Cause 2 of 6: RotateSecret reports the missing rotation Lambda instead of the missing ClientRequestToken.
AWS: RotateSecret without a ClientRequestToken is refused HTTP 400 with __type InvalidParameterException and the fixed message "You must provide a ClientRequestToken value. We recommend a UUID-type value." — that check precedes the rotation-function check.
Emulator: it answers __type InvalidRequestException with "No Lambda rotation function ARN is associated with this secret."
Why: the caller is told to configure a rotation function when the actual defect is the absent token, so the suggested fix does not clear the refusal, and the error class is wrong as well.
Fix: the precondition order in the RotateSecret handler — validate ClientRequestToken before resolving the rotation Lambda.
Traces: secretsmanager-create-secret-name-and-rotation-rule-refusals#task#12 (cluster also covers secretsmanager-tag-name-rotation-rule-and-principal-edge-values#task#10).

Cause 3 of 6: DeleteSecret reports the force/window conflict when the window is out of range.
AWS: Smithy DeleteSecret takes RecoveryWindowInDays and ForceDeleteWithoutRecovery. With both supplied and the window outside the allowed span, the range check wins: HTTP 400 with "The RecoveryWindowInDays value must be between 7 and 30 days (inclusive)." — fixed text, with 7 and 30 the documented bounds rather than request values. The conflict sentence is reserved for force=true beside an in-range window.
Emulator: that request is refused with "You can't use ForceDeleteWithoutRecovery in conjunction with RecoveryWindowInDays."
Why: the caller is told to drop the force flag when the real defect is the window value, so the obvious remediation still fails.
Fix: the validation order in DeleteSecret — range-check RecoveryWindowInDays before the force/window conflict.
Traces: secretsmanager-delete-secret-refusal-precedence#task#6 (cluster also covers task#7).

Cause 4 of 6: DeleteSecret refuses a scheduled deletion AWS accepts.
AWS: DeleteSecret with a valid in-range RecoveryWindowInDays (and ForceDeleteWithoutRecovery absent or false) answers HTTP 200 with ARN, Name and a DeletionDate that many days after the call.
Emulator: the call answers HTTP 400 and returns none of ARN, Name or DeletionDate.
Why: a secret cannot be scheduled for deletion with a recovery window at all, which is the normal deletion path for every client that passes the flag explicitly.
Fix: DeleteSecret's parameter validation — branch on ForceDeleteWithoutRecovery's value, not on whether the member was sent.
Traces: secretsmanager-delete-secret-refusal-precedence#task#11.

Cause 5 of 6: PutSecretValue validates the body before the secret's deletion state.
AWS: PutSecretValue against a secret that is marked for deletion is refused HTTP 400 with "You can't perform this operation on the secret because it was marked for deletion." — the deletion-state check precedes the SecretString/SecretBinary presence check.
Emulator: it answers "You must provide either SecretString or SecretBinary." instead.
Why: the caller is told to add a secret value when the secret cannot accept any write until it is restored, so the retry with a value fails the same way.
Fix: the precondition order in the PutSecretValue handler — deletion state before body validation.
Traces: secretsmanager-put-secret-value-refusal-precedence#task#6.

Cause 6 of 6: the same inversion with both body members supplied, and the wrong error class.
AWS: with both SecretString and SecretBinary set on a secret marked for deletion, the refusal is still __type InvalidRequestException with "You can't perform this operation on the secret because it was marked for deletion."
Emulator: __type InvalidParameterException with "You can't specify both a binary secret value and a string secret value in the same secret."
Why: both the error class and the message are wrong, so a client that branches on InvalidRequestException to detect a deletion-pending secret never takes that branch.
Fix: same ordering fix as Cause 5, which also restores the correct error class.
Traces: secretsmanager-put-secret-value-refusal-precedence#task#7.

## Evidence
Cause 1 (secretsmanager-custom-stage-only-put-update-token-replay-and-byte-limit#task#7): expected HTTP 400 with {"__type": "InvalidRequestException", "Message": "You must provide a ClientRequestToken value. We recommend a UUID-type value."}; got HTTP 200 with neither member.
Cause 2 (secretsmanager-create-secret-name-and-rotation-rule-refusals#task#12): $.__type expected "InvalidParameterException", got "InvalidRequestException"; $.Message expected "You must provide a ClientRequestToken value. We recommend a UUID-type value.", got "No Lambda rotation function ARN is associated with this secret."
Cause 3 (secretsmanager-delete-secret-refusal-precedence#task#6): $.Message expected "The RecoveryWindowInDays value must be between 7 and 30 days (inclusive).", got "You can't use ForceDeleteWithoutRecovery in conjunction with RecoveryWindowInDays."
Cause 4 (#task#11): expected HTTP 200 with $.ARN, $.Name and $.DeletionDate; got HTTP 400 with none of them.
Cause 5 (secretsmanager-put-secret-value-refusal-precedence#task#6): $.Message expected "You can't perform this operation on the secret because it was marked for deletion.", got "You must provide either SecretString or SecretBinary."
Cause 6 (#task#7): $.__type expected "InvalidRequestException", got "InvalidParameterException"; $.Message expected "You can't perform this operation on the secret because it was marked for deletion.", got "You can't specify both a binary secret value and a string secret value in the same secret."

## Steps to Reproduce
Cause 1: CreateSecret, then UpdateSecret(SecretId, SecretString=<new value>) with no ClientRequestToken — answers 200 instead of InvalidRequestException.
Cause 2: CreateSecret with no rotation Lambda, then RotateSecret(SecretId) with no ClientRequestToken.
Cause 3: CreateSecret, then DeleteSecret(SecretId, ForceDeleteWithoutRecovery=True, RecoveryWindowInDays=<out of range>).
Cause 4: CreateSecret, then DeleteSecret(SecretId, ForceDeleteWithoutRecovery=False, RecoveryWindowInDays=<in range>) — refused instead of scheduling.
Cause 5: CreateSecret, DeleteSecret to mark it for deletion, then PutSecretValue(SecretId) with no SecretString/SecretBinary.
Cause 6: same secret, PutSecretValue(SecretId, SecretString=..., SecretBinary=...).
