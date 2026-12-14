Issue-Source: trace-sweep-divergence
Issue-Trace: resource-api-key-provider-name-validation
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resource-api-key-provider-name-validation
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|GetResourceApiKey|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 37ce4843404830a85a0521d381332d158c741c19

# GetResourceApiKey 401 refusal announces an x-amzn-errortype that diverges in shape from AWS's

> _Note: this issue was identified against the code base at commit `37ce4843404830a85a0521d381332d158c741c19`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourceApiKey

## Description
Cause 1 of 1: the unauthorized refusal of GetResourceApiKey carries the wrong error-type header value.

AWS: Smithy (com-amazonaws-bedrockagentcore-amazonbedrockagentcore) binds GetResourceApiKey (POST /identities/api-key) to the error UnauthorizedException with @httpError 401, alongside AccessDeniedException(403), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400) and InternalServerException(500). For this AWS JSON/REST-JSON service the error identity travels in the x-amzn-errortype response header, and the recorded AWS 401 for an unauthorized/invalid workloadIdentityToken carries that header with a value the fixture asserts by SHAPE rather than by literal text (recorded behavior only: the fixture masks the value as '<shaped-not-asserted>', so the recorded text itself is not reproduced here). The fixed part of the requirement is that the header names this error class in the same form AWS emits it; there are no request- or state-derived variable parts in this header.

Emulator: the 401 body and status match the recording, but the emulator sets x-amzn-errortype to the bare token 'UnauthorizedException', and the replay reports '$headers.x-amzn-errortype: shape_mismatch (expected "<shaped-not-asserted>", got "UnauthorizedException")'. The emulator's value is therefore not of the same shape as the header AWS returned for this refusal. Hypothesis: AgentCore identity returns the Coral-qualified form for this error class (shape name followed by ':' and a service locator, e.g. 'UnauthorizedException:<locator>'), which a bare shape name does not match; the replay output only establishes that the shape differs, not the recorded text.

Why: SDKs and hand-written clients dispatch on x-amzn-errortype to choose the exception class to raise. A client that resolves the header in the form AWS actually emits does not recognise the emulator's value for this refusal, so an unauthorized GetResourceApiKey surfaces as an unmodelled/unknown service error instead of UnauthorizedException, and retry/credential-refresh logic keyed on that class never fires. Everything else about the response (401, body) is already correct, so the divergence is invisible in a status check and only bites error handling.

Fix: the bedrock-agentcore identity error serializer — the component that renders a modeled exception into the HTTP envelope for the /identities/* routes — must emit x-amzn-errortype for UnauthorizedException in the same form AWS does rather than the bare shape name; the body and 401 status it already produces are correct. The neighbouring open issue 20261209T204118Z-bedrock-agentcore-agentcore-identity-validation-messages-quote-the-rejected-value.md covers the WORDING of identity validation messages and does not cover this header, and 20261213T015420Z-kinesis-video-signaling-both-signaling-routes-announce-a-locator-qualified-badrequestexception.md is a different service.

Traces: resource-api-key-provider-name-validation#task#7 (GetResourceApiKey, expected 401 / got 401, only $headers.x-amzn-errortype diverging).

## Evidence
Fixture resource-api-key-provider-name-validation, step task#7, operation GetResourceApiKey.
Expected status 401, actual status 401 — status and body agree.
Divergence detail, verbatim from the replay: "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'UnauthorizedException')".
Divergence key: service=bedrock-agentcore|GetResourceApiKey|status=401->401|keys=$headers.x-amzn-errortype (affected_count 1, stub_path empty, owned_by empty — not covered by any open issue).
Model evidence: Smithy GetResourceApiKey errors = [AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, UnauthorizedException 401, ValidationException 400]; http {method POST, uri /identities/api-key, code 200}.

## Steps to Reproduce
1. Boot the emulator and replay fixture resource-api-key-provider-name-validation.
2. The fixture reaches step task#7: POST /identities/api-key (GetResourceApiKey) with a workloadIdentityToken that is not authorized for the named resourceCredentialProviderName.
3. Observe the response: HTTP 401 with the UnauthorizedException body (correct), but inspect the response headers.
4. The x-amzn-errortype header is the bare token 'UnauthorizedException', whose shape does not match the header value recorded from AWS for this refusal — the replay reports shape_mismatch on $headers.x-amzn-errortype while status and body pass.
