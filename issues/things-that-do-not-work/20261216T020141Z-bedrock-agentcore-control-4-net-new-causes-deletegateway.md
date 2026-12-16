Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-gateway-lifecycle-basic
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-gateway-lifecycle-basic bedrock-agentcore-control-catalog-list-evaluators
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|DeleteGateway|4xx->2xx|$.message
Issue-Key: bedrock-agentcore-control|DeleteGateway|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|DeleteGateway|4xx->2xx|status
Issue-Key: bedrock-agentcore-control|GetGateway|2xx->4xx|$
Issue-Key: bedrock-agentcore-control|GetGateway|2xx->4xx|$.authorizerType
Issue-Key: bedrock-agentcore-control|GetGateway|2xx->4xx|$.createdAt
Issue-Key: bedrock-agentcore-control|GetGateway|2xx->4xx|$.gatewayArn
Issue-Key: bedrock-agentcore-control|GetGateway|2xx->4xx|$.gatewayId
Issue-Key: bedrock-agentcore-control|GetGateway|2xx->4xx|$.gatewayUrl
Issue-Key: bedrock-agentcore-control|GetGateway|2xx->4xx|$.name
Issue-Key: bedrock-agentcore-control|GetGateway|2xx->4xx|$.roleArn
Issue-Key: bedrock-agentcore-control|GetGateway|2xx->4xx|$.status
Issue-Key: bedrock-agentcore-control|GetGateway|2xx->4xx|$.updatedAt
Issue-Key: bedrock-agentcore-control|GetGateway|2xx->4xx|$.workloadIdentityDetails
Issue-Key: bedrock-agentcore-control|GetGateway|2xx->4xx|status
Issue-Key: bedrock-agentcore-control|DeleteGateway|2xx->4xx|status
Issue-Key: bedrock-agentcore-control|ListEvaluators|2xx->2xx|$.evaluators[*]
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: ddacece212d9de448ecc389b8481a948ca1e6b75

# bedrock-agentcore-control: 4 net-new causes — DeleteGateway is accepted while the gateway is CREATING and destroys it, and the built-in evaluator catalog text diverges

> _Note: this issue was identified against the code base at commit `ddacece212d9de448ecc389b8481a948ca1e6b75`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteGateway

## Description
Four net-new wire divergences on bedrock-agentcore-control, bundled because they share one service. Causes 1-3 form one gateway-lifecycle chain and cause 4 is the built-in evaluator catalog; ALL FOUR must be closed before this issue is submitted, and each carries its own replay key.

=== Cause 1 of 4: DeleteGateway does not gate on the gateway's own status and deletes a gateway that is still CREATING ===
AWS: DeleteGateway (Smithy: DELETE /gateways/{gatewayIdentifier}/, success code 202, output gatewayId/status/statusReasons; errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400 with message and reason both @required; GatewayStatus enum = CREATING|UPDATING|UPDATE_UNSUCCESSFUL|DELETING|READY|FAILED) refuses a delete issued while the gateway has not reached a terminal state. The recorded response is HTTP 400 with header x-amzn-errortype: ValidationException and the message "DeleteGateway operation can't be performed on gateway when it is in Creating state. Retry the request when the gateway is in a valid state." Message template: the fixed text is " operation can't be performed on gateway when it is in ", " state. Retry the request when the gateway is in a valid state."; the variable parts are the operation name taken from the request (DeleteGateway) and the gateway's current state taken from service state (here Creating). That the gate exists at all, and its wording, is recorded behavior only — the model carries no state trait for it; the 400 status and the ValidationException shape ARE modeled.
Emulator: answers HTTP 202 and performs the delete. No error body is produced: $.message is absent (expected the ValidationException message above) and the x-amzn-errortype header is absent (expected 'ValidationException').
Why: a client that creates a gateway and races a delete against it is told the delete was accepted, so it never implements the wait-for-READY/retry loop AWS forces it into; worse, the emulator actually removes the resource, so the client's subsequent reads and its own teardown behave nothing like AWS (see causes 2 and 3, which are the observable fallout in the very same fixture).
Fix: the DeleteGateway handler's pre-condition check — it must read the target gateway's status out of state and raise ValidationException (400, x-amzn-errortype: ValidationException) with the message above whenever the gateway is in a non-terminal state, instead of falling through to the delete path. The open issue "Gateway sub-resource deletes ignore the parent gateway's state and answer 404 instead of 400" (20261211T173629Z-bedrock-agentcore-control-gateway-sub-resource-deletes-ignore-the-parent-gateway.md) and "bedrock-agentcore-control: 3 net-new causes — parent-gateway state gating, ..." (20261212T071956Z-...) cover the same gate for gateway SUB-resources (DeleteGatewayTarget / DeleteGatewayRule / CreateGatewayTarget); neither covers the gateway's own delete and neither carries this step's replay key, so this cause is net-new.
Traces: bedrock-agentcore-control-gateway-lifecycle-basic#task#2 (expected 400, got 202).

