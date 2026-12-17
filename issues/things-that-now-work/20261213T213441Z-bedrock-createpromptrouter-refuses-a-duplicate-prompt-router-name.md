Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.create-prompt-router-duplicate-name-conflict-rejected
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.create-prompt-router-duplicate-name-conflict-rejected|run#8|AssertionError|assert code == "ValidationException", f"expected ValidationException, got {code!r}"
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: facb8dd4276e33003f579adf2a3a9873f573e846

# bedrock CreatePromptRouter refuses a duplicate prompt-router name with ConflictException instead of ValidationException "... already exists."

> _Note: this issue was identified against the code base at commit `facb8dd4276e33003f579adf2a3a9873f573e846`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePromptRouter

## Description
Cause 1 of 1: CreatePromptRouter's duplicate-name refusal is raised in the wrong modeled error class (and therefore with the wrong message), so a client that distinguishes AWS's name-collision rejection from a resource-state conflict mis-handles it. Failing check: bedrock.create-prompt-router-duplicate-name-conflict-rejected.

AWS: Smithy (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json) models CreatePromptRouter with BOTH ValidationException (client, httpError 400) and ConflictException (client, httpError 400) among its errors; promptRouterName is @required PromptRouterName (length 1..64, pattern ^([0-9a-zA-Z][ _-]?)+$). Recorded behavior: creating a prompt router whose promptRouterName equals an existing custom router's name is refused 400 ValidationException with the message "Failed to create the resource because the prompt router with name <promptRouterName> already exists." — the fixed text is "Failed to create the resource because the prompt router with name " + " already exists." and the only variable part is the promptRouterName taken verbatim from the request; no ARN, id or timestamp appears in it. The pre-existing router must be left untouched (exactly one router listed under the name, its routingCriteria unchanged) and a fresh name must still create normally.

Emulator: the second CreatePromptRouter with the same promptRouterName is refused with error code 'ConflictException' instead of 'ValidationException' (assertion: expected ValidationException, got 'ConflictException'). The check stops at the code comparison, so the message assertion was never reached; because the emulator raises a different error class, its message is its ConflictException wording and not AWS's "Failed to create the resource because the prompt router with name ... already exists." text.

Why: a client branching on the error code — SDK error-shape matching, retry/idempotency wrappers, or any "name already taken, pick another" path keyed on ValidationException — does not recognize the refusal. ConflictException is modeled on this operation for genuine resource-state conflicts, so the emulator teaches callers a classification AWS does not use, and error-handling written against the emulator breaks on real AWS (and vice versa).

Fix: the CreatePromptRouter handler's duplicate-name pre-condition in the bedrock control-plane crate (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice) must raise ValidationException with AWS's fixed message text, interpolating the request's promptRouterName, rather than ConflictException. The surrounding behavior the check also asserts (one unchanged router under the name, and a fresh name still creating a router GetPromptRouter reads back) is not independently in evidence because the check aborts at the error-code assertion; it should be re-verified once the class is corrected. Related but distinct open issue, which does NOT cover this check: 20261029T172312Z-bedrock-control-plane-is-over-permissive-enforced-guardrail.md (that one is about refusals the emulator omits entirely; here the emulator does refuse, in the wrong class).

Traces: bedrock.create-prompt-router-duplicate-name-conflict-rejected.

## Evidence
Check bedrock.create-prompt-router-duplicate-name-conflict-rejected (mismatch):
  File "check_bedrock_create_prompt_router_duplicate_name_conflict_rejected.py", line 41, in run
    assert code == "ValidationException", f"expected ValidationException, got {code!r}"
  AssertionError: expected ValidationException, got 'ConflictException'

Expected (AWS): 400 ValidationException, Message = "Failed to create the resource because the prompt router with name <promptRouterName> already exists." where <promptRouterName> is the name sent in the request.
Actual (emulator): error code ConflictException (with the emulator's own conflict message).

Smithy: CreatePromptRouter errors = [AccessDeniedException 403, ConflictException 400, InternalServerException 500, ResourceNotFoundException 404, ServiceQuotaExceededException 400, ThrottlingException 429, TooManyTagsException 400, ValidationException 400]; input promptRouterName @required, length 1..64, pattern ^([0-9a-zA-Z][ _-]?)+$; http POST /prompt-routers, success 200.

## Steps to Reproduce
1. bedrock.list_prompt_routers(type='default') and take models + fallbackModel from one default router.
2. bedrock.create_prompt_router(promptRouterName=<N>, models=<models>, routingCriteria={'responseQualityDifference': 10.0}, fallbackModel=<fallback>) -> succeeds, returns promptRouterArn.
3. Call create_prompt_router again with the SAME promptRouterName=<N> (any routingCriteria, e.g. responseQualityDifference 20.0).
4. Observe the error: the emulator answers ConflictException; AWS answers ValidationException with "Failed to create the resource because the prompt router with name <N> already exists."
5. (Blocked by step 4 in the emulator) list_prompt_routers(type='custom') must show exactly one router named <N>, still carrying responseQualityDifference 10.0, and a create with a fresh name must still succeed and be readable via get_prompt_router.
