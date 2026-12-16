Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-http-api-create-integration-invalid-combinations-refused-and-store-nothing
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-http-api-create-integration-invalid-combinations-refused-and-store-nothing apigatewayv2-http-integration-response-parameter-mapping-refusals apigatewayv2-http-proxy-integration-members-round-trip-through-get-integration
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|CreateIntegration|4xx->2xx|$.message
Issue-Key: apigateway|CreateIntegration|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigateway|CreateIntegration|4xx->2xx|status
Issue-Key: apigateway|GetIntegrations|2xx->2xx|$.items[*]
Issue-Key: apigateway|GetIntegrations|2xx->2xx|$.items[*].integrationId
Issue-Key: apigateway|GetIntegrations|2xx->2xx|$.items[*].requestParameters.append:header.x
Issue-Key: apigateway|GetIntegrations|2xx->2xx|$.items[*].responseParameters
Issue-Key: apigateway|GetIntegration|2xx->2xx|$.tlsConfig
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# apigateway CreateIntegration accepts invalid integration combinations and stores them (5 causes)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIntegration

## Description
CreateIntegration performs none of the cross-member checks AWS performs on an HTTP API integration, so combinations AWS refuses with 400 are created (201) and then served by GetIntegration/GetIntegrations. Five causes.

Cause 1 of 5: CreateIntegration accepts member combinations AWS refuses.
AWS: Smithy models ConnectionType as the enum [INTERNET, VPC_LINK] and ConnectionId separately, but the combination is validated by the service: with ConnectionType INTERNET and a ConnectionId present, CreateIntegration answers 400 BadRequestException with message 'INTERNET ConnectionType does not support connection ids.' (fixed text in full; the only variable part is the connection type named at the front) and an x-amzn-errortype header. The same cluster covers the other refused combinations in the fixture (AWS_PROXY with an integrationSubtype plus conflicting members, HTTP_PROXY with no integrationUri, and the response-parameter forms below) — each is refused 400 and stores nothing.
Emulator: answers 201 and creates the integration.
Why: a client's malformed integration is accepted in the emulator and refused in AWS; the API is left wired to an integration that cannot exist, and validation-handling code paths are never taken.
Fix: CreateIntegration's cross-member validation in the apigatewayv2 operation handler.
Traces: apigatewayv2-http-api-create-integration-invalid-combinations-refused-and-store-nothing#task#2.

Cause 2 of 5: GetIntegrations lists the integrations AWS never created.
AWS: $.items contains only the single integration created by the one accepted call, with its responseParameters {'200': {'append:header.x': 'y'}}.
Emulator: $.items[0] is a different integration (its integrationId does not match the accepted one and its responseParameters are absent) and items[1]..[7] are the integrations created from the refused requests.
Why: 'the refusal stored nothing' is the contract this step checks, and the emulator stored everything.
Fix: resolved with cause 1 — the refused request must not reach the integration state.
Traces: apigatewayv2-http-api-create-integration-invalid-combinations-refused-and-store-nothing#task#10.

Cause 3 of 5: integrations built from invalid responseParameters mappings persist.
AWS: Smithy ResponseParameters maps a status-code key to an IntegrationParameters map; the service refuses mappings whose action/target is not a supported one (for example an 'overwrite:statuscode' whose value is not a valid status code, or an unsupported 'overwrite:body' target) with 400, so GetIntegrations lists only the accepted integration.
Emulator: GetIntegrations lists three extra integrations carrying responseParameters {'500': {'overwrite:statuscode': '600'}}, {'500': {'overwrite:body': 'degraded'}} and {'500': {'overwrite:statuscode': 'abc'}}.
Why: a client believes an unsupported response mapping was accepted.
Fix: CreateIntegration's responseParameters validation.
Traces: apigatewayv2-http-integration-response-parameter-mapping-refusals#task#10.

Cause 4 of 5: GetIntegration echoes a tlsConfig AWS does not hold for this integration.
AWS: Smithy documents TlsConfig as 'The TLS configuration for a private integration ... Supported only for HTTP APIs'; the recording shows GetIntegration answering 200 with no tlsConfig member for this HTTP_PROXY integration.
Emulator: returns $.tlsConfig {'serverNameToVerify': 'example.com'}.
Hypothesis: the emulator persists TlsConfigInput unconditionally rather than only where the service keeps it (a private integration).
Why: a client round-tripping an integration reads back a member AWS does not return, so config-diff and idempotent-update logic sees a spurious change.
Fix: CreateIntegration's handling of the tlsConfig member and the integration serializer.
Traces: apigatewayv2-http-proxy-integration-members-round-trip-through-get-integration#task#6.

Cause 5 of 5: GetIntegrations in the round-trip fixture lists an extra integration from a refused create.
AWS: $.items holds only the integrations the accepted calls created.
Emulator: an additional HTTP_PROXY integration (description, requestParameters 'rename:header.x-order-source', responseParameters on 500/404, timeoutInMillis 12500) is present.
Fix: resolved with cause 1/cause 3 — refused creates must not mutate state.
Traces: apigatewayv2-http-proxy-integration-members-round-trip-through-get-integration#task#7.

## Evidence
Cause 1: expected status 400 with $.message 'INTERNET ConnectionType does not support connection ids.' and an x-amzn-errortype header; got 201 with neither. The cluster also covers task#3..task#8 of the same fixture, apigatewayv2-http-integration-response-parameter-mapping-refusals#task#4/#task#5/#task#7 and apigatewayv2-http-proxy-integration-members-round-trip-through-get-integration#task#2 (11 steps).
Cause 2: $.items[0].integrationId expected 'yq4zval', got '2l5x6ct'; $.items[0].responseParameters expected {'200': {'append:header.x': 'y'}}, got none; $.items[1]..$.items[7] are extra (AWS_PROXY/SQS-SendMessage, HTTP_PROXY with connectionId 'abc123', HTTP_PROXY with 'badaction:header.x', AWS_PROXY/EventBridge-PutEvent, HTTP_PROXY with no method, and more).
Cause 3: $.items[1], $.items[2] and $.items[3] extra, carrying responseParameters {'500': {'overwrite:statuscode': '600'}}, {'500': {'overwrite:body': 'degraded'}} and {'500': {'overwrite:statuscode': 'abc'}}.
Cause 4: $.tlsConfig expected absent, got {'serverNameToVerify': 'example.com'}.
Cause 5: $.items[2] extra — an HTTP_PROXY integration with description 'forwards order writes to the fulfilment backend', requestParameters {'rename:header.x-order-source': '$context.requestId'} and responseParameters on 500 and 404.

## Steps to Reproduce
1. Replay apigatewayv2-http-api-create-integration-invalid-combinations-refused-and-store-nothing task#2 (CreateIntegration with connectionType INTERNET plus a connectionId): 201 instead of 400 'INTERNET ConnectionType does not support connection ids.'; then task#10 (GetIntegrations) lists all eight integrations instead of the one accepted.
2. Replay apigatewayv2-http-integration-response-parameter-mapping-refusals task#10: the list carries the three integrations whose responseParameters AWS refused.
3. Replay apigatewayv2-http-proxy-integration-members-round-trip-through-get-integration task#6 (GetIntegration returns a tlsConfig) and task#7 (GetIntegrations carries an extra integration).
