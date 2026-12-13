Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation
Issue-Key: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation|_stays_absent#22|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 0d95e0d5a13d0c0f973fb89b60d222926c05f3e3

# apigateway__lambda__logs: a REST stage with a TOKEN Lambda authorizer that denies never answers, so the deny-blocks-backend-invocation sequence never completes

> _Note: this issue was identified against the code base at commit `0d95e0d5a13d0c0f973fb89b60d222926c05f3e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestInvokeAuthorizer

## Description
Cause 1 of 1: a request to a deployed REST stage whose TOKEN Lambda authorizer returns a Deny policy never produces an answer, so the sequence that asserts the backend was not invoked never completes.
AWS: recorded behavior only (the authorizer decision is not a Smithy shape). A REST method guarded by a TOKEN Lambda authorizer that returns a policy denying the method ARN is refused by API Gateway with HTTP 403 and error code `AccessDeniedException` (body `{"Message":"User is not authorized to access this resource with an explicit deny"}` — fixed text; the surrounding request id and the method ARN in the authorizer input come from the request), the backend integration is never invoked, and the access log records the refusal. Recorded behavior: the whole sequence completes well inside the check's budget.
Emulator: the check reaches its ceiling with no answer — `Check timed out after 60.0s`. Hypothesis: the deployed stage never answers at all once a TOKEN Lambda authorizer is attached (either the authorizer invoke or the gateway's handling of its Deny policy does not return), so neither the 403 nor the backend-not-invoked observation is ever produced.
Why: a client cannot use Lambda authorizers at all on a REST stage — an authorized request and a denied request alike hang instead of getting an answer, and no deny is ever logged.
Fix: the REST front door's Lambda (TOKEN) authorizer invocation and its handling of the returned policy document, plus the refusal serializer that must emit 403/AccessDeniedException.
Traces: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation.

## Evidence
Expected: HTTP 403 with error code `AccessDeniedException` and message `User is not authorized to access this resource with an explicit deny`, with the backend function's invocation count unchanged and the refusal present in the stage access log. Actual: `Error: Check timed out after 60.0s` — no response was produced for the guarded request.

## Steps to Reproduce
1. Create a REST API with a TOKEN Lambda authorizer whose handler returns a policy with Effect: Deny for the method ARN, and a backend Lambda proxy integration on the method.
2. Deploy the API to a stage with access logging to a CloudWatch log group.
3. GET the method with the authorization token header -> the request never receives an answer (expected 403 AccessDeniedException with no backend invocation).
