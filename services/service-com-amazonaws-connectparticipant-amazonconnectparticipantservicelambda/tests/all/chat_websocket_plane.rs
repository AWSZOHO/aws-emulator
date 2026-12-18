// SPDX-License-Identifier: CC0-1.0

//! The chat's own WebSocket data plane, driven over a real connection: the RFC 6455 opening
//! handshake the reported `Websocket$Url` completes (or refuses), the topics a client
//! subscribes to over it, and the chat items it is then delivered.
//!
//! The rule these cases assert, one level above the recorded case (one chat, one socket, one
//! subscription and one message):
//!
//! > The `Websocket$Url` a chat reports is a LIVE endpoint. An opening handshake against it
//! > is answered FROM THE CHAT STORE: one carrying a connection token that authenticates a
//! > live chat is answered `101 Switching Protocols`, one carrying a value that authenticates
//! > no chat is refused `403`, and one to any other path `404`. Over the established socket a
//! > client asks for topics with an `aws/subscribe` frame and is acknowledged the topics it
//! > is subscribed to, and from then on EVERY item appended to that chat's transcript arrives
//! > on it as an `aws/chat` frame whose `content` is the item as the transcript reports it —
//! > on that chat's sockets and on no other chat's. A chat that ENDS closes the sockets
//! > carrying it.
//!
//! The rows span what the rule generalises over: the content type and content of the item
//! delivered, the kind of value the handshake presents, the path it is made to, how many
//! sockets one chat holds, and which chat the item was appended to.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{json, Value};
use service_com_amazonaws_connectparticipant_amazonconnectparticipantservicelambda as participant;
use smithy_server_runtime::MultiServiceRouter;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;

/// The endpoint host the modelled requests address. The chat socket is NOT reached there:
/// the data plane is served on a socket of its own.
const HOST: &str = "participant.connect.us-east-1.amazonaws.com";

/// A SigV4 credential scope naming this service's signing name, which is what the router
/// resolves a request's target service from.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/\
                             execute-api/aws4_request, SignedHeaders=host, Signature=00";

/// The chat display name a started chat registers its participant with.
const DISPLAY_NAME: &str = "sim-customer";

/// The content types the chats below are started with, so a message of any of them is one
/// their contact admits (`StartChatContactRequest$SupportedMessagingContentTypes`).
const SUPPORTED_MESSAGING_CONTENT_TYPES: &[&str] =
    &["text/plain", "text/markdown", "application/json"];

/// The status a completed handshake carries (RFC 6455 §4.1).
const SWITCHING_PROTOCOLS: u16 = 101;

/// How long a case waits for one frame before failing: generous for a loaded test machine,
/// and bounded so a case that will never be answered fails instead of hanging the suite.
const FRAME_DEADLINE: Duration = Duration::from_secs(30);

/// The loopback host the core binds a resource listener on by default, and so the only
/// address these cases ever dial.
const LOOPBACK_HOST: &str = "127.0.0.1";

/// The socket a client gets from a completed handshake.
type ClientSocket = tokio_tungstenite::WebSocketStream<TcpStream>;

/// A router with just this service mounted on one shared engine, plus that engine: the store
/// a STARTED chat is registered in.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    /// This service's store in the shared engine.
    fn store(
        &self,
    ) -> ::engine::ServiceState<
        participant::state::ComAmazonawsConnectparticipantAmazonconnectparticipantservicelambdaState,
    > {
        participant::state::service_state(&*self.engine).expect("the connectparticipant store")
    }

    /// Register the chat a `StartChatContact` would have started for `participant_token`,
    /// and answer its contact id.
    fn start_chat(&self, participant_token: &str) -> String {
        let store = self.store();
        let mut state = store.lock();
        let mut session = participant::state::ChatSession::started(
            participant::state::new_id(),
            participant::state::new_id(),
            Some(DISPLAY_NAME.to_string()),
            std::time::SystemTime::now() + participant::state::CONNECTION_TOKEN_TTL,
        );
        session.supported_messaging_content_types = SUPPORTED_MESSAGING_CONTENT_TYPES
            .iter()
            .map(|content_type| (*content_type).to_string())
            .collect();
        let contact_id = session.contact_id.clone();
        state.register_session(participant_token.to_string(), session);
        contact_id
    }
}

