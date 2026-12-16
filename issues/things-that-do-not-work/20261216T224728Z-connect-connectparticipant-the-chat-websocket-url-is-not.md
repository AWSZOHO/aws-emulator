Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connect__connectparticipant.chat-websocket-url-delivers-messages-without-participant-connection connect__connectparticipant.participant-token-as-connection-token-rejected-until-connection-created
Issue-Key: connect__connectparticipant.chat-websocket-url-delivers-messages-without-participant-connection|run#20|WebSocketBadStatusException|sock = websocket.create_connection(
Issue-Key: connect__connectparticipant.participant-token-as-connection-token-rejected-until-connection-created|run#16|AssertionError|assert (code, msg) == ("AccessDeniedException", _DENIED), (
Issue-Finder-Service: com.amazonaws.connectparticipant#AmazonConnectParticipantServiceLambda
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService com.amazonaws.connectparticipant#AmazonConnectParticipantServiceLambda
Issue-Commit: 90ab7802670ab9777e8814960e23f76c9aff07da

# connect__connectparticipant: the chat WebSocket URL is not served (wss upgrade answered 404 UnknownService) and the participant-token-as-connection-token refusal carries the wrong AccessDeniedException message (2 causes)

> _Note: this issue was identified against the code base at commit `90ab7802670ab9777e8814960e23f76c9aff07da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartChatContact

## Description
Two net-new root causes on the Amazon Connect chat data plane, both grounded in failing behavioral checks listed under `### connect__connectparticipant`.

