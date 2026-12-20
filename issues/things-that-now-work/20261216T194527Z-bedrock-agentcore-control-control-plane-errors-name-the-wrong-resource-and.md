Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-get-policy-id-length-edges
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-get-policy-id-length-edges bedrock-agentcore-control-delete-policy-id-length-edges evaluator-delete-id-length-edge bacc-payment-connector-create-length-bounds bacc-payment-connector-create-pattern-bounds bedrock-agentcore-control-workload-identity-name-and-tag-count-edges bedrock-agentcore-control-catalog-list-evaluators bedrock-agentcore-control-api-key-provider-delete-name-length-edge bedrock-agentcore-control-api-key-provider-get-name-length-edge
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|GetPolicy|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|DeletePolicy|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|DeleteEvaluator|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|CreatePaymentConnector|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|CreatePaymentConnector|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|CreatePaymentConnector|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|ListTagsForResource|2xx->4xx|$.tags
Issue-Key: bedrock-agentcore-control|ListTagsForResource|2xx->4xx|status
Issue-Key: bedrock-agentcore-control|ListEvaluators|2xx->2xx|$.evaluators[*]
Issue-Key: bedrock-agentcore-control|GetApiKeyCredentialProvider|2xx->2xx|$.apiKeySecretArn.secretArn
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# Control-plane errors name the wrong resource and payloads carry wrong derived values

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPolicy

## Description
Seven independent fidelity defects in bedrock-agentcore-control responses: error bodies that name the wrong resource or the wrong error class, and success bodies that carry wrongly derived values. 7 causes.

Cause 1 of 7 - GetPolicy's not-found message names the policy instead of the policy engine.
AWS: Smithy: GetPolicy takes both policyEngineId and policyId as @httpLabel members (URI /policy-engines/{policyEngineId}/policies/{policyId}) and declares ResourceNotFoundException @httpError 404. Recorded response when the policy ENGINE does not exist: 404 with $.message "Policy engine with ID <policyEngineId> not found" - fixed text "Policy engine with ID " + the policyEngineId taken from the request URI + " not found". AWS resolves the engine before the policy, so the engine is the resource it names.
Emulator: 404 with "Policy with ID <policyId> not found" - it names the inner resource and echoes the policyId.
Why: the caller is told the policy is missing when it is the engine that is missing, so remediation targets the wrong resource (re-create a policy under an engine that does not exist).
Fix: the GetPolicy handler's resource-resolution order and the message it builds for ResourceNotFoundException.
Traces: bedrock-agentcore-control-get-policy-id-length-edges#task#1.

Cause 2 of 7 - DeletePolicy's not-found message names the policy engine instead of the policy (the mirror image).
AWS: Smithy: DeletePolicy, same two httpLabel members, ResourceNotFoundException @httpError 404. Recorded response for this step: 404 with $.message "Policy with ID <policyId> not found" - fixed text "Policy with ID " + the policyId from the request URI + " not found" (here the engine resolves and the policy does not).
Emulator: 404 with "Policy engine with ID <policyEngineId> not found".
Why: as cause 1, inverted - an existing engine is reported absent, so a client's delete-retry loop or cleanup logic abandons the engine.
Fix: as cause 1, in the DeletePolicy handler.
Traces: bedrock-agentcore-control-delete-policy-id-length-edges#task#1.

Cause 3 of 7 - DeleteEvaluator's refusal wording for built-in evaluators.
AWS: recorded behavior only; the refusal is a 400 whose $.message is the fixed sentence "Built-in evaluator delete is not allowed" (no request or state values in it).
Emulator: 400 with "Built-in evaluator deletion is not allowed".
Why: message text is a wire requirement; a client matching the refusal sentence does not recognise it.
Fix: the DeleteEvaluator handler's built-in guard message.
Traces: evaluator-delete-id-length-edge#task#2.

