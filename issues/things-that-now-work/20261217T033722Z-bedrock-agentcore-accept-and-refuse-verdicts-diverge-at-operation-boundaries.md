Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-evaluate-evaluator-id-pattern-forms
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-evaluate-evaluator-id-pattern-forms bedrock-agentcore-dataset-generation-source-bounds-refused bedrock-agentcore-start-dataset-generation-identifier-patterns start-recommendation-type-enum-edge bedrock-agentcore-browser-stream-update-after-stop-refused resource-api-key-provider-name-validation
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|Evaluate|4xx->2xx|$.message
Issue-Key: bedrock-agentcore|Evaluate|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore|Evaluate|4xx->2xx|status
Issue-Key: bedrock-agentcore|StartDatasetGeneration|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|StartDatasetGeneration|2xx->4xx|$.createdAt
Issue-Key: bedrock-agentcore|StartDatasetGeneration|2xx->4xx|$.datasetId
Issue-Key: bedrock-agentcore|StartDatasetGeneration|2xx->4xx|$.generationId
Issue-Key: bedrock-agentcore|StartDatasetGeneration|2xx->4xx|$.name
Issue-Key: bedrock-agentcore|StartDatasetGeneration|2xx->4xx|$.status
Issue-Key: bedrock-agentcore|StartDatasetGeneration|2xx->4xx|status
Issue-Key: bedrock-agentcore|StartRecommendation|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|UpdateBrowserStream|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|UpdateBrowserStream|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore|UpdateBrowserStream|4xx->4xx|status
Issue-Key: bedrock-agentcore|GetResourceApiKey|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 29e468c2b9da7f676a8117659c50c6683c4dfb0b

# Accept and refuse verdicts diverge at operation boundaries: a missing refusal, wrong statuses, a short enum set and a namespaced error type

