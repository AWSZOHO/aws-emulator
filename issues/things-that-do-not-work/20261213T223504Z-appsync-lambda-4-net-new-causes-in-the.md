Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__lambda.appsync-update-graphql-api-lambda-auth-without-authorizer-config-rejected appsync__lambda.update-graphql-api-to-aws-lambda-without-authorizer-config-rejected appsync__lambda.lambda-authorizer-event-reflects-each-request-into-resolver-context appsync__lambda.lambda-authorizer-exception-answers-authorizer-failure-and-skips-resolver-rejected appsync__lambda.lambda-authorizer-running-past-ten-seconds-rejected
Issue-Key: appsync__lambda.appsync-update-graphql-api-lambda-auth-without-authorizer-config-rejected|run#40|AssertionError|assert admitted[1] == {"data": {"ping": None}, "errors": [{
Issue-Key: appsync__lambda.update-graphql-api-to-aws-lambda-without-authorizer-config-rejected|run#32|AssertionError|assert body == withheld, f"the admitted request must have probe withheld, got {body!r}"
Issue-Key: appsync__lambda.lambda-authorizer-event-reflects-each-request-into-resolver-context|run#35|AssertionError|assert seen == expected, (
Issue-Key: appsync__lambda.lambda-authorizer-exception-answers-authorizer-failure-and-skips-resolver-rejected|run#39|AssertionError|assert body == {"errors": [{"errorType": "AuthorizerFailureException",
Issue-Key: appsync__lambda.lambda-authorizer-running-past-ten-seconds-rejected|run#38|AssertionError|assert got == ("UnauthorizedException",
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 65ddd3b81b2316b1f6bcb0ff601bd45b69e46ae9

# appsync__lambda: 4 net-new causes in the AWS_LAMBDA authorization path — field errors omit data/errorInfo, the authorizer event carries no requestHeaders, and both the failure and timeout refusal messages are emulator-authored

