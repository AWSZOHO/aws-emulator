Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agent__bedrock-agentcore.kb-connector-custom-reranking-without-configuration-rejected bedrock-agent__bedrock-agentcore.kb-connector-retrieve-schema-exposes-only-query-text
Issue-Key: bedrock-agent__bedrock-agentcore.kb-connector-custom-reranking-without-configuration-rejected|_until#26|Timeout|value = read()
Issue-Key: bedrock-agent__bedrock-agentcore.kb-connector-retrieve-schema-exposes-only-query-text|_until#25|Timeout|value = read()
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagent#AmazonBedrockAgentBuildTimeLambda com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agent__bedrock-agentcore: the knowledge-base gateway-target flow never settles — both KB-connector checks are killed at their 60 s budget with nothing graded

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGatewayTarget

## Description
Cause 1 of 1: a gateway target built over a Bedrock Agent knowledge base never becomes usable inside a client's wait budget, so neither its tool schema nor its refusal behavior can be observed.
AWS: recorded behavior only — the recorded runs complete: CreateKnowledgeBase reaches ACTIVE, CreateGateway reaches READY, each knowledge-base target reaches READY, and tools/list then advertises '<target>___Retrieve' whose inputSchema exposes only retrievalQuery.text (required: ['retrievalQuery']); a CUSTOM reranking configuration with no reranking model configured answers a tool result with isError true whose single content text is "DependencyFailedException - " followed by a JSON detail {"errorType":"UnknownError","errorMessage":<reason>,"statusCode":400,"service":"bedrock","operation":"Retrieve"} and no retrievalResults.
Emulator: both checks are killed at 60 s with nothing graded — a step of that chain (knowledge base ACTIVE, gateway READY, or target READY) never settles.
Why: a client polling CreateGatewayTarget/CreateKnowledgeBase for readiness never proceeds; the whole knowledge-base connector surface (tool schema projection and the dependency-failure refusal shape) is unverifiable.
Fix: the readiness/status progression of the knowledge-base gateway target (CreateGatewayTarget status handling and the knowledge-base status it waits on).
Traces: bedrock-agent__bedrock-agentcore.kb-connector-custom-reranking-without-configuration-rejected, bedrock-agent__bedrock-agentcore.kb-connector-retrieve-schema-exposes-only-query-text.

## Evidence
Both failing checks report only: "Error: Check timed out after 60.0s". The checks poll CreateKnowledgeBase to ACTIVE, CreateGateway to READY and each target to READY (asserting "target <name> settled at <status>") before any tools/list or tools/call assertion is reached; no assertion was reached.

## Steps to Reproduce
1. CreateKnowledgeBase and wait for ACTIVE.
2. CreateGateway (MCP) and wait for READY.
3. CreateGatewayTarget of the knowledge-base connector kind (plain and with an overridden retrievalConfiguration) and poll GetGatewayTarget for READY — it does not settle within 60 s.
