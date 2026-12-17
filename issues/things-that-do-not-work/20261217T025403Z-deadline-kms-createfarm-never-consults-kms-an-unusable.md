Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: deadline__kms.create-farm-with-disabled-key-rejected deadline__kms.create-farm-with-key-policy-denying-create-grant-rejected deadline__kms.farm-with-customer-key-grants-deadline-farm-scoped-use deadline__kms.deleting-a-farm-retires-its-key-grants
Issue-Key: deadline__kms.create-farm-with-disabled-key-rejected|_refused#10|AssertionError|raise AssertionError(f"CreateFarm on a disabled key was accepted: {answer!r}")
Issue-Key: deadline__kms.create-farm-with-key-policy-denying-create-grant-rejected|_refusal#9|AssertionError|raise AssertionError(f"CreateFarm was accepted on a key that denies it grants: {resp!r}")
Issue-Key: deadline__kms.farm-with-customer-key-grants-deadline-farm-scoped-use|_until#21|Timeout|time.sleep(pause)
Issue-Key: deadline__kms.deleting-a-farm-retires-its-key-grants|_wait_for#10|Timeout|time.sleep(nap)
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.deadline#Deadline com.amazonaws.kms#TrentService
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# deadline__kms: CreateFarm never consults KMS — an unusable kmsKeyArn is accepted and no farm-scoped grant is ever created or retired (2 causes)

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFarm

## Description
Deadline Cloud's CreateFarm stores kmsKeyArn without calling KMS at all.

Cause 1 of 2: a key CreateFarm cannot use is accepted instead of refused.
AWS: Smithy (deadline): CreateFarm models ResourceNotFoundException (client, 404) and AccessDeniedException (client, 403). Recorded behavior: a disabled customer managed key is refused 404 ResourceNotFoundException with message 'The key <key-arn> could not be found.' (fixed text 'The key ' / ' could not be found.', <key-arn> copied from the request), and a key whose policy denies kms:CreateGrant via Deadline Cloud is refused 403 AccessDeniedException with message 'Request could not be completed: User does not have sufficient access to perform CreateGrant' (entirely fixed text). Neither call leaves a farm in ListFarms, and the denied call leaves no grant on the key; lifting the deny makes the identical call succeed.
Emulator: both calls answer HTTP 200 with a farmId (e.g. {'farmId': 'farm-<32 hex>'}) and the farm is created.
Why: a client that disables a key, or fences it with a key policy, to keep a farm from being created sees the fence ignored and gets a farm whose key cannot wrap its data; the 404/403 paths it handles never execute.
Fix: the CreateFarm handler's validation — resolve kmsKeyArn through KMS and attempt kms:CreateGrant before any farm state is written.
Traces: deadline__kms.create-farm-with-disabled-key-rejected, deadline__kms.create-farm-with-key-policy-denying-create-grant-rejected

Cause 2 of 2: a farm on a customer managed key holds no KMS grant, and deleting it retires none.
AWS: recorded behavior only — creating a farm with kmsKeyArn produces a grant on that key for the Deadline Cloud service principal, scoped to the farm (its encryption context names the farm), and DeleteFarm retires that grant, after which kms:ListGrants shows it gone.
Emulator: kms:ListGrants on the farm's key shows no grant at all, so the checks that wait for the farm-scoped grant to appear — and then for it to be retired — never observe one and run out their budget ('Check timed out after 60.0s').
Why: a client auditing which principals may use its key cannot see Deadline's access, and cannot verify that deleting a farm revoked it — the key looks unused while a farm is encrypting under it.
Fix: farm state and the CreateFarm / DeleteFarm handlers — create the farm-scoped grant on create and retire it on delete.
Traces: deadline__kms.farm-with-customer-key-grants-deadline-farm-scoped-use, deadline__kms.deleting-a-farm-retires-its-key-grants

## Evidence
Expected (AWS): CreateFarm with a disabled key -> 404 ResourceNotFoundException 'The key <key-arn> could not be found.'; CreateFarm on a key whose policy denies kms:CreateGrant via Deadline -> 403 AccessDeniedException 'Request could not be completed: User does not have sufficient access to perform CreateGrant'; no farm listed, no grant left behind.
Actual (emulator): 'CreateFarm on a disabled key was accepted: {... HTTPStatusCode 200 ..., 'farmId': 'farm-582e8428991daec20f2c836a4179dbf9'}' and 'CreateFarm was accepted on a key that denies it grants: {... 200 ..., 'farmId': 'farm-3afd06723af4c6f180b1b13412c81408'}'.
For the grant lifecycle: ListGrants on the farm's key returns nothing, so deadline__kms.farm-with-customer-key-grants-deadline-farm-scoped-use and deadline__kms.deleting-a-farm-retires-its-key-grants both end with 'Check timed out after 60.0s' waiting for a grant that is never created.

## Steps to Reproduce
1. kms:CreateKey (symmetric) then kms:DisableKey; call deadline:CreateFarm(displayName=..., kmsKeyArn=<that key>) -> emulator answers 200 with a farmId; AWS answers 404 ResourceNotFoundException.
2. kms:PutKeyPolicy denying kms:CreateGrant when the request comes via deadline.amazonaws.com; call CreateFarm with that key -> emulator answers 200; AWS answers 403 AccessDeniedException and leaves no grant.
3. CreateFarm with an enabled, permissive key, then kms:ListGrants on the key -> emulator shows no grant; AWS shows a farm-scoped grant for the Deadline service principal. DeleteFarm and list again -> AWS shows it retired.