=== Cause 2 of 4: after that delete the gateway never resolves again — GetGateway answers 404 forever where AWS serves the READY gateway ===
AWS: GetGateway (Smithy: GET /gateways/{gatewayIdentifier}/, success 200, required output members gatewayArn, gatewayId, createdAt, updatedAt, status, name, authorizerType; errors include ResourceNotFoundException 404) keeps a gateway whose premature delete it refused (cause 1), so the gateway completes creation and a poll of GetGateway reaches HTTP 200 with status READY and the full gateway representation (gatewayArn, gatewayId, name, roleArn, authorizerType, createdAt/updatedAt, workloadIdentityDetails). Recorded behavior for the transition CREATING -> READY; the 200 shape is modeled.
Emulator: answers HTTP 404 with {"__type":"ResourceNotFoundException","message":"Failed to retrieve gateway because it doesn't exist. Retry the request with a different resource identifier."} on every poll until the fixture's 180 s cap, so status/READY and every required member of the 200 body are simply absent. The gateway is gone because the emulator honoured the delete it should have refused.
Why: a client that creates a gateway and waits for READY gets a permanent 404 instead of a gateway, so no code path after creation is reachable; the resource is silently destroyed rather than protected.
Fix: same component as cause 1 — once DeleteGateway refuses the non-terminal delete, the gateway must stay in state and finish its CREATING -> READY transition so GetGateway serves 200. Verify the gateway's lifecycle/state machine in the gateway state store, not only the delete handler.
Traces: bedrock-agentcore-control-gateway-lifecycle-basic#task#5 (expected 200 READY, got 404 ResourceNotFoundException, poll capped at 180 s). The gatewayUrl host in that recorded body is covered by the open issue 20261102T055559Z-bedrock-agentcore-control-creategateway-and-getgateway-gateway-representation-diverges-gatewayurl-carries.md and is not part of this cause.

=== Cause 3 of 4: the legitimate teardown delete is then refused 404 where AWS answers 202 ===
AWS: DeleteGateway of a gateway that exists and has reached a terminal state answers HTTP 202 with gatewayId and status (modeled: success code 202, output gatewayId/status @required).
Emulator: answers HTTP 404 — the gateway was already removed by the delete that should have been refused in cause 1, so the delete the client is entitled to make reports the resource missing.
Why: a teardown or idempotent cleanup path that expects 202 for a gateway it created sees 404 and treats the environment as inconsistent; the 404/202 flip is the mirror image of the 202/400 flip in cause 1 and shows the gateway's state is being destroyed one step too early.
Fix: no separate fix is expected beyond cause 1 — but this step's replay key must be re-run, because it is the only step that proves the terminal-state delete still answers 202 once the non-terminal delete is refused.
Traces: bedrock-agentcore-control-gateway-lifecycle-basic#teardown#6 (expected 202, got 404).

=== Cause 4 of 4: the built-in evaluator catalog served by ListEvaluators carries different descriptions from AWS's for 30 of its 31 entries ===
AWS: ListEvaluators (Smithy: POST /evaluators, success 200, output evaluators @required of EvaluatorSummaryList, paginated by nextToken/maxResults 1..100) serves the service-owned built-in evaluator catalog. Each EvaluatorSummary carries description (EvaluatorDescription, @length 1..200, @sensitive) alongside evaluatorId/evaluatorArn/evaluatorName/evaluatorType/provider/level/status/createdAt/updatedAt/lockedForModification. The catalog's TEXT is recorded behavior only — the model fixes the shape, the recording fixes the content: e.g. Builtin.Faithfulness is described "Response Quality Metric. Evaluates whether information in the response is supported by provided context/sources" and Builtin.Helpfulness "Response Quality Metric. Evaluates from user's perspective how useful and valuable the agent's response is".
Emulator: returns 200 with the same evaluator ids, arns, names, types, providers, levels, statuses and timestamps, but a different description string for each of evaluators[1] through evaluators[30] — e.g. Builtin.Faithfulness comes back "Response Quality Metric. Evaluates whether the agent's response is supported by the context the agent was given" and Builtin.Helpfulness "Response Quality Metric. Evaluates whether the agent's response helps the user with what they asked for". Only evaluators[0] matches.
Why: the built-in catalog is service-owned reference data, not per-run state, so a client that surfaces, caches or golden-files the evaluator descriptions (an operator console listing the built-ins, a test asserting the catalog page) gets text from the emulator that no AWS account ever returns, and a diff against the real service fails for 30 of 31 rows.
Fix: the built-in evaluator catalog seed data behind the ListEvaluators handler — each Builtin.* entry's description must carry AWS's wording for that evaluator, not a paraphrase.
Traces: bedrock-agentcore-control-catalog-list-evaluators#task#1 (200 vs 200; $.evaluators[1] .. $.evaluators[30] description mismatch).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up=true, 729 steps, 672 passed, 53 mismatched, 4 blocked, score 92.2%). All four clusters below carried an empty stub_path and an empty owned_by, i.e. no open issue holds their replay keys.

