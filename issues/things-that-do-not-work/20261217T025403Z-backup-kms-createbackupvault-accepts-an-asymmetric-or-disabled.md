Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__kms.vault-with-asymmetric-key-rejected backup__kms.vault-with-disabled-customer-key-rejected
Issue-Key: backup__kms.vault-with-asymmetric-key-rejected|_refused#15|AssertionError|raise AssertionError(f"expected a refusal, got a success: {answer!r}")
Issue-Key: backup__kms.vault-with-disabled-customer-key-rejected|_refusal#13|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {out!r}")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.kms#TrentService
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# backup__kms: CreateBackupVault accepts an asymmetric or disabled EncryptionKeyArn that AWS refuses (2 causes)

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBackupVault

## Description
CreateBackupVault stores whatever EncryptionKeyArn it is handed without ever asking KMS about the key, so vaults are created on keys AWS Backup rejects.

Cause 1 of 2: an asymmetric (RSA) customer managed key is accepted.
AWS: AWS Backup requires a symmetric encryption key for a vault. Smithy (backup): CreateBackupVault.EncryptionKeyArn is a free-form ARN with no modeled key-spec constraint, and CreateBackupVault models InvalidParameterValueException (client, 400); recorded behavior shows AWS answering HTTP 400 InvalidParameterValueException with the message 'Invalid Key provided by the user. CustomerMasterKeySpec of type <key-spec> is not supported. Please use type of SYMMETRIC_DEFAULT.' — the fixed text is everything but <key-spec>, which is the KeySpec/CustomerMasterKeySpec KMS reports for the named key (RSA_2048 in the recording). No vault is listed under the refused name.
Emulator: returns HTTP 200 with BackupVaultName/BackupVaultArn/CreationDate and creates the vault.
Why: a client that relies on Backup rejecting an unusable key gets a vault that can never seal a recovery point; the validation error it is written to handle never arrives, and cleanup/listing logic sees a vault AWS would not have created.
Fix: CreateBackupVault's handler/validation — resolve EncryptionKeyArn through KMS and refuse a non-SYMMETRIC_DEFAULT key before any vault state is written.
Traces: backup__kms.vault-with-asymmetric-key-rejected

Cause 2 of 2: a disabled customer managed key is accepted.
AWS: a vault may only be created on an enabled key. Recorded behavior: HTTP 400 InvalidParameterValueException, message 'Invalid Key provided by the user. <key-arn> is disabled.' — fixed text 'Invalid Key provided by the user. ' and ' is disabled.' with <key-arn> taken from the request; ListBackupVaults does not show the refused name.
Emulator: returns HTTP 200 and creates the vault on the disabled key.
Why: callers that disable a key to fence a vault see the fence silently ignored, and a vault exists whose key cannot be used.
Fix: CreateBackupVault's handler/validation — check the key's KeyState with KMS and refuse anything other than Enabled.
Traces: backup__kms.vault-with-disabled-customer-key-rejected

## Evidence
Expected (AWS): CreateBackupVault -> 400 InvalidParameterValueException, 'Invalid Key provided by the user. CustomerMasterKeySpec of type RSA_2048 is not supported. Please use type of SYMMETRIC_DEFAULT.' (asymmetric key) / 'Invalid Key provided by the user. <key-arn> is disabled.' (disabled key); no vault created.
Actual (emulator): HTTP 200 with {'BackupVaultName': 'sim2real-xsvc-vault-72608a2d786c', 'BackupVaultArn': 'arn:aws:backup:us-west-2:<account>:backup-vault:...', 'CreationDate': ...} for the RSA key, and the same 200 for the disabled key; the checks fail with 'expected a refusal, got a success' / 'the call was expected to be refused but returned ...'.

## Steps to Reproduce
1. kms:CreateKey with KeySpec=RSA_2048, KeyUsage=ENCRYPT_DECRYPT; call backup:CreateBackupVault with EncryptionKeyArn = that key's ARN -> emulator answers 200 and creates the vault.
2. kms:CreateKey (symmetric) then kms:DisableKey; call backup:CreateBackupVault with that key's ARN -> emulator answers 200 and creates the vault.
3. In both cases AWS answers 400 InvalidParameterValueException and ListBackupVaults shows no vault under that name.