Cause 4 of 7 - CreatePaymentConnector rejects an unknown credential provider as a missing payment manager, with the wrong status and error class.
AWS: recorded behavior only for the wording; the operation declares both ValidationException (400) and ResourceNotFoundException (404). Recorded response: HTTP 400 with $.message "credentialProviderArn does not reference an existing payment credential provider" - a fixed sentence about the credentialProviderArn member of the request.
Emulator: HTTP 404 with x-amzn-errortype ResourceNotFoundException and $.message "Payment manager not found: managerId=<identifier>" - it fails on the payment manager lookup and reports a different resource and a different error class.
Why: a client gets 404/ResourceNotFoundException (resource gone, often cache-invalidating and non-retryable at a different layer) instead of 400/ValidationException about a bad input member, and is pointed at the manager rather than at the credential provider it actually got wrong.
Fix: CreatePaymentConnector's validation order - validate credentialProviderArn against existing payment credential providers and raise ValidationException (400) with that fixed message.
Traces: bacc-payment-connector-create-length-bounds#task#2 (also task#4 and bacc-payment-connector-create-pattern-bounds#task#2, #task#4).

Cause 5 of 7 - ListTagsForResource fails on a workload-identity ARN carrying a full 50-tag set.
AWS: Smithy: ListTagsForResource.resourceArn is @httpLabel with @pattern ^arn:(?:[^:]+)?:bedrock-agentcore:[a-z0-9-]+:[0-9]{12}:([a-z-]+/[^/]+)(?:/[a-z-]+/[^/]+)*$ - multi-segment resource paths such as workload-identity-directory/<dir>/workload-identity/<name> are explicitly allowed - and output.tags is a TagsMap with @length max 50. Recorded response: HTTP 200 with the complete 50-entry tag map created on the resource.
Emulator: HTTP 400 with no $.tags at all, i.e. it refuses the request rather than listing the tags.
Why: tags on any multi-segment taggable resource are unreadable; cost-allocation, policy and cleanup tooling that enumerates tags breaks outright on a request AWS accepts.
Fix: ListTagsForResource input validation / ARN parsing (accept the modeled multi-segment resource path and the 50-tag maximum) in the tagging handler.
Traces: bedrock-agentcore-control-workload-identity-name-and-tag-count-edges#task#4.

Cause 6 of 7 - ListEvaluators returns the built-in evaluator catalog with the wrong createdAt/updatedAt.
AWS: Smithy: ListEvaluators output.evaluators is required (EvaluatorSummaryList). The built-in catalog is service-owned static data, so its timestamps are part of the service's fixture, not per-run values: the recording gives every Builtin.* evaluator createdAt 1764633600 and updatedAt 1790812800, with createdAt != updatedAt.
Emulator: every built-in evaluator carries createdAt 1729555200 and updatedAt 1729555200 - one wrong constant for both fields. All other members of each entry (evaluatorArn, evaluatorId, evaluatorName, description, evaluatorType, provider, level, status, lockedForModification) match.
Why: a client that orders, caches or diffs the catalog by its timestamps, or asserts that an entry has been updated since creation, reads wrong values for a catalog that is identical in every account.
Fix: the built-in evaluator catalog seed data behind ListEvaluators (its createdAt/updatedAt constants).
Traces: bedrock-agentcore-control-catalog-list-evaluators#task#1.

Cause 7 of 7 - GetApiKeyCredentialProvider's apiKeySecretArn uses '/' where AWS uses '!' after the secret-name prefix.
AWS: Smithy: GetApiKeyCredentialProvider output.apiKeySecretArn is a required Secret (member secretArn). The recorded value has the form arn:aws:secretsmanager:<region>:<account>:secret:bedrock-agentcore-identity!default/apikey/<provider-name>-<suffix>: the Secrets Manager secret NAME begins "bedrock-agentcore-identity!" - an exclamation mark separates the owning-service prefix from the rest of the secret path - and ends with Secrets Manager's own 6-character random suffix. The region, account, provider name and suffix are values; the "!" separator is fixed structure.
Emulator: builds "...secret:bedrock-agentcore-identity/default/apikey/<provider-name>-<suffix>" with a '/' instead of '!'.
Why: the ARN is handed to Secrets Manager (GetSecretValue, IAM resource policies); with the wrong separator it names a secret that cannot be resolved and IAM conditions written against the real ARN shape do not match. Note the open issue "Response bodies omit modeled members and mis-shape the API key secret ARN" owns the CreateApiKeyCredentialProvider instance of this shape; this cause is the GetApiKeyCredentialProvider read path, which that issue does not cover.
Fix: the shared API-key secret ARN derivation used by the identity credential-provider handlers.
Traces: bedrock-agentcore-control-api-key-provider-delete-name-length-edge#task#3 (also bedrock-agentcore-control-api-key-provider-get-name-length-edge#task#3).

