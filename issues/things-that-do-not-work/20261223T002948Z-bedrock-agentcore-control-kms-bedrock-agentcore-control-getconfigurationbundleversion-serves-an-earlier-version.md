Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__kms.configuration-bundle-key-rotation-rewraps-earlier-versions-to-new-key
Issue-Key: bedrock-agentcore-control__kms.configuration-bundle-key-rotation-rewraps-earlier-versions-to-new-key|run#27|AssertionError|raise AssertionError(f"version one read with the second key fenced: {leaked['components']!r}")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.kms#TrentService
Issue-Commit: f837b5fb4f05511f5c5232286eaee7d79e22e997

# bedrock-agentcore-control: GetConfigurationBundleVersion serves an earlier version's components while the bundle's current KMS key fences the bundle's encryption context

> _Note: this issue was identified against the code base at commit `f837b5fb4f05511f5c5232286eaee7d79e22e997`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConfigurationBundleVersion

## Description
Cause 1 of 1: after UpdateConfigurationBundle moves a configuration bundle to a second customer managed key, GetConfigurationBundleVersion of an EARLIER version is served in clear even when that second key's policy denies the caller every use of it under the bundle's encryption context. The read path performs no KMS authorization against the key the version's data key is wrapped under.

AWS: Smithy (bedrock-agentcore-control) — GetConfigurationBundleVersion is `GET /configuration-bundles/{bundleId}/versions/{versionId}`, 200 on success, and models AccessDeniedException (client, httpError 403) among its errors; its output carries `components` (required) and `kmsKeyArn`. Recorded behavior: once the bundle's current key refuses the caller for the bundle's encryption context (`aws:bedrock-agentcore:configurationBundleArn`), the read of ANY version — including versions written before the key move — is refused 403 AccessDeniedException, and the message head (everything before ` User: `) is the fixed KMS-denied text `The caller does not have permission to use the KMS key: <keyArn>.`, where `<keyArn>` is the bundle's CURRENT key ARN taken from bundle state and the remainder of the message is the calling principal and request id. When the deny statement is removed, the same read succeeds again and returns the version's original components. Fixed text: `The caller does not have permission to use the KMS key: ` and the trailing `.`; the only variable part is the key ARN.

Emulator: the read returns HTTP 200 with the version's components — `{'assistant': {'configuration': {'temperature': 0, 'systemPrompt': 'written under the first key'}}}` for version one — with no KMS call and no refusal, while the key policy in force denies kms:Encrypt/Decrypt/ReEncrypt*/GenerateDataKey for that bundle ARN's encryption context (a direct kms:Encrypt under the same context from the same principal IS refused AccessDeniedException, so the fence is in force at KMS; only the bundle read ignores it).

Why: the key policy is the customer's only control over who can read a bundle's encrypted components. A client that revokes access by fencing the bundle's encryption context on its key believes the configuration (system prompts and other component configuration) is no longer readable; against the emulator it is still served to a principal AWS refuses, so no revocation path is testable and the emulator reports access where AWS reports none.

Fix: the GetConfigurationBundleVersion handler's read path and the configuration-bundle state that records which key each version's data key is wrapped under — the read must authorize the caller against the bundle's current key with the bundle ARN encryption context and surface the 403 AccessDeniedException with the message above.

Relation to an existing issue: the open issue 20261217T025403Z-bedrock-agentcore-control-kms-7-net-new-causes.md lists this check id under its Cause 2, but its replay key for the check names the assertion `read.get("kmsKeyArn") == second_arn` (version one reporting the first key's ARN after the move). That assertion now passes — the version-to-key rebinding is served correctly — and the check now fails further on, at the fenced read. The replay suite did not mark this check as owned, so the remaining divergence is filed here; a fixer should treat this as the read-authorization half, not a re-report of the rebinding.

Traces: bedrock-agentcore-control__kms.configuration-bundle-key-rotation-rewraps-earlier-versions-to-new-key (fails at check line 157).

## Evidence
Check bedrock-agentcore-control__kms.configuration-bundle-key-rotation-rewraps-earlier-versions-to-new-key:
  Expected: after the bundle is moved from key one to key two and key two's policy adds a Deny on kms:Encrypt/Decrypt/ReEncrypt*/GenerateDataKey conditioned on StringLike `kms:EncryptionContext:aws:bedrock-agentcore:configurationBundleArn` = the bundle ARN pattern, GetConfigurationBundleVersion(bundleId, versionId=v1) is refused with Error.Code `AccessDeniedException` and Error.Message head `The caller does not have permission to use the KMS key: <second key ARN>.`
  Actual: HTTP 200 with the version body served —
    AssertionError: version one read with the second key fenced: {'assistant': {'configuration': {'temperature': 0, 'systemPrompt': 'written under the first key'}}}
  The fence was confirmed to be live immediately before the read: the check loops kms:Encrypt(KeyId=second key, EncryptionContext={aws:bedrock-agentcore:configurationBundleArn: <bundle ARN>}) until KMS answers AccessDeniedException, and it does, so KMS itself enforces the policy and only the bundle read bypasses it.
  Earlier assertions in the same check pass: the bundleArn form, the UUID versionIds, the post-move read reporting kmsKeyArn = the second key, and both versions reading with the FIRST key fenced.

Model facts used (smithy_query operation): GetConfigurationBundleVersion — http GET /configuration-bundles/{bundleId}/versions/{versionId}, code 200, errors include AccessDeniedException (client, 403), ValidationException (400), ResourceNotFoundException (404); output members `components` (required) and `kmsKeyArn`. UpdateConfigurationBundle — PUT /configuration-bundles/{bundleId}, input `kmsKeyArn`, same AccessDeniedException (403).

## Steps to Reproduce
1. kms:CreateKey twice (SYMMETRIC_DEFAULT / ENCRYPT_DECRYPT) with a policy letting the account root administer and use the key; call them key one and key two.
2. bedrock-agentcore-control CreateConfigurationBundle(bundleName=<name>, components=<any component map>, kmsKeyArn=<key one ARN>) -> note bundleId, bundleArn and the returned versionId v1.
3. UpdateConfigurationBundle(bundleId, parentVersionIds=[v1], kmsKeyArn=<key two ARN>, components=<changed map>, commitMessage=<any>) -> note versionId v2. GetConfigurationBundle now reports kmsKeyArn = key two.
4. kms:PutKeyPolicy on key TWO adding a Deny for the account root on kms:Encrypt, kms:Decrypt, kms:ReEncrypt*, kms:GenerateDataKey with Condition StringLike `kms:EncryptionContext:aws:bedrock-agentcore:configurationBundleArn` = `arn:aws:bedrock-agentcore:<region>:<account>:configuration-bundle/<name>-*`.
5. Confirm the fence is live: kms:Encrypt(KeyId=key two, Plaintext=<any>, EncryptionContext={"aws:bedrock-agentcore:configurationBundleArn": <bundleArn>}) -> AccessDeniedException.
6. GetConfigurationBundleVersion(bundleId, versionId=v1) -> the emulator answers 200 with the version's components; AWS answers 403 AccessDeniedException with message head `The caller does not have permission to use the KMS key: <key two ARN>.`
7. Remove the Deny statement and repeat step 6 -> the read must succeed again and return version one's original components.
