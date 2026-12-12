Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__lambda.lambda-proxy-response-mapping-removes-a-function-header-and-rewrites-the-status
Issue-Key: apigatewayv2__lambda.lambda-proxy-response-mapping-removes-a-function-header-and-rewrites-the-status|run#8|AssertionError|assert refused == ("BadRequestException", _BAD_KEY), (
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 99b65e94ad8b38e621a01dbf6c630db673c86240

# apigatewayv2: CreateIntegration refuses an out-of-range ResponseParameters status key with the wrong BadRequestException message

> _Note: this issue was identified against the code base at commit `99b65e94ad8b38e621a01dbf6c630db673c86240`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIntegration

## Description
REOPENS 20261209T095639Z-apigatewayv2-lambda-apigatewayv2-7-net-new-causes-parameter-mapping-ignored.md: its fix left the call refused. That (fixed) issue's Cause 2 reported that CreateIntegration ACCEPTED a ResponseParameters map keyed by a status code outside 200-599 (answered 201 and stored it). The call is now refused, and refusing it is right, but the refusal is rendered with an error message that is not the one AWS returns, so the same check still fails.

Cause 1 of 1: the BadRequestException message for an invalid ResponseParameters selection key does not match AWS's wording.

AWS: CreateIntegration models ResponseParameters (Smithy: apigatewayv2 CreateIntegration input member ResponseParameters, target shape ResponseParameters, a map keyed by a selection status code) and declares BadRequestException with httpError 400 (Smithy: CreateIntegration errors = BadRequestException(400), ConflictException(409), NotFoundException(404), TooManyRequestsException(429)). The model does not state the key grammar or the message text, so for the message this is recorded behavior only: the recording shows AWS refusing a key of 199 with HTTP 400, error code BadRequestException and message `Invalid mapping expression specified: Validation Result: warnings : [], errors : [Status Code <key> is not valid.]`. In that message the fixed text is `Invalid mapping expression specified: Validation Result: warnings : [], errors : [Status Code ` ... ` is not valid.]`; the only variable part is the offending ResponseParameters key taken from the request (199 in this run — a value, not part of the template).

Emulator: the same call is refused with error code BadRequestException (correct) but message `The selection key must be a valid HTTP status code within the range of 200-599.` — wholly different fixed text, and it never names the offending key from the request.

Why: a client that matches on the refusal text, or that surfaces it to a user/CI log to identify WHICH mapping key its template got wrong, gets neither AWS's wording nor the rejected key. Tooling that parses the `Validation Result: warnings : [...], errors : [...]` envelope API Gateway uses for mapping-expression validation sees no envelope at all, so an error AWS reports as a mapping-expression validation failure is unrecognisable.

Fix: the apigatewayv2 CreateIntegration/UpdateIntegration ResponseParameters validation — keep the 400/BadRequestException classification and emit AWS's mapping-expression validation message, interpolating the rejected selection key from the request.

Note: because the check stops at this first assertion, the rest of the check (response-parameter mapping actually removing a function header, rewriting 200 to 202 and appending a header on the mapped route, while an unmapped twin route keeps the function's answer) was never exercised in this run and is NOT part of this report.

Traces: apigatewayv2__lambda.lambda-proxy-response-mapping-removes-a-function-header-and-rewrites-the-status

## Evidence
Check apigatewayv2__lambda.lambda-proxy-response-mapping-removes-a-function-header-and-rewrites-the-status, assertion `assert refused == ("BadRequestException", _BAD_KEY)`:

Expected (AWS, recorded): ("BadRequestException", "Invalid mapping expression specified: Validation Result: warnings : [], errors : [Status Code 199 is not valid.]") with HTTP 400.
Actual (emulator): ("BadRequestException", "The selection key must be a valid HTTP status code within the range of 200-599.")

Failure text: `AssertionError: a response mapping keyed by status 199 answered ('BadRequestException', 'The selection key must be a valid HTTP status code within the range of 200-599.')`

Status code and error code agree; only the message's fixed text diverges, and the emulator's message omits the rejected key (199) that AWS interpolates from the request.

## Steps to Reproduce
1. CreateApi(Name=<any>, ProtocolType="HTTP").
2. Create a Lambda function and allow apigateway.amazonaws.com to invoke it (any AWS_PROXY target works).
3. Call CreateIntegration(ApiId=<api>, IntegrationType="AWS_PROXY", IntegrationUri=<fn arn>, PayloadFormatVersion="2.0", ResponseParameters={"199": {"overwrite:statuscode": "202"}}).
4. Observe the refusal: HTTP 400 / BadRequestException is correct, but the message is `The selection key must be a valid HTTP status code within the range of 200-599.` instead of AWS's `Invalid mapping expression specified: Validation Result: warnings : [], errors : [Status Code 199 is not valid.]`.
5. Re-run the check to confirm: it must then proceed past this assertion.