Cause 1 — fixture bedrock-agentcore-control-gateway-lifecycle-basic, step task#2, operation DeleteGateway:
  status: expected 400, got 202
  $.message: missing (expected "DeleteGateway operation can't be performed on gateway when it is in Creating state. Retry the request when the gateway is in a valid state.", got None)
  $headers.x-amzn-errortype: missing (expected 'ValidationException', got None)

Cause 2 — fixture bedrock-agentcore-control-gateway-lifecycle-basic, step task#5, operation GetGateway:
  status: expected 200, got 404
  $: poll capped at 180s (expected the gateway body with 'status': 'READY', got {'__type': 'ResourceNotFoundException', 'message': "Failed to retrieve gateway because it doesn't exist. Retry the request with a different resource identifier."})
  $.status / $.gatewayArn / $.gatewayId / $.name / $.roleArn / $.authorizerType / $.createdAt / $.updatedAt / $.workloadIdentityDetails: all missing

Cause 3 — fixture bedrock-agentcore-control-gateway-lifecycle-basic, step teardown#6, operation DeleteGateway:
  status: expected 202, got 404

Cause 4 — fixture bedrock-agentcore-control-catalog-list-evaluators, step task#1, operation ListEvaluators (200 vs 200):
  $.evaluators[1].description: expected 'Response Quality Metric. Evaluates whether information in the response is supported by provided context/sources', got "Response Quality Metric. Evaluates whether the agent's response is supported by the context the agent was given" (evaluatorId Builtin.Faithfulness on both sides)
  $.evaluators[2].description: expected "Response Quality Metric. Evaluates from user's perspective how useful and valuable the agent's response is", got "Response Quality Metric. Evaluates whether the agent's response helps the user with what they asked for" (evaluatorId Builtin.Helpfulness on both sides)
  ... same divergence reported for $.evaluators[3] through $.evaluators[30]

Model evidence (services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json):
  DeleteGateway: http 202 DELETE /gateways/{gatewayIdentifier}/; output gatewayId @required, status @required (GatewayStatus); errors include ValidationException (httpError 400) and ResourceNotFoundException (httpError 404).
  GetGateway: http 200 GET /gateways/{gatewayIdentifier}/; gatewayArn, gatewayId, createdAt, updatedAt, status, name, authorizerType all @required.
  GatewayStatus enum: CREATING, UPDATING, UPDATE_UNSUCCESSFUL, DELETING, READY, FAILED.
  ValidationException: httpError 400, members message @required and reason @required.
  ListEvaluators: http POST /evaluators (code 200), output evaluators @required; EvaluatorSummary.description is EvaluatorDescription @length(1,200) @sensitive.

## Steps to Reproduce
Cause 1: POST /gateways/ to create a gateway (it comes back 202 with status CREATING), then immediately DELETE /gateways/{gatewayIdentifier}/ before it reaches READY — replay fixture bedrock-agentcore-control-gateway-lifecycle-basic step task#2. Expect HTTP 400, header x-amzn-errortype: ValidationException, message "DeleteGateway operation can't be performed on gateway when it is in Creating state. Retry the request when the gateway is in a valid state."; the emulator answers 202 and deletes the gateway.

Cause 2: after the step above, poll GET /gateways/{gatewayIdentifier}/ until status is READY — replay fixture bedrock-agentcore-control-gateway-lifecycle-basic step task#5. Expect HTTP 200 with status READY and the full gateway representation; the emulator answers 404 ResourceNotFoundException on every poll until the 180 s cap.

Cause 3: still in that fixture, issue the teardown DELETE /gateways/{gatewayIdentifier}/ — replay step teardown#6. Expect HTTP 202 with gatewayId and status; the emulator answers 404.

Cause 4: POST /evaluators with no filters — replay fixture bedrock-agentcore-control-catalog-list-evaluators step task#1 — and compare each evaluators[].description against AWS's catalog text. Entries 1..30 (Builtin.Faithfulness, Builtin.Helpfulness and the rest) carry emulator-authored paraphrases instead of AWS's descriptions.
