Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.annotation-update-stale-hash-rejected
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.annotation-update-stale-hash-rejected|run#15|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 8b8c3b2c0b63e2e3c92cdfb0a88ec4900116f85f

# bedrock UpdateAutomatedReasoningPolicyAnnotations: the stale-hash ConflictException carries the emulator's own sentence, not AWS's wording

> _Note: this issue was identified against the code base at commit `8b8c3b2c0b63e2e3c92cdfb0a88ec4900116f85f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAutomatedReasoningPolicyAnnotations

## Description
One cause.

Cause 1 of 1: the optimistic-concurrency refusal of UpdateAutomatedReasoningPolicyAnnotations answers the right error class with the wrong message text.

AWS: Smithy (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json) — UpdateAutomatedReasoningPolicyAnnotations input lastUpdatedAnnotationSetHash -> AutomatedReasoningPolicyHash, @required, @length 128..128, @pattern ^[0-9a-z]{128}$, documented as "used for optimistic concurrency control to prevent conflicting updates"; the operation models ConflictException (errorKind client, httpError 400, "Error occurred because of a conflict while performing an operation"). Recorded behavior: an update quoting a hash that a previous accepted update has superseded is refused with HTTP 400, error code ConflictException and the message "Conflict with updating annotations: The expected annotation set hash is different from existing one." That sentence is entirely fixed text for this error class — it carries no value from the request or from state (neither the submitted hash nor the current one is interpolated), so it is the message verbatim for every stale-hash refusal of this operation.

Emulator: refuses the same call with code ConflictException but the message "Provided annotation set hash does not match the current annotation set hash." — the emulator's own sentence. The status and code match; only the message diverges.

Why: the message is part of the error contract. A client (or a test, a log-scraper, a support runbook, or an SDK retry/branching rule keyed on the human-readable reason) that matches AWS's wording to distinguish an annotation-set hash conflict from the other ConflictException causes this control plane raises sees no match against the emulator, and a client written against the emulator will fail to match once pointed at AWS. Because the message is the only thing that distinguishes the several conflict causes that all answer 400/ConflictException, the divergence is not cosmetic.

Fix: the shared message constant the annotations-update handler cites — crate::state::AUTOMATED_REASONING_POLICY_ANNOTATION_SET_HASH_CONFLICT, used at services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/update_automated_reasoning_policy_annotations.rs:204 (the ConflictException arm at lines 197-211). Only the constant's text is wrong; the hash comparison, the error class and the 400 are already correct.

Note: this is distinct from the open issue 20261209T125847Z-bedrock-automated-reasoning-build-state-diverges-annotation-sets.md, which is about annotation-set contents, annotationSetHash/definitionHash derivation and test results — not about the wording of this refusal. The check aborts at this message assertion, so its later assertions (that the refused update leaves the stored set and hash untouched, and that re-issuing it with the current hash is accepted and moves the hash) were never reached and are not claimed here either way.

Traces: behavioral check bedrock.annotation-update-stale-hash-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, check bedrock.annotation-update-stale-hash-rejected ([mismatch]):

  check_bedrock_annotation_update_stale_hash_rejected.py, line 118, in run
    assert got == (
  AssertionError: stale-hash update answered ('ConflictException', 'Provided annotation set hash does not match the current annotation set hash.')

Expected (AWS, from the recording the check encodes):
  code    = "ConflictException"  (HTTP 400)
  message = "Conflict with updating annotations: The expected annotation set hash is different from existing one."

Actual (emulator):
  code    = "ConflictException"  (HTTP 400)
  message = "Provided annotation set hash does not match the current annotation set hash."

Message breakdown: the expected message is 100% fixed text for this error class — no request value, resource id, hash, name or timestamp appears in it, so it is reproducible exactly. The emulator's handler supplies it from crate::state::AUTOMATED_REASONING_POLICY_ANNOTATION_SET_HASH_CONFLICT (cited at src/ops/update_automated_reasoning_policy_annotations.rs:204).

Model citation: UpdateAutomatedReasoningPolicyAnnotations errors include ConflictException {errorKind: client, httpError: 400}; input lastUpdatedAnnotationSetHash is @required with @length 128..128 and @pattern ^[0-9a-z]{128}$.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. CreateAutomatedReasoningPolicy with a small policyDefinition (one BOOL variable pair and one rule), then StartAutomatedReasoningPolicyBuildWorkflow with buildWorkflowType=IMPORT_POLICY and sourceContent.policyDefinition set to that definition; poll GetAutomatedReasoningPolicyBuildWorkflow until status=COMPLETED.
3. GetAutomatedReasoningPolicyAnnotations(policyArn, buildWorkflowId) and keep its annotationSetHash as H0.
4. UpdateAutomatedReasoningPolicyAnnotations(policyArn, buildWorkflowId, annotations=[{addRule:{expression:"(=> isMember mayBorrow)"}}], lastUpdatedAnnotationSetHash=H0) — accepted; it returns a new hash H1.
5. Re-issue UpdateAutomatedReasoningPolicyAnnotations with a DIFFERENT annotations list and the now-superseded lastUpdatedAnnotationSetHash=H0 (PATCH /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}/annotations).
6. Observe the refusal: the status (400) and code (ConflictException) are correct, but the message is "Provided annotation set hash does not match the current annotation set hash." instead of AWS's "Conflict with updating annotations: The expected annotation set hash is different from existing one."
7. Re-replay bedrock.annotation-update-stale-hash-rejected to confirm the fix; note the check continues past this assertion to verify that the refused update changed nothing and that the same update with H1 is accepted.