Cause 1 of 2: the chat WebSocket endpoint returned by StartChatContact/CreateParticipantConnection is not served at all.
AWS: StartChatContact (Smithy: com.amazonaws.connect#StartChatContact, PUT /contact/chat) accepts `ConnectionTypes` (ConnectionTypeList, @length min 1 max 2) and, when WEBSOCKET is requested, returns the `Websocket` member (Websocket.Url, Websocket.ConnectionExpiry). That URL is a live wss:// endpoint: an RFC 6455 upgrade to it must be answered 101 Switching Protocols, a frame `{"topic":"aws/subscribe","content":{"topics":["aws/chat"]}}` must be acknowledged with `{"topic":"aws/subscribe","content":{"status":"success","topics":["aws/chat"]}}`, and every chat item created afterwards (SendMessage) must arrive as an `aws/chat` frame with contentType `application/json` whose JSON content carries Type/Content/ContentType/ParticipantId/ParticipantRole/ContactId. The model says nothing more about the socket protocol itself, so beyond the `Websocket` member this is recorded behavior only.
Emulator: the wss upgrade to the URL the emulator itself handed out is answered with HTTP `404 Not Found`, `content-type: application/x-amz-json-1.1`, `x-amzn-errortype: UnknownService`, body `{"__type":"UnknownService","message":"could not resolve a target service from the request (no SigV4 credential scope, X-Amz-Target, or Host header)"}`. The handshake never reaches 101, so the websocket client raises WebSocketBadStatusException and nothing downstream (subscribe ack, chat frame delivery, transcript) is reachable. The front door treats the chat websocket path as an unrouted RPC request rather than as the connectparticipant chat data plane.
Why: every chat client — the Amazon Connect chat widget and every chat.js/ChatSDK integration — receives messages over this socket and never calls GetTranscript in a loop. A client built against AWS gets a hard handshake failure on an endpoint the emulator advertised as valid, so no chat conversation can be observed at all.
Fix: the front door's request routing / upgrade handling for the chat websocket URL that the connect StartChatContact handler (and the connectparticipant CreateParticipantConnection handler) mints, plus the chat-item fan-out that must push `aws/chat` frames to subscribed sockets. Note the same `404 UnknownService` upgrade answer is already filed for other services' websocket data planes (e.g. 20261118T013251Z-ivschat-the-native-chat-messaging-websocket-endpoint-is.md, 20261117T175408Z-iotsecuretunneling-the-secure-tunneling-data-plane-is-not.md); those issues do not cover the Connect chat endpoint.
Traces: connect__connectparticipant.chat-websocket-url-delivers-messages-without-participant-connection.

Cause 2 of 2: using a StartChatContact ParticipantToken where a ConnectionToken is required is refused with the wrong message.
AWS: connectparticipant SendMessage (Smithy: com.amazonaws.connectparticipant#SendMessage, POST /participant/message) takes `ConnectionToken` in the `X-Amz-Bearer` header and models AccessDeniedException (client error, HTTP 403). A participant token that has not yet been exchanged by CreateParticipantConnection is refused with code `AccessDeniedException` and the message `User is not authorized to access this resource with an explicit deny in an identity-based policy` — that sentence is fixed text in full and carries no request-derived values. (Distinctly, SendMessage on a chat that has been stopped is refused `AccessDeniedException` with the message `Access denied`, so the two refusals are not interchangeable.)
Emulator: returns `AccessDeniedException` with the message `Access denied` for the un-exchanged participant token, i.e. it uses the stopped-chat text for the explicit-deny case.
Why: a client that surfaces the service's text, or that distinguishes an explicit-deny authorization failure from a generic one by matching the message, cannot tell the two refusals apart and diverges from production on an error the participant API expects callers to handle.
Fix: the AccessDeniedException message construction in the connectparticipant connection-token validation path, which must emit the explicit-deny sentence for an unexchanged participant token and keep `Access denied` for a closed chat. This is the same root cause already filed as 20261216T215331Z-connect-connectparticipant-sns-sqs-a-participant-token-used.md, which carries only the `connect__connectparticipant__sns__sqs.third-streaming-topic-on-a-chat-rejected-while-two-topics-deliver` replay key; the check below is a second, unowned failure of it on the non-streaming chat path.
Traces: connect__connectparticipant.participant-token-as-connection-token-rejected-until-connection-created.

## Evidence
Cause 1 — connect__connectparticipant.chat-websocket-url-delivers-messages-without-participant-connection:
Expected: `websocket.create_connection(<Websocket.Url from StartChatContact>)` completes with HTTP 101 Switching Protocols, then the aws/subscribe frame is acked `{"topic": "aws/subscribe", "content": {"status": "success", "topics": ["aws/chat"]}}` and the SendMessage item arrives as an `aws/chat` frame.
Actual: `websocket._exceptions.WebSocketBadStatusException: Handshake status 404 Not Found -+-+- {'content-type': 'application/x-amz-json-1.1', 'x-amzn-errortype': 'UnknownService', ...} -+-+- {"__type":"UnknownService","message":"could not resolve a target service from the request (no SigV4 credential scope, X-Amz-Target, or Host header)"}` raised from `_handshake.py:173 _get_resp_headers`.

Cause 2 — connect__connectparticipant.participant-token-as-connection-token-rejected-until-connection-created:
Expected: `("AccessDeniedException", "User is not authorized to access this resource with an explicit deny in an identity-based policy")` (HTTP 403).
Actual: `AssertionError: SendMessage with the participant token gave ('AccessDeniedException', 'Access denied')`.
Fixed text vs values: the whole expected sentence is fixed text; no part of it is taken from the request or from emulator state.

## Steps to Reproduce
Cause 1:
1. connect.CreateInstance (CONNECT_MANAGED) and wait for ACTIVE; CreateContactFlow with a flow that parks the contact in BasicQueue.
2. connect.StartChatContact(InstanceId, ContactFlowId, ParticipantDetails, ConnectionTypes=["WEBSOCKET","CONNECTION_CREDENTIALS"]) and read Websocket.Url.
3. Open an RFC 6455 connection to that wss URL. AWS answers 101 Switching Protocols; the emulator answers HTTP 404 with x-amzn-errortype: UnknownService.
4. (Blocked by step 3) send {"topic":"aws/subscribe","content":{"topics":["aws/chat"]}}, expect the success ack, then connectparticipant.SendMessage and expect the message to arrive as an aws/chat frame.

Cause 2:
1. Same instance and holding flow; connect.StartChatContact(InstanceId, ContactFlowId, ParticipantDetails) with no ConnectionTypes, and read ParticipantToken.
2. Call connectparticipant.SendMessage(ConnectionToken=<that ParticipantToken>, ContentType="text/plain", Content="...") before any CreateParticipantConnection.
3. AWS refuses with AccessDeniedException / "User is not authorized to access this resource with an explicit deny in an identity-based policy"; the emulator refuses with AccessDeniedException / "Access denied".