/// A harness with just this service mounted on one shared engine.
fn harness() -> Harness {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(participant::EmulatedService::new(engine.clone()));
    Harness { router, engine }
}

/// POST `path` carrying `bearer`, answering the status and the decoded JSON body.
async fn post(harness: &Harness, path: &str, bearer: Option<&str>, body: &Value) -> (u16, Value) {
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{HOST}{path}"))
        .header("host", HOST)
        .header("content-type", "application/json")
        .header("authorization", AUTHORIZATION);
    if let Some(bearer) = bearer {
        request = request.header("x-amz-bearer", bearer);
    }
    let request = request
        .body(Bytes::from(
            serde_json::to_vec(body).expect("serialize the request body"),
        ))
        .expect("build the request");
    let response = harness.router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let document = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, document)
}

/// Exchange `participant_token` for a connection, as a chat client does, and answer the
/// connection token and the websocket URL that call reported.
async fn connect(harness: &Harness, participant_token: &str) -> (String, String) {
    let (status, body) = post(
        harness,
        "/participant/connection",
        Some(participant_token),
        &json!({"Type": ["CONNECTION_CREDENTIALS", "WEBSOCKET"]}),
    )
    .await;
    assert_eq!(status, 200, "CreateParticipantConnection: got {body:?}");
    let connection_token = body["ConnectionCredentials"]["ConnectionToken"]
        .as_str()
        .unwrap_or_else(|| panic!("no ConnectionToken: {body:?}"))
        .to_string();
    let url = body["Websocket"]["Url"]
        .as_str()
        .unwrap_or_else(|| panic!("no Websocket.Url: {body:?}"))
        .to_string();
    (connection_token, url)
}

/// The `host:port`, the path-with-query and the PORT a reported `wss://` URL names, having
/// checked its host is [`LOOPBACK_HOST`] — so the dial below reaches this emulator's own
/// socket and nothing else.
fn dialled(case: &str, url: &str) -> (String, String, u16) {
    let rest = url
        .strip_prefix("wss://")
        .unwrap_or_else(|| panic!("case {case:?}: expected a wss:// URL, got {url:?}"));
    let (authority, path_and_query) = rest
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: expected a path, got {url:?}"));
    let (host, port) = authority
        .rsplit_once(':')
        .unwrap_or_else(|| panic!("case {case:?}: expected a host:port, got {authority:?}"));
    assert_eq!(
        host, LOOPBACK_HOST,
        "case {case:?}: a case dials only the emulator's own loopback listener, got \
         {authority:?}"
    );
    let port = port
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: expected a port, got {authority:?}"));
    (authority.to_string(), format!("/{path_and_query}"), port)
}

/// Open an RFC 6455 handshake against `url`, as a WebSocket client library does: the
/// established socket, or the status a refusal carries.
async fn handshake(case: &str, url: &str) -> Result<ClientSocket, u16> {
    let (authority, path_and_query, port) = dialled(case, url);
    // The emulator's own loopback port, named as a literal: a case dials this address and
    // nothing else.
    let stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the reported socket must accept a connection, got {error}")
        });
    // The same address and path the URL names, dialled in the clear: one announced address
    // serves both schemes, and a test harness verifies no self-signed certificate.
    let dial = format!("ws://{authority}{path_and_query}");
    match tokio_tungstenite::client_async(&dial, stream).await {
        Ok((socket, response)) => {
            assert_eq!(
                response.status().as_u16(),
                SWITCHING_PROTOCOLS,
                "case {case:?}: a completed handshake must answer 101"
            );
            Ok(socket)
        }
        Err(tokio_tungstenite::tungstenite::Error::Http(response)) => {
            Err(response.status().as_u16())
        }
        Err(error) => panic!("case {case:?}: the handshake failed before any answer: {error}"),
    }
}

