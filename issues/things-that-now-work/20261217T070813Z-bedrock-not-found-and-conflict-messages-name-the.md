Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-delete-guardrail-identifier-and-version-pattern-edges
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-delete-guardrail-identifier-and-version-pattern-edges bedrock-get-resource-policy-arn-length bedrock-list-build-workflows-arn-and-token-pattern bedrock-automated-reasoning-import-build-assets-and-annotations bedrock-reasoning-policy-refine-annotations bedrock-prompt-optimization-job-create-name-and-description-length-edges bedrock-prompt-optimization-job-create-name-and-token-pattern-edges
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|DeleteGuardrail|4xx->4xx|$.message
Issue-Key: bedrock|UpdateAutomatedReasoningPolicyAnnotations|4xx->4xx|$.message
Issue-Key: bedrock|CreateAdvancedPromptOptimizationJob|4xx->4xx|$.message
Issue-Related: 20261217T070813Z-bedrock-identifier-refusals-return-the-generic-validation-template.md
Issue-Related: 20261217T070813Z-bedrock-validationexception-messages-echo-the-rejected-value-where.md
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6

# bedrock not-found and conflict messages name the wrong resource or reword AWS's sentence

> _Note: this issue was identified against the code base at commit `dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteGuardrail

## Description
Five refusals that land on the right status but carry the wrong sentence: the resource named is the parent rather than the version, the sentence is missing its terminating period, the conflict is reworded in the emulator's own words, or an entirely different failure is reported. An error message is a requirement, so each of these is a defect even where the status matches. 5 net-new causes.

Cause 1 of 5: DeleteGuardrail — existing guardrail, absent version
AWS: 404 ResourceNotFoundException, message "This guardrail version does not exist." (fixed text).
Emulator: 404 with "This guardrail does not exist." — it names the guardrail, not the version.
Why: a client cannot tell a wrong version from a wrong guardrail id, so it retries against the wrong input.
Fix: DeleteGuardrail's version lookup — distinguish the guardrail-missing from the version-missing branch.
Traces: bedrock-delete-guardrail-identifier-and-version-pattern-edges#task#4.

Cause 2 of 5: GetResourcePolicy — resourceArn naming an absent guardrail
AWS: 404, message "This guardrail does not exist." (fixed text) — the resource-policy read reports the underlying guardrail.
Emulator: 404 with the generic "The specified resource Amazon Resource Name (ARN) was not found. Check the Amazon Resource Name (ARN) and try your request again.".
Why: as above — the generic sentence does not identify what was missing.
Fix: GetResourcePolicy's resource resolution.
Traces: bedrock-get-resource-policy-arn-length#task#3.

Cause 3 of 5: ListAutomatedReasoningPolicyBuildWorkflows — absent policy
AWS: 404, message "Policy does not exist." — with the terminating period.
Emulator: 404, "Policy does not exist" — no period.
Why: exact-match handling on the refusal text fails on a one-character difference; the same emulator string is reused across operations where AWS punctuates differently.
Fix: the not-found message emitted by ListAutomatedReasoningPolicyBuildWorkflows.
Traces: bedrock-list-build-workflows-arn-and-token-pattern#task#3.

Cause 4 of 5: UpdateAutomatedReasoningPolicyAnnotations — stale annotation-set hash
AWS: 400, message "Conflict with updating annotations: The expected annotation set hash is different from existing one." (fixed text).
Emulator: 400 with "Provided annotation set hash does not match the current annotation set hash." — the emulator's own wording.
Why: a client that keys optimistic-concurrency retry off the conflict sentence does not recognise it.
Fix: the conflict branch of UpdateAutomatedReasoningPolicyAnnotations. Related open issue 20261216T190328Z-bedrock-updateautomatedreasoningpolicyannotations-the-stale-hash-conflictexception-carries-the.md describes this wording, but the replay does not report this cluster as owned by it, so it is filed here with its replay key.
Traces: bedrock-automated-reasoning-import-build-assets-and-annotations#task#13 (cluster of 2 steps, also bedrock-reasoning-policy-refine-annotations#task#8).

Cause 5 of 5: CreateAdvancedPromptOptimizationJob — inaccessible customer KMS key
AWS: 400, message "You don't have sufficient access to the provided KMS key. Check that kms:GenerateDataKey and kms:Decrypt permissions are correctly configured and retry your request." (fixed text).
Emulator: 400 reporting a completely different failure — an S3 access error naming the input bucket and an SDK status line.
Why: the client is told its S3 input is wrong when AWS refuses on the KMS key, so it fixes the wrong thing; the emulator's message also embeds per-run SDK/request detail that is not part of any AWS message.
Fix: CreateAdvancedPromptOptimizationJob's input validation order — check the customer encryption key before reading the S3 location, and emit AWS's KMS sentence.
Traces: bedrock-prompt-optimization-job-create-name-and-description-length-edges#task#3 (cluster of 2 steps, also bedrock-prompt-optimization-job-create-name-and-token-pattern-edges#task#3).

## Evidence
Replay of simparity-wire-aws-v1, 5 mismatch clusters on $.message with matching status. bedrock-delete-guardrail-identifier-and-version-pattern-edges#task#4 (404->404): expected 'This guardrail version does not exist.', got 'This guardrail does not exist.'. bedrock-get-resource-policy-arn-length#task#3 (404->404): expected 'This guardrail does not exist.', got 'The specified resource Amazon Resource Name (ARN) was not found. Check the Amazon Resource Name (ARN) and try your request again.'. bedrock-list-build-workflows-arn-and-token-pattern#task#3 (404->404): expected 'Policy does not exist.', got 'Policy does not exist'. bedrock-automated-reasoning-import-build-assets-and-annotations#task#13 (400->400): expected 'Conflict with updating annotations: The expected annotation set hash is different from existing one.', got 'Provided annotation set hash does not match the current annotation set hash.'. bedrock-prompt-optimization-job-create-name-and-description-length-edges#task#3 (400->400): expected the KMS-access sentence, got 'Cannot access S3 location: ... The specified bucket does not exist (Service: S3, Status Code: 404, ...)'.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay each listed fixture step, e.g. bedrock-delete-guardrail-identifier-and-version-pattern-edges task#4 (DeleteGuardrail with an existing guardrail and an absent version) and bedrock-prompt-optimization-job-create-name-and-description-length-edges task#3 (CreateAdvancedPromptOptimizationJob with an inaccessible KMS key). 3. Compare $.message with the recorded body.
