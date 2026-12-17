Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-memory-event-expiry-upper-bound
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-memory-event-expiry-upper-bound
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore-control|CreateMemory|2xx->4xx|$.memory
Issue-Key: bedrock-agentcore-control|CreateMemory|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 29e468c2b9da7f676a8117659c50c6683c4dfb0b

# CreateMemory refuses an eventExpiryDuration equal to the modeled maximum of 3650 days

> _Note: this issue was identified against the code base at commit `29e468c2b9da7f676a8117659c50c6683c4dfb0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMemory

## Description
1 cause.

Cause 1 of 1: CreateMemory rejects the inclusive upper bound of eventExpiryDuration.
  AWS: Smithy: CreateMemory.eventExpiryDuration -> Integer, required, @range(min: 3, max: 3650); operation http code 202; errors ValidationException 400. A @range maximum is INCLUSIVE, so 3650 is a valid value: the recorded response is HTTP 202 whose `memory` member carries the request's name and description, eventExpiryDuration echoed as 3650, an empty strategies list, and service-minted arn/id/status/createdAt/updatedAt.
  Emulator: HTTP 400 and no `memory` member at all.
  Why: a client provisioning the longest permitted retention (ten years) cannot create a memory store; the bound is enforced as exclusive, so the entire top of the documented range is unusable and any infrastructure template pinned to the maximum fails.
  Fix: CreateMemory validation — apply the @range check inclusively (reject only > 3650 and < 3), then return the 202 Memory projection.
  Traces: bedrock-agentcore-memory-event-expiry-upper-bound#task#2.

## Evidence
Expected HTTP 202 with $.memory = {arn, createdAt, description: 'memory at the event expiry bound', eventExpiryDuration: 3650, id, name, status, strategies: [], updatedAt}; got HTTP 400 with $.memory absent. Smithy: CreateMemory.eventExpiryDuration @range min 3 max 3650 (required), http code 202.

## Steps to Reproduce
1. Replay fixture bedrock-agentcore-memory-event-expiry-upper-bound, step task#2.
2. The step calls CreateMemory with eventExpiryDuration = 3650 (the modeled maximum); compare the status and the memory projection with the recording.