/// Send one frame on `socket`.
async fn send(case: &str, socket: &mut ClientSocket, frame: &Value) {
    socket
        .send(Message::Text(frame.to_string().into()))
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the frame must be sent, got {error}"));
}

/// The next frame `socket` is delivered, parsed. Fails the case when none arrives within
/// [`FRAME_DEADLINE`], rather than hanging the suite.
async fn next_frame(case: &str, socket: &mut ClientSocket) -> Value {
    match tokio::time::timeout(FRAME_DEADLINE, socket.next()).await {
        Ok(Some(Ok(Message::Text(text)))) => serde_json::from_str(text.as_str())
            .unwrap_or_else(|error| panic!("case {case:?}: frame is not JSON ({error}): {text}")),
        Ok(Some(Ok(other))) => panic!("case {case:?}: unexpected frame {other:?}"),
        Ok(Some(Err(error))) => panic!("case {case:?}: the socket failed: {error}"),
        Ok(None) => panic!("case {case:?}: the socket closed instead of delivering a frame"),
        Err(_elapsed) => panic!("case {case:?}: no frame arrived within {FRAME_DEADLINE:?}"),
    }
}

/// The `aws/subscribe` frame a chat client sends for the chat topic.
fn subscribe_frame(topics: &[&str]) -> Value {
    json!({"topic": "aws/subscribe", "content": {"topics": topics}})
}

/// Subscribe `socket` to the chat topic and assert the acknowledgement it is answered with.
async fn subscribe_to_the_chat(case: &str, socket: &mut ClientSocket) {
    send(case, socket, &subscribe_frame(&["aws/chat"])).await;
    let ack = next_frame(case, socket).await;
    assert_eq!(
        ack,
        json!({
            "topic": "aws/subscribe",
            "content": {"status": "success", "topics": ["aws/chat"]},
        }),
        "case {case:?}: expected the subscription to be acknowledged for the chat topic"
    );
}

