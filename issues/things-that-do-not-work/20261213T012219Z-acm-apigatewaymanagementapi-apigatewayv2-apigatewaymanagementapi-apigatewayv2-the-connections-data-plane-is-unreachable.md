Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigatewaymanagementapi__apigatewayv2__lambda__route53.websocket-post-to-closed-connection-rejected-gone acm__apigatewaymanagementapi__apigatewayv2__lambda__route53.websocket-post-to-connection-via-custom-domain
Issue-Key: acm__apigatewaymanagementapi__apigatewayv2__lambda__route53.websocket-post-to-closed-connection-rejected-gone|_open_patiently#6|Timeout|time.sleep(backoff)
Issue-Key: acm__apigatewaymanagementapi__apigatewayv2__lambda__route53.websocket-post-to-connection-via-custom-domain|_open_patiently#6|Timeout|time.sleep(backoff)
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.apigatewaymanagementapi#ApiGatewayManagementApi com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.lambda#AWSGirApiService com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: f070005719b7e2e65ce9dda227a0e495a7ab0dd6

# apigatewaymanagementapi/apigatewayv2: the @connections data plane is unreachable — a deployed WEBSOCKET stage never completes the RFC 6455 upgrade, so neither the 200 delivery to an open connection nor the 410 GoneException for a closed one is ever served (1 cause)