## Evidence
Cause 1 - GetPolicy, bedrock-agentcore-control-get-policy-id-length-edges#task#1: both 404; $.message expected "Policy engine with ID Readenginekkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk-r4t8w2m6q0 not found", got "Policy with ID Readpolicykkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk-r4t8w2m6q0 not found".
Cause 2 - DeletePolicy, bedrock-agentcore-control-delete-policy-id-length-edges#task#1: both 404; $.message expected "Policy with ID Droppolicykkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk-r4t8w2m6q0 not found", got "Policy engine with ID Dropenginekkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk-r4t8w2m6q0 not found".
Cause 3 - DeleteEvaluator, evaluator-delete-id-length-edge#task#2: both 400; $.message expected "Built-in evaluator delete is not allowed", got "Built-in evaluator deletion is not allowed".
Cause 4 - CreatePaymentConnector, bacc-payment-connector-create-length-bounds#task#2: status expected 400, got 404; $.message expected "credentialProviderArn does not reference an existing payment credential provider", got "Payment manager not found: managerId=absentmgr-p4w8z2c6n0"; $headers.x-amzn-errortype got 'ResourceNotFoundException'.
Cause 5 - ListTagsForResource, bedrock-agentcore-control-workload-identity-name-and-tag-count-edges#task#4: status expected 200, got 400; $.tags expected the 50-entry map {tagaa..tagbx: 'v'}, got None.
Cause 6 - ListEvaluators, bedrock-agentcore-control-catalog-list-evaluators#task#1: both 200; every $.evaluators[i] differs only in timestamps - expected createdAt 1764633600 / updatedAt 1790812800, got createdAt 1729555200 / updatedAt 1729555200 (32 entries, Builtin.Correctness, Builtin.Faithfulness, ...).
Cause 7 - GetApiKeyCredentialProvider, bedrock-agentcore-control-api-key-provider-delete-name-length-edge#task#3: both 200; $.apiKeySecretArn.secretArn expected "arn:aws:secretsmanager:us-west-2:000000000000:secret:bedrock-agentcore-identity!default/apikey/<name>-<suffix>", got "arn:aws:secretsmanager:us-west-2:000000000000:secret:bedrock-agentcore-identity/default/apikey/<name>-<suffix>" ('!' replaced by '/').

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Cause 1: GET /policy-engines/{unknownEngineId}/policies/{policyId} -> 404 names the policy, not the engine.
3. Cause 2: DELETE /policy-engines/{existingEngineId}/policies/{unknownPolicyId} -> 404 names the engine, not the policy.
4. Cause 3: DeleteEvaluator on a Builtin.* evaluator -> message says "deletion is not allowed".
5. Cause 4: CreatePaymentConnector with a credentialProviderArn that references nothing -> 404 ResourceNotFoundException about a payment manager instead of 400 about credentialProviderArn.
6. Cause 5: CreateWorkloadIdentity with 50 tags, then ListTagsForResource on its ARN -> 400 instead of 200 with the tag map.
7. Cause 6: ListEvaluators -> every built-in entry has createdAt == updatedAt == 1729555200.
8. Cause 7: CreateApiKeyCredentialProvider then GetApiKeyCredentialProvider -> apiKeySecretArn.secretArn uses '/' after "bedrock-agentcore-identity" instead of '!'.