/// The `content` of a delivered `aws/chat` frame, parsed out of the JSON text it is carried
/// as, having checked the frame's own members.
fn delivered_item(case: &str, frame: &Value) -> Value {
    assert_eq!(
        frame["topic"].as_str(),
        Some("aws/chat"),
        "case {case:?}: expected a delivered item to carry the chat topic, got {frame}"
    );
    assert_eq!(
        frame["contentType"].as_str(),
        Some("application/json"),
        "case {case:?}: expected a delivered item to state its content is JSON, got {frame}"
    );
    let text = frame["content"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected the content as text, got {frame}"));
    serde_json::from_str(text)
        .unwrap_or_else(|error| panic!("case {case:?}: content is not JSON ({error}): {text}"))
}

/// One message sent on a subscribed chat, and what the socket must be delivered for it.
struct Row {
    case: &'static str,
    content_type: &'static str,
    content: &'static str,
}

#[tokio::test]
async fn every_message_sent_on_a_chat_arrives_on_its_subscribed_socket() {
    let harness = harness();
    let contact_id = harness.start_chat("participant-token-delivery");
    let (connection_token, url) = connect(&harness, "participant-token-delivery").await;
    let mut socket = handshake("a connection token of a live chat", &url)
        .await
        .unwrap_or_else(|status| {
            panic!("the reported URL must complete a handshake, got {status}")
        });
    subscribe_to_the_chat("a connection token of a live chat", &mut socket).await;

    // The rows span what the rule generalises over: the content type the chat was started
    // with and the content it carries, including one whose content is itself JSON.
    let rows = [
        Row {
            case: "a plain-text message",
            content_type: "text/plain",
            content: "hello",
        },
        Row {
            case: "a markdown message",
            content_type: "text/markdown",
            content: "**hello**",
        },
        Row {
            case: "a message whose content is JSON",
            content_type: "application/json",
            content: r#"{"templateType":"ListPicker"}"#,
        },
        Row {
            case: "a message carrying one character",
            content_type: "text/plain",
            content: "x",
        },
    ];
    for Row {
        case,
        content_type,
        content,
    } in rows
    {
        let (status, sent) = post(
            &harness,
            "/participant/message",
            Some(&connection_token),
            &json!({"ContentType": content_type, "Content": content}),
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: SendMessage got {sent:?}");

        let frame = next_frame(case, &mut socket).await;
        let item = delivered_item(case, &frame);
        for (member, expected) in [
            ("Type", "MESSAGE"),
            ("Content", content),
            ("ContentType", content_type),
            ("ContactId", contact_id.as_str()),
            ("InitialContactId", contact_id.as_str()),
            ("DisplayName", DISPLAY_NAME),
            (
                "Id",
                sent["Id"].as_str().expect("SendMessage reports an Id"),
            ),
            (
                "AbsoluteTime",
                sent["AbsoluteTime"]
                    .as_str()
                    .expect("SendMessage reports an AbsoluteTime"),
            ),
        ] {
            assert_eq!(
                item[member].as_str(),
                Some(expected),
                "case {case:?}: expected {member} {expected:?}, got {item}"
            );
        }
        assert!(
            item["ParticipantId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {case:?}: expected the sending participant, got {item}"
        );
        assert_eq!(
            item["ParticipantRole"].as_str(),
            Some("CUSTOMER"),
            "case {case:?}: expected the participant's role, got {item}"
        );
    }
}

#[tokio::test]
async fn a_handshake_is_answered_from_the_chat_store() {
    let harness = harness();
    harness.start_chat("participant-token-admission");
    let (_, url) = connect(&harness, "participant-token-admission").await;
    let (authority, _, _) = dialled("the reported URL", &url);

    // A second chat whose participant has left: its connection token authenticates nobody
    // from then on.
    harness.start_chat("participant-token-left");
    let (gone_token, gone_url) = connect(&harness, "participant-token-left").await;
    let (status, body) = post(
        &harness,
        "/participant/disconnect",
        Some(&gone_token),
        &json!({}),
    )
    .await;
    assert_eq!(status, 200, "DisconnectParticipant: got {body:?}");

    // The rows span what the rule generalises over: which kind of value the handshake
    // presents, whether it presents one at all, and which path it is made to.
    let refused: Vec<(&str, String)> = vec![
        (
            "a value no chat ever issued",
            format!("wss://{authority}/participant/websocket?connectionToken=no-such-token"),
        ),
        (
            "a participant token, which is not a connection token",
            format!(
                "wss://{authority}/participant/websocket\
                 ?connectionToken=participant-token-admission"
            ),
        ),
        (
            "no connection token at all",
            format!("wss://{authority}/participant/websocket"),
        ),
        (
            "an empty connection token",
            format!("wss://{authority}/participant/websocket?connectionToken="),
        ),
        ("the connection token of a chat that ended", gone_url),
    ];
    for (case, refused_url) in refused {
        let answered = handshake(case, &refused_url).await;
        assert_eq!(
            answered.err(),
            Some(403),
            "case {case:?}: expected the handshake to be refused 403"
        );
    }

    // And a path this socket does not serve names nothing on it, whatever credential it
    // carries.
    for (case, path) in [
        ("the chat socket's root", "/"),
        ("another path of this service", "/participant/message"),
        ("a path one segment deeper", "/participant/websocket/extra"),
    ] {
        let answered = handshake(
            case,
            &format!("wss://{authority}{path}?connectionToken=participant-token-admission"),
        )
        .await;
        assert_eq!(
            answered.err(),
            Some(404),
            "case {case:?}: expected the handshake to be refused 404"
        );
    }
}

#[tokio::test]
async fn an_item_reaches_every_socket_of_its_own_chat_and_no_other_chats() {
    let harness = harness();
    let first_contact = harness.start_chat("participant-token-fan-out");
    let (first_token, first_url) = connect(&harness, "participant-token-fan-out").await;
    // A second socket of the SAME chat, opened with a connection of its own, as a second
    // browser tab of one participant holds.
    let (_, second_url) = connect(&harness, "participant-token-fan-out").await;
    let other_contact = harness.start_chat("participant-token-other-chat");
    let (other_token, other_url) = connect(&harness, "participant-token-other-chat").await;

    let mut first = handshake("the chat's first socket", &first_url)
        .await
        .expect("the first socket completes its handshake");
    let mut second = handshake("the chat's second socket", &second_url)
        .await
        .expect("the second socket completes its handshake");
    let mut other = handshake("another chat's socket", &other_url)
        .await
        .expect("the other chat's socket completes its handshake");
    subscribe_to_the_chat("the chat's first socket", &mut first).await;
    subscribe_to_the_chat("the chat's second socket", &mut second).await;
    subscribe_to_the_chat("another chat's socket", &mut other).await;

    let (status, sent) = post(
        &harness,
        "/participant/message",
        Some(&first_token),
        &json!({"ContentType": "text/plain", "Content": "to both sockets"}),
    )
    .await;
    assert_eq!(status, 200, "SendMessage on the first chat: got {sent:?}");
    for (case, socket) in [
        ("the chat's first socket", &mut first),
        ("the chat's second socket", &mut second),
    ] {
        let item = delivered_item(case, &next_frame(case, socket).await);
        assert_eq!(
            (item["Content"].as_str(), item["ContactId"].as_str()),
            (Some("to both sockets"), Some(first_contact.as_str())),
            "case {case:?}: every socket of the chat is delivered its item, got {item}"
        );
    }

    // The other chat's socket was delivered nothing of that chat: the first frame it ever
    // reads is its OWN chat's item.
    let (status, sent) = post(
        &harness,
        "/participant/message",
        Some(&other_token),
        &json!({"ContentType": "text/plain", "Content": "to the other chat"}),
    )
    .await;
    assert_eq!(status, 200, "SendMessage on the other chat: got {sent:?}");
    let case = "another chat's socket";
    let item = delivered_item(case, &next_frame(case, &mut other).await);
    assert_eq!(
        (item["Content"].as_str(), item["ContactId"].as_str()),
        (Some("to the other chat"), Some(other_contact.as_str())),
        "case {case:?}: a socket reads only its own chat's items, got {item}"
    );
}

#[tokio::test]
async fn an_idle_socket_is_kept_alive_and_a_chat_that_ends_closes_it() {
    let harness = harness();
    harness.start_chat("participant-token-lifecycle");
    let (connection_token, url) = connect(&harness, "participant-token-lifecycle").await;
    let case = "an open chat socket";
    let mut socket = handshake(case, &url)
        .await
        .expect("the reported URL completes a handshake");
    subscribe_to_the_chat(case, &mut socket).await;

    // The heartbeat an idle client keeps the connection alive with is answered.
    send(case, &mut socket, &json!({"topic": "aws/heartbeat"})).await;
    assert_eq!(
        next_frame(case, &mut socket).await,
        json!({"topic": "aws/heartbeat"}),
        "case {case:?}: expected the heartbeat to be answered"
    );

    // The chat ENDS: its data plane does not outlive it, so the socket is closed. Read
    // until the stream ends rather than waiting a fixed time for it.
    let (status, body) = post(
        &harness,
        "/participant/disconnect",
        Some(&connection_token),
        &json!({}),
    )
    .await;
    assert_eq!(status, 200, "DisconnectParticipant: got {body:?}");
    let closed = tokio::time::timeout(FRAME_DEADLINE, async {
        while let Some(frame) = socket.next().await {
            match frame {
                Ok(Message::Close(_)) | Err(_) => break,
                Ok(_) => continue,
            }
        }
    })
    .await;
    assert!(
        closed.is_ok(),
        "case {case:?}: a chat that ended must close the socket carrying it"
    );
}
