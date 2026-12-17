Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.http-api-integration-response-rejected-websocket-default-key-accepted apigatewayv2.http-api-route-response-rejected-with-or-without-model-selection apigatewayv2.http-api-route-api-key-required-rejected-websocket-route-accepts apigatewayv2.reimport-into-websocket-api-rejected-and-its-routing-unchanged apigatewayv2.update-api-removing-quick-create-target-rejected apigatewayv2.quick-create-target-without-url-scheme-rejected apigatewayv2.update-websocket-api-target-creates-no-integration
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.http-api-integration-response-rejected-websocket-default-key-accepted|run#9|AssertionError|assert got == (
Issue-Key: apigatewayv2.http-api-route-response-rejected-with-or-without-model-selection|run#14|AssertionError|assert with_select == ("BadRequestException", _HTTP_REFUSAL), (
Issue-Key: apigatewayv2.http-api-route-api-key-required-rejected-websocket-route-accepts|run#8|AssertionError|assert _graded(created) == ("BadRequestException", _REFUSAL, _REMEDY), (
Issue-Key: apigatewayv2.reimport-into-websocket-api-rejected-and-its-routing-unchanged|run#24|AssertionError|assert got == ("BadRequestException", "Currently import is only supported for HTTP apis"), (
Issue-Key: apigatewayv2.update-api-removing-quick-create-target-rejected|run#11|AssertionError|assert got == (
Issue-Key: apigatewayv2|UpdateApi|BadRequestException
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 5c8463bb73772a0aec29148ce0bf3934685d04d6

# apigatewayv2: 4 net-new causes — protocol-guard refusals use a generic "Currently, <X> is not permitted for APIs with a protocol type of <Y>" template, and UpdateApi's Target branch refuses/misnames what AWS accepts