> _Note: this issue was identified against the code base at commit `29e468c2b9da7f676a8117659c50c6683c4dfb0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Evaluate

## Description
6 causes in which the emulator's accept/refuse verdict itself diverges — a request AWS refuses is served, requests AWS serves are refused, or the refusal is classified/announced differently.

Cause 1 of 6: Evaluate accepts an unknown third-party evaluator id.
  AWS: Smithy: Evaluate.evaluatorId httpLabel, @length 1..111, @pattern ^(Builtin\\.[a-zA-Z0-9._-]+|ThirdParty\\.[a-zA-Z0-9_-]+\\.[a-zA-Z0-9_-]+|[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10})$; errors include ValidationException 400. A ThirdParty.<vendor>.<metric> id is pattern-valid but must also resolve to a managed third-party evaluator. Recorded response: HTTP 400 with message 'Third-party evaluator <evaluatorId> does not exist. Please provide a valid managed third-party evaluator id and retry.' — fixed text with the requested evaluator id as its only variable part.
  Emulator: HTTP 200 with an evaluation result body and no message/x-amzn-errortype at all.
  Why: a typo in a vendor metric id silently yields fabricated evaluation results instead of an error — the worst failure mode of the three classes here.
  Fix: Evaluate handler — resolve the evaluator id against the managed third-party registry after the pattern check and refuse unknown ids.
  Traces: bedrock-agentcore-evaluate-evaluator-id-pattern-forms#task#5.

Cause 2 of 6: StartDatasetGeneration reports a timestamp-parse failure where AWS reports the window rule.
  AWS: Smithy: StartDatasetGeneration.source -> GenerationSource (required), errors ValidationException 400, http code 202. Recorded response: HTTP 400 with message 'startTime must be earlier than endTime after window defaulting' — wholly fixed text stating the rule: the source window's start/end are defaulted first, then compared.
  Emulator: HTTP 400 with 'invalid timestamp: failed to parse int' — an internal parse error, so the window rule is never reached.
  Why: the client is told its timestamp is unparseable when the real problem is the ordering of a window the service itself defaults; the message does not name the rule that was violated.
  Fix: StartDatasetGeneration validation — parse/default the source window (accepting the modeled timestamp encodings) and then apply the start<end rule with AWS's message.
  Traces: bedrock-agentcore-dataset-generation-source-bounds-refused#task#8 (cluster also covers bedrock-agentcore-start-dataset-generation-identifier-patterns#task#2).

Cause 3 of 6: StartDatasetGeneration refuses a request AWS accepts.
  AWS: Smithy: StartDatasetGeneration http code 202; output requires generationId (@pattern ^[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}$), name, datasetId, status and createdAt. Recorded response: HTTP 202 with the generation accepted — datasetId and name echoed from the request, generationId/status/createdAt minted by the service.
  Emulator: HTTP 400 with an empty body (no datasetId/generationId/name/status/createdAt).
  Why: a boundary-valid generation request cannot be started at all, so the whole dataset-generation flow is unavailable to clients that sit on the accepted edge of the window bounds.
  Fix: StartDatasetGeneration validation/handler — stop refusing at the accepted bound and return the 202 projection.
  Traces: bedrock-agentcore-dataset-generation-source-bounds-refused#task#9.

Cause 4 of 6: StartRecommendation's enum refusal lists a shorter value set than AWS.
  AWS: Smithy: StartRecommendation.type -> RecommendationType (required, enum); ValidationException 400. Recorded response: HTTP 400 with "1 validation error detected: Value at 'type' failed to satisfy constraint: Member must satisfy enum value set: [TOOL_DESCRIPTION_RECOMMENDATION, SYSTEM_PROMPT_RECOMMENDATION, HARNESS_RECOMMENDATION]" — fixed template whose variable part is the member name and the service's accepted value set, which includes HARNESS_RECOMMENDATION.
  Emulator: the same message with the set '[TOOL_DESCRIPTION_RECOMMENDATION, SYSTEM_PROMPT_RECOMMENDATION]'.
  Why: the refusal advertises a smaller capability than the service has — a client reading the message concludes harness recommendations are unsupported. (The on-disk RecommendationType enum also carries only the two values, so the accepted set itself is likely short, not just the message.)
  Fix: the RecommendationType value set used by StartRecommendation validation and its message rendering.
  Traces: start-recommendation-type-enum-edge#task#1 (cluster also covers #task#2).

Cause 5 of 6: UpdateBrowserStream on a stopped session answers 409 ConflictException where AWS answers 400.
  AWS: Smithy: UpdateBrowserStream errors include ValidationException (httpError 400) and ConflictException (httpError 409). Recorded response: HTTP 400 with message 'Browser session <sessionId> is not active' — fixed text whose only variable part is the session id from the request.
  Emulator: HTTP 409, x-amzn-errortype 'ConflictException', message 'Session already terminated: <sessionId>'.
  Why: 409 is retryable-conflict semantics in SDK retry policies, so clients retry a stream update that can never succeed; and the error shape the client deserializes is the wrong one.
  Fix: UpdateBrowserStream handler's terminated-session branch — raise ValidationException 400 with AWS's message.
  Traces: bedrock-agentcore-browser-stream-update-after-stop-refused#task#5.

Cause 6 of 6: GetResourceApiKey's 401 announces a Coral-namespaced error type.
  AWS: Smithy: GetResourceApiKey errors include UnauthorizedException (httpError 401). Recorded response: HTTP 401 whose x-amzn-errortype header names the error shape alone ('UnauthorizedException'), with no namespace suffix.
  Emulator: x-amzn-errortype 'UnauthorizedException:http://internal.amazon.com/coral/com.amazon.bedrock.agentcore.common/'.
  Why: SDKs resolve the modeled error by the header value; a value carrying an internal Coral namespace does not match the modeled shape, so the error degrades to a generic/unknown service error and typed catch blocks never fire.
  Fix: the error serializer for this service — write the bare shape name into x-amzn-errortype.
  Traces: resource-api-key-provider-name-validation#task#7.

## Evidence
Evaluate: expected 400 'Third-party evaluator <id> does not exist. Please provide a valid managed third-party evaluator id and retry.'; got 200 with results and no error.
StartDatasetGeneration #task#8: expected 400 'startTime must be earlier than endTime after window defaulting'; got 400 'invalid timestamp: failed to parse int'.
StartDatasetGeneration #task#9: expected 202 with datasetId/name echoed plus generationId/status/createdAt; got 400 with none of those members.
StartRecommendation: expected enum value set '[TOOL_DESCRIPTION_RECOMMENDATION, SYSTEM_PROMPT_RECOMMENDATION, HARNESS_RECOMMENDATION]'; got '[TOOL_DESCRIPTION_RECOMMENDATION, SYSTEM_PROMPT_RECOMMENDATION]'.
UpdateBrowserStream: expected 400 'Browser session <sessionId> is not active'; got 409 ConflictException 'Session already terminated: <sessionId>'.
GetResourceApiKey: expected x-amzn-errortype 'UnauthorizedException'; got 'UnauthorizedException:http://internal.amazon.com/coral/com.amazon.bedrock.agentcore.common/' (status 401 matches).

## Steps to Reproduce
1. Replay bedrock-agentcore-evaluate-evaluator-id-pattern-forms#task#5 (representative) — a ThirdParty.<vendor>.<metric> evaluator id that does not resolve.
2. Replay bedrock-agentcore-dataset-generation-source-bounds-refused steps task#8 and task#9.
3. Replay start-recommendation-type-enum-edge#task#1 with an out-of-set type.
4. Replay bedrock-agentcore-browser-stream-update-after-stop-refused#task#5 (UpdateBrowserStream after StopBrowserSession).
5. Replay resource-api-key-provider-name-validation#task#7 and inspect the x-amzn-errortype header.
