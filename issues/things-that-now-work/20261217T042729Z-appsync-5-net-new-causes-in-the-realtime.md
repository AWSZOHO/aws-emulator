Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync.event-ws-subscribe-id-over-128-characters-rejected appsync.event-ws-subscribe-id-past-128-characters-rejected appsync.event-ws-client-normal-close-answered-with-close-1000 appsync.event-ws-client-close-reserved-code-1005-rejected appsync.graphql-realtime-duplicate-start-id-rejected appsync.graphql-realtime-start-with-mutation-document-rejected appsync.event-on-publish-handler-unknown-event-id-rejected
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync.event-ws-subscribe-id-over-128-characters-rejected|run#19|AssertionError|assert refused == {"type": "error", "errors": [{
Issue-Key: appsync.event-ws-subscribe-id-past-128-characters-rejected|run#17|AssertionError|assert refusal == expected, (
Issue-Key: appsync.event-ws-client-normal-close-answered-with-close-1000|_frames_until_close#13|WebSocketConnectionClosedException|frame = ws.recv_frame()
Issue-Key: appsync.event-ws-client-close-reserved-code-1005-rejected|_close_answer#13|WebSocketConnectionClosedException|frame = ws.recv_frame()
Issue-Key: appsync.graphql-realtime-duplicate-start-id-rejected|run#14|AssertionError|assert second == refusal, f"the repeated start was answered {second!r}, expected {refusal!r}"
Issue-Key: appsync.graphql-realtime-start-with-mutation-document-rejected|run#21|AssertionError|assert refused == expected, f"the mutation start was answered {refused!r}, expected {expected!r}"
Issue-Key: appsync.event-on-publish-handler-unknown-event-id-rejected|run#21|AssertionError|assert (status, refusal) == (
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Commit: a002c20ab9e7f9ca380a32e0484493f0b42f3be8

# appsync: 5 net-new causes in the realtime channel — oversized subscribe ids accepted, client Close frames answered by dropping the socket, wrong error types for duplicate/mutation starts, and an onPublish handler returning an unknown event id reported as success

