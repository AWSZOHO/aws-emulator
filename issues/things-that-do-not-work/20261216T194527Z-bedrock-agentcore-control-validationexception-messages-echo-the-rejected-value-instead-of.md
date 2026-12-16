Issue-Source: trace-sweep-divergence
Issue-Trace: agent-insight-store-default-discovery
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: agent-insight-store-default-discovery agent-insight-store-update-refusals bedrock-agentcore-control-browser-description-length-edge bedrock-agentcore-control-code-interpreter-create-description-length-edge gateway-target-create-description-and-client-token-length-edges gateway-target-create-identifier-and-name-pattern-edges gateway-update-description-length-edge bedrock-agentcore-control-batch-put-gateway-rate-limits-token-256-and-50-limits-past-validation bedrock-agentcore-control-put-resource-policy-document-length-edge
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListAgentInsightStores|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|UpdateAgentInsightStore|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|CreateBrowser|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|CreateCodeInterpreter|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|CreateGatewayTarget|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|UpdateGateway|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|BatchPutGatewayRateLimits|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|PutResourcePolicy|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# ValidationException messages echo the rejected value instead of AWS's rendering

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBrowser

## Description
The emulator's shared ValidationException message formatter renders the rejected member value differently from AWS. For the constrained scalar members below AWS emits the constraint clause WITHOUT the offending value ("Value at '<member>' failed to satisfy constraint: ..."), while the emulator always splices the value in ("Value '<v>' at '<member>' ..."); for the two large/structured members it renders the value in a different form from AWS's. Status (400) and error code (ValidationException) are correct in every cause; only $.message diverges. 8 causes, all in the same formatter.

Cause 1 of 8 - ListAgentInsightStores, maxResults above the modeled range.
AWS: Smithy: ListAgentInsightStores.maxResults @range max 100; error ValidationException (httpError 400). Recorded response 400 with message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100". Fixed text: "<n> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must have value less than or equal to <max>"; the variable parts are the member path taken from the request and the bound taken from the model. The rejected value itself is NOT part of the message.
Emulator: 400 ValidationException with "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" - an extra "Value '<v>' at" prefix.
Why: a client that asserts on, logs or classifies the validation message sees a message AWS never emits; message text is a wire requirement.
Fix: the shared request-validation message formatter for ValidationException (the clause builder that prefixes the rejected value).
Traces: agent-insight-store-default-discovery#task#4.

Cause 2 of 8 - UpdateAgentInsightStore, enablementStatus outside the modeled enum.
AWS: Smithy: UpdateAgentInsightStore.enablementStatus is an enum; error ValidationException (400). Recorded message "1 validation error detected: Value at 'enablementStatus' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, DISABLED]". Fixed text is the clause; the variable parts are the member path and the modeled value set.
Emulator: "1 validation error detected: Value 'PAUSED' at 'enablementStatus' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, DISABLED]".
Why: same as cause 1 - the rejected enum value is leaked into a message AWS keeps value-free.
Fix: same formatter, enum-constraint branch.
Traces: agent-insight-store-update-refusals#task#2 (also task#4).

Cause 3 of 8 - CreateBrowser, description over its length bound.
AWS: Smithy: CreateBrowser.description @length max 4096; error ValidationException (400). Recorded message "1 validation error detected: Value at 'description' failed to satisfy constraint: Member must have length less than or equal to 4096".
Emulator: splices a truncated echo of the 4097-byte description - "Value 'edge edge edge ... [4097 bytes]' at 'description' ..." - including an emulator-invented "... [N bytes]" elision marker that appears nowhere in AWS's wire format.
Why: the message is both wrong and unboundedly large; clients matching the message fail and logs are polluted with request payload.
Fix: same formatter, length-constraint branch; drop the value echo and the "[N bytes]" marker.
Traces: bedrock-agentcore-control-browser-description-length-edge#task#1.

Cause 4 of 8 - CreateCodeInterpreter, description over its length bound.
AWS: Smithy: CreateCodeInterpreter.description @length max 4096; ValidationException (400). Recorded message "1 validation error detected: Value at 'description' failed to satisfy constraint: Member must have length less than or equal to 4096".
Emulator: same defect as cause 3 - "Value 'ddddd...[4097 bytes]' at 'description' ...".
Why: as cause 3.
Fix: as cause 3.
Traces: bedrock-agentcore-control-code-interpreter-create-description-length-edge#task#1.

Cause 5 of 8 - CreateGatewayTarget, description over its length bound.
AWS: Smithy: CreateGatewayTarget.description @length max 200; ValidationException (400). Recorded message "1 validation error detected: Value at 'description' failed to satisfy constraint: Member must have length less than or equal to 200".
Emulator: "1 validation error detected: Value '<the 201-char description>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 200".
Why: as cause 1.
Fix: as cause 1.
Traces: gateway-target-create-description-and-client-token-length-edges#task#1 (also gateway-target-create-identifier-and-name-pattern-edges#task#1).