> _Note: this issue was identified against the code base at commit `5c8463bb73772a0aec29148ce0bf3934685d04d6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateApi

## Description
Four distinct root causes in the apigatewayv2 control plane, all about WHICH refusal (code + message) an operation gives — or whether it refuses at all — when a request mixes protocol-specific or quick-create-specific input. All four are refusal-contract divergences: the HTTP status class and error code are right, the message (or the decision) is not.

Cause 1 of 4: every protocol guard renders one generic message template instead of the per-feature message AWS words.
  AWS: the model (Smithy: CreateIntegrationResponse / CreateRouteResponse / CreateRoute / ImportApi all declare BadRequestException, httpError 400) says only that the refusal is a 400 BadRequestException; the per-feature wording is recorded behavior. AWS words it per feature, with no variable parts: CreateIntegrationResponse on an HTTP API -> "IntegrationResponses are currently not supported for this API protocol type. This is because the API may only be configured with proxy integration at this time."; CreateRouteResponse on an HTTP API -> "RouteResponses are currently not supported for this API protocol type. This is because the API may only be configured with proxy integration at this time." (same for a route response with and without a ModelSelectionExpression); CreateRoute with ApiKeyRequired=true on an HTTP API -> a message naming "ApiKeyRequired is not currently supported for HTTP APIs" and the remedy "Please set ApiKeyRequired to false for route"; ImportApi/ReimportApi against a WEBSOCKET API -> "Currently import is only supported for HTTP apis". Each of those strings is fixed text; nothing in it comes from the request.
  Emulator: all four answer BadRequestException with one synthesized template, "Currently, <member> is not permitted for APIs with a protocol type of <PROTOCOL>" — e.g. 'Currently, Integration responses are not permitted for APIs with a protocol type of HTTP', 'Currently, Route responses are not permitted for APIs with a protocol type of HTTP', 'Currently, ApiKeyRequired is not permitted for APIs with a protocol type of HTTP', 'Currently, Body is not permitted for APIs with a protocol type of WEBSOCKET'. The decision to refuse is right; the rendered message is not AWS's, and the ApiKeyRequired message carries no remedy sentence.
  Why: clients, CDK/Terraform providers and support tooling match on these messages to tell "this feature does not exist for this protocol" from "this field was rejected"; a message AWS never emits breaks that matching and makes the emulator's refusals unusable as fixtures.
  Fix: the shared protocol-guard validation used by the CreateIntegrationResponse, CreateRouteResponse, CreateRoute and ImportApi/ReimportApi handlers in the apigatewayv2 service crate — give each guard the message AWS words for that feature instead of formatting one template over the member name and protocol.
  Traces: apigatewayv2.http-api-integration-response-rejected-websocket-default-key-accepted, apigatewayv2.http-api-route-response-rejected-with-or-without-model-selection, apigatewayv2.http-api-route-api-key-required-rejected-websocket-route-accepts, apigatewayv2.reimport-into-websocket-api-rejected-and-its-routing-unchanged.

Cause 2 of 4: UpdateApi with an empty Target on a quick-created API is refused with the wrong message.
  AWS: removing a quick-create target is refused 400 BadRequestException "This API was created via quick create. The target cannot be removed." — fixed text, no variable parts (Smithy: UpdateApi.Target -> UriWithLengthBetween1And2048; errors include BadRequestException httpError 400).
  Emulator: answers BadRequestException 'Target only supports HTTP Proxy or Lambda Proxy' — the message for an unparseable target, not for removing one.
  Why: a caller cannot distinguish "this value is not a valid proxy target" from "a quick-create target may never be removed", which are different remedies.
  Fix: the UpdateApi handler's Target validation in the apigatewayv2 service crate — branch on the empty/removal case before the proxy-target shape check.
  Traces: apigatewayv2.update-api-removing-quick-create-target-rejected.

Cause 3 of 4: UpdateApi refuses a Target that has no URL scheme, where AWS accepts the call and keeps the stored target.
  AWS: CreateApi refuses a scheme-less Target 400 BadRequestException "Target only supports HTTP Proxy or Lambda Proxy" (this leg passes), but UpdateApi with the same scheme-less value is NOT refused: it answers 200 and leaves the quick-create integration's IntegrationUri at its previously stored, fully qualified value. Recorded behavior only — the model constrains Target solely by length.
  Emulator: UpdateApi raises BadRequestException "Target only supports HTTP Proxy or Lambda Proxy", i.e. it applies the create-time Target parser to the update path.
  Why: an idempotent re-apply (CDK/Terraform re-sending a normalized target) fails against the emulator where AWS accepts it, and the integration's actual URI is never observable.
  Fix: the UpdateApi handler in the apigatewayv2 service crate — the create-time Target validation must not be reused verbatim on update.
  Traces: apigatewayv2.quick-create-target-without-url-scheme-rejected.

Cause 4 of 4: UpdateApi with a Target on a WEBSOCKET API is refused instead of being ignored.
  AWS: Target/CredentialsArn act only on HTTP quick-create APIs. UpdateApi(ApiId=<websocket api>, Target=<url>) answers 200 with the API's own representation (ApiId, ProtocolType=WEBSOCKET, Name and RouteSelectionExpression unchanged) and creates no integration and no route. Recorded behavior only.
  Emulator: refuses with BadRequestException "Target and CredentialsArn are part of quick create, and this API has no quick create integration to update." — AWS's message for an HTTP API that has no quick-create integration, applied to a WebSocket API.
  Why: a template or script that re-applies a common property set across both protocols fails; the caller is told the API is mis-shaped when AWS simply ignores the member.
  Fix: the UpdateApi handler's quick-create branch in the apigatewayv2 service crate — gate it on ProtocolType=HTTP and ignore Target for WEBSOCKET.
  Traces: apigatewayv2.update-websocket-api-target-creates-no-integration.

## Evidence
Cause 1:
- CreateIntegrationResponse(ApiId=<http api>, IntegrationId=<HTTP_PROXY>, IntegrationResponseKey="$default") expected ('BadRequestException', 'IntegrationResponses are currently not supported for this API protocol type. This is because the API may only be configured with proxy integration at this time.'), got ('BadRequestException', 'Currently, Integration responses are not permitted for APIs with a protocol type of HTTP').
- CreateRouteResponse on an HTTP API expected 'RouteResponses are currently not supported for this API protocol type. This is because the API may only be configured with proxy integration at this time.', got 'Currently, Route responses are not permitted for APIs with a protocol type of HTTP'.
- CreateRoute(ApiKeyRequired=true) on an HTTP API expected the message naming 'ApiKeyRequired is not currently supported for HTTP APIs' plus the remedy 'Please set ApiKeyRequired to false for route', got 'Currently, ApiKeyRequired is not permitted for APIs with a protocol type of HTTP'.
- ReimportApi into a WEBSOCKET API expected ('BadRequestException', 'Currently import is only supported for HTTP apis'), got ('BadRequestException', 'Currently, Body is not permitted for APIs with a protocol type of WEBSOCKET').

Cause 2: UpdateApi(ApiId=<quick-created http api>, Target="") expected ('BadRequestException', 'This API was created via quick create. The target cannot be removed.'), got ('BadRequestException', 'Target only supports HTTP Proxy or Lambda Proxy').

Cause 3: after CreateApi(Target='https://<host>/items') succeeded, UpdateApi(ApiId=<api>, Target='<host>/items') must answer 200 and leave GetIntegrations at [('HTTP_PROXY', 'https://<host>/items')]; the emulator raised botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the UpdateApi operation: Target only supports HTTP Proxy or Lambda Proxy.

Cause 4: UpdateApi(ApiId=<websocket api>, Target='https://<host>/beta') must answer 200 with ProtocolType WEBSOCKET and leave GetIntegrations/GetRoutes empty; the emulator raised botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the UpdateApi operation: Target and CredentialsArn are part of quick create, and this API has no quick create integration to update.

## Steps to Reproduce
1. CreateApi(ProtocolType='HTTP'); CreateIntegration(IntegrationType='HTTP_PROXY'); CreateIntegrationResponse(IntegrationResponseKey='$default') -> observe the refusal message. Repeat for CreateRouteResponse (with and without ModelSelectionExpression) and for CreateRoute(ApiKeyRequired=True) on the same HTTP API, and for ImportApi/ReimportApi with an OpenAPI body against a WEBSOCKET API.
2. CreateApi(ProtocolType='HTTP', Target='https://example.com/one'); UpdateApi(Target='') -> observe the message.
3. CreateApi(ProtocolType='HTTP', Target='https://<host>/items'); UpdateApi(Target='<host>/items') (same value without the scheme) -> AWS answers 200 and keeps the stored URI; the emulator refuses.
4. CreateApi(ProtocolType='WEBSOCKET', RouteSelectionExpression='$request.body.op'); UpdateApi(ApiId=<that api>, Target='https://<host>/beta') -> AWS answers 200 and creates nothing; the emulator refuses.