> _Note: this issue was identified against the code base at commit `65ddd3b81b2316b1f6bcb0ff601bd45b69e46ae9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GraphQL endpoint (AWS_LAMBDA authorization) / UpdateGraphqlApi

## Description
Four distinct net-new defects in AppSync's AWS_LAMBDA authorization path, all reached through the GraphQL data plane of an API whose authenticationType is AWS_LAMBDA. They are independent and must all be closed. None is covered by the open AppSync issues (20261212T215807Z-appsync-lambda-a-batched-direct-lambda-resolver-whose.md and 20261213T071555Z-appsync-appsync-js-resolver-runtime-stringifies-undefined-as.md describe resolver-side defects, not the authorizer or the error envelope).

Cause 1 of 4: a field-level Unauthorized error object omits the `data` and `errorInfo` members.
AWS: recorded behavior only — the GraphQL data plane is not in the Smithy model. When a Lambda authorizer admits the request but withholds a field, AppSync answers HTTP 200 with `data` holding the field as null and one error object whose members are, in full: `path`, `data` (null), `errorType` ("Unauthorized"), `errorInfo` (null), `locations` (one entry: line, column, sourceName) and `message` ("Not Authorized to access <field> on type <Type>"). The fixed text is "Not Authorized to access " + " on type "; the variable parts are the field name and the parent type name taken from the request's selection set, and the line/column taken from the query text.
Emulator: answers the same status, errorType, message, path and locations, but the error object has only `path`, `errorType`, `message` and `locations` — the `data: null` and `errorInfo: null` members are absent, so the body is not equal to AWS's.
Why: a client that reads `errors[0].errorInfo` (the documented channel for resolver-supplied error detail) or `errors[0].data` gets a KeyError/undefined instead of an explicit null, and any client comparing the whole error envelope diverges.
Fix: the GraphQL error serializer for field-level errors in the AppSync data-plane handler — it must always emit `data` and `errorInfo` members, null when there is nothing to report.
Traces: appsync__lambda.appsync-update-graphql-api-lambda-auth-without-authorizer-config-rejected, appsync__lambda.update-graphql-api-to-aws-lambda-without-authorizer-config-rejected.

Cause 2 of 4: the Lambda authorizer invocation payload carries no `requestHeaders`.
AWS: recorded behavior only — AppSync invokes the authorizer function with an event holding `authorizationToken`, `requestContext` (apiId, accountId, operationName, queryString, variables) and `requestHeaders`, a map of the viewer request's headers (lower-cased names) including caller-supplied custom headers.
Emulator: every `requestContext` member the authorizer echoed matched, but `event["requestHeaders"]` was empty/absent, so the authorizer read `None` for the request's own `x-mirror-marker` header and the resolverContext it returned carried the string "None" for that key while all other keys matched.
Why: Lambda authorizers that key their decision or their resolverContext off a request header (API keys, tenant ids, tracing headers) cannot see them at all, so every such authorizer behaves as if the header were never sent.
Fix: the authorizer-invocation payload builder in the AppSync data-plane handler — populate `requestHeaders` from the inbound viewer request.
Traces: appsync__lambda.lambda-authorizer-event-reflects-each-request-into-resolver-context.

Cause 3 of 4: an authorizer that raises is reported with an emulator-authored generic message.
AWS: recorded behavior only — when the authorizer function raises, AppSync refuses the request with HTTP 500 and exactly one error object `{"errorType": "AuthorizerFailureException", "message": <the function's error message>}`. The fixed part is the errorType "AuthorizerFailureException"; the message's value comes from the failed invocation, not from AppSync.
Emulator: answers 500 with errorType "AuthorizerFailureException" but message "An internal AppSync error occurred. Try your request again." — a constant that discards the function's error message.
Why: the only diagnostic a caller (and the operator reading the response) has for a broken authorizer is the function's own error text; a fixed sentence makes every authorizer bug look identical and hides which function failed and why.
Fix: the authorizer-failure path of the AppSync data-plane handler — propagate the invocation's error message into the error object instead of substituting a constant.
Traces: appsync__lambda.lambda-authorizer-exception-answers-authorizer-failure-and-skips-resolver-rejected.

Cause 4 of 4: an authorizer that runs past the 10 s wait is refused with the wrong message.
AWS: recorded behavior only (documented at https://docs.aws.amazon.com/appsync/latest/devguide/security-authz.html) — AppSync stops waiting for a Lambda authorizer after 10 s and refuses the request with HTTP 401 and one error object `{"errorType": "UnauthorizedException", "message": "You are not authorized to make this call because the lambda invocation timed out."}`. That whole sentence is fixed text; it is distinct from the plain denial sentence "You are not authorized to make this call." used when the authorizer answers isAuthorized false.
Emulator: answers 401 and errorType UnauthorizedException, but with the plain denial message "You are not authorized to make this call.", so a timed-out authorizer is indistinguishable from a deliberate denial.
Why: operators and clients cannot tell a slow/hung authorizer from a refusal decision, which is the difference between a latency bug to fix and an intended deny.
Fix: the authorizer-timeout branch of the AppSync data-plane handler's authorization step — emit the timeout sentence for the 10 s lapse.
Traces: appsync__lambda.lambda-authorizer-running-past-ten-seconds-rejected.

## Evidence
Cause 1 — expected (check): {"data": {"ping": None}, "errors": [{"path": ["ping"], "data": None, "errorType": "Unauthorized", "errorInfo": None, "locations": [{"line": 1, "column": 9, "sourceName": None}], "message": "Not Authorized to access ping on type Query"}]}; emulator answered (200, {'data': {'ping': None}, 'errors': [{'path': ['ping'], 'errorType': 'Unauthorized', 'message': 'Not Authorized to access ping on type Query', 'locations': [{'line': 1, 'column': 9, 'sourceName': None}]}]}) — `data` and `errorInfo` missing. Same diff for field `probe`: AssertionError: the admitted request must have probe withheld, got {'data': {'probe': None}, 'errors': [{'path': ['probe'], 'errorType': 'Unauthorized', 'message': 'Not Authorized to access probe on type Query', 'locations': [...]}]}.

Cause 2 — AssertionError: the resolver's resolverContext for First should mirror that request's authorizer event; mismatched keys ['marker'], got {'token': 'tok-…', 'api': '…', 'account': '000000000000', 'operation': 'First', 'query': '…', 'variables': '{"label": "…"}', 'marker': 'None'}. The authorizer computes marker as str(event['requestHeaders']['x-mirror-marker'].lower()); every other key matched, so only requestHeaders was empty.

Cause 3 — expected errors == [{'errorType': 'AuthorizerFailureException', 'message': 'authorizer blew up on explode-<id>'}]; AssertionError: the refusal body was {'errors': [{'errorType': 'AuthorizerFailureException', 'message': 'An internal AppSync error occurred. Try your request again.'}]}.

Cause 4 — expected ('UnauthorizedException', 'You are not authorized to make this call because the lambda invocation timed out.'); AssertionError: the timed-out authorization was refused with ('UnauthorizedException', 'You are not authorized to make this call.').

## Steps to Reproduce
1. CreateGraphqlApi (or UpdateGraphqlApi) with authenticationType=AWS_LAMBDA and lambdaAuthorizerConfig.authorizerUri pointing at a python3.13 function; add the appsync.amazonaws.com InvokeFunction permission; create a schema with a single Query field and a resolver.
2. Cause 1: have the authorizer return {"isAuthorized": true} but deny the field (no resolver grant); POST the query and compare the whole error object — AWS includes data:null and errorInfo:null members, the emulator omits them.
3. Cause 2: have the authorizer echo {k.lower(): v for k,v in (event.get("requestHeaders") or {}).items()} into resolverContext and POST the query with a custom header (x-mirror-marker); read ctx.identity.resolverContext in the resolver — the header value is absent.
4. Cause 3: have the authorizer raise an exception with a distinctive message; POST the query — AWS answers 500 with that message under errorType AuthorizerFailureException.
5. Cause 4: have the authorizer sleep 20 s then return isAuthorized true; POST the query — AWS answers 401 with the "…because the lambda invocation timed out." message after 10 s.
