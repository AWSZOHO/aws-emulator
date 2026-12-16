Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-gateway-target-workflow
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-gateway-target-workflow bedrock-agentcore-control-list-policy-engines-page-size-bounds bedrock-agentcore-control-payment-error-paths
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|CreateGatewayTarget|4xx->2xx|$.message
Issue-Key: bedrock-agentcore-control|CreateGatewayTarget|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|CreateGatewayTarget|4xx->2xx|status
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_ba1aa2b73c"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_ba1aa2b73c"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_c95996f5bc"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_c95996f5bc"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Key: bedrock-agentcore-control|DeletePaymentConnector|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: a46e2f4551f6cc6953c4d2703298308c1f866f6c

# bedrock-agentcore-control: 3 net-new causes — parent-gateway state gating, provider capability list order, and not-found precedence

> _Note: this issue was identified against the code base at commit `a46e2f4551f6cc6953c4d2703298308c1f866f6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGatewayTarget

## Description
Three net-new wire divergences on bedrock-agentcore-control, bundled because they share one service. Each cause must be closed before this issue is submitted.

=== Cause 1 of 3: CreateGatewayTarget ignores the parent gateway's non-terminal state and creates the target anyway ===
AWS: CreateGatewayTarget (POST /gateways/{gatewayIdentifier}/targets/, Smithy: success code 202, errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ServiceQuotaExceededException 402, ThrottlingException 429, ValidationException 400; ValidationException.message is @required) rejects a target create while the parent gateway has not reached a terminal state. The recorded response is HTTP 400 with header x-amzn-errortype: ValidationException and message "Cannot perform operation CreateGatewayTarget when gateway is in CREATING status". Message template: the fixed text is "Cannot perform operation ", " when gateway is in " and " status"; the variable parts are the operation name taken from the request (CreateGatewayTarget) and the parent gateway's current status taken from service state (here CREATING). Beyond the error shape and status, the gate itself is recorded behavior only — the model carries no state trait for it.
Emulator: answers HTTP 202 with a successfully created target. No error body is produced at all: $.message is absent (expected the ValidationException message) and the x-amzn-errortype header is absent (expected 'ValidationException').
Why: a client that creates a gateway and immediately attaches a target sees the attach succeed against an emulator and fail with 400 ValidationException against AWS, so retry/wait-for-ACTIVE logic is never exercised and the emulator's gateway ends up holding targets AWS would never have accepted. Error-path tests that assert the 400 cannot be written against the emulator.
Fix: the CreateGatewayTarget handler's pre-condition check — it must read the parent gateway's status out of state and raise ValidationException (400) with the message above whenever the gateway is not in a state that admits target creation, instead of proceeding to the create path. The open issue "Gateway sub-resource deletes ignore the parent gateway's state and answer 404 instead of 400" (20261211T173629Z-...-gateway-sub-resource-deletes-ignore-the-parent-gateway.md) covers the DELETE side of the same gate and does not carry this step's replay key; this cause is the create side and is net-new.
Traces: bedrock-agentcore-control-gateway-target-workflow#task#2 (expected 400, got 202).

=== Cause 2 of 3: ListPolicyEngines sorts providerCapabilities outputType.required alphabetically instead of serving the catalog's declared order ===
AWS: PolicyInformationProviderCapability.outputType is a PolicyInformationProviderParameterType whose `required` member targets PolicyInformationProviderRequiredFields — Smithy: a `list` of String with @length(min:0,max:35), with no @uniqueItems and no sort trait. A list is order-significant on the wire, and AWS serves the order declared by the built-in capability catalog for the BedrockGuardrails provider (recorded behavior only — the model fixes the shape, the recording fixes the order). The recording shows BedrockGuardrails::ContentFilter.outputType.required as VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS, and BedrockGuardrails::SensitiveInformation.outputType.required continuing ..., CREDIT_DEBIT_CARD_NUMBER, EMAIL, NAME, ... — i.e. catalog order, not lexicographic.
Emulator: emits the same members re-ordered lexicographically for every policy engine in the page: ContentFilter required comes back HATE, INSULTS, MISCONDUCT, SEXUAL, VIOLENCE, and SensitiveInformation required comes back ..., AWS_ACCESS_KEY, AWS_SECRET_KEY, CA_HEALTH_NUMBER, ... Status is 200 on both sides; only the element order of these lists diverges, across every policyEngines[] entry returned.
Why: a client that reads outputType.required positionally — binding the first required field of a capability, rendering the entity list in service order, or diffing the list against a stored copy — gets a different answer from the emulator than from AWS, and golden-file comparisons of the ListPolicyEngines page fail against the real service even though they pass locally.
Fix: the ListPolicyEngines response projection/serializer for PolicyInformationProviderCapability.outputType — the required-fields list must be emitted in the order held by the built-in provider-capability catalog, with the sort removed; nothing in the modeled shape licenses re-ordering. The open issues "PolicyEngine providerCapabilities entity lists are sorted alphabetically instead of AWS's declared order" (20261211T173629Z-...) and "ListPolicyEngines page projection sorts providerCapabilities entity lists and announces a foreign BedrockGuardrails url" (20261211T204946Z-...) describe the same family of fault but neither carries this step's replay key, so this cluster is reported net-new and should be closed together with them.
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6 (200 vs 200, element order of outputType.required under BedrockGuardrails::ContentFilter and BedrockGuardrails::SensitiveInformation for policy engines sim2real_pgsize_a_* and sim2real_pgsize_b_*).

=== Cause 3 of 3: DeletePaymentConnector reports the parent manager as missing instead of the connector ===
AWS: DeletePaymentConnector (DELETE /payments/managers/{paymentManagerId}/connectors/{paymentConnectorId}, Smithy: success 202, errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429) answers 404 ResourceNotFoundException when the connector cannot be resolved, and words that error in terms of the connector even when the enclosing manager does not exist either. The recorded message is "Payment connector not found: connectorId=<paymentConnectorId>, managerId=<paymentManagerId>": the fixed text is "Payment connector not found: connectorId=", ", managerId="; the variable parts are the two identifiers taken verbatim from the request path. Which resource the message names is recorded behavior only; the status and error shape are modeled.
Emulator: returns 404 as well, but with "Payment manager not found: managerId=<paymentManagerId>" — it resolves and reports the parent manager first and never mentions the connector id, so the error identifies the wrong resource and omits one of the two values AWS echoes.
Why: a client that branches on the not-found message (or surfaces it to an operator) is told the payment manager is missing when AWS would say the connector is missing, which sends cleanup and reconciliation logic down the wrong path; any assertion on the connector id in the message fails.
Fix: the DeletePaymentConnector handler's not-found resolution order and message construction — a failed lookup on this path must raise ResourceNotFoundException worded for the connector with both the connectorId and managerId from the request, rather than short-circuiting on the manager lookup.
Traces: bedrock-agentcore-control-payment-error-paths#task#6 (404 vs 404, $.message value_mismatch).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 729 steps, 594 passed, score 81.5%). The three clusters below carried no owning issue and no stub.

Cause 1 — fixture bedrock-agentcore-control-gateway-target-workflow, step task#2, operation CreateGatewayTarget:
  status: expected 400, got 202
  $.message: missing (expected 'Cannot perform operation CreateGatewayTarget when gateway is in CREATING status', got None)
  $headers.x-amzn-errortype: missing (expected 'ValidationException', got None)

Cause 2 — fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds, step task#6, operation ListPolicyEngines (200 vs 200):
  $.policyEngines[name="sim2real_pgsize_a_ba1aa2b73c"]...BedrockGuardrails::ContentFilter.outputType.required[0]: expected 'VIOLENCE', got 'HATE'
  ...required[1]: expected 'HATE', got 'INSULTS'
  ...required[2]: expected 'SEXUAL', got 'MISCONDUCT'
  ...required[3]: expected 'MISCONDUCT', got 'SEXUAL'
  ...required[4]: expected 'INSULTS', got 'VIOLENCE'
  ...BedrockGuardrails::SensitiveInformation.outputType.required[2]: expected 'CREDIT_DEBIT_CARD_NUMBER', got 'AWS_ACCESS_KEY'
  ...required[3]: expected 'EMAIL', got 'AWS_SECRET_KEY'
  ...required[4]: expected 'NAME', got 'CA_HEALTH_NUMBER'
  (same divergence repeated for policy engine sim2real_pgsize_b_c95996f5bc across required[0..30] of both capabilities)

Cause 3 — fixture bedrock-agentcore-control-payment-error-paths, step task#6, operation DeletePaymentConnector (404 vs 404):
  $.message: expected 'Payment connector not found: connectorId=missingconn-bbbbbbbbbb, managerId=missingmgr-aaaaaaaaaa', got 'Payment manager not found: managerId=missingmgr-aaaaaaaaaa'

Model evidence (services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json):
  CreateGatewayTarget: http 202 POST /gateways/{gatewayIdentifier}/targets/; errors include ValidationException (httpError 400, message @required).
  PolicyInformationProviderRequiredFields: type list, member String, @length(0,35), no @uniqueItems — order is wire-significant.
  DeletePaymentConnector: http 202 DELETE /payments/managers/{paymentManagerId}/connectors/{paymentConnectorId}; errors include ResourceNotFoundException (httpError 404).

## Steps to Reproduce
Cause 1: POST /gateways/{gatewayIdentifier}/targets/ for a gateway that is still in CREATING status (create the gateway, then immediately call CreateGatewayTarget — replay fixture bedrock-agentcore-control-gateway-target-workflow step task#2). Expect 400 with x-amzn-errortype: ValidationException and message "Cannot perform operation CreateGatewayTarget when gateway is in CREATING status"; the emulator returns 202 and a created target.

Cause 2: create two policy engines with a BedrockGuardrails policy information provider, then GET /policy-engines (replay fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds step task#6) and inspect policyEngines[].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities["BedrockGuardrails::ContentFilter"].outputType.required and ["BedrockGuardrails::SensitiveInformation"].outputType.required. The emulator returns the members sorted A→Z; AWS returns the catalog order (ContentFilter: VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS).

Cause 3: DELETE /payments/managers/{paymentManagerId}/connectors/{paymentConnectorId} using a manager id and a connector id that both do not exist (replay fixture bedrock-agentcore-control-payment-error-paths step task#6). Expect 404 ResourceNotFoundException whose message names the connector and echoes both ids; the emulator returns 404 naming only the manager.
