Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-http-api-route-api-key-required-and-integration-response-refused
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-http-api-route-api-key-required-and-integration-response-refused apigatewayv2-http-stage-variable-hyphen-name-refused-space-in-value-stored update-product-page-applies-and-refuses-unknown-page-or-product
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|CreateRoute|4xx->4xx|$.message
Issue-Key: apigateway|CreateIntegrationResponse|4xx->4xx|$.message
Issue-Key: apigateway|UpdateProductPage|4xx->4xx|$.message
Issue-Related: 20261216T192029Z-apigateway-stage-authorizer-route-and-domain-create-validation.md
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# apigateway refusal messages diverge from AWS wording on four control-plane operations (4 causes)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRoute

## Description
Four refusals carry the right HTTP status but an emulator-authored message instead of AWS's. The message is part of the contract, so each is a defect. (Related but distinct: the open issue 20261209T133528Z-apigateway-control-plane-10-causes-clientcertificateid-refuses-every.md covers four REST-API refusal-message divergences; none of the four below is among them, and the open issue carries no replay key for them.)

Cause 1 of 4: CreateRoute refusing ApiKeyRequired on an HTTP API.
AWS: 400 BadRequestException with message 'ApiKeyRequired is not currently supported for HTTP APIs. Please set ApiKeyRequired to false for route null' — fixed text 'ApiKeyRequired is not currently supported for HTTP APIs. Please set ApiKeyRequired to false for route ' followed by the route identifier, which on a create (no route id yet) AWS renders as 'null'. (Smithy: CreateRoute.ApiKeyRequired is modeled for both protocols; the HTTP-protocol restriction is recorded behavior, error BadRequestException @httpError 400.)
Emulator: 400 with message 'Currently, ApiKeyRequired is not permitted for APIs with a protocol type of HTTP'.
Why: clients and test suites that match on the documented sentence, or that parse the trailing route identifier, do not recognise the refusal.
Fix: CreateRoute's validation message for the HTTP protocol type.
Traces: apigatewayv2-http-api-route-api-key-required-and-integration-response-refused#task#3.

Cause 2 of 4: CreateIntegrationResponse refusing an integration response on an HTTP API.
AWS: 400 BadRequestException with message 'IntegrationResponses are currently not supported for this API protocol type. This is because the API may only be configured with proxy integration at this time.' (fixed text in full; no variable part).
Emulator: 400 with message 'Currently, Integration responses are not permitted for APIs with a protocol type of HTTP'.
Fix: CreateIntegrationResponse's protocol-type validation message.
Traces: apigatewayv2-http-api-route-api-key-required-and-integration-response-refused#task#5.

Cause 3 of 4: CreateStage refusing an invalid stage variable name.
AWS: 400 BadRequestException with message 'Invalid stage variable name: backend-host.  Please use names with only word characters.' — fixed text 'Invalid stage variable name: ' + the offending name from the request + '.  Please use names with only word characters.' (note the two spaces before 'Please').
Emulator: 400 with message "Invalid value for StageVariables: variable names can have alphanumeric and underscore characters, got 'backend-host'."
Why: the emulator names the member rather than the AWS rule, and quotes the value differently, so message-matching clients miss it.
Fix: CreateStage's stageVariables name validation message.
Traces: apigatewayv2-http-stage-variable-hyphen-name-refused-space-in-value-stored#task#4.

Cause 4 of 4: UpdateProductPage refusing an unknown product.
AWS: 404 with message 'Product not found in account 000000000000 with id nosuchproduct0001' — fixed text 'Product not found in account ' + the caller's account id + ' with id ' + the product id from the request. The missing resource named is the PRODUCT, not the page.
Emulator: 404 with message 'ProductPage not found'.
Why: the caller cannot tell which of the two identifiers was wrong, and the account id AWS reports is absent.
Fix: UpdateProductPage's lookup order and its not-found message (resolve and report the product before the page).
Traces: update-product-page-applies-and-refuses-unknown-page-or-product#task#6.

## Evidence
Cause 1: status 400 on both sides; $.message expected 'ApiKeyRequired is not currently supported for HTTP APIs. Please set ApiKeyRequired to false for route null', got 'Currently, ApiKeyRequired is not permitted for APIs with a protocol type of HTTP'.
Cause 2: status 400 on both sides; $.message expected 'IntegrationResponses are currently not supported for this API protocol type. This is because the API may only be configured with proxy integration at this time.', got 'Currently, Integration responses are not permitted for APIs with a protocol type of HTTP'.
Cause 3: status 400 on both sides; $.message expected 'Invalid stage variable name: backend-host.  Please use names with only word characters.', got "Invalid value for StageVariables: variable names can have alphanumeric and underscore characters, got 'backend-host'."
Cause 4: status 404 on both sides; $.message expected 'Product not found in account 000000000000 with id nosuchproduct0001', got 'ProductPage not found'.

## Steps to Reproduce
1. Replay apigatewayv2-http-api-route-api-key-required-and-integration-response-refused task#3 (CreateRoute with apiKeyRequired true on an HTTP API) and task#5 (CreateIntegrationResponse on an HTTP API) and compare $.message.
2. Replay apigatewayv2-http-stage-variable-hyphen-name-refused-space-in-value-stored task#4 (CreateStage with stage variable name 'backend-host') and compare $.message.
3. Replay update-product-page-applies-and-refuses-unknown-page-or-product task#6 (UpdateProductPage naming a product id that does not exist) and compare $.message.
