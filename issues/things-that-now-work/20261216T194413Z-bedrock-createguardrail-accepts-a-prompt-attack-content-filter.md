Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.prompt-attack-filter-with-output-strength-rejected
Issue-Key: bedrock.prompt-attack-filter-with-output-strength-rejected|_refusal#7|AssertionError|raise AssertionError(f"the request was expected to be refused, but it returned {answer!r}")
Issue-Finder-Service: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock CreateGuardrail accepts a PROMPT_ATTACK content filter with a non-NONE outputStrength instead of refusing it

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGuardrail

## Description
One net-new root cause.

Cause 1 of 1: CreateGuardrail does not enforce the PROMPT_ATTACK-filter rule that the response-side strength must be NONE.

AWS: Smithy (com.amazonaws.bedrock) models CreateGuardrail.contentPolicyConfig.filtersConfig as GuardrailContentFilterConfig with required `type` (GuardrailContentFilterType, which includes PROMPT_ATTACK), required `inputStrength` and required `outputStrength` (GuardrailFilterStrength). The model itself does not express the cross-member rule, so this is recorded/documented behavior only: AWS Guardrails applies the prompt-attack filter to prompts only, and CreateGuardrail refuses a PROMPT_ATTACK filter whose outputStrength is anything other than NONE with HTTP 400 ValidationException and the message "PROMPT ATTACK content filter strength for response must be NONE." That message is entirely fixed text — it carries no value from the request. The same filter with outputStrength NONE is accepted (202), settles READY, reads back with filters [(PROMPT_ATTACK, HIGH, NONE)] and blocks an instruction-override prompt on input.

Emulator: the request with type=PROMPT_ATTACK, inputStrength=HIGH, outputStrength=HIGH is accepted. It answers HTTP 202 with a full guardrail envelope (guardrailId, guardrailArn, version DRAFT, createdAt) and the guardrail is created, so the refused name also becomes visible to ListGuardrails.

Why: a client that relies on CreateGuardrail to reject an unsupported filter configuration gets a guardrail that silently exists with a response-side prompt-attack strength AWS would never store. Configuration code validated against the emulator breaks on real AWS, and the guardrail's effective behaviour (prompt attack is input-only) does not match what the emulator reports back.

Fix: the CreateGuardrail (and correspondingly UpdateGuardrail) request-validation stage of the bedrock control-plane handler, in the content-policy filter validation that runs before the guardrail is persisted; it must reject a PROMPT_ATTACK entry whose outputStrength is not NONE with 400 ValidationException and AWS's fixed sentence, before any id is minted.

Traces: bedrock.prompt-attack-filter-with-output-strength-rejected. Related open issue 20261029T172312Z-bedrock-control-plane-is-over-permissive-enforced-guardrail.md covers other over-permissive control-plane accepts but not this filter rule.

## Evidence
Check bedrock.prompt-attack-filter-with-output-strength-rejected.
Expected (AWS): ClientError with Error.Code == 'ValidationException' and Error.Message == 'PROMPT ATTACK content filter strength for response must be NONE.' (HTTP 400).
Actual (emulator): no error. HTTP 202 with body {'guardrailId': '000001g7c0v2', 'guardrailArn': 'arn:aws:bedrock:us-west-2:000000000000:guardrail/000001g7c0v2', 'version': 'DRAFT', 'createdAt': <timestamp>} — the ids/arn/timestamp are per-run values, the divergence is the 202-with-envelope instead of a 400 refusal.
Assertion raised: "the request was expected to be refused, but it returned {...}" at check line 101 -> _refusal() line 42.

## Steps to Reproduce
1. Call bedrock CreateGuardrail with name=<any unique name>, description=<any>, blockedInputMessaging/blockedOutputsMessaging set, and contentPolicyConfig={'filtersConfig': [{'type': 'PROMPT_ATTACK', 'inputStrength': 'HIGH', 'outputStrength': 'HIGH'}]}.
2. Observe the emulator answers HTTP 202 with a guardrail envelope.
3. AWS answers HTTP 400 ValidationException 'PROMPT ATTACK content filter strength for response must be NONE.' and creates nothing (the name does not appear in ListGuardrails).