> _Note: this issue was identified against the code base at commit `f070005719b7e2e65ce9dda227a0e495a7ab0dd6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PostToConnection

## Description
Cause 1 of 1: a WebSocket client can never establish a connection against a deployed apigatewayv2 WEBSOCKET stage, so every ApiGatewayManagementApi @connections behaviour that is defined in terms of a live connection id is unobservable. Both failing checks hang in their upgrade-retry loop until the harness's 60 s cap and reach none of their assertions. Failing check ids: acm__apigatewaymanagementapi__apigatewayv2__lambda__route53.websocket-post-to-closed-connection-rejected-gone, acm__apigatewaymanagementapi__apigatewayv2__lambda__route53.websocket-post-to-connection-via-custom-domain.

AWS: a deployed WEBSOCKET stage answers an RFC 6455 handshake on wss://<api-id>.execute-api.<region>.amazonaws.com/<stage> (and on a custom domain mapped to that stage with an empty ApiMappingKey) with HTTP 101 Switching Protocols, runs the $connect route's integration, and assigns the socket a connectionId that the backend sees in event.requestContext.connectionId. A SigV4-signed (service name execute-api) POST to /@connections/{ConnectionId} on the stage's management endpoint is then, per the Smithy model for com.amazonaws.apigatewaymanagementapi#PostToConnection, 'POST /@connections/{ConnectionId}' with http code 200, Data bound as @httpPayload (blob, @length 0..131072) — it answers HTTP 200 with an empty body and the payload arrives on the socket as a text frame. Once that socket has closed, the same POST is answered with the modelled GoneException, httpError 410, with an empty body and the error type carried in the x-amzn-ErrorType response header as 'GoneException'. The 410/GoneException and 200/empty-body pairing is the requirement; the connection id itself is a per-run value.

Emulator: the handshake never completes. Both checks call a helper that retries the wss upgrade with backoff and asserts only after it succeeds, with budgets of 120 s and 1800 s; neither ever gets a socket, so each check is killed by the harness at its 60 s cap with 'Check timed out after 60.0s' and never reaches _whoami(), the signed POST, the frame assertion, or the post-close refusal. Nothing downstream of the upgrade is exercised: no connectionId is minted, so PostToConnection can be neither delivered (200) nor refused (410).

Why: a client that uses API Gateway WebSocket APIs cannot do anything at all. Server-initiated push (the whole point of @connections) never works, and the GoneException contract clients rely on to garbage-collect dead connection ids never fires — code that treats 'not 410' as 'still connected' will retain closed connections forever, while code that waits for a 101 upgrade hangs. A custom domain mapped to a WebSocket stage with an empty key is likewise dead.

Fix: the execute-api front door's WebSocket seam — the request path that must detect an Upgrade: websocket request on a deployed apigatewayv2 WEBSOCKET stage (and on a custom domain mapping to it), answer 101, and hand the upgraded connection to the apigatewayv2 service so it can run $connect/$default and register the connection id; plus the apigatewaymanagementapi PostToConnection handler and its connection-registry state, which must answer 200 with an empty body for a registered open connection and GoneException/410 for a closed or unknown one.

Related already-open issues describe the same unserved upgrade from other checks but do not carry these two checks' replay keys: 20261023T223918Z-apigatewaymanagementapi-is-untestable-end-to-end-the-websocket.md, 20261104T160000Z-apigatewayv2-websocket-execute-api-upgrade-remains-unservable.md, 20261110T200558Z-apigatewayv2-lambda-logs-2-net-new-causes-a.md.

Traces: the two failing check ids listed above.

## Evidence
Expected (AWS):
- wss upgrade to the deployed WEBSOCKET stage URL (and to the mapped custom domain) -> HTTP 101 Switching Protocols, $connect integration invoked, socket assigned a connectionId.
- SigV4-signed POST <stage-path>/@connections/<urlencoded connectionId> while the socket is open -> HTTP 200, empty body, no x-amzn-ErrorType header; the request body arrives on the socket as a text frame with the same bytes (checks post 'still-open' and 'via-domain').
- The same POST after the socket closed -> HTTP 410, x-amzn-ErrorType: GoneException, empty body (the check's expected tuple is (410, 'GoneException', '')).

Actual (emulator):
- acm__apigatewaymanagementapi__apigatewayv2__lambda__route53.websocket-post-to-closed-connection-rejected-gone: 'Error: Check timed out after 60.0s'. The check blocks in _open_patiently(ctx, host, host, stage.path, 120), which retries _open() with exponential backoff and only asserts after an upgrade succeeds; no upgrade ever succeeds, so the 200-delivery assertion and the (410, 'GoneException', '') assertion are never evaluated.
- acm__apigatewaymanagementapi__apigatewayv2__lambda__route53.websocket-post-to-connection-via-custom-domain: 'Error: Check timed out after 60.0s'. It blocks on the same helper against the stage's own endpoint ('the stage's own endpoint answered no connection id' leg) before it ever reaches the ACM certificate, CreateDomainName/CreateApiMapping, the AVAILABLE wait or the twin PostToConnection via the stage management endpoint.

Model grounding: smithy_query(operation='PostToConnection') on services/service-com-amazonaws-apigatewaymanagementapi-apigatewaymanagementapi/smithy-model/com-amazonaws-apigatewaymanagementapi-apigatewaymanagementapi.json reports http {method: POST, uri: /@connections/{ConnectionId}, code: 200}, Data httpPayload blob length 0..131072, and errors GoneException (410), ForbiddenException (403), PayloadTooLargeException (413), LimitExceededException (429).

## Steps to Reproduce
1. Create a Lambda function whose handler returns {'statusCode': 200} for routeKey '$connect' and {'statusCode': 200, 'body': json.dumps({'id': event['requestContext']['connectionId']})} otherwise.
2. Create an apigatewayv2 API with ProtocolType=WEBSOCKET and RouteSelectionExpression '$request.body.action', add the $connect and $default routes with AWS_PROXY integrations to that function, grant lambda:InvokeFunction to apigateway, and create/deploy a stage named 'live'.
3. Open a WebSocket to wss://<stage host><stage path> (TLS, SNI and Host set to the stage host). Expected: HTTP 101 Switching Protocols. Observed: the upgrade never completes, so a retry loop with a 120 s budget never returns a socket.
4. (Blocked by 3) Send {"action":"whoami"} on the socket and read the connection id from the reply frame.
5. (Blocked by 3) Send a SigV4-signed (execute-api) POST to <stage path>/@connections/<connectionId> with body 'still-open'. Expected HTTP 200, empty body, and the bytes 'still-open' delivered on the socket.
6. (Blocked by 3) Close the socket and repeat the POST. Expected HTTP 410 with x-amzn-ErrorType: GoneException and an empty body.
7. (Blocked by 3) Repeat 3-5 through an apigatewayv2 custom domain (REGIONAL, TLS_1_2, ACM certificate) with an ApiMapping to stage 'live' and ApiMappingKey '', once GetDomainName reports DomainNameStatus AVAILABLE, posting 'via-domain'; then post 'via-stage' through an apigatewaymanagementapi client pointed at the stage's management endpoint and expect it on the same socket.