Cause 6 of 8 - UpdateGateway, description over its length bound.
AWS: Smithy: UpdateGateway.description @length max 200; ValidationException (400). Recorded message "1 validation error detected: Value at 'description' failed to satisfy constraint: Member must have length less than or equal to 200".
Emulator: echoes the rejected description the same way.
Why: as cause 1.
Fix: as cause 1.
Traces: gateway-update-description-length-edge#task#1.

Cause 7 of 8 - BatchPutGatewayRateLimits, limits list past its element bound.
AWS: recorded behavior only for the rendering: AWS answers 400 ValidationException whose message DOES render the rejected list, as the service's Java-style structure rendering - "1 validation error detected: Value '[BatchPutLimitEntry(rateLimitId=null, description=null, dimensionKeys=[toolName], entries=[LimitEntry(dimensions={toolName=tool0}, requests=[RateConfig(rate=10.0, period=minute)], tokens=null, connections=null)]), ...]' at '<member>' failed to satisfy constraint: ...". Fixed text is the clause plus that structure rendering; the variable parts are the entries taken from the request.
Emulator: 400 ValidationException whose $.message diverges from that rendering (the replay detail is truncated at the diff, so only the divergence of $.message is recorded; status and error code match).
Why: a client parsing or asserting the message of an over-limit batch sees a different structure rendering from AWS's.
Fix: same formatter - the structured-value rendering branch used when the rejected member is a list of structures.
Traces: bedrock-agentcore-control-batch-put-gateway-rate-limits-token-256-and-50-limits-past-validation#task#4.

Cause 8 of 8 - PutResourcePolicy, policy document over its length bound.
AWS: recorded behavior only for the rendering: AWS answers 400 ValidationException whose message renders the rejected policy document verbatim inside "Value '<document>' at '<member>' failed to satisfy constraint: ...".
Emulator: 400 ValidationException whose $.message diverges from that rendering (replay detail truncated at the diff; status and error code match).
Why: as cause 7.
Fix: same formatter - the long-string rendering branch (no "[N bytes]" truncation marker exists in AWS's output).
Traces: bedrock-agentcore-control-put-resource-policy-document-length-edge#task#1.

## Evidence
Cause 1 - ListAgentInsightStores, agent-insight-store-default-discovery#task#4: expected 400 $.message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"; actual 400 $.message "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
Cause 2 - UpdateAgentInsightStore, agent-insight-store-update-refusals#task#2: expected "...Value at 'enablementStatus' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, DISABLED]"; actual "...Value 'PAUSED' at 'enablementStatus' ...".
Cause 3 - CreateBrowser, bedrock-agentcore-control-browser-description-length-edge#task#1: expected "...Value at 'description' failed to satisfy constraint: Member must have length less than or equal to 4096"; actual "...Value 'edge edge edge ... [4097 bytes]' at 'description' ...".
Cause 4 - CreateCodeInterpreter, bedrock-agentcore-control-code-interpreter-create-description-length-edge#task#1: expected "...Value at 'description' ... less than or equal to 4096"; actual "...Value 'dddd... [4097 bytes]' at 'description' ...".
Cause 5 - CreateGatewayTarget, gateway-target-create-description-and-client-token-length-edges#task#1: expected "...Value at 'description' ... less than or equal to 200"; actual "...Value 'ddd...(201 chars)' at 'description' ...".
Cause 6 - UpdateGateway, gateway-update-description-length-edge#task#1: expected "...Value at 'description' ... less than or equal to 200"; actual echoes the value.
Cause 7 - BatchPutGatewayRateLimits, bedrock-agentcore-control-batch-put-gateway-rate-limits-token-256-and-50-limits-past-validation#task#4: both 400, $.message value_mismatch against the recorded "Value '[BatchPutLimitEntry(rateLimitId=null, description=null, dimensionKeys=[toolName], entries=[LimitEntry(dimensions={toolName=tool0}, requests=[RateConfig(rate=10.0, period=minute)], tokens=null, connections=null)]), ...]'" rendering.
Cause 8 - PutResourcePolicy, bedrock-agentcore-control-put-resource-policy-document-length-edge#task#1: both 400, $.message value_mismatch against the recorded message that renders the submitted policy document verbatim.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Cause 1: ListAgentInsightStores with maxResults=101 -> inspect $.message of the 400.
3. Cause 2: UpdateAgentInsightStore with enablementStatus=PAUSED.
4. Cause 3/4: CreateBrowser / CreateCodeInterpreter with a 4097-byte description.
5. Cause 5/6: CreateGatewayTarget / UpdateGateway with a 201-char description.
6. Cause 7: BatchPutGatewayRateLimits with more limit entries than the modeled bound.
7. Cause 8: PutResourcePolicy with a policy document over its length bound.
In every case the emulator's $.message contains a "Value '<rejected value>' at" rendering that does not match the recorded AWS message.
