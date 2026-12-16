Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals
Issue-Key: apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals|run#29|AssertionError|assert latency.isdigit(), f"the {label} line's integrationLatency is {latency!r}"
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 954c0148d8240d9885f2f4936934670c803fcd2c

# apigateway__lambda__logs: the access log's $context.integrationLatency is '-' even for a request whose integration ran, so no access-log line ever reports an integration latency

> _Note: this issue was identified against the code base at commit `954c0148d8240d9885f2f4936934670c803fcd2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke (execute-api data plane, access logging)

## Description
This issue carries 1 net-new root cause for the apigateway__lambda__logs group, grounded in 1 failing behavioral check the replay report marked neither ALREADY FILED nor OWNED, so no open issue carries its replay key. Open issues 20261029T180026Z-apigateway-dynamodb-lambda-logs-4-of-the-9-causes-remain-open.md (access-log destination ARN validation and the log-group resource policy) and 20261107T191316Z-apigateway-lambda-logs-the-lambda-authorizer-deny-check.md (a check that never completes) concern other observations on the same surface and do not cover the value of $context.integrationLatency.

Cause 1 of 1: $context.integrationLatency resolves to the not-applicable placeholder '-' in every access-log line, including lines for requests the gateway actually dispatched to an integration.

AWS: not in the Smithy model — Stage/AccessLogSettings only models the format string (com.amazonaws.apigateway#AccessLogSettings$format: 'A single line format of the access logs of data, as specified by selected $context variables. The format must include at least $context.requestId'), so the value of a $context variable is recorded behavior only (reference: https://docs.aws.amazon.com/apigateway/latest/developerguide/api-gateway-mapping-template-reference.html, where $context.integrationLatency is documented as the integration latency in ms). Recorded behavior: a request the gateway dispatched to an integration logs integrationLatency as a decimal integer count of milliseconds — the number is a per-run measurement, the requirement is that the field is an integer string rather than the placeholder; a request refused before any integration runs (403 MISSING_AUTHENTICATION_TOKEN on an unmatched path, 429 THROTTLED by a method throttle, 500 AUTHORIZER_FAILURE when the authorizer function errors) logs '-'. In the recording the MOCK-integration request (200, body {"served": true}) and the AWS_PROXY request whose function returned a non-string body (502 DEFAULT_5XX) both carry an integer.

Emulator: the stage writes the configured JSON line and every other asserted field on it matches (the five answers 200/403/429/500/502 with their x-amzn-ErrorType headers and bodies, and $context.responseLength equal to the served body's byte length, all compared before this assertion), but $context.integrationLatency is the string '-' for the request served 200 by its MOCK integration, i.e. for a request whose integration demonstrably ran. The check stops there, so the remaining per-line field comparison (resource/status/type/message/authorizerError/waf, and the AWS_PROXY line's own integrationLatency) was never graded; the defect observed is that the variable is never bound to a measured latency.

Why: integrationLatency is how a client separates gateway-side refusals from backend slowness — dashboards, log-based latency SLOs and alarms built on the documented access-log format read it as a number. Against the emulator every line reports '-', so a parser that casts the field to an int fails, and a p99-integration-latency panel or alarm built on real access logs silently produces no data instead of an error, which makes the emulator unusable for validating access-log pipelines. It also erases the distinction the placeholder is reserved for: a line for a request that never reached an integration becomes indistinguishable from one that did.

Fix: the execute-api data plane's access-log context binding (the $context variable resolver used when rendering AccessLogSettings.format) — measure the elapsed time of the integration dispatch and bind $context.integrationLatency to that millisecond count whenever an integration was invoked (MOCK integrations included), keeping '-' only for requests terminated before dispatch.

Traces: apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals (mismatch).

## Evidence
Check apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals [mismatch]:

  File "check_apigateway__lambda__logs_access_log_error_context_fields_on_gateway_refusals.py", line 293, in run
    assert latency.isdigit(), f"the {label} line's integrationLatency is {latency!r}"
  AssertionError: the open line's integrationLatency is '-'

Stage access-log format under test (one line, JSON): {"rid":"$context.requestId","resource":"$context.resourcePath","status":"$context.status","type":"$context.error.responseType","message":"$context.error.message","authorizerError":"$context.authorizer.error","integrationLatency":"$context.integrationLatency","length":"$context.responseLength","waf":"$context.wafResponseCode"}.

Expected (AWS): for the 'open' request — GET /open on a method with authorizationType NONE over a MOCK integration, answered 200 with body {"served": true} — the access-log line's integrationLatency is a decimal integer string of milliseconds (the number itself is per-run and is not part of the requirement). Same for the 'malformed' request (GET /broken, AWS_PROXY to a function returning a non-string body, answered 502 with x-amzn-ErrorType InternalServerErrorException). The placeholder '-' is expected only on the lines for requests refused before any integration ran: 403 MISSING_AUTHENTICATION_TOKEN (/nope), 429 THROTTLED (/limited, rateLimit and burstLimit patched to 0) and 500 AUTHORIZER_FAILURE (/guarded, TOKEN authorizer function raising).

Actual (emulator): the 'open' line's integrationLatency is the string '-'. All earlier assertions on the same five requests passed: the answers were exactly (200, None, '{"served": true}'), (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}'), (429, 'TooManyRequestsException', '{"message":"Too Many Requests"}'), (500, 'AuthorizerConfigurationException', '{"message":null}'), (502, 'InternalServerErrorException', '{"message": "Internal server error"}'), and every line's $context.responseLength matched the served body's byte length. The run ended at the integrationLatency assertion, so the remaining line fields and the 'malformed' line's latency are ungraded.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite(); the check in trace_ids reproduces this deterministically.
2. Create an IAM role trusted by apigateway.amazonaws.com with logs:* on '*' and set it as the account-level cloudwatchRoleArn (UpdateAccount), and create a CloudWatch Logs log group for the access logs.
3. Create a Lambda function that raises when event['type'] == 'TOKEN' and otherwise returns {"statusCode": 200, "body": {"not": "a string"}}; grant apigateway.amazonaws.com lambda:InvokeFunction for the API.
4. CreateRestApi(endpointConfiguration={types:[REGIONAL]}); CreateAuthorizer(type='TOKEN', authorizerUri=<that function>, identitySource='method.request.header.Authorization', authorizerResultTtlInSeconds=0); create resources /open, /limited, /guarded (authorizationType CUSTOM with the authorizer) each with a MOCK integration returning 200 {"served": true}, and /broken with an AWS_PROXY integration to the function; CreateDeployment + CreateStage(stageName='logged').
5. UpdateStage patching /accessLogSettings/destinationArn to the log group ARN, /accessLogSettings/format to the one-line JSON format above, and /limited/GET/throttling/rateLimit and burstLimit to 0.
6. GET {invoke_url}/open until access logging is flowing, then GET /open, /nope, /limited, /guarded (Authorization: token) and /broken, keeping each response's x-amzn-RequestId.
7. Read each request's access-log line from the log group. ASSERT the /open line's integrationLatency is an integer string of milliseconds — observe '-'. The lines for /nope, /limited and /guarded are the only ones that may carry '-'.
