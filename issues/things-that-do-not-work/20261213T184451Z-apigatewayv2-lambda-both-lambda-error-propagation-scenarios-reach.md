Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__lambda.xsvc-apigatewayv2-3-http-api-lambda-handler-raises-rejected-500 apigatewayv2__lambda.xsvc-apigatewayv2-3-http-api-malformed-proxy-response-rejected-500-not-502
Issue-Key: apigatewayv2__lambda.xsvc-apigatewayv2-3-http-api-lambda-handler-raises-rejected-500|_poll_http#11|Timeout|time.sleep(interval_s)
Issue-Key: apigatewayv2__lambda.xsvc-apigatewayv2-3-http-api-malformed-proxy-response-rejected-500-not-502|_poll_http#12|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 5f5b88748cc2de2378ec2f69dc8f95f87089086e

# apigatewayv2__lambda: both Lambda error-propagation scenarios reach no verdict — a raising handler and a malformed proxy response are each consumed by the whole 60 s budget (1 cause)

> _Note: this issue was identified against the code base at commit `5f5b88748cc2de2378ec2f69dc8f95f87089086e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke (execute-api data plane, AWS_PROXY Lambda integration error propagation)

## Description
One net-new root cause (Cause 1 of 1), grounded in two failing checks. Neither is marked ALREADY FILED or OWNED by the replay report.

Cause 1 of 1 — the HTTP API AWS_PROXY data plane produces no response for these scenarios, so the Lambda error-propagation contract is never exercised: both checks spin to the 60 s cap, including on their positive-control route.
AWS: recorded behavior only for the scenario shape; the response contract itself is AWS's documented Lambda-proxy error behaviour and is what the checks assert. (a) A handler that raises surfaces to the HTTP client as exactly `500` with body `{"message":"Internal Server Error"}` and `content-type: application/json`, at PayloadFormatVersion 1.0 and 2.0 alike; the Lambda error document is withheld — none of the exception message, `RuntimeError`, `errorMessage` or `errorType` reaches the client, while a direct lambda.Invoke of the same function still reports FunctionError `Unhandled` with errorType/errorMessage. (b) A handler that returns a malformed proxy envelope (no `statusCode`, a non-string `body`, a non-integer `statusCode`, or a bare string instead of an object) is likewise answered `500` {"message":"Internal Server Error"}, not 502. In both checks the twin `/ok` route on the same function and integration answers `200` with the handler's body. The message `{"message":"Internal Server Error"}` is fixed text with no variable part; the marker value in the handler's body is a per-run value.
Emulator: each check is cut off with `Check timed out after 60.0s`. The first thing each does after creating the API is poll the healthy twin route (`GET <prefix>/ok`) until it answers 200 — that poll never accepts, so no status, body or header of either the healthy or the failing leg is ever observed and the 500-vs-502 contract and the no-leak requirement cannot be graded.
Why: a client gets no response at all where AWS returns a 200 from a working route and a sanitized 500 from a broken one. Error handling cannot be written or tested against the emulator, and because nothing is ever served there is also no evidence the Lambda error document (which carries the handler's exception message) would be withheld rather than leaked to the HTTP client.
Fix: the execute-api HTTP data plane's AWS_PROXY integration path — the component that binds an auto-deployed $default stage to the published invoke endpoint and serves routes, plus the Lambda-invocation result mapping that must turn a FunctionError or a malformed proxy envelope into 500 {"message":"Internal Server Error"} with content-type application/json.
Traces: apigatewayv2__lambda.xsvc-apigatewayv2-3-http-api-lambda-handler-raises-rejected-500, apigatewayv2__lambda.xsvc-apigatewayv2-3-http-api-malformed-proxy-response-rejected-500-not-502.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, 402/446 passed (90.1%). Service heading `### apigatewayv2__lambda`: 32/35 (91%), 3 failed; the third failure is reported OWNED by 20261212T104016Z-apigatewayv2-lambda-apigatewayv2-createintegration-refuses-an-out-of-range-responseparameters.md and is excluded here.

[mismatch] apigatewayv2__lambda.xsvc-apigatewayv2-3-http-api-lambda-handler-raises-rejected-500
  Error: Check timed out after 60.0s
[mismatch] apigatewayv2__lambda.xsvc-apigatewayv2-3-http-api-malformed-proxy-response-rejected-500-not-502
  Error: Check timed out after 60.0s

Both checks create one python3.12 function, an HTTP API with two AWS_PROXY integrations (PayloadFormatVersion 1.0 and 2.0), routes GET /v1/{ok,boom} and GET /v2/{ok,boom}, a $default stage with AutoDeploy=true and a lambda:InvokeFunction grant for apigateway.amazonaws.com, then poll `<invoke-url>/v1/ok` for a 200 before touching the failing route.
Expected (AWS): `/ok` -> 200 with the handler's body; `/boom` (raising) and the malformed-envelope routes -> 500, body exactly {"message":"Internal Server Error"}, content-type application/json, with no `errorMessage`, `errorType`, `RuntimeError` or handler secret in the body; a direct lambda.Invoke still reports FunctionError "Unhandled".
Actual (emulator): the poll on the healthy twin never accepts and the run is cut off at 60 s — no response is produced for either leg.

## Steps to Reproduce
1. Build and boot the emulator, then replay the two checks listed in trace_ids.

By hand:
1. Create a python3.12 Lambda whose handler raises RuntimeError when the request path ends in `/boom` and otherwise returns {"statusCode": 200, "body": "<marker>:<path>"}.
2. apigatewayv2.create_api(ProtocolType="HTTP"); create two AWS_PROXY integrations on that function with PayloadFormatVersion "1.0" and "2.0"; create routes GET /v1/ok, GET /v1/boom, GET /v2/ok, GET /v2/boom targeting them; create the $default stage with AutoDeploy=true; lambda.add_permission for apigateway.amazonaws.com on arn:aws:execute-api:<region>:<account>:<api-id>/*.
3. GET <invoke-url>/v1/ok.
   Expected: 200 with the handler's body. Actual: no response the poll accepts; the scenario never gets past this step.
4. GET <invoke-url>/v1/boom and /v2/boom.
   Expected: 500, body exactly {"message":"Internal Server Error"}, content-type application/json, nothing of the Lambda error document in the body.
5. Repeat with a handler that returns a malformed envelope (missing statusCode / dict body / non-integer statusCode / bare string).
   Expected: 500 {"message":"Internal Server Error"}, not 502.