> _Note: this issue was identified against the code base at commit `a002c20ab9e7f9ca380a32e0484493f0b42f3be8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubscribeWebSocket

## Description
Five independent divergences on the AppSync realtime (WebSocket) data plane and the Event API publish path. Each cause is numbered; a fixer must close all five.

Cause 1 of 5: an Event API subscribe whose id exceeds 128 characters is accepted.
AWS: recorded behavior only (the realtime protocol is not in the Smithy model; reference: Event API WebSocket protocol). A subscribe frame whose `id` is 129 characters is refused on the socket with exactly {"type":"error","errors":[{"errorType":"UnsupportedOperation","message":"Operation not supported through the realtime channel"}]} — fixed text, no variable parts — while an id at the 128-character limit is accepted with subscribe_success.
Emulator: answers the 129-character id with {"type":"subscribe_success","id":<the oversized id>}, i.e. no length boundary is enforced.
Why: a client relying on the boundary gets a subscription AWS refuses, and never receives the error frame its error handling is written against.
Fix: the Event API realtime channel's subscribe-frame validation.
Traces: appsync.event-ws-subscribe-id-over-128-characters-rejected, appsync.event-ws-subscribe-id-past-128-characters-rejected

Cause 2 of 5: a client Close frame is answered by dropping the connection instead of a Close frame.
AWS: recorded behavior only (RFC 6455 §7.4.1 + Event API WebSocket protocol). On an acknowledged realtime connection, a client Close with status 1000 is answered with the server's own Close 1000 and an empty reason, and no frames in between; a client Close carrying 1005 (a code RFC 6455 keeps off the wire) is answered with Close 1002 and the reason "invalid close code" (fixed text).
Emulator: no Close frame is sent at all — the next read raises WebSocketConnectionClosedException ("Connection to remote host was lost."), i.e. the socket is reset.
Why: a client performing a clean shutdown cannot distinguish a protocol refusal from a network failure, and never sees the 1002/"invalid close code" refusal for a reserved code.
Fix: the realtime endpoint's WebSocket close handling (its frame handler).
Traces: appsync.event-ws-client-normal-close-answered-with-close-1000, appsync.event-ws-client-close-reserved-code-1005-rejected

Cause 3 of 5: a repeated GraphQL realtime `start` id is refused with the wrong error type and message.
AWS: the second start carrying an id already in use on the connection is answered {"type":"error","id":<the id>,"payload":{"errors":[{"errorType":"DuplicatedOperationError","message":"Duplicated operation with id <id>"}]}} — fixed text "Duplicated operation with id " plus the id taken from the request, and no errorCode member.
Emulator: answers errorType "BadRequestException" with errorCode 400 and the message "This connection already holds a subscription under that id."
Why: a client branching on DuplicatedOperationError (and on the absence of errorCode) mis-handles the frame.
Fix: the GraphQL realtime channel's start-frame error serializer.
Traces: appsync.graphql-realtime-duplicate-start-id-rejected

Cause 4 of 5: a GraphQL realtime `start` carrying a mutation document is refused with the wrong error type and message.
AWS: answers {"type":"error","id":<the id>,"payload":{"errors":[{"errorType":"UnsupportedOperation","message":"mutation not supported through the realtime channel"}]}} (fixed text; the id comes from the request) and sends no further frames.
Emulator: answers errorType "BadRequestException", errorCode 400, message "A start must carry a GraphQL subscription document in payload.data."
Why: the emulator reports a malformed request where AWS reports an unsupported operation, so a client cannot tell a bad frame from an operation the channel refuses.
Fix: the GraphQL realtime channel's document-kind check and its error serializer.
Traces: appsync.graphql-realtime-start-with-mutation-document-rejected

Cause 5 of 5: an onPublish handler returning an unknown event id is reported as a successful publish.
AWS: an HTTP publish to a channel namespace whose onPublish handler returns an event id that was not in the request is refused with HTTP 502 and body {"errors":[{"errorType":"DependencyFailedException","message":"Unable to process request"}]} (fixed text), with no `successful` and no `failed` member, and nothing is delivered to subscribers.
Emulator: answers HTTP 200 with {"failed": [], "successful": [{identifier, index}, …]} for every event in the batch.
Why: a client treats a handler bug as a delivered publish; the 502 that tells it the handler broke the contract never arrives, and the events are reported delivered.
Fix: the Event API publish handler's validation of the onPublish handler's returned event ids.
Traces: appsync.event-on-publish-handler-unknown-event-id-rejected

## Evidence
appsync.event-ws-subscribe-id-over-128-characters-rejected / appsync.event-ws-subscribe-id-past-128-characters-rejected: "the 129-character id was answered {'type': 'subscribe_success', 'id': '…'}, expected {'type': 'error', 'errors': [{'errorType': 'UnsupportedOperation', 'message': 'Operation not supported through the realtime channel'}]}".
appsync.event-ws-client-normal-close-answered-with-close-1000 and appsync.event-ws-client-close-reserved-code-1005-rejected: both error with websocket._exceptions.WebSocketConnectionClosedException: Connection to remote host was lost.; expected (1000, '', []) and (1002, 'invalid close code', []).
appsync.graphql-realtime-duplicate-start-id-rejected: got {'id': '<id>', 'type': 'error', 'payload': {'errors': [{'errorType': 'BadRequestException', 'errorCode': 400, 'message': 'This connection already holds a subscription under that id.'}]}}, expected {'type': 'error', 'id': '<id>', 'payload': {'errors': [{'errorType': 'DuplicatedOperationError', 'message': 'Duplicated operation with id <id>'}]}}.
appsync.graphql-realtime-start-with-mutation-document-rejected: got errorType 'BadRequestException'/errorCode 400/'A start must carry a GraphQL subscription document in payload.data.', expected errorType 'UnsupportedOperation'/'mutation not supported through the realtime channel'.
appsync.event-on-publish-handler-unknown-event-id-rejected: "a handler returning an unknown event id answered 200 {'failed': [], 'successful': [{...},{...}]}"; expected 502 with [('DependencyFailedException', 'Unable to process request')] and no per-event arrays.

## Steps to Reproduce
1. CreateApi (Event API, API_KEY auth modes) + CreateApiKey; open the realtime socket at <REALTIME dns>/event/realtime and wait for connection_ack.
2. Send a subscribe frame whose id is 129 characters -> observe subscribe_success instead of the UnsupportedOperation error frame.
3. On an acked connection send a WebSocket Close 1000 -> observe no server Close frame, socket reset. Repeat with Close 1005 -> expect Close 1002 'invalid close code'.
4. On a GraphQL API realtime connection, send two `start` frames with the same id -> observe BadRequestException/400 instead of DuplicatedOperationError. Send a `start` whose payload.data is a mutation -> observe BadRequestException instead of UnsupportedOperation.
5. CreateChannelNamespace whose onPublish handler returns an event with an id not present in the request, then POST /event with two events -> observe HTTP 200 with `successful` entries instead of HTTP 502 DependencyFailedException.
