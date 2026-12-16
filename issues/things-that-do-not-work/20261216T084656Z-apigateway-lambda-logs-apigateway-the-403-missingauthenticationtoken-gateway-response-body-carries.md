Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals
Issue-Key: apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals|run#28|AssertionError|assert answers == want_answers, f"the stage answered {answers!r}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: ab832ac635e0fcd55220343420bef2c2759994be

# apigateway: the 403 MissingAuthenticationToken gateway response body carries a trailing newline AWS does not send

> _Note: this issue was identified against the code base at commit `ab832ac635e0fcd55220343420bef2c2759994be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
execute-api:Invoke (REST stage GET)

## Description
One net-new root cause. Cause count: 1 — it must be closed.

Cause 1 of 1: the body the execute-api front door serves for the MISSING_AUTHENTICATION_TOKEN gateway response ends with an extra "\n" byte.

AWS: a request to a deployed REST stage whose path matches no resource/method is refused by the gateway itself with HTTP 403, response header x-amzn-ErrorType: MissingAuthenticationTokenException and the body exactly `{"message":"Missing Authentication Token"}` — 41 bytes, no trailing newline and no whitespace around the JSON. The body is entirely fixed text for this gateway response type (MISSING_AUTHENTICATION_TOKEN); only the response's request id (header x-amzn-RequestId) is a per-run value, and it is not in the body. recorded behavior only for the byte-exact framing: the API Gateway Smithy model does not model the execute-api data plane, so the recorded refusal is the authority. The four sibling gateway responses the same check exercises all match the emulator byte for byte: 200 `{"served": true}`, 429 TooManyRequestsException `{"message":"Too Many Requests"}`, 500 AuthorizerConfigurationException `{"message":null}`, 502 InternalServerErrorException `{"message": "Internal server error"}` — so the divergence is isolated to this one response's trailing byte.

Emulator: answers the same 403 and the same x-amzn-ErrorType, but the body is `{"message":"Missing Authentication Token"}\n` (42 bytes) — one trailing LF past the closing brace.

Why: a client that compares the refusal body against the documented gateway-response payload (API Gateway lets callers customise and assert on these templates, and SDK/test harnesses hash or equality-check the body) sees a payload that is not AWS's. The extra byte also changes the byte count the stage reports: $context.responseLength in the access log is one greater than AWS logs for the identical refusal, so log-based size accounting and any assertion on the 41-byte length is wrong.

Fix: the gateway-response serializer in the execute-api front door for the MISSING_AUTHENTICATION_TOKEN response type — emit the template body with no trailing newline (the other gateway response types in the same path are already correct), and let $context.responseLength be derived from that body.

Related but NOT covering this cause: open issue 20261212T214353Z-apigateway-lambda-logs-the-access-log-s-context.md covers the access-log $context.integrationLatency field on the same check; the assertion that fails here is the earlier response-body comparison, and closing the integrationLatency cause does not change the refusal body. Open issue 20261213T014831Z-apigateway-lambda-logs-a-rest-stage-with-a.md covers a TOKEN-authorizer deny path that never answers, a different scenario.

Traces: behavioral check apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals.

## Evidence
Failing behavioral check apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals (verdict: mismatch).

Assertion from the replay:
  File "check_apigateway__lambda__logs_access_log_error_context_fields_on_gateway_refusals.py", line 289, in run
    assert answers == want_answers, f"the stage answered {answers!r}"
  AssertionError: the stage answered {'open': (200, None, '{"served": true}'), 'missing': (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}\n'), 'throttled': (429, 'TooManyRequestsException', '{"message":"Too Many Requests"}'), 'authorizer': (500, 'AuthorizerConfigurationException', '{"message":null}'), 'malformed': (502, 'InternalServerErrorException', '{"message": "Internal server error"}')}

Expected (AWS), for the 'missing' leg: (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}').
Actual (emulator): (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}\n').

Every other key in the mapping is identical to AWS, so status, error type and all other gateway-response bodies are correct; the sole difference is the trailing LF on the MISSING_AUTHENTICATION_TOKEN body. The generated API id, stage host and request ids are per-run values and are not part of the requirement.

## Steps to Reproduce
1. CreateRestApi; add a MOCK-integrated resource /open returning 200 '{"served": true}'; CreateDeployment to a stage named 'logged'.
2. GET https://<api>.execute-api.<region>.amazonaws.com/logged/nope — a path that matches no resource.
   Expect: HTTP 403, header x-amzn-ErrorType: MissingAuthenticationTokenException, body exactly the 41 bytes {"message":"Missing Authentication Token"} with no trailing newline.
   Observed: the same status and header, body {"message":"Missing Authentication Token"}\n (42 bytes).
3. Compare len(body) == 41 and body[-1] != '\n'.

Replay: behavioral check apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals.
